use gtd_core::{
    Admission, HostCommands as _, Interactive as _, LibraryWrite, Queries as _, Snapshots as _,
    TaskWrite,
};
mod area;
mod bulk;
mod capture;
mod codex;
use capture::restore_panel;
mod appearance;
mod controls;
mod copy;
mod home;
mod hotkey;
mod inactivity;
mod journal;
mod manage;
mod notifications;
mod organization;
mod preferences;
mod reminders;
mod reorder;
mod review;
mod search;
mod sync;
mod task_actions;
mod undo;
mod views;
mod workspace;
use gtd_core::{Access::Owner, CaptureDefaults, CaptureDraft, CaptureFields, Error, Library, Task};
use gtd_core::{List, Location, Update};
use organization::DestinationField;
use preferences::Preferences;
use rune::{App, AppHandle, AppSpec, Key, TextEdit, Tx, WindowOptions, WindowSpec};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(test)]
use workspace::reload;
use workspace::{refresh_after, refresh_external, refresh_outcomes};

const SIZE: (f32, f32) = (1280., 800.);
const SETTINGS: (f32, f32) = (560., 660.);
const PANEL: (f32, f32) = (560., 220.);
const EXPANDED_PANEL: (f32, f32) = (560., 550.);

enum Request {
    Destinations(u64),
    Refresh,
    Sort(gtd_core::SortView, gtd_core::SortMode),
    Reorder(gtd_core::ReorderView),
    Search(search::Query),
    Sweep,
    Review(Option<String>, String, gtd_core::ReviewCommand),
    AgentAccess(u64, gtd_core::agents::Manage),
    StartCodex(i64, String),
    StopCodex,
    AcknowledgeCodex,
    Clients(Option<gtd_core::agents::Change>),
    ReplicaStatus,
    Sync(sync::Action),
    SyncRefresh,
    FinishSync(rune::QuitCleanup),
    PreviewRetention(gtd_core::RetentionPolicy),
    Inactivity(
        Option<gtd_core::SetInactivityPolicy>,
        Option<(String, gtd_core::RetentionPreview)>,
    ),
    Permission(rune_notify::Permission),
    Alerts(gtd_core::alerts::Preferences),
    Deliver,
    Confirm(Vec<String>),
    Observed(gtd_core::NativeReminders),
    Reminder(gtd_core::edit_draft::ReminderSave),
    SaveParticipant(gtd_core::Participant),
    Manage(String, gtd_core::Management),
    Area(gtd_core::ChangeArea),
    ProjectArea(gtd_core::SetProjectArea),
    CloseProject(gtd_core::CloseProject),
    Place(organization::Creation),
    Checkpoint(u64, Option<CaptureDraft>),
    Editors(Vec<gtd_core::edit_draft::EditorDraft>),
    Capture(CaptureDraft),
    Update(Update),
    MarkSeen(Vec<Update>),
    Bulk(bulk::Batch),
    Delete(gtd_core::Deletion),
    Note(String, TaskWrite),
    Convert(gtd_core::Conversion, Option<String>),
}

struct Home {
    appearance: rune::ColorScheme,
    connection: sync::Session,
    preferences: AppHandle<Preferences>,
    automation: gtd_core::AutomationSummary,
    inactivity: gtd_core::InactivityPolicy,
    controls: controls::Controls,
    data: gtd_core::task_view::TaskRows,
    index: home::RowIndex,
    undo: Option<undo::TaskUndo>,
    selection: bulk::Selection,
    review: review::Review,
    management: Option<manage::Dialog>,
    find: search::Search,
    yesterday: String,
    org: organization::Organization,
    journal: journal::Journal,
    worker: mpsc::Sender<Request>,
    pending: bool,
    people: Vec<gtd_core::Participant>,
    clock_ms: i64,
    permission: rune_notify::Permission,
    sections: home::Sections,
    reminder: Option<reminders::Draft>,
    lift: Option<reorder::Lift>,
    list: List,
    kept: Vec<gtd_core::task_view::Checked>,
    today: String,
    task_action: Option<task_actions::TaskAction>,
    draft: Option<home::Draft>,
    status: Option<&'static str>,
    panel: AppHandle<CapturePanel>,
}

