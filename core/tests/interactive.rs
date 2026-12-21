use gtd_core::{
    Access::{Agent, Owner, ProjectReader},
    Admission, CaptureTask, CommandStatus as Status, CreateArea, CreateProject, Error, Interactive,
    Library, LibraryWrite, List, Location, ReviewCommand, Snapshots, TaskWrite,
    replication::{Decision, Read, SyncProgress, client::Response, outbox::Request},
};

#[path = "support/pair.rs"]
mod pairing;
use pairing::pair;

fn capture(id: &str) -> TaskWrite {
    titled_capture(id, "Window")
}

fn titled_capture(id: &str, title: &str) -> TaskWrite {
    TaskWrite::Capture {
        input: CaptureTask {
            operation_id: format!("save-{id}"),
            task_id: id.into(),
            title: title.into(),
            next: true,
        },
        location: Location::Project("p".into()),
        reminder: None,
        assignment: None,
    }
}

fn standalone() -> Library {
    let mut db = Library::open(":memory:").unwrap();
    db.execute(
        Owner,
        LibraryWrite::CreateProject(CreateProject {
            operation_id: "create".into(),
            id: "p".into(),
            name: "Project".into(),
            area_id: None,
        }),
        1,
    )
    .unwrap();
    db
}

fn save_twice(client: &mut dyn Interactive, id: &str) -> Admission {
    let write = capture(id);
    let outcome = client
        .execute_outcome(Owner, write.clone().into(), 3)
        .unwrap();
    assert_eq!(outcome.operation_id, format!("save-{id}"));
    assert!(
        matches!(outcome.changes, gtd_core::Changes::Records { tasks, deletion: false, .. } if tasks == [id])
    );
    let first = outcome.admission;
    assert_eq!(client.execute(Owner, write.into(), 4).unwrap(), first);
    let changed = titled_capture(id, "Different");
    assert_eq!(
        client.execute(Owner, changed.into(), 4),
        Err(Error::OperationConflict)
    );
    let rows = client.rows(Owner, List::Next).unwrap();
    assert_eq!(rows.iter().filter(|t| t.id == id).count(), 1);
    first
}

#[test]
fn failed_projection_keeps_admission_and_unchanged_rename_needs_no_refresh() {
    let mut db = standalone();
    db.execute(Owner, capture("t").into(), 2).unwrap();
    let rename = |id: &str| {
        TaskWrite::Update(gtd_core::Update {
            task_id: "t".into(),
            operation_id: id.into(),
            edit: gtd_core::Edit::RenameTask {
                expected: "Window".into(),
                title: "Door".into(),
            },
        })
    };
    let saved = db
        .execute_outcome(Owner, rename("first").into(), 3)
        .unwrap()
        .project(|| Err::<(), _>(Error::Storage("read failed".into())));
    assert!(matches!(saved.projection, Some(Err(Error::Storage(_)))));
    assert!(matches!(
        saved.admission,
        Admission::Accepted {
            revision: Some(2),
            ..
        }
    ));
    assert_eq!(
        db.command_status(Owner, &saved.operation_id).unwrap(),
        Some(Status::Confirmed)
    );
    assert_eq!(db.detail(Owner, "t").unwrap().unwrap().title, "Door");
    let same = db
        .execute_outcome(Owner, rename("second").into(), 4)
        .unwrap();
    assert_eq!(same.changes, gtd_core::Changes::Unchanged);
    assert!(matches!(
        same.admission,
        Admission::Accepted {
            revision: Some(2),
            ..
        }
    ));
    assert_eq!(db.detail(Owner, "t").unwrap().unwrap().last_activity_ms, 3);
}

