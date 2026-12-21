use super::*;
use gtd_core::replication::{
    Decision, ReplicaStatus, Resolution, SyncHealth, SyncProgress, client::Response,
    outbox::Request,
};

const EXCHANGE_BUDGET: usize = 32;

struct Pair {
    main: Installation,
    replica: Installation,
}

impl Pair {
    fn new(whole: bool) -> Self {
        let main = Installation::new();
        let replica = Installation::new();
        let mut db = main.read();
        create_project(&mut db, None);
        pairing::pair(&mut db, &mut replica.read(), whole);
        Self { main, replica }
    }

    fn sync(&self, now: i64) {
        let mut db = self.replica.read();
        let mut main = self.main.read();
        let mut pass = db.replication_state().unwrap().start_pass();
        let result = pass
            .run(&mut db, EXCHANGE_BUDGET, |d| {
                main.replication_request("peer", d, now)
            })
            .unwrap();
        assert!(matches!(result, SyncProgress::Complete(_)), "{result:?}");
    }

    fn check_health(&self, pending: usize, conflicts: usize) {
        let Some(ReplicaStatus::Ready(report)) = self.replica.read().replica_status(Owner).unwrap()
        else {
            panic!("replica unavailable")
        };
        assert_eq!(
            (
                report.pending,
                report.conflicts,
                report.denied,
                report.uncertain
            ),
            (pending, conflicts, 0, 0)
        );
    }
}

fn assert_note(db: &impl Queries) {
    assert_eq!(ids(&db.rows(Owner, List::All).unwrap()), ["sample"]);
    let task = db.detail(Owner, "sample").unwrap().unwrap();
    assert_eq!(task.title, "Window");
    assert_eq!(task.location(), project());
    assert_eq!(task.note_count, 1);
    let notes = db.task_notes(Owner, "sample").unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].id, "progress");
    assert_eq!(notes[0].body, "Measured");
    assert_eq!(notes[0].actor, "local-owner");
}

fn offline_restart(whole: bool) {
    let pair = Pair::new(whole);
    let mut client = pair.replica.launch();
    client.begin("Window", context(List::All, project()));
    assert_eq!(client.save("sample"), Ok(Pending));
    let note = TaskWrite::Append(AppendNote {
        operation_id: "append".into(),
        note_id: "progress".into(),
        task_id: Some("sample".into()),
        body: "Measured".into(),
        sources: vec![],
    });
    assert_eq!(client.app.execute(Owner, note.into(), NOW + 1), Ok(Pending));
    drop(client);

    let mut client = pair.replica.launch();
    assert_note(&client.app);
    pair.check_health(2, 0);
    assert!(pair.main.read().detail(Owner, "sample").unwrap().is_none());

    let sent = client.app.poll_replication().unwrap().unwrap();
    assert!(matches!(sent.request, Request::Push(_)));
    let reply = pair
        .main
        .read()
        .replication_request("peer", &sent, NOW + 2)
        .unwrap();
    assert!(matches!(reply, Response::Decision(Decision::Accepted(_))));
    drop(client);
    let db = pair.main.read();
    assert_eq!(db.detail(Owner, "sample").unwrap().unwrap().title, "Window");
    assert!(db.task_notes(Owner, "sample").unwrap().is_empty());
    drop(db);

    let client = pair.replica.launch();
    assert_eq!(
        client.app.command_status(Owner, "save-sample").unwrap(),
        Some(CommandStatus::Reconciling)
    );
    assert_note(&client.app);
    pair.check_health(2, 0);
    drop(client);
    pair.sync(NOW + 3);
    pair.check_health(0, 0);
    for db in [pair.main.read(), pair.replica.read()] {
        assert_note(&db);
        for op in ["save-sample", "append"] {
            assert_eq!(
                db.command_status(Owner, op).unwrap(),
                Some(CommandStatus::Confirmed)
            );
        }
    }
}

fn reviewed(expected: &str) -> Resolution {
    Resolution::Rename {
        operation_id: "reviewed".into(),
        expected: expected.into(),
        title: "Reviewed title".into(),
    }
}

fn assert_dispute(db: &impl Queries) -> Key {
    let conflicts = db.replication_conflicts(Owner).unwrap();
    assert_eq!(conflicts.len(), 1);
    let conflict = &conflicts[0];
    assert_eq!(conflict.proposed_title(), Some("Local title"));
    assert_eq!(conflict.current_title.as_deref(), Some("Main title"));
    assert_eq!(conflict.key.operation_id, "offline");
    conflict.key.clone()
}