struct CaptureTarget {
    location: Location,
    label: String,
    next: bool,
    reminder: bool,
}

struct CapturePanel {
    appearance: rune::ColorScheme,
    destination_request: u64,
    checkpoint_request: u64,
    destination: organization::QuickDestination,
    people: Vec<gtd_core::Participant>,
    target: Option<CaptureTarget>,
    title: TextEdit,
    busy: bool,
    error: Option<&'static str>,
    draft: CaptureDraft,
    note_title: TextEdit,
    assignee: TextEdit,

    today: Option<rune_headless::DateValue>,
    permission: rune_notify::Permission,
    reminder: Option<reminders::Picker>,
    worker: mpsc::Sender<Request>,
    panel: AppHandle<CapturePanel>,
}

fn show(panel: &AppHandle<CapturePanel>, target: Option<CaptureTarget>) {
    panel.place(
        rune::DisplayTarget::UnderPointer,
        rune::OverlayPlacement::Edge {
            edge: rune::ScreenEdge::Top,
            margin: 180.,
            align: rune::Align::Center,
            inset: 0.,
        },
    );
    panel.update(move |s, tx| {
        if !s.busy && !s.draft.has_text() {
            let with_reminder = target.as_ref().is_some_and(|target| target.reminder);
            s.target = target;
            s.destination = Default::default();
            if with_reminder != s.reminder.is_some() {
                s.toggle_reminder(tx);
            }
            s.draft = CaptureDraft::default();
            s.error = None;
        }
        s.title.focused = true;
        tx.focus("title", false);
    });
    panel.open();
}

fn id() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("system random source");
    format!("{:032x}", u128::from_ne_bytes(bytes))
}

fn database(path: &std::path::Path) -> Result<impl gtd_core::Application, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    Library::open(path).map_err(|e| format!("{e:?}"))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

#[derive(Clone, Copy)]
enum Refresh {
    Background,
    Immediate,
    TaskFeedback,
    Next(i64),
    Attention(i64),
}

impl Refresh {
    fn for_update(input: &Update, version: Option<i64>) -> Self {
        match (&input.edit, version) {
            (gtd_core::Edit::SetNext(_), Some(v)) => Self::Next(v),
            (
                gtd_core::Edit::AcknowledgeActivity { .. }
                | gtd_core::Edit::AcknowledgeEvent { .. },
                Some(v),
            ) => Self::Attention(v),
            _ => Self::after_edit(task_feedback(input)),
        }
    }

    fn after_edit(feedback: bool) -> Self {
        if feedback {
            Self::TaskFeedback
        } else {
            Self::Immediate
        }
    }
}

fn task_feedback(update: &Update) -> bool {
    matches!(
        update.edit,
        gtd_core::Edit::MoveTask { .. }
            | gtd_core::Edit::PutBack { .. }
            | gtd_core::Edit::SetNext(_)
            | gtd_core::Edit::CompleteTask { .. }
            | gtd_core::Edit::DropTask { .. }
            | gtd_core::Edit::RestoreTask { .. }
            | gtd_core::Edit::SetMaybeLater { .. }
    )
}

fn finish_update(
    home: &AppHandle<Home>,
    library: &Result<impl gtd_core::Snapshots, String>,
    result: Result<gtd_core::Outcome, Error>,
    mode: Refresh,
    version: &mut Option<i64>,
) {
    if let Ok(db) = library {
        refresh_outcomes(
            home,
            db,
            version,
            mode,
            result.as_ref().map(std::slice::from_ref),
        );
    }
    home.update(move |s, tx| {
        let advance = matches!(s.find.reviewing.take(), Some(search::ReviewAction::Next))
            && result.is_ok()
            && s.find.catching_up;
        s.finish(result.map(drop));
        s.focus_neighbor(tx);
        if advance {
            s.advance_activity(tx);
        }
        if let Some(task) = s.detail() {
            tx.scroll_into_view(s.row_key(&task.id));
        }
    });
}

