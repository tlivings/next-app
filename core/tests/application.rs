use gtd_core::{
    Access::{Agent, Owner, ProjectReader},
    CaptureTask, Command, Commands, CreateProject, Error, Intent, Library, List, Queries,
    SaveResult, Snapshots,
    replication::{client::Response, outbox::Policy},
};

fn shared(db: &mut dyn Commands) {
    db.create_project(
        Owner,
        CreateProject {
            operation_id: "create".into(),
            id: "p".into(),
            name: "Project".into(),
            area_id: None,
        },
        1,
    )
    .unwrap();
}
fn task() -> Intent {
    Intent {
        actor: "codex".into(),
        after: None,
        command: Command::CaptureV1(CaptureTask {
            operation_id: "capture".into(),
            task_id: "window".into(),
            title: "Window".into(),
            next: true,
        }),
    }
}
fn save(db: &mut dyn Commands) -> SaveResult {
    db.submit(Agent, "p", task(), 123).unwrap()
}
fn verify(db: &dyn Queries) {
    let tasks = db.rows(ProjectReader("p"), List::Next).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Window");
    assert_eq!(tasks[0].actor, "codex");
    assert_eq!(tasks[0].created_ms, 123);
    assert_eq!(
        db.search(Owner, "Window", None, None, 10)
            .unwrap()
            .hits
            .len(),
        1
    );
    assert!(
        db.rows(ProjectReader("private"), List::All)
            .unwrap()
            .is_empty()
    );
}
#[test]
fn same_command_and_query_contract_across_roles() {
    let mut a = Library::open(":memory:").unwrap();
    let mut b = Library::open(":memory:").unwrap();
    shared(&mut a);
    let route = a.grant_replication(Owner, "p", "peer", &["codex"]).unwrap();
    let policy = Policy {
        timeout_ms: 10,
        retry_ms: 1,
        max_delay_ms: 5,
        max_attempts: 3,
    };
    b.initialize_replica(Owner, route.clone(), "Project", &[9; 32], policy)
        .unwrap();
    assert_eq!(save(&mut b), SaveResult::Pending);
    verify(&b);
    assert_eq!(save(&mut a), SaveResult::Accepted);
    verify(&a);
    assert_eq!(save(&mut a), SaveResult::Accepted);
    assert_eq!(
        b.submit(ProjectReader("p"), "p", task(), 0),
        Err(Error::Denied)
    );
    assert_eq!(b.submit(Agent, "wrong", task(), 0), Err(Error::Denied));
    assert_eq!(
        a.initialize_replica(Owner, route, "Project", &[9; 32], policy),
        Err(Error::Denied)
    );
    let snapshot = b.poll_replication().unwrap().unwrap();
    assert!(matches!(
        a.replication_request("impostor", &snapshot, 10),
        Ok(Response::Revoked)
    ));
    let response = a.replication_request("peer", &snapshot, 10).unwrap();
    b.receive_replication(&snapshot, response).unwrap();
    let push = b.poll_replication().unwrap().unwrap();
    let result = a.replication_request("peer", &push, 10).unwrap();
    b.receive_replication(&push, result).unwrap();
    assert_eq!(save(&mut b), SaveResult::Accepted);
    verify(&b);
    b.revoke_replica().unwrap();
    assert!(b.projects(Owner).unwrap().is_empty());
    assert!(
        b.search(Owner, "Project", None, None, 10)
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(
        b.search(Owner, "Window", None, None, 10)
            .unwrap()
            .hits
            .is_empty()
    );
}
#[test]
fn queries_share_one_snapshot_even_if_a_second_writer_commits() {
    let path = std::env::temp_dir().join(format!("gtd-snapshot-{}.sqlite", std::process::id()));
    let mut reader = Library::open(&path).unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "journal_mode", "WAL")
        .unwrap();
    shared(&mut reader);
    reader
        .grant_replication(Owner, "p", "b", &["codex"])
        .unwrap();
    let mut writer = Library::open_current(&path).unwrap();
    reader
        .read_snapshot(|q| {
            assert!(q.rows(Owner, List::All)?.is_empty());
            assert_eq!(save(&mut writer), SaveResult::Accepted);
            assert!(q.detail(Owner, "window")?.is_none());
            assert!(q.search(Owner, "Window", None, None, 10)?.hits.is_empty());
            q.preview_retention(Owner, None, 0)?;
            Ok(())
        })
        .unwrap();
    verify(&reader);
    drop(writer);
    drop(reader);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn project_grants_and_work_survive_reopen() {
    let path = std::env::temp_dir().join(format!("gtd-grants-{}.sqlite", std::process::id()));
    let mut older = Library::open(&path).unwrap();
    shared(&mut older);
    let Command::CaptureV1(input) = task().command else {
        unreachable!()
    };
    older
        .capture_in(Agent, input, gtd_core::Location::Project("p".into()), 123)
        .unwrap();
    let mut current = Library::open(&path).unwrap();
    let route = current
        .grant_replication(Owner, "p", "peer", &["codex"])
        .unwrap();
    assert_eq!(route.epoch, 1);
    assert_eq!(
        current.rows(ProjectReader("p"), List::All).unwrap().len(),
        1
    );
    drop(current);
    let mut reopened = Library::open_current(&path).unwrap();
    assert_eq!(
        route,
        reopened
            .grant_replication(Owner, "p", "peer", &["codex"])
            .unwrap()
    );
    assert_eq!(
        reopened
            .search(Owner, "Window", None, None, 10)
            .unwrap()
            .hits
            .len(),
        1
    );
    drop(reopened);
    drop(older);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn mixed_task_writes_enforce_scope_permissions_and_local_batch_atomicity() {
    use gtd_core::{AppendNote, CorrectNote, Edit, Location, TaskWrite, Update};
    let mut a = Library::open(":memory:").unwrap();
    let mut b = Library::open(":memory:").unwrap();
    shared(&mut a);
    let route = a
        .grant_replication(Owner, "p", "peer", &["local-owner", "local-agent"])
        .unwrap();
    b.initialize_replica(
        Owner,
        route,
        "Project",
        &[9; 32],
        Policy {
            timeout_ms: 10,
            retry_ms: 1,
            max_delay_ms: 5,
            max_attempts: 3,
        },
    )
    .unwrap();
    let capture = TaskWrite::Capture {
        input: CaptureTask {
            operation_id: "new".into(),
            task_id: "t".into(),
            title: "Window".into(),
            next: false,
        },
        location: Location::Project("p".into()),
        reminder: None,
        assignment: None,
    };
    let update = |task: &str, next| {
        TaskWrite::Update(Update {
            operation_id: format!("next-{task}"),
            task_id: task.into(),
            edit: Edit::SetNext(next),
        })
    };
    let append = TaskWrite::Append(AppendNote {
        operation_id: "append".into(),
        task_id: Some("t".into()),
        note_id: "n".into(),
        body: "first".into(),
        sources: vec![],
    });
    let correct = TaskWrite::Correct(CorrectNote {
        operation_id: "fix".into(),
        note_id: "n".into(),
        revision: 1,
        body: "second".into(),
    });
    for (db, expected) in [
        (&mut a, SaveResult::Accepted),
        (&mut b, SaveResult::Pending),
    ] {
        assert!(
            db.write_task(Agent, Some("other"), capture.clone(), 1)
                .is_err()
        );
        let r = db.write_task(Agent, Some("p"), capture.clone(), 2).unwrap();
        assert_eq!(r.state, expected);
        assert_eq!(r.sequence.is_some(), expected == SaveResult::Accepted);
        assert_eq!(
            db.write_task(Agent, Some("p"), update("t", true), 3),
            Err(Error::Denied)
        );
        assert_eq!(
            db.write_tasks(
                Owner,
                None,
                vec![update("t", true), update("missing", true)],
                4
            ),
            Err(Error::Missing)
        );
        assert!(!db.detail(Owner, "t").unwrap().unwrap().next);
        assert_eq!(
            db.write_task(Owner, None, update("t", true), 5)
                .unwrap()
                .state,
            expected
        );
        assert_eq!(
            db.write_task(Owner, None, update("t", false), 6),
            Err(Error::OperationConflict)
        );
        db.write_task(Agent, Some("p"), append.clone(), 7).unwrap();
        assert_eq!(
            db.write_task(Agent, Some("p"), correct.clone(), 8),
            Err(Error::Denied)
        );
        db.write_task(Owner, None, correct.clone(), 9).unwrap();
        db.write_task(Agent, Some("p"), append.clone(), 10).unwrap();
        let notes = db.task_notes(Owner, "t").unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].body, "second");
        assert_eq!(notes[0].actor, "local-agent");
        assert!(db.detail(Owner, "t").unwrap().unwrap().next);
    }
}