fn resolve_rename(whole: bool, keep_main: bool) {
    let pair = Pair::new(whole);
    let mut main = pair.main.launch();
    let location = if whole { Location::Unfiled } else { project() };
    main.begin("Original", context(List::All, location.clone()));
    main.save("target").unwrap();
    pair.sync(NOW);
    let mut local = pair.replica.launch();
    assert_eq!(local.rename("target", "offline", "Local title"), Pending);
    assert!(matches!(
        main.rename("target", "main", "Main title"),
        Accepted { .. }
    ));
    local.begin("Unrelated", context(List::Next, location));
    assert_eq!(local.save("other"), Ok(Pending));
    drop((main, local));

    pair.sync(NOW + 2);
    let mut local = pair.replica.launch();
    let key = assert_dispute(&local.app);
    pair.check_health(0, 1);
    assert_eq!(
        ids(&pair.main.read().rows(Owner, List::Next).unwrap()),
        ["other"]
    );
    assert_eq!(
        local.app.command_status(Owner, "offline").unwrap(),
        Some(CommandStatus::Conflict)
    );
    assert_eq!(
        local
            .app
            .resolve_conflict(Agent, &key, Resolution::KeepServer, NOW + 3),
        Err(Error::Denied)
    );
    assert_eq!(
        local
            .app
            .resolve_conflict(Owner, &key, reviewed("Original"), NOW + 3),
        Err(Error::Stale)
    );
    drop(local);
    assert_eq!(assert_dispute(&pair.replica.read()), key);
    assert_eq!(
        pair.main
            .read()
            .detail(Owner, "target")
            .unwrap()
            .unwrap()
            .title,
        "Main title"
    );

    let mut local = pair.replica.launch();
    let choice = if keep_main {
        Resolution::KeepServer
    } else {
        reviewed("Main title")
    };
    local
        .app
        .resolve_conflict(Owner, &key, choice, NOW + 4)
        .unwrap();
    drop(local);
    let local = pair.replica.launch();
    assert_eq!(
        local.app.command_status(Owner, "offline").unwrap(),
        Some(CommandStatus::Reviewed)
    );
    let expected = if keep_main {
        "Main title"
    } else {
        "Reviewed title"
    };
    assert_eq!(
        local.app.detail(Owner, "target").unwrap().unwrap().title,
        expected
    );
    pair.check_health(usize::from(!keep_main), 0);
    drop(local);
    pair.sync(NOW + 5);
    pair.check_health(0, 0);
    assert!(
        pair.replica
            .read()
            .replication_conflicts(Owner)
            .unwrap()
            .is_empty()
    );
    for db in [pair.main.read(), pair.replica.read()] {
        assert_eq!(db.rows(Owner, List::All).unwrap().len(), 2);
        assert_eq!(
            db.command_status(Owner, "reviewed").unwrap(),
            (!keep_main).then_some(CommandStatus::Confirmed)
        );
        assert_eq!(db.detail(Owner, "target").unwrap().unwrap().title, expected);
        let next = db.rows(Owner, List::Next).unwrap();
        assert_eq!(ids(&next), ["other"]);
        assert_eq!(next[0].title, "Unrelated");
    }
}