fn delivery_changed(home: &AppHandle<Home>, result: Result<bool, Error>) -> bool {
    result.unwrap_or_else(|_| {
        home.update(|s, _| s.status = Some("Couldn’t verify reminder delivery. Check Next."));
        false
    })
}

fn serve(
    path: PathBuf,
    home: AppHandle<Home>,
    panel: AppHandle<CapturePanel>,
    settings: AppHandle<Preferences>,
    requests: mpsc::Receiver<Request>,
    mut sweeps: Option<inactivity::Sweeps>,
) {
    let mut library = database(&path);
    let mut alerts = notifications::Destination::load(
        &path,
        &settings,
        library
            .as_ref()
            .is_ok_and(|db| db.can_run_shared_jobs() == Ok(true)),
    );
    if !path.with_added_extension("alerts").exists()
        && let Ok(handle) = std::env::var("NEXT_INITIAL_ALERT_HANDLE")
        && let Ok(db) = &library
    {
        alerts.configure(
            db,
            gtd_core::alerts::Preferences {
                mask: 7,
                handle: handle.clone(),
            },
            now_ms(),
            &settings,
        );
        settings.update(move |s, _| s.alert_handle = TextEdit::new(handle));
        home.update(|s, _| notifications::enable(s.worker.clone()));
    }
    let mut allowed = false;
    if let Ok(db) = &mut library {
        // Queue draft recovery before Quick Entry reports its date is ready.
        restore_panel(db, &panel);
        if let Ok(today) = db.local_date(now_ms()) {
            panel.update(move |s, _| s.today = rune_headless::DateValue::parse(&today));
        }
    }
    let mut service = sync::Service::start(&path, &home, &settings);
    let mut codex = codex::Listener::new(&path, &settings);
    let mut version = library.as_ref().ok().and_then(|db| db.data_version().ok());
    match &mut library {
        Ok(db) => match &mut sweeps {
            Some(sweeps) => sweeps.run(&home, db, true, &mut version),
            None => refresh_after(&home, db, Refresh::Immediate, &mut version),
        },
        Err(message) => {
            eprintln!("{message}");
            home.update(|s, _| s.status = Some("Couldn’t open the local library."));
        }
    }
    if let Ok(db) = &mut library {
        let recovered = db.recover_editors(Owner);
        home.update(move |s, tx| match recovered {
            Ok(drafts) => s.restore_editors(drafts, tx),
            Err(_) => s.status = Some("Couldn’t recover local edits."),
        });
    }
    const CLOCK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(15);
    const LIBRARY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);
    // The startup snapshot already includes the clock and Review windows.
    notifications::check(home.clone());
    let started = std::time::Instant::now();
    let mut tick = started + CLOCK_INTERVAL;
    let mut check = started + LIBRARY_INTERVAL;
    let mut withdraw = true;
    let mut deferred_request = None;
    loop {
        if std::time::Instant::now() >= check {
            service.poll(&path, &settings);
            codex.poll();
            if allowed && let Ok(db) = &library {
                alerts.poll(db, now_ms(), &settings);
            }
            if let Ok(db) = &library
                && refresh_external(&home, db, &mut version)
            {
                withdraw = true;
            }
            check = std::time::Instant::now() + LIBRARY_INTERVAL;
        }
        if (std::mem::take(&mut withdraw) || std::time::Instant::now() >= tick)
            && rune_notify::available()
            && let Ok(db) = &mut library
            && notifications::withdraw(db, &home).is_err()
        {
            home.update(|s, _| s.status = Some("Couldn’t remove an old notification. Will retry."));
        }
        if std::time::Instant::now() >= tick {
            let now = now_ms();
            if let Ok(db) = &library
                && let Ok((today, yesterday)) = db.local_days(now)
            {
                let windows = db.rediscover(Owner, now);
                let date = rune_headless::DateValue::parse(&today);
                panel.update(move |s, _| s.today = date);
                home.update(move |s, _| s.tick(now, today, yesterday, windows));
            }
            notifications::check(home.clone());
            tick = std::time::Instant::now() + CLOCK_INTERVAL;
        }
        if let Some(sweeps) = &mut sweeps {
            sweeps.poll(&home);
        }
        let command = if let Some(next) = deferred_request.take() {
            next
        } else {
            match requests.recv_timeout(
                tick.min(check)
                    .saturating_duration_since(std::time::Instant::now()),
            ) {
                Ok(command) => command,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
            }
        };
        if library.is_err() {
            library = database(&path);
        }
        let now = now_ms();
        withdraw = matches!(
            command,
            Request::Refresh
                | Request::SyncRefresh
                | Request::Sweep
                | Request::Inactivity(..)
                | Request::Review(..)
                | Request::Delete(_)
                | Request::Reminder(_)
                | Request::Update(_)
                | Request::Bulk(_)
                | Request::Manage(..)
                | Request::Sync(_)
        );
        let mut db = library.as_mut().map_err(|_| Error::Missing);
        let mut submit = |write| {
            let db = db.as_deref_mut().map_err(|_| Error::Missing)?;
            let result = db.execute_outcome(Owner, write, now);
            refresh_outcomes(
                &home,
                db,
                &mut version,
                Refresh::Immediate,
                result.as_ref().map(std::slice::from_ref),
            );
            result.map(|r| r.admission)
        };
        match command {
            Request::Refresh => {}
            Request::Destinations(generation) => {
                let choices = db.and_then(|db| {
                    db.read_snapshot(|db| {
                        let areas = db.areas(Owner)?;
                        let mut projects = db.projects(Owner)?;
                        db.ordering(Owner)?.sort_projects(&mut projects);
                        Ok((areas, projects))
                    })
                });
                panel.update(move |s, _| s.destinations_loaded(generation, choices));
                continue;
            }
            Request::Reorder(input) => {
                let result = db.and_then(|db| {
                    db.execute_outcome(Owner, LibraryWrite::ReorderView(input), now)
                });
                finish_update(&home, &library, result, Refresh::TaskFeedback, &mut version);
                continue;
            }
            Request::Sort(view, mode) => {
                let result = db.and_then(|db| db.set_sort(Owner, view, mode));
                if let Ok(db) = &library {
                    refresh_after(&home, db, Refresh::Immediate, &mut version);
                }
                home.update(move |s, _| s.finish(result));
                continue;
            }
            Request::Search(q) => {
                let result = db.and_then(|db| q.read(db));
                home.update(move |s, tx| s.searched(q.generation, result, tx));
                continue;
            }
            Request::Review(area, op, command) => {
                let undo = matches!(
                    command,
                    gtd_core::ReviewCommand::UndoReviewDecision(_)
                        | gtd_core::ReviewCommand::ReturnReviewPick(_)
                );
                let result = submit(LibraryWrite::review(area, op, command, || {
                    getrandom::u64().expect("system random source")
                }));
                home.update(move |s, tx| s.finish_review(result, undo, tx));
                continue;
            }
            Request::Sweep => {
                if let (Ok(db), Some(sweeps)) = (db, &mut sweeps) {
                    sweeps.run(&home, db, false, &mut version);
                }
                continue;
            }
            Request::FinishSync(cleanup) => {
                codex.cancel();
                service.finish(cleanup);
                continue;
            }
            Request::SyncRefresh => {
                if let Ok(db) = db {
                    refresh_external(&home, db, &mut version);
                }
                continue;
            }
            Request::Sync(action) => {
                service.handle(&path, action, &settings);
                continue;
            }
            Request::ReplicaStatus => {
                let result = db
                    .as_deref()
                    .map_err(|_| Error::Missing)
                    .and_then(|db| db.installation_status(Owner));
                let details = match (db, &result) {
                    (Ok(db), Ok(status)) => {
                        sync::details(&path, db, status).map_err(|e| e.to_string())
                    }
                    _ => Err("Couldn’t load pairing details.".into()),
                };
                settings.update(move |s, tx| {
                    match details {
                        Ok(info) => s.sync.info = info,
                        Err(message) => {
                            s.sync.info = Default::default();
                            s.sync.message = message;
                        }
                    }
                    if let Some((key, _, _)) = &s.sync.merge
                        && !s.sync.info.conflicts.iter().any(|c| &c.key == key)
                    {
                        s.sync.merge = None;
                    }
                    s.replica_status = result.map(|status| status.replica);
                    s.loading_replica = false;
                    tx.instant();
                });
                continue;
            }
            Request::StartCodex(client, epoch) => {
                codex.start(client, epoch);
                continue;
            }
            Request::StopCodex => {
                codex.stop();
                continue;
            }
            Request::AcknowledgeCodex => {
                codex.acknowledge();
                continue;
            }
            Request::AgentAccess(generation, action) => {
                codex.before(&action);
                let start = match &action {
                    gtd_core::agents::Manage::CodexNotifications {
                        id, enabled: true, ..
                    } => Some(*id),
                    _ => None,
                };
                let path = path.clone();
                let settings = settings.clone();
                std::thread::spawn(move || {
                    let result = gtd_sync::Device::open(path)
                        .and_then(|d| d.manage_agents(action))
                        .map_err(|e| e.to_string());
                    settings.update(move |s, tx| {
                        if let (Some(id), Ok(directory)) = (start, &result) {
                            s.start_codex(generation, id, directory);
                        }
                        if let Some(ticket) = s.agent_reply(generation, result, now_ms()) {
                            let _ = tx.copy_secret(ticket, std::time::Duration::from_secs(300));
                        }
                        tx.instant();
                    });
                });
                continue;
            }
            Request::Clients(change) => {
                let result = db.and_then(|db| {
                    let registry = gtd_core::agents::Registry::open(&path)?;
                    if let Some(change) = change {
                        registry.apply(Owner, change)?;
                    }
                    preferences::clients(db, &registry)
                });
                settings.update(move |s, tx| {
                    s.received_clients(result, change.is_some());
                    tx.instant();
                });
                continue;
            }
            Request::PreviewRetention(policy) => {
                let result = db.and_then(|db| db.preview_cleanup(Owner, policy, now));
                if matches!(result, Err(Error::Stale)) {
                    let latest = library
                        .as_mut()
                        .map_err(|_| Error::Missing)
                        .and_then(|db| preferences::policies(db, true));
                    settings.update(move |s, _| s.finish(latest));
                    continue;
                }
                settings.update(move |s, _| {
                    s.pending = false;
                    match result {
                        Ok(plan) => s.preview_ready(policy, plan),
                        Err(_) => s.status = Some("Couldn’t preview retention."),
                    }
                });
                continue;
            }
            Request::Inactivity(input, plan) => {
                let saving = input.is_some();
                let mut admitted = false;
                let result = db.and_then(|db| {
                    if let Some(input) = input {
                        match db.execute_outcome(Owner, LibraryWrite::Policies(input, plan), now) {
                            Ok(_) => admitted = true,
                            Err(Error::Stale) => return preferences::policies(db, true),
                            Err(error) => return Err(error),
                        }
                    }
                    preferences::policies(db, false)
                });
                if admitted && let Some(sweeps) = &mut sweeps {
                    sweeps.policy_changed();
                }
                settings.update(move |s, _| {
                    if admitted && result.is_err() {
                        s.pending = false;
                        s.request(None);
                    } else {
                        s.finish(result);
                    }
                });
                if saving && let Ok(db) = &library {
                    refresh_after(&home, db, Refresh::Background, &mut version);
                }
                continue;
            }
            Request::Permission(permission) => {
                allowed = permission.is_allowed();
                settings.update(move |s, _| s.notification_permission = permission);
                home.update(move |s, _| s.permission_changed(permission));
                continue;
            }
            Request::Alerts(prefs) => {
                if let Ok(db) = db {
                    alerts.configure(db, prefs, now, &settings);
                }
                continue;
            }
            Request::Deliver => {
                allowed = true;
                if let Ok(db) = &db {
                    alerts.poll(*db, now, &settings);
                }
                if !alerts.main_reminders()
                    || !db
                        .as_ref()
                        .is_ok_and(|db| db.can_run_shared_jobs() == Ok(true))
                {
                    continue;
                }
                let result =
                    db.and_then(|db| notifications::dispatch(db, now, notifications::post));
                if !delivery_changed(&home, result) {
                    continue;
                }
            }
            Request::Observed(native) => {
                let result = db.and_then(|db| db.reconcile_reminders(Owner, native, now));
                if !delivery_changed(&home, result) {
                    continue;
                }
            }
            Request::Confirm(ids) => {
                let result = db.and_then(|db| notifications::confirm(db, ids, now));
                if !delivery_changed(&home, result) {
                    continue;
                }
            }
            Request::SaveParticipant(person) => {
                let result = db.and_then(|db| db.save_participant(Owner, person));
                if let Ok(db) = &library {
                    refresh_after(&home, db, Refresh::Immediate, &mut version);
                }
                home.update(move |s, _| s.managed(result, None));
                continue;
            }
            Request::Manage(op, input) => {
                let reopened = match &input {
                    gtd_core::Management::ReopenProject { project, .. } => Some(project.clone()),
                    _ => None,
                };
                let result = submit(LibraryWrite::Manage(op, input));
                home.update(move |s, _| s.managed(result.map(drop), reopened));
                continue;
            }
            Request::Area(input) => {
                let key = input.area_id.clone();
                let result = submit(LibraryWrite::ChangeArea(input));
                home.update(move |s, _| {
                    if result.is_ok() {
                        let name = s
                            .org
                            .areas
                            .iter()
                            .find(|a| a.id == key)
                            .map(|a| a.name.clone());
                        s.panel
                            .update(move |panel, _| panel.area_changed(&key, name));
                    }
                    s.area_saved(result);
                });
                continue;
            }
            Request::CloseProject(input) => {
                let result = submit(LibraryWrite::CloseProject(input));
                home.update(move |s, _| {
                    s.pending = false;
                    match result {
                        Ok(_) | Err(Error::Completed) => {}
                        Err(Error::OpenTasks) => s.status = Some("Finish or move the remaining tasks before completing this project."),
                        Err(_) => s.status = Some("Couldn’t complete the project. Please try again."),
                    }
                });
                continue;
            }
            Request::ProjectArea(input) => {
                let result = submit(LibraryWrite::SetProjectArea(input));
                home.update(move |s, _| {
                    s.pending = false;
                    if result.is_err() {
                        s.status =
                            Some("Couldn’t move this project. Check its area and try again.");
                    }
                    if !s.project_in_focus() {
                        s.kept.clear();
                        s.org.scope = None;
                        s.close();
                    }
                });
                continue;
            }
            Request::Place(c) => {
                let result = c.command().and_then(submit);
                let key = c.location;
                home.update(move |s, _| s.place_saved(result, key));
                continue;
            }
            Request::Editors(mut drafts) => {
                // Collapse consecutive typing snapshots, never cross a command.
                while let Ok(next) = requests.try_recv() {
                    match next {
                        Request::Editors(newer) => drafts = newer,
                        other => {
                            deferred_request = Some(other);
                            break;
                        }
                    }
                }
                if db
                    .and_then(|db| db.checkpoint_editors(Owner, &drafts))
                    .is_err()
                {
                    home.update(|s, _| s.status = Some("Couldn’t save local edits for restart."));
                }
                continue;
            }
            Request::Checkpoint(generation, draft) => {
                if db
                    .and_then(|db| db.checkpoint_capture(Owner, draft.as_ref()))
                    .is_err()
                {
                    if draft.is_none() {
                        home.update(|s, _| {
                            s.status = Some(
                                "Couldn’t discard the local draft. It may reopen after restart.",
                            )
                        });
                    } else {
                        panel.update(move |s, _| s.checkpoint_failed(generation));
                    }
                }
                continue;
            }
            Request::Capture(mut draft) => {
                let operation = draft.attempt().map(|a| a.operation_id.clone());
                let result = db
                    .and_then(|db| db.capture_outcome(Owner, &mut draft, now))
                    .map(drop);
                panel.update(move |s, tx| s.saved(operation, draft, result, tx));
            }
            Request::Convert(command, next) => {
                let result = submit(LibraryWrite::Convert(command.clone()));
                home.update(move |s, tx| s.converted(command, next, result, tx));
                continue;
            }
            Request::Note(note_id, write) => {
                let operation = write.operation_id().to_owned();
                let result = submit(write.into()).map(|_| note_id);
                home.update(move |s, tx| s.note_saved(&operation, result, tx));
                continue;
            }
            Request::MarkSeen(items) => {
                let result = db.and_then(|db| bulk::Batch::Edit(items).apply(db, now));
                if let Ok(db) = &library {
                    let mode = version.map_or(Refresh::Immediate, Refresh::Attention);
                    refresh_outcomes(&home, db, &mut version, mode, result.as_deref());
                }
                let failed = result.is_err();
                home.update(move |s, _| {
                    s.pending = false;
                    s.find.mark_failed = failed;
                });
                continue;
            }
            Request::Bulk(batch) => {
                let feedback =
                    matches!(&batch, bulk::Batch::Edit(items) if items.iter().any(task_feedback));
                let result = db.and_then(|db| batch.apply(db, now));
                if let Ok(db) = &library {
                    refresh_outcomes(
                        &home,
                        db,
                        &mut version,
                        Refresh::after_edit(feedback),
                        result.as_deref(),
                    );
                }
                home.update(move |s, tx| s.finish_batch(result.map(drop), tx));
                continue;
            }
            Request::Delete(input) => {
                let result = submit(TaskWrite::Delete(input).into());
                home.update(move |s, _| s.deleted(result));
                continue;
            }
            Request::Reminder(save) => {
                let result = db.and_then(|db| {
                    let input = save.resolve(db)?;
                    db.execute_outcome(Owner, TaskWrite::Update(input).into(), now)
                });
                finish_update(&home, &library, result, Refresh::Immediate, &mut version);
                continue;
            }
            Request::Update(input) => {
                let mode = Refresh::for_update(&input, version);
                let result = db
                    .and_then(|db| db.execute_outcome(Owner, TaskWrite::Update(input).into(), now));
                finish_update(&home, &library, result, mode, &mut version);
                continue;
            }
        }
        if let Ok(db) = &library {
            refresh_after(&home, db, Refresh::Immediate, &mut version);
        }
    }
}

