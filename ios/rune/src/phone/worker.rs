use super::*;
#[cfg(feature = "simulator-tests")]
mod failures;
use gtd_core::{Access::Owner, Edit, Interactive, Library, Snapshots, Update};
use std::{
    sync::mpsc::Receiver,
    time::{SystemTime, UNIX_EPOCH},
};

macro_rules! measure {
    ($path:expr, $label:literal, $operation:expr) => {{
        #[cfg(feature = "simulator-tests")]
        {
            failures::measure($path, $label, || $operation)
        }
        #[cfg(not(feature = "simulator-tests"))]
        {
            $operation
        }
    }};
}

pub(super) enum Request {
    StartReview(Option<String>),
    Activity(Option<String>, usize),
    Sort(gtd_core::SortView, gtd_core::SortMode),
    Preview(gtd_core::RetentionPolicy),
    Resolve(
        gtd_core::replication::Key,
        gtd_core::replication::Resolution,
    ),
    Batch(Vec<TaskWrite>),
    Reminder(gtd_core::edit_draft::ReminderSave),
    Reconcile(gtd_core::replication::SyncHealth, String),
    Search(u64, String, Option<String>, usize),
    Editors(Vec<EditorDraft>),
    Send(String, LibraryWrite),
    Checkpoint(u64, CaptureDraft),
    Discard,
    Capture(CaptureDraft),
    Write(LibraryWrite),
    Refresh,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

struct Snapshot {
    tasks: TaskSnapshot,
    index: gtd_core::task_view::TaskIndex,
    notes: Vec<NoteRecord>,
    platform: platform::Read,
}

fn read(
    db: &Library,
    activity_task: Option<&str>,
    activity_limit: usize,
) -> Result<Snapshot, Error> {
    let clock_ms = now();
    let (tasks, notes, platform) = db.read_snapshot(|q| {
        let status = q.installation_status(Owner)?;
        let activity = q.activity(Owner, "", None, activity_task, activity_limit)?;
        Ok((
            TaskSnapshot::read(q, Owner, clock_ms)?,
            q.search_notes(Owner, "")?,
            platform::Read {
                can_edit_policies: matches!(status.role,
                    gtd_core::replication::InstallationRole::Active |
                    gtd_core::replication::InstallationRole::Replica(gtd_core::replication::ReplicaScope::Owner))
                    && !matches!(status.replica, Some(gtd_core::replication::ReplicaStatus::Unavailable(_))),
                policy: q.retention_policy(Owner)?,
                aging: q.inactivity_policy(Owner)?,
                people: q.participants(Owner)?,
                automation: q.automation_summary(Owner)?,
                project_only: status.role.project_only(),
                conflicts: if matches!(
                    status.replica,
                    Some(gtd_core::replication::ReplicaStatus::Ready(_))
                ) {
                    q.replication_conflicts(Owner)?
                } else {
                    vec![]
                },
                replica: status.replica,
                more_activity: activity.more,
                activity_task: activity_task.map(str::to_owned),
                activity: activity.hits.into_iter().filter_map(|h| h.event).collect(),
                reviews: q.rediscover(Owner, clock_ms)?,
                available_review_scopes: if status.role.project_only() {
                    Vec::new()
                } else {
                    q.available_review_scopes(Owner, clock_ms)?
                },
            },
        ))
    })?;
    let index = gtd_core::task_view::TaskIndex::new(&tasks.data);
    Ok(Snapshot { tasks, index, notes, platform })
}

pub(super) fn run(path: String, rx: Receiver<Request>, ui: AppHandle<Phone>, replica: bool) {
    let opened = measure!(
        &path,
        "open",
        (if replica {
            Library::open_current(&path)
        } else {
            Library::open(&path)
        })
        .and_then(|mut db| {
            if db.replica_status(Owner)?.is_some() != replica {
                return Err(Error::Denied);
            }
            // A developer-launched recovery names the exact conflicts and saved
            // decision IDs approved by the owner. Normal launches skip this.
            let recovery_failed = replica && std::env::var("NEXT_REVIEW_RECOVERY")
                .ok().is_some_and(|manifest| {
                    let Ok(repairs) = serde_json::from_str::<Vec<(String, Vec<String>)>>(&manifest)
                        else { return true };
                    repairs.into_iter().any(|(conflict, choices)|
                        db.recover_duplicate_review(Owner, &conflict, &choices).is_err())
                });
            let draft = db.recover_capture(Owner)?;
            #[cfg(feature = "simulator-tests")]
            failures::seed(&mut db)?;
            let data = measure!(&path, "initial-snapshot", read(&db, None, 100))?;
            let editors = db.recover_editors(Owner)?;
            Ok((db, draft, data, editors, recovery_failed))
        })
    );
    let Ok((mut db, draft, initial, editors, recovery_failed)) = opened.inspect_err(|e| e.diagnose("open")) else {
        ui.update(|s, _| s.error = Some("Couldn’t open your library. Reopen Next to retry."));
        return;
    };
    ui.update(move |s, tx| {
        s.data = Some(initial.tasks);
        s.index = initial.index;
        s.notes = initial.notes;
        s.publish(initial.platform);
        if recovery_failed {
            s.error = Some("Review recovery stopped. Check the current sync conflicts.");
        }
        s.threads.restore(editors);
        if let Some(draft) = draft {
            s.edit(Sheet::Capture, &draft.fields().title, tx);
            s.draft = draft;
        }
    });
    let mut activity_task = None;
    let mut activity_limit = 100;
    let mut waiting_reviews = HashMap::<Option<String>, String>::new();
    for request in rx {
        let loading_activity = matches!(&request, Request::Activity(..));
        let pull_result = matches!(&request, Request::Reconcile(..))
            || (!replica && matches!(&request, Request::Refresh));
        let refreshing = matches!(
            &request,
            Request::Refresh | Request::Reconcile(..) | Request::Activity(..)
        );
        let completes = |write: &TaskWrite| matches!(write, TaskWrite::Update(Update {
            edit: Edit::CompleteTask { .. }, ..
        }));
        let completing = match &request {
            Request::Write(LibraryWrite::Task { write, .. }) => completes(write),
            Request::Batch(commands) => commands.iter().any(completes),
            _ => false,
        };
        let marking_all_read = matches!(&request, Request::Batch(commands)
            if !commands.is_empty() && commands.iter().all(|command| {
                matches!(command, TaskWrite::Update(Update {
                    edit: Edit::AcknowledgeActivity { .. }, ..
                }))
            }));
        let mut pass = None;
        let mut sent = None;
        let result = match request {
            Request::StartReview(area) => {
                if replica {
                    match db.pending_review_start(Owner, area.as_deref()).inspect_err(|e| e.diagnose("pending_review")) {
                        Ok(Some(op)) => {
                            waiting_reviews.insert(area.clone(), op);
                            ui.update(move |s, _| {
                                s.review_starts.insert(area, ReviewStart::WaitingForSync);
                                s.sync_now();
                            });
                            continue;
                        }
                        Err(error) => {
                            ui.update(move |s, _| {
                                s.review_starts.remove(&area);
                                s.error = Some(message(error));
                            });
                            continue;
                        }
                        Ok(None) => {}
                    }
                }
                let op = id();
                let command = LibraryWrite::review(area.clone(), op.clone(),
                    gtd_core::ReviewCommand::PrepareRediscover,
                    || getrandom::u64().expect("system random source"));
                let saved = db.execute_outcome(Owner, command, now());
                // Preparing a window changes review receipts and queue membership only.
                // Existing task and note projections can render its first card immediately.
                let reviews = db.rediscover(Owner, now()).inspect_err(|e| e.diagnose("review_snapshot"));
                let active = reviews.as_ref().is_ok_and(|windows| windows.iter()
                    .any(|w| w.area == area && !w.items.is_empty()));
                let queued = saved.as_ref().is_ok_and(|outcome|
                    matches!(outcome.admission, gtd_core::Admission::Pending));
                if queued && !active {
                    waiting_reviews.insert(area.clone(), op);
                }
                ui.update(move |s, _| {
                    s.review_starts.remove(&area);
                    match reviews {
                        Ok(windows) => s.host.read.reviews = windows,
                        Err(_) => {
                            s.refresh_failed = true;
                            s.send(Request::Refresh);
                        }
                    }
                    if queued {
                        if !active { s.review_starts.insert(area, ReviewStart::WaitingForSync); }
                        s.sync_now();
                    } else if let Err(error) = saved
                        && !(active && matches!(error, Error::Stale))
                    {
                        s.error = Some(message(error));
                    }
                });
                continue;
            }
            Request::Activity(task, limit) => {
                activity_task = task;
                activity_limit = limit;
                Ok(())
            }
            Request::Preview(policy) => {
                let result = db.preview_cleanup(Owner, policy, now()).inspect_err(|e| e.diagnose("preview"));
                ui.update(move |s, _| {
                    s.busy = false;
                    match result {
                        Ok(preview) => {
                            s.sheet = Some(Sheet::Preview(Some(preview)));
                        }
                        Err(error) => s.error = Some(message(error)),
                    }
                });
                continue;
            }
            Request::Resolve(key, choice) => db.resolve_conflict(Owner, &key, choice, now()).inspect_err(|e| e.diagnose("resolve")),
            Request::Sort(view, mode) => db.set_sort(Owner, view, mode).inspect_err(|e| e.diagnose("sort")),
            Request::Batch(commands) => {
                #[cfg(feature = "simulator-tests")]
                {
                    failures::batch(&path, &mut db, commands)
                }
                #[cfg(not(feature = "simulator-tests"))]
                {
                    db.execute_batch(Owner, commands, now()).map(|_| ())
                }
            }
            Request::Reminder(save) => save.resolve(&db).inspect_err(|e| e.diagnose("reminder")).and_then(|update| {
                #[cfg(feature = "simulator-tests")]
                failures::before_reminder(&path, &update)?;
                db.execute_outcome(Owner, TaskWrite::Update(update).into(), now())
                    .map(|_| ())
            }),
            Request::Reconcile(health, status) => {
                pass = Some((health, status));
                Ok(())
            }
            Request::Search(generation, query, area, limit) => {
                let page = measure!(
                    &path,
                    "search",
                    db.search(Owner, &query, area.as_deref(), None, limit).inspect_err(|e| e.diagnose("search"))
                );
                ui.update_if(move |s, _| {
                    if s.search_generation != generation {
                        return false;
                    }
                    match page {
                        Ok(page) => s.results = Some(page),
                        Err(_) => s.error = Some("Search unavailable. Try again."),
                    }
                    true
                });
                continue;
            }
            Request::Editors(drafts) => {
                if let Err(e) = db.checkpoint_editors(Owner, &drafts) {
                    e.diagnose("checkpoint_editors");
                    ui.update(|s, _| s.error = Some("Note draft not saved. Keep Next open."));
                }
                continue;
            }
            Request::Send(key, write) => {
                sent = Some(key);
                db.execute_outcome(Owner, write, now()).map(|_| ())
            }
            Request::Checkpoint(version, draft) => {
                let result = measure!(&path, "draft", db.checkpoint_capture(Owner, Some(&draft)))
                    .inspect_err(|e| e.diagnose("checkpoint_capture"));
                ui.update_if(move |s, _| {
                    if version != s.checkpoint || s.sheet.is_none() {
                        return false;
                    }
                    if result.is_ok() {
                        s.saved = version;
                    } else {
                        s.error = Some("Draft not saved. Keep this window open.");
                    }
                    true
                });
                continue;
            }
            Request::Discard => db.checkpoint_capture(Owner, None).inspect_err(|e| e.diagnose("discard")),
            Request::Capture(mut draft) => {
                #[cfg(feature = "simulator-tests")]
                let _lock = failures::before_save(&path, &mut db, &draft);
                let result = measure!(
                    &path,
                    "capture",
                    db.capture_outcome(Owner, &mut draft, now()).inspect_err(|e| e.diagnose("capture")).map(|_| ())
                );
                #[cfg(feature = "simulator-tests")]
                if result.is_ok() {
                    failures::after_save(&mut db, &draft);
                }
                result
            }
            Request::Write(write) => {
                #[cfg(feature = "simulator-tests")]
                let injected = failures::before_write(&path, &write);
                #[cfg(not(feature = "simulator-tests"))]
                let injected: Result<(), Error> = Ok(());
                injected.and_then(|()| db.execute_outcome(Owner, write, now()).map(|_| ()))
            }
            Request::Refresh if !replica => db.run_maintenance(Owner, now(), 32).inspect_err(|e| e.diagnose("maintenance")).map(|_| ()),
            Request::Refresh => Ok(()),
        };
        let show_all_activity = marking_all_read && result.is_ok();
        let refresh_ok = result.is_ok();
        if show_all_activity {
            activity_task = None;
            activity_limit = 100;
        }
        // An accepted write must never be retried just because its follow-up read failed.
        let snapshot = measure!(
            &path,
            "refresh-snapshot",
            read(&db, activity_task.as_deref(), activity_limit).inspect_err(|e| e.diagnose("snapshot"))
        );
        let stale = matches!(
            &result,
            Err(Error::Stale | Error::TitleConflict(_) | Error::NoteConflict { .. })
        );
        let mut settled_reviews = Vec::new();
        if let Ok(snapshot) = &snapshot {
            waiting_reviews.retain(|area, op| {
                use gtd_core::CommandStatus::*;
                let active = snapshot.platform.reviews.iter().any(|w| &w.area == area && !w.items.is_empty());
                let status = db.command_status(Owner, op).inspect_err(|e| e.diagnose("review_status"));
                let pending = matches!(status, Ok(Some(Pending | Reconciling | AwaitingProjection)) | Err(Error::Storage(_)));
                if !active && pending { return true; }
                let failed = !active && !matches!(status, Ok(Some(Confirmed | Reviewed)));
                settled_reviews.push((area.clone(), failed));
                false
            });
        }
        ui.update(move |s, tx| {
            if let Some(key) = sent {
                s.sent(&key, result, tx);
            } else if refreshing {
                if result.is_err() {
                    s.error = Some("Maintenance did not finish. Refresh to retry.");
                }
                if let Some((health, status)) = pass {
                    tx.instant();
                    s.host.status = status;
                    s.host.sync = Some(if snapshot.is_ok() {
                        health
                    } else {
                        gtd_core::replication::SyncHealth::Failed
                    });
                }
            } else {
                if matches!(s.attempt, Some(Attempt::Single(LibraryWrite::ReorderView(_), _)))
                    && s.row_drag.take().is_some()
                {
                    s.animate_panel(tx);
                }
                match result {
                    Ok(()) => {
                        if completing {
                            s.host.call("completion-haptic");
                            if s.detail.is_some() {
                                tx.animated();
                            }
                        }
                        s.finished(tx);
                        if show_all_activity && matches!(s.sheet, Some(Sheet::Unseen)) {
                            if snapshot.is_ok() {
                                s.sheet = Some(Sheet::Activity);
                                s.activity_limit = 100;
                            } else {
                                s.open_activity(Sheet::Activity, tx);
                            }
                            tx.scroll_to_y("fields-Activity", 0.);
                        }
                    }
                    Err(error) => {
                        s.busy = false;
                        if matches!(s.attempt, Some(Attempt::Undo))
                            || (matches!(s.attempt, Some(Attempt::Batch(..))) && !matches!(error, Error::Storage(_)))
                        {
                            s.attempt = None;
                        }
                        s.error = Some(message(error));
                    }
                }
            }
            s.refresh_failed = snapshot.is_err();
            if let Ok(Snapshot { tasks: data, index, notes, platform: read }) = snapshot {
                s.notes = notes;
                let prior_key = s.list_key();
                for (index, path) in s.projects.iter_mut().enumerate() {
                    if let Some(Location::Project(id)) = path
                        && !(if index == Tab::All as usize && s.closed_project_path {
                            data.completed.iter().any(|p| &p.id == id)
                        } else {
                            data.projects.iter().any(|p| &p.id == id)
                        })
                    {
                        *path = None;
                        s.selection[index] = None;
                        if index == Tab::All as usize {
                            s.closed_project_path = false;
                        }
                    }
                }
                if s.area
                    .as_ref()
                    .is_some_and(|id| !data.areas.iter().any(|area| &area.id == id))
                {
                    s.area = None;
                }
                for (view, filters) in &mut s.task_filters {
                    view.reconcile(filters, None, &data.projects, &data.completed);
                }
                gtd_core::task_view::View::Notes.reconcile(
                    &mut s.filters,
                    None,
                    &data.projects,
                    &data.completed,
                );
                if prior_key != s.list_key() {
                    s.set_selection(false);
                    s.restore_scroll(tx);
                }
                let was_active = s
                    .selected()
                    .is_some_and(|t| t.completed_ms.is_none() && t.dropped.is_none());
                s.data = Some(data);
                s.index = index;
                if stale {
                    if matches!(s.sheet, Some(Sheet::Resolve(_))) {
                        s.sheet = Some(s.host.sync_sheet());
                        s.host.status =
                            "This conflict changed. Open its current details to review.".into();
                    }
                    s.review_stale_edit();
                }
                if s.sheet.is_none()
                    && s.selected().is_none_or(|t| {
                        was_active && (t.completed_ms.is_some() || t.dropped.is_some())
                    })
                {
                    s.detail = None;
                }
                s.publish(read);
                if (loading_activity || show_all_activity) && matches!(s.sheet, Some(Sheet::Activity)) {
                    s.animate_panel(tx);
                }
                let limit = s
                    .results
                    .as_ref()
                    .map_or(50, |page| page.hits.len().max(50));
                s.refresh_search(limit);
            }
            s.start_undo_timer();
            for (area, failed) in settled_reviews {
                s.review_starts.remove(&area);
                if failed && s.in_review() && s.area == area {
                    s.error = Some("Review changed during sync. Open the current review.");
                }
            }
            if pull_result && s.host.refreshing {
                s.finish_pull(refresh_ok && !s.refresh_failed);
            }
        });
    }
}