fn bounded_pass(whole: bool) {
    let pair = Pair::new(whole);
    let mut client = pair.replica.launch();
    let mut db = pair.replica.read();
    let mut main = pair.main.read();
    assert_eq!(db.replica_status(Agent), Err(Error::Denied));
    let initial = db.replica_status(Owner).unwrap();
    assert_eq!(
        SyncHealth::NotSynced.recheck(initial.as_ref()),
        SyncHealth::NotSynced
    );

    let mut pass = db.replication_state().unwrap().start_pass();
    assert_eq!(
        pass.run(&mut db, 0, |_| panic!()).unwrap(),
        SyncProgress::More
    );
    let pull = pass
        .step(&mut db, |d| {
            assert!(matches!(d.request, Request::Pull(_)));
            client.begin("Window", context(List::All, project()));
            assert_eq!(client.save("sample"), Ok(Pending));
            main.replication_request("peer", d, NOW)
        })
        .unwrap();
    assert_eq!(pull.health(), SyncHealth::Syncing);
    let pending = pass
        .step(&mut db, |d| {
            assert!(matches!(d.request, Request::Pull(_)));
            main.replication_request("peer", d, NOW)
        })
        .unwrap();
    assert!(matches!(pending, SyncProgress::Complete(ref r) if r.pending == 1));
    assert_eq!(pending.health(), SyncHealth::NotSynced);
    assert_eq!(pass.step(&mut db, |_| panic!()), Err(Error::Stale));
    assert!(main.detail(Owner, "sample").unwrap().is_none());
    pair.check_health(1, 0);

    let mut pass = db.replication_state().unwrap().start_pass();
    for push in [false, true] {
        let step = pass
            .step(&mut db, |d| {
                assert_eq!(matches!(d.request, Request::Push(_)), push);
                main.replication_request("peer", d, NOW + 1)
            })
            .unwrap();
        assert_eq!(step, SyncProgress::More);
    }
    drop(client);
    drop(db);
    pair.check_health(1, 0);
    assert_eq!(
        pair.replica
            .read()
            .command_status(Owner, "save-sample")
            .unwrap(),
        Some(CommandStatus::AwaitingProjection)
    );
    assert_eq!(
        pair.main
            .read()
            .detail(Owner, "sample")
            .unwrap()
            .unwrap()
            .title,
        "Window"
    );

    let mut client = pair.replica.launch();
    let mut resumed = client.app.replication_state().unwrap().start_pass();
    let clean = resumed
        .run(&mut client.app, EXCHANGE_BUDGET, |d| {
            assert!(matches!(d.request, Request::Pull(_)));
            main.replication_request("peer", d, NOW + 2)
        })
        .unwrap();
    assert_eq!(clean.health(), SyncHealth::Synced);
    pair.check_health(0, 0);
    assert_eq!(
        pair.replica
            .read()
            .command_status(Owner, "save-sample")
            .unwrap(),
        Some(CommandStatus::Confirmed)
    );
    client.begin("Door", context(List::All, project()));
    assert_eq!(client.save("later"), Ok(Pending));
    let current = pair.replica.read().installation_status(Owner).unwrap();
    assert_eq!(current.role.project_only(), !whole);
    assert_eq!(current.health(clean.health()), SyncHealth::NotSynced);
}

mod project_grant {
    use super::*;
    #[test]
    fn cap_06_interrupted_save() {
        interrupted_save(&Pair::new(false).replica, true);
    }
    #[test]
    fn sync_01_lost_reply() {
        offline_restart(false);
    }
    #[test]
    fn sync_03_bounded_pass() {
        bounded_pass(false);
    }
    #[test]
    fn sync_02_keep_main() {
        resolve_rename(false, true);
    }
    #[test]
    fn sync_02_reviewed_replacement() {
        resolve_rename(false, false);
    }
}

mod whole_library {
    use super::*;
    #[test]
    fn cap_06_interrupted_save() {
        interrupted_save(&Pair::new(true).replica, true);
    }
    #[test]
    fn sync_01_lost_reply() {
        offline_restart(true);
    }
    #[test]
    fn sync_03_bounded_pass() {
        bounded_pass(true);
    }
    #[test]
    fn sync_02_keep_main() {
        resolve_rename(true, true);
    }
    #[test]
    fn sync_02_reviewed_replacement() {
        resolve_rename(true, false);
    }
}

#[test]
fn reminder_look_ahead_changes_at_the_same_instant_offline_and_after_sync() {
    let pair = Pair::new(true);
    let mut client = pair.replica.launch();
    client.begin("Call", context(List::All, project()));
    assert_eq!(client.save("call"), Ok(Pending));
    let at = NOW + 60_000;
    let schedule = Edit::SetReminder {
        expected_version: 0,
        at_ms: Some(at),
    };
    assert_eq!(client.edit("call", "schedule", schedule), Ok(Pending));
    let check = |client: &Client<Library>| {
        let snapshot = client.snapshot();
        let mut view = snapshot.view(List::Reminders);
        assert_eq!(ids(view.visible()), ["call"]);
        view.clock_ms = at;
        assert_eq!(view.count(List::Reminders), 0);
        assert!(view.action_target("call").is_none());
        view.list = List::Next;
        assert_eq!(ids(view.selectable_tasks()), ["call"]);
        view.list = List::All;
        assert_eq!(view.action_target("call").unwrap().reminder_ms, Some(at));
    };
    check(&client);
    drop(client);
    pair.sync(NOW + 1);
    pair.check_health(0, 0);
    check(&pair.main.launch());
    check(&pair.replica.launch());
}