fn desktop_apps(path: PathBuf) -> (App<Home>, App<CapturePanel>, App<Preferences>) {
    apps_with_sweeps(path, Some(inactivity::Sweeps::new(now_ms)))
}

fn apps_with_sweeps(
    path: PathBuf,
    sweeps: Option<inactivity::Sweeps>,
) -> (App<Home>, App<CapturePanel>, App<Preferences>) {
    let (worker, requests) = mpsc::channel();
    let shortcut_path = path.with_added_extension("quick-entry");
    let appearance_path = path.with_added_extension("appearance");
    let path = gtd::selected_path(path);
    let capture = App::new(AppSpec::new(
        "Quick entry",
        PANEL,
        || unreachable!(),
        views::capture,
    ));
    let panel = capture.handle();
    let home = App::new(AppSpec::new("Next", SIZE, || unreachable!(), views::home));
    let tasks = home.handle();
    let quick = panel.clone();
    let appearance = appearance::Appearance::load(appearance_path, move |mode| {
        tasks.set_color_scheme(mode);
        tasks.update(move |s, _| s.appearance = mode);
        quick.update(move |s, _| s.appearance = mode);
    });
    let mode = appearance.mode;
    home.handle().set_color_scheme(mode);
    let entry = panel.clone();
    let hotkey = hotkey::Hotkey::load(
        shortcut_path,
        Box::new(move |key| hotkey::register(&entry, key)),
    );
    let shortcut = hotkey.shortcut.clone();
    let settings_worker = worker.clone();
    let settings = App::new(AppSpec::new(
        "Settings",
        SETTINGS,
        || unreachable!(),
        views::preferences::page,
    ))
    .init(move || Preferences::new(settings_worker, hotkey, appearance))
    .windowless()
    .on_key_capture(|s, event, tx| {
        let hotkey = &mut s.hotkey;
        if hotkey.recording {
            if event.key == Key::Escape {
                hotkey.recording = false;
            } else if let Some(key) = tx.physical_key()
                && let Ok(shortcut) = rune::Shortcut::from_physical_key(key, event.mods)
            {
                hotkey.change(shortcut);
            }
            return true;
        }
        if event.key != Key::Escape {
            return false;
        }
        s.reset();
        tx.close_window();
        true
    });
    let preferences = settings.handle();
    let device = settings.handle();
    panel.update(move |s, _| {
        let release = hotkey::register(&s.panel, shortcut);
        device.update(move |s, _| s.hotkey.started(release));
    });
    let handles = (home.handle(), panel.clone(), settings.handle());
    std::thread::spawn(move || serve(path, handles.0, handles.1, handles.2, requests, sweeps));
    let home_panel = panel.clone();
    let home_worker = worker.clone();
    let home = home
        .on_quit_cleanup(gtd_sync::shutdown::GRACE, |s, cleanup, _| {
            let _ = s.worker.send(Request::FinishSync(cleanup));
        })
        .init(move || Home {
            appearance: mode,
            connection: Default::default(),
            preferences,
            automation: Default::default(),
            inactivity: Default::default(),
            data: Default::default(),
            index: Default::default(),
            controls: Default::default(),
            undo: None,
            selection: Default::default(),
            review: Default::default(),
            management: None,
            find: Default::default(),
            yesterday: String::new(),
            org: Default::default(),
            worker: home_worker,
            journal: journal::Journal::new(),
            pending: false,
            people: vec![],
            clock_ms: now_ms(),
            permission: rune_notify::Permission::Unavailable,
            sections: Default::default(),
            reminder: None,
            lift: None,
            list: List::All,
            kept: vec![],
            today: String::new(),
            task_action: None,
            draft: None,
            status: Some("Loading…"),
            panel: home_panel,
        })
        .menu_item(
            rune::MenuItem::new("Settings…", |s: &mut Home, _| s.open_preferences())
                .id("settings")
                .key_equivalent(rune::Shortcut::parse_on("mod+,", rune::KeyPlatform::Mac).unwrap()),
        )
        .on_key_capture(Home::key);
    let capture = capture
        .init(move || {
            let mut title = TextEdit::new("");
            title.focused = true;
            CapturePanel {
                appearance: mode,
                destination_request: 0,
                checkpoint_request: 0,
                destination: Default::default(),
                people: vec![],
                title,
                busy: false,
                error: None,
                target: None,
                draft: CaptureDraft::default(),
                note_title: TextEdit::new(""),
                assignee: TextEdit::new(""),

                today: None,
                permission: rune_notify::Permission::Unavailable,
                reminder: None,
                worker,
                panel,
            }
        })
        .on_key_capture(|s, event, tx| match event.key {
            Key::Escape if s.destination.picker.is_some() => {
                s.destination.picker = None;
                tx.focus("title", false);
                true
            }
            _ if s.destination.picker.is_some() => false,
            Key::Escape => {
                s.dismiss();
                true
            }
            Key::Enter
                if event.mods.cmd || (!s.draft.is_note() && tx.focused() == Some("title")) =>
            {
                s.save(event.mods.cmd);
                true
            }
            _ => false,
        });
    (home, capture, settings)
}

fn main() {
    let path = gtd::library_path();
    let (send, handle) = mpsc::channel::<AppHandle<Home>>();
    gtd_sync::shutdown::on_termination(move || {
        if let Ok(home) = handle.recv() {
            home.quit();
        }
    })
    .expect("Install quit handler");
    rune::run_windows(move |_| {
        let (home, capture, settings) = desktop_apps(path);
        let tasks = home.handle();
        let _ = send.send(tasks.clone());
        rune_notify::on_click(move |click| {
            tasks.open();
            tasks.update(move |s, _| {
                let _ = s.worker.send(Request::Confirm(vec![click.id]));
                s.show_list(List::Next);
            });
        });
        let windows: Vec<rune::AnyWindowSpec> = vec![
            WindowSpec::from_app("tasks", home)
                .options(WindowOptions::default().min_size((540., 340.)))
                .into(),
            WindowSpec::from_app("settings", settings)
                .options(WindowOptions::default().min_size((360., 340.)))
                .into(),
            WindowSpec::from_app("entry", capture.windowless())
                .options(WindowOptions::launcher_panel())
                .into(),
        ];
        windows
    });
}

#[cfg(test)]
mod tests;