#[test]
fn one_client_contract_routes_capture_and_recovers_a_lost_reply() {
    for whole in [true, false] {
        let mut main = standalone();
        assert!(matches!(
            save_twice(&mut main, "standalone"),
            Admission::Accepted {
                revision: Some(1),
                ..
            }
        ));
        let path =
            std::env::temp_dir().join(format!("interactive-{}-{whole}.db", std::process::id()));
        let mut replica = Library::open(&path).unwrap();
        pair(&mut main, &mut replica, whole);
        assert!(matches!(
            save_twice(&mut main, "main"),
            Admission::Accepted { .. }
        ));
        assert_eq!(
            main.command_status(Owner, "save-main").unwrap(),
            Some(Status::Confirmed)
        );
        assert_eq!(save_twice(&mut replica, "offline"), Admission::Pending);
        replica
            .read_snapshot(|q| {
                assert_eq!(
                    q.command_status(Owner, "save-offline")?,
                    Some(Status::Pending)
                );
                assert_eq!(q.detail(Owner, "offline")?.unwrap().title, "Window");
                Ok(())
            })
            .unwrap();
        assert!(main.detail(Owner, "offline").unwrap().is_none());
        drop(replica);
        let mut replica = Library::open_current(&path).unwrap();
        replica.restart_replication().unwrap();
        assert_eq!(
            replica.command_status(Owner, "save-offline").unwrap(),
            Some(Status::Pending)
        );
        assert_eq!(
            replica.detail(Owner, "offline").unwrap().unwrap().title,
            "Window"
        );
        let snapshot = replica
            .read_snapshot(|q| gtd_core::task_view::TaskSnapshot::read(q, Owner, 4))
            .unwrap();
        let view = snapshot.view(List::Next);
        assert_eq!(view.count(List::Next), 2);
        assert!(view.action_target("standalone").is_some());
        assert!(view.action_target("main").is_none());
        assert!(
            view.projection(view.action_target("offline").unwrap())
                .offers
                .rename
                .is_some()
        );
        assert_eq!(view.data.ordering.project_only, !whole);
        let sent = replica.poll_replication().unwrap().unwrap();
        assert!(matches!(sent.request, Request::Push(_)));
        assert!(matches!(
            main.replication_request("peer", &sent, 5).unwrap(),
            Response::Decision(Decision::Accepted(_))
        ));
        drop(replica);
        let mut replica = Library::open_current(&path).unwrap();
        replica.restart_replication().unwrap();
        assert_eq!(
            replica.command_status(Owner, "save-offline").unwrap(),
            Some(Status::Reconciling)
        );
        let mut pass = replica.replication_state().unwrap().start_pass();
        let result = pass
            .run(&mut replica, 32, |request| {
                assert!(matches!(request.request, Request::Pull(_)));
                main.replication_request("peer", request, 6)
            })
            .unwrap();
        assert!(matches!(result, SyncProgress::Complete(_)));
        for db in [&main, &replica] {
            let snapshot = db
                .read_snapshot(|q| gtd_core::task_view::TaskSnapshot::read(q, Owner, 7))
                .unwrap();
            let next = snapshot.view(List::Next);
            assert_eq!(next.count(List::Next), 3);
            assert!(next.action_target("main").is_some());
            assert_eq!(
                db.command_status(Owner, "save-offline").unwrap(),
                Some(Status::Confirmed)
            );
            let rows = db.rows(Owner, List::Next).unwrap();
            assert_eq!(rows.len(), 3);
            for id in ["standalone", "main", "offline"] {
                let mut matches = rows.iter().filter(|t| t.id == id);
                let task = matches.next().unwrap();
                assert_eq!(task.project_id.as_deref(), Some("p"));
                assert_eq!(task.title, "Window");
                assert!(matches.next().is_none());
            }
        }
        drop(replica);
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn confirmation_waits_for_the_authoritative_projection() {
    let mut main = standalone();
    let mut replica = Library::open(":memory:").unwrap();
    pair(&mut main, &mut replica, true);
    save_twice(&mut replica, "t");
    let sent = replica.poll_replication().unwrap().unwrap();
    let reply = main.replication_request("peer", &sent, 5).unwrap();
    replica.receive_replication(&sent, reply).unwrap();
    assert_eq!(
        replica.command_status(Owner, "save-t").unwrap(),
        Some(Status::AwaitingProjection)
    );
    let pull = replica.poll_replication().unwrap().unwrap();
    replica
        .receive_replication(&pull, main.replication_request("peer", &pull, 6).unwrap())
        .unwrap();
    assert_eq!(
        replica.command_status(Owner, "save-t").unwrap(),
        Some(Status::Confirmed)
    );
}

#[test]
fn scope_and_failed_batches_leave_no_local_work() {
    let mut main = standalone();
    let mut replica = Library::open(":memory:").unwrap();
    pair(&mut main, &mut replica, false);
    let area = LibraryWrite::CreateArea(CreateArea {
        operation_id: "area".into(),
        id: "a".into(),
        name: "Home".into(),
    });
    assert_eq!(replica.execute(Owner, area, 3), Err(Error::Denied));
    for db in [&mut main, &mut replica] {
        for access in [Agent, ProjectReader("p")] {
            assert_eq!(
                db.execute(access, capture("t").into(), 3),
                Err(Error::Denied)
            );
            assert_eq!(db.command_status(access, "save-t"), Err(Error::Denied));
        }
        let changed = titled_capture("t", "Different");
        assert_eq!(
            db.execute_tasks(Owner, vec![capture("t"), changed], 3),
            Err(Error::OperationConflict)
        );
        assert_eq!(db.command_status(Owner, "save-t").unwrap(), None);
        assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    }
    let batch = vec![capture("t"), capture("other")];
    let admissions = replica.execute_tasks(Owner, batch, 4).unwrap();
    assert_eq!(admissions, [Admission::Pending, Admission::Pending]);
    assert_eq!(replica.rows(Owner, List::Next).unwrap().len(), 2);
    replica.revoke_replica().unwrap();
    assert_eq!(replica.command_status(Owner, "save-t"), Err(Error::Denied));
}

#[test]
fn refused_and_uncertain_writes_are_distinct_after_recovery() {
    for decision in [Decision::Denied, Decision::Uncertain] {
        let mut main = standalone();
        let mut replica = Library::open(":memory:").unwrap();
        pair(&mut main, &mut replica, false);
        save_twice(&mut replica, "t");
        let sent = replica.poll_replication().unwrap().unwrap();
        replica
            .receive_replication(&sent, Response::Unknown)
            .unwrap();
        let mut pass = replica.replication_state().unwrap().start_pass();
        pass.run(&mut replica, 32, |d| match &d.request {
            Request::Pull(Read::Verify { .. }) => Ok(Response::Decision(decision.clone())),
            Request::Pull(_) => main.replication_request("peer", d, 4),
            Request::Push(_) => panic!("resent without evidence"),
        })
        .unwrap();
        let (status, refusal) = if decision == Decision::Denied {
            (Status::Denied, Error::Denied)
        } else {
            (Status::Uncertain, Error::Uncertain)
        };
        assert_eq!(
            replica.command_status(Owner, "save-t").unwrap(),
            Some(status)
        );
        assert_eq!(replica.execute(Owner, capture("t").into(), 5), Err(refusal));
        assert!(replica.detail(Owner, "t").unwrap().is_none());
    }
}

#[test]
fn review_can_be_recovered_without_creating_task_activity() {
    let mut db = standalone();
    let review = LibraryWrite::review(
        None,
        "review".into(),
        ReviewCommand::PrepareRediscover,
        || 0,
    );
    db.execute(Owner, review, 2).unwrap();
    assert_eq!(
        db.command_status(Owner, "review").unwrap(),
        Some(Status::Confirmed)
    );
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
}

#[test]
fn capture_defaults_follow_the_invoking_view() {
    use gtd_core::CaptureDefaults;
    assert_eq!(
        CaptureDefaults::default(),
        CaptureDefaults {
            location: Location::Unfiled,
            next: false,
            reminder: false
        }
    );
    let scope = Location::Project("open".into());
    for (list, scoped, project, filtered, location, next, reminder) in [
        (
            List::All,
            Some(&scope),
            Some("filtered"),
            false,
            scope.clone(),
            false,
            false,
        ),
        (
            List::Next,
            None,
            Some("filtered"),
            false,
            Location::Project("filtered".into()),
            true,
            false,
        ),
        (
            List::Reminders,
            None,
            None,
            true,
            Location::Area("focus".into()),
            true,
            true,
        ),
        (
            List::Reminders,
            None,
            None,
            false,
            Location::Area("focus".into()),
            false,
            true,
        ),
    ] {
        assert_eq!(
            CaptureDefaults::for_view(list, scoped, project, Some("focus"), filtered),
            Some(CaptureDefaults {
                location,
                next,
                reminder
            })
        );
    }
    for list in [List::History, List::MaybeLater, List::Dropped] {
        assert_eq!(
            CaptureDefaults::for_view(list, None, None, None, false),
            None
        );
    }
}

fn prepared_draft(location: Location) -> gtd_core::CaptureDraft {
    let mut draft = gtd_core::CaptureDraft::default();
    draft.edit(gtd_core::CaptureFields {
        title: "Collect samples".into(),
        contextual: true,
        location,
        next: true,
        ..Default::default()
    });
    let mut ids = ["save-samples", "samples"].into_iter();
    draft
        .prepare(false, &[], || ids.next().unwrap().into())
        .unwrap();
    draft
}

#[test]
fn interrupted_capture_restores_exact_intent_and_retries_once() {
    let path = std::env::temp_dir().join(format!("draft-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    let mut draft = prepared_draft(Location::Unfiled);
    let fields = gtd_core::CaptureFields {
        local_reminder: Some("2030-03-22 15:00".into()),
        assignee: "Sam".into(),
        ..draft.fields().clone()
    };
    draft.edit(fields.clone());
    assert!(draft.attempt().is_none());
    db.checkpoint_capture(Owner, Some(&draft)).unwrap();
    assert_eq!(db.recover_capture(Agent), Err(Error::Denied));
    assert_eq!(
        db.checkpoint_capture(ProjectReader("p"), None),
        Err(Error::Denied)
    );
    drop(db);
    let mut db = Library::open_current(&path).unwrap();
    let mut restored = db.recover_capture(Owner).unwrap().unwrap();
    assert_eq!(restored, draft);
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
    let mut ids = ["save", "task"].into_iter();
    restored
        .prepare(false, &[], || ids.next().unwrap().into())
        .unwrap();
    db.checkpoint_capture(Owner, Some(&restored)).unwrap();
    drop(db);
    let mut db = Library::open_current(&path).unwrap();
    let mut retry = db.recover_capture(Owner).unwrap().unwrap();
    retry.edit(fields);
    retry
        .prepare(false, &[], || panic!("changed identity"))
        .unwrap();
    assert_eq!(db.submit_capture(Agent, &mut retry, 1), Err(Error::Denied));
    let first = db.submit_capture(Owner, &mut retry, 2).unwrap();
    assert_eq!(db.submit_capture(Owner, &mut retry, 3).unwrap(), first);
    assert!(db.recover_capture(Owner).unwrap().is_none());
    db.checkpoint_capture(Owner, Some(&retry)).unwrap();
    drop(db);
    let mut db = Library::open_current(&path).unwrap();
    assert!(db.recover_capture(Owner).unwrap().is_none());
    let rows = db.rows(Owner, List::Next).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "task");
    assert_eq!(rows[0].assigned_to.as_deref(), Some("Sam"));
    assert_eq!(
        rows[0].reminder_ms,
        Some(db.local_reminder_ms("2030-03-22 15:00").unwrap())
    );
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn failed_capture_keeps_draft_and_new_destination_replaces_identity() {
    let path = std::env::temp_dir().join(format!("refused-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    let mut draft = prepared_draft(Location::Project("gone".into()));
    assert!(db.submit_capture(Owner, &mut draft, 1).is_err());
    drop(db);
    let mut db = Library::open_current(&path).unwrap();
    let mut recovered = db.recover_capture(Owner).unwrap().unwrap();
    assert_eq!(recovered, draft);
    recovered.edit(gtd_core::CaptureFields {
        location: Location::Unfiled,
        ..draft.fields().clone()
    });
    let mut ids = ["new-save", "new-task"].into_iter();
    recovered
        .prepare(false, &[], || ids.next().unwrap().into())
        .unwrap();
    let input = recovered.attempt().unwrap();
    assert_eq!(input.task_id, "new-task");
    assert_eq!(input.operation_id, "new-save");
    db.checkpoint_capture(Owner, None).unwrap();
    assert!(db.recover_capture(Owner).unwrap().is_none());
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn pending_capture_does_not_reopen_as_a_draft_on_either_replica() {
    for whole in [true, false] {
        let path =
            std::env::temp_dir().join(format!("draft-replica-{}-{whole}.db", std::process::id()));
        let mut main = standalone();
        let mut replica = Library::open(&path).unwrap();
        pair(&mut main, &mut replica, whole);
        let mut draft = prepared_draft(Location::Project("p".into()));
        for now in [4, 5] {
            assert_eq!(
                replica.submit_capture(Owner, &mut draft, now),
                Ok(Admission::Pending)
            );
        }
        replica.checkpoint_capture(Owner, Some(&draft)).unwrap();
        drop(replica);
        let mut replica = Library::open_current(&path).unwrap();
        replica.restart_replication().unwrap();
        assert!(replica.recover_capture(Owner).unwrap().is_none());
        assert_eq!(replica.rows(Owner, List::Next).unwrap().len(), 1);
        assert_eq!(
            replica.command_status(Owner, "save-samples").unwrap(),
            Some(Status::Pending)
        );
        assert!(main.rows(Owner, List::All).unwrap().is_empty());
        drop(replica);
        std::fs::remove_file(path).unwrap();
    }
}

fn with_note() -> Library {
    let mut db = standalone();
    db.execute(Owner, capture("sample").into(), 10).unwrap();
    db.execute(
        Owner,
        TaskWrite::Append(gtd_core::AppendNote {
            operation_id: "append".into(),
            task_id: Some("sample".into()),
            note_id: "note".into(),
            body: "Original".into(),
            sources: vec![],
        })
        .into(),
        20,
    )
    .unwrap();
    db
}

fn correction(op: &str, revision: i64, body: &str) -> TaskWrite {
    TaskWrite::Correct(gtd_core::CorrectNote {
        operation_id: op.into(),
        note_id: "note".into(),
        revision,
        body: body.into(),
    })
}

#[test]
fn edit_effects_only_meaningful_corrections_restart_inactivity() {
    let mut main = with_note();
    let mut project = Library::open(":memory:").unwrap();
    let mut owner = Library::open(":memory:").unwrap();
    pair(&mut main, &mut project, false);
    pair(&mut with_note(), &mut owner, true);
    for db in [&mut main, &mut project, &mut owner] {
        let activity = |db: &Library| {
            db.detail(Owner, "sample")
                .unwrap()
                .unwrap()
                .last_activity_ms
        };
        assert_eq!(activity(db), 20);
        let same = correction("same", 1, "Original  ");
        let first = db.execute(Owner, same.clone().into(), 30).unwrap();
        assert_eq!(activity(db), 20);
        assert_eq!(db.note(Owner, "note").unwrap().unwrap().revision, 2);
        db.execute(Owner, correction("change", 2, "Revised").into(), 40)
            .unwrap();
        assert_eq!(db.execute(Owner, same.into(), 50), Ok(first));
        assert_eq!(activity(db), 40);
        assert_eq!(db.note(Owner, "note").unwrap().unwrap().body, "Revised");
    }
}

#[test]
fn edit_effects_converge_at_authority_time_for_both_grants() {
    for whole in [false, true] {
        let mut main = with_note();
        let mut replica = Library::open(":memory:").unwrap();
        pair(&mut main, &mut replica, whole);
        for (op, revision, body, sent, decided, activity) in [
            ("same", 1, "Original  ", 30, 35, 20),
            ("change", 2, "Revised", 40, 45, 45),
        ] {
            let write = correction(op, revision, body);
            assert_eq!(
                replica.execute(Owner, write.into(), sent),
                Ok(Admission::Pending)
            );
            let result = replica
                .replication_state()
                .unwrap()
                .start_pass()
                .run(&mut replica, 32, |dispatch| {
                    main.replication_request("peer", dispatch, decided)
                })
                .unwrap();
            assert_eq!(result.health(), gtd_core::replication::SyncHealth::Synced);
            for db in [&main, &replica] {
                let note = db.note(Owner, "note").unwrap().unwrap();
                assert_eq!(note.revision, revision + 1);
                assert_eq!(note.body, body.trim_end());
                assert_eq!(
                    db.detail(Owner, "sample")
                        .unwrap()
                        .unwrap()
                        .last_activity_ms,
                    activity
                );
            }
        }
    }
}
