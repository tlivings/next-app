use super::*;
use crate::{
    Access::{Agent, Owner},
    SaveResult, TaskWrite,
};

fn change(op: &str, id: &str, edit: Edit) -> TaskWrite {
    TaskWrite::Update(Update {
        operation_id: op.into(),
        task_id: id.into(),
        edit,
    })
}

fn create(db: &mut Library, id: &str, project: &str) {
    let Command::CaptureV1(input) = capture(id).command else {
        unreachable!()
    };
    let write = TaskWrite::Capture {
        input,
        location: Location::Project(project.into()),
        reminder: None,
        assignment: None,
    };
    assert_eq!(
        db.write_task(Owner, None, write, NOW).unwrap().state,
        SaveResult::Accepted
    );
}

fn pending(b: &mut Peer, write: &TaskWrite) {
    let r =
        b.db.write_task(Owner, None, write.clone(), NOW - 100)
            .unwrap();
    assert_eq!(r.state, SaveResult::Pending);
    assert_eq!(r.sequence, None);
}

fn ids(db: &Library, list: List) -> Vec<String> {
    db.rows(Owner, list)
        .unwrap()
        .into_iter()
        .map(|t| t.id)
        .collect()
}

#[test]
fn offline_reorder_rotates_only_visible_project_slots_and_survives_restart() {
    let f = Fixture::new();
    let mut a = f.authority();
    create(&mut a, "one", PROJECT);
    create(&mut a, "hidden", "private");
    create(&mut a, "two", PROJECT);
    let mut b = Peer::new(&f, "b");
    let mut c = Peer::new(&f, "c");
    b.step(&mut a);
    c.step(&mut a);
    let reorder = |op: &str, anchor: &str| {
        change(
            op,
            "one",
            Edit::ReorderTask {
                list: List::Next,
                anchor: anchor.into(),
                side: Placement::Before,
            },
        )
    };
    let write = reorder("first", "two");
    assert_eq!(
        b.db.write_task(Owner, None, reorder("bad", "hidden"), NOW),
        Err(Error::Stale)
    );
    b.db.0.execute_batch("CREATE TEMP TRIGGER preserve_history BEFORE DELETE ON tasks WHEN old.id='two' BEGIN SELECT raise(ABORT,'rank-only edit rebuilt task'); END").unwrap();
    pending(&mut b, &write);
    b.restart();
    pending(&mut b, &write);
    assert_eq!(ids(&b.db, List::Next), ["one", "two"]);
    assert_eq!(ids(&b.db, List::All), ["two", "one"]);
    assert_eq!(ids(&c.db, List::Next), ["two", "one"]);
    b.drain(&mut a);
    c.drain(&mut a);
    assert_eq!(ids(&a, List::Next), ["one", "hidden", "two"]);
    assert_eq!(ids(&c.db, List::Next), ["one", "two"]);
    assert_eq!(a.detail(Owner, "one").unwrap().unwrap().revision, 2);
}

#[test]
fn pending_drop_restores_by_identity_and_preserves_reminder() {
    let f = Fixture::new();
    let mut a = f.authority();
    create(&mut a, "one", PROJECT);
    owner(
        &mut a,
        "one",
        Edit::SetReminder {
            expected_version: 0,
            at_ms: Some(NOW + 1000),
        },
    )
    .unwrap();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    let drop = change("drop", "one", Edit::DropTask { revision: 2 });
    pending(&mut b, &drop);
    b.restart();
    let task = b.db.rows(Owner, List::Dropped).unwrap().pop().unwrap();
    assert!(task.reminder_ms.is_none());
    let saved = task.dropped.unwrap();
    assert_eq!(saved.expires_ms, None);
    assert_eq!(saved.at_ms, NOW - 100);
    let restore = change("restore", "one", saved.restore(true));
    pending(&mut b, &restore);
    assert_eq!(
        b.db.rows(Owner, List::Next).unwrap()[0].reminder_ms,
        Some(NOW + 1000)
    );
    b.drain(&mut a);
    assert_eq!(ids(&a, List::Next), ["one"]);
    let again = change("again", "one", Edit::DropTask { revision: 4 });
    pending(&mut b, &again);
    b.drain(&mut a);
    let current = b.db.rows(Owner, List::Dropped).unwrap().pop().unwrap();
    assert_eq!(
        current,
        a.rows(Owner, List::Dropped).unwrap().pop().unwrap()
    );
    assert_eq!(current.dropped.unwrap().at_ms, NOW);
    assert_eq!(
        b.db.write_task(
            Owner,
            None,
            change("stale", "one", saved.restore(false)),
            NOW
        ),
        Err(Error::Stale)
    );
}

#[test]
fn project_exit_rechecks_destination_grant_and_removes_search_hits() {
    let f = Fixture::new();
    let mut a = f.authority();
    create(&mut a, "door", PROJECT);
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    let destination = Location::Project("private".into());
    let move_to = |op: &str| {
        change(
            op,
            "door",
            Edit::MoveTask {
                expected: Location::Project(PROJECT.into()),
                destination: destination.clone(),
            },
        )
    };
    a.set_move_destinations(Owner, "b", std::slice::from_ref(&destination))
        .unwrap();
    pending(&mut b, &move_to("first"));
    assert!(b.db.search_titles(Owner, "door").unwrap().is_empty());
    assert!(
        a.detail(Access::ProjectReader(PROJECT), "door")
            .unwrap()
            .is_some()
    );
    a.set_move_destinations(Owner, "b", &[]).unwrap();
    let dispatch = b.poll();
    assert!(matches!(
        answer(&mut a, &dispatch),
        Ok(Response::Decision(Decision::Denied))
    ));
    b.restart();
    a.set_move_destinations(Owner, "b", std::slice::from_ref(&destination))
        .unwrap();
    assert!(matches!(
        answer(&mut a, &dispatch),
        Ok(Response::Decision(Decision::Denied))
    ));
    b.drain(&mut a);
    assert_eq!(ids(&b.db, List::Next), ["door"]);
    assert_eq!(
        b.db.write_task(Owner, None, move_to("first"), NOW),
        Err(Error::Denied)
    );
    pending(&mut b, &move_to("second"));
    b.drain(&mut a);
    assert!(b.db.detail(Owner, "door").unwrap().is_none());
    assert_eq!(
        a.detail(Owner, "door").unwrap().unwrap().location(),
        destination
    );
}

fn delete(db: &Library, op: &str) -> TaskWrite {
    let task = db.detail(Owner, "door").unwrap().unwrap();
    let notes = db.task_notes(Owner, "door").unwrap();
    TaskWrite::Delete(Deletion::Task(DeleteTask::preview(
        op.into(),
        &task,
        &notes,
    )))
}

#[test]
fn deletion_waits_for_confirmation_and_rechecks_the_complete_note_set() {
    let f = Fixture::new();
    let mut a = f.authority();
    create(&mut a, "door", PROJECT);
    let mut b = Peer::new(&f, "b");
    let mut c = Peer::new(&f, "c");
    b.step(&mut a);
    let first = delete(&b.db, "first");
    assert_eq!(
        b.db.write_task(Agent, Some(PROJECT), first.clone(), NOW),
        Err(Error::Denied)
    );
    pending(&mut b, &first);
    b.restart();
    assert!(b.db.deletion_pending(Owner).unwrap());
    assert_eq!(ids(&b.db, List::Next), ["door"]);
    let Command::AppendV1(input) = note("door").command else {
        unreachable!()
    };
    a.write_task(Agent, Some(PROJECT), TaskWrite::Append(input), NOW)
        .unwrap();
    b.drain(&mut a);
    assert!(!b.db.deletion_pending(Owner).unwrap());
    assert_eq!(b.db.write_task(Owner, None, first, NOW), Err(Error::Stale));
    c.step(&mut a);
    let remove = TaskWrite::Delete(Deletion::Note {
        operation_id: "remove".into(),
        note_id: "n-door".into(),
        revision: 1,
    });
    pending(&mut b, &remove);
    assert_eq!(b.db.search_notes(Owner, "Width").unwrap().len(), 1);
    b.drain(&mut a);
    c.drain(&mut a);
    assert!(c.db.search_notes(Owner, "Width").unwrap().is_empty());
    let confirmed = delete(&b.db, "confirmed");
    pending(&mut b, &confirmed);
    let sent = b.poll();
    assert!(matches!(sent.request, Request::Push(_)));
    let reply = answer(&mut a, &sent).unwrap();
    assert!(matches!(reply, Response::Decision(Decision::Accepted(_))));
    b.restart();
    assert!(b.db.deletion_pending(Owner).unwrap());
    b.drain(&mut a);
    c.drain(&mut a);
    assert!(!b.db.deletion_pending(Owner).unwrap());
    assert_eq!(
        b.db.write_task(Owner, None, confirmed, NOW).unwrap().state,
        SaveResult::Accepted
    );
    for db in [&a, &b.db, &c.db] {
        assert!(db.search_titles(Owner, "door").unwrap().is_empty());
        assert!(db.detail(Owner, "door").unwrap().is_none());
    }
}

#[test]
fn local_batch_rolls_back_with_its_events_when_outbox_admission_fails() {
    let f = Fixture::new();
    let mut a = f.authority();
    create(&mut a, "door", PROJECT);
    create(&mut a, "window", PROJECT);
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    let writes = vec![
        change("drop", "window", Edit::DropTask { revision: 1 }),
        delete(&b.db, "delete"),
    ];
    b.db.0.execute_batch("CREATE TEMP TRIGGER fail_second BEFORE INSERT ON sync_queue WHEN new.ordinal=1 BEGIN SELECT raise(ABORT,'disk full'); END").unwrap();
    assert!(b.db.write_tasks(Owner, None, writes.clone(), NOW).is_err());
    b.restart();
    assert_eq!(ids(&b.db, List::Next), ["window", "door"]);
    assert!(!b.db.deletion_pending(Owner).unwrap());
    assert!(b.state().outbox.entries.is_empty());
    let results = b.db.write_tasks(Owner, None, writes, NOW).unwrap();
    assert!(results.iter().all(|r| r.state == SaveResult::Pending));
    assert_eq!(ids(&b.db, List::Dropped), ["window"]);
    assert_eq!(ids(&b.db, List::Next), ["door"]);
    assert!(b.db.deletion_pending(Owner).unwrap());
    b.drain(&mut a);
    assert_eq!(ids(&a, List::Dropped), ["window"]);
    assert!(a.detail(Owner, "door").unwrap().is_none());
}

#[test]
fn expired_drop_cannot_be_restored_by_a_stale_replica() {
    let f = Fixture::new();
    let mut a = f.authority();
    create(&mut a, "door", PROJECT);
    let policy = a.preview_retention(Owner, Some(1), NOW).unwrap();
    a.set_retention(Owner, "policy", &policy, NOW).unwrap();
    a.write_task(
        Owner,
        None,
        change("drop", "door", Edit::DropTask { revision: 1 }),
        NOW,
    )
    .unwrap();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    let saved =
        b.db.rows(Owner, List::Dropped)
            .unwrap()
            .pop()
            .unwrap()
            .dropped
            .unwrap();
    let restore = change("restore", "door", saved.restore(true));
    pending(&mut b, &restore);
    assert_eq!(ids(&b.db, List::Next), ["door"]);
    assert_eq!(
        a.expire_dropped(Owner, saved.expires_ms.unwrap(), 1)
            .unwrap(),
        1
    );
    b.drain(&mut a);
    assert!(b.db.search_titles(Owner, "door").unwrap().is_empty());
    assert_eq!(
        b.db.write_task(Owner, None, restore, NOW),
        Err(Error::Stale)
    );
}

fn transfer_task(op: &str, source: &str, dest: &str) -> TaskWrite {
    change(
        op,
        "door",
        Edit::MoveTask {
            expected: Location::Project(source.into()),
            destination: Location::Project(dest.into()),
        },
    )
}

#[test]
fn move_between_granted_projects_is_local_and_atomic_across_partial_replicas() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::multi(&f, &mut a, "b");
    let mut c = Peer::new(&f, "c");
    let shared = Access::ProjectReader(PROJECT);
    let private = Access::ProjectReader("private");
    create(&mut a, "door", PROJECT);
    create(&mut a, "safe", "private");
    b.step(&mut a);
    c.step(&mut a);
    assert_eq!(ids(&c.db, List::All), ["door"]);
    assert_eq!(c.db.projects(Owner).unwrap().len(), 1);
    assert_eq!(b.db.projects(Owner).unwrap().len(), 2);
    let first = transfer_task("to-private", PROJECT, "private");
    let Command::AppendV1(n) = note("door").command else {
        unreachable!()
    };
    let append = TaskWrite::Append(n);
    pending(&mut b, &first);
    assert_eq!(
        b.db.write_task(Agent, Some(PROJECT), append.clone(), NOW),
        Err(Error::Missing)
    );
    b.db.write_task(Agent, Some("private"), append.clone(), NOW)
        .unwrap();
    b.restart();
    pending(&mut b, &first);
    assert!(b.db.detail(shared, "door").unwrap().is_none());
    assert_eq!(b.db.task_notes(private, "door").unwrap().len(), 1);
    assert_eq!(b.db.search_notes(private, "width").unwrap().len(), 1);
    assert_eq!(a.rows(shared, List::Next).unwrap().len(), 1);
    let dispatch = b.poll();
    let reply = answer(&mut a, &dispatch).unwrap();
    assert!(matches!(reply, Response::Decision(Decision::Accepted(_))));
    b.restart();
    b.drain(&mut a);
    c.drain(&mut a);
    assert!(c.db.search_titles(Owner, "door").unwrap().is_empty());
    assert!(c.db.search_notes(Owner, "width").unwrap().is_empty());
    assert_eq!(a.task_notes(private, "door").unwrap().len(), 1);
    assert_eq!(a.detail(private, "door").unwrap().unwrap().revision, 2);
    let back = transfer_task("to-shared", "private", PROJECT);
    pending(&mut b, &back);
    pending(
        &mut b,
        &TaskWrite::Correct(crate::CorrectNote {
            operation_id: "correct-after-move".into(),
            note_id: "n-door".into(),
            revision: 1,
            body: "Corrected width".into(),
        }),
    );
    b.restart();
    let state = b.state();
    let edits = &state.replica().edits;
    assert_eq!(
        edits.last().unwrap().intent.after,
        Some(edits[edits.len() - 2].intent.key())
    );
    b.drain(&mut a);
    c.drain(&mut a);
    assert_eq!(c.db.search_notes(shared, "Corrected").unwrap().len(), 1);
    assert_eq!(ids(&c.db, List::Next), ["door"]);
    assert_eq!(a.detail(shared, "door").unwrap().unwrap().revision, 3);
}

#[test]
fn unrelated_pages_do_not_leak_content_and_stale_agent_writes_cannot_follow_moves() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::multi(&f, &mut a, "b");
    let mut c = Peer::new(&f, "c");
    create(&mut a, "door", PROJECT);
    b.step(&mut a);
    c.step(&mut a);
    create(&mut a, "safe", "private");
    let d = c.poll();
    let reply = answer(&mut a, &d).unwrap();
    let Response::Changes(page) = &reply else {
        panic!()
    };
    assert!(
        page.groups
            .iter()
            .all(|g| g.origin.is_none() && g.upserts.is_empty() && g.removed.is_empty())
    );
    c.receive(&d, reply);
    let stale = change("old", "door", rename("Measure door", "Wrong project"));
    b.db.write_task(Agent, Some(PROJECT), stale.clone(), NOW)
        .unwrap();
    a.write_task(Owner, None, transfer_task("move", PROJECT, "private"), NOW)
        .unwrap();
    b.drain(&mut a);
    assert_eq!(
        b.db.write_task(Agent, Some(PROJECT), stale, NOW),
        Err(Error::Stale)
    );
    assert_eq!(
        a.detail(Owner, "door").unwrap().unwrap().title,
        "Measure door"
    );
    assert!(
        b.db.detail(Access::ProjectReader(PROJECT), "door")
            .unwrap()
            .is_none()
    );
    a.revoke_replication(Owner, "b").unwrap();
    b.step(&mut a);
    b.restart();
    assert!(b.db.projects(Owner).unwrap().is_empty());
    assert!(b.db.search_titles(Owner, "").unwrap().is_empty());
    assert!(
        b.db.search(Owner, "private", None, None, 10)
            .unwrap()
            .hits
            .is_empty()
    );
}

#[test]
fn mixed_project_batch_rejects_cross_project_anchor_and_ungranted_capture() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::multi(&f, &mut a, "b");
    create(&mut a, "door", PROJECT);
    create(&mut a, "safe", "private");
    b.step(&mut a);
    let edits = vec![
        change("rename", "door", rename("Measure door", "New")),
        change(
            "rank",
            "door",
            Edit::ReorderTask {
                list: List::All,
                anchor: "safe".into(),
                side: Placement::After,
            },
        ),
    ];
    assert_eq!(b.db.write_tasks(Owner, None, edits, NOW), Err(Error::Stale));
    assert!(b.state().outbox.entries.is_empty());
    assert_eq!(
        b.db.detail(Owner, "door").unwrap().unwrap().title,
        "Measure door"
    );
    let Command::CaptureV1(input) = capture("other").command else {
        unreachable!()
    };
    let denied = TaskWrite::Capture {
        input,
        location: Location::Project("ungranted".into()),
        assignment: None,
        reminder: None,
    };
    assert_eq!(
        b.db.write_task(Owner, None, denied, NOW),
        Err(Error::Denied)
    );
    let batch = vec![
        transfer_task("move", PROJECT, "private"),
        change("rename", "door", rename("Measure door", "New")),
        change(
            "rank",
            "door",
            Edit::ReorderTask {
                list: List::All,
                anchor: "safe".into(),
                side: Placement::Before,
            },
        ),
    ];
    b.db.write_tasks(Owner, None, batch, NOW).unwrap();
    assert_eq!(ids(&b.db, List::All), ["door", "safe"]);
    b.drain(&mut a);
    assert_eq!(ids(&a, List::All), ["door", "safe"]);
    assert_eq!(a.detail(Owner, "door").unwrap().unwrap().title, "New");
}

#[test]
fn destination_only_peer_gets_the_moved_task_without_the_source_project() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::multi(&f, &mut a, "b");
    let mut c = Peer::new(&f, "c");
    create(&mut a, "door", "private");
    b.step(&mut a);
    c.step(&mut a);
    assert!(ids(&c.db, List::All).is_empty());
    pending(&mut b, &transfer_task("file", "private", PROJECT));
    b.drain(&mut a);
    let d = c.poll();
    let reply = answer(&mut a, &d).unwrap();
    let Response::Changes(page) = &reply else {
        panic!()
    };
    assert_eq!(page.groups[0].upserts.len(), 1);
    assert!(
        !serde_json::to_string(&page.groups[0])
            .unwrap()
            .contains("project:private")
    );
    c.receive(&d, reply);
    c.drain(&mut a);
    assert_eq!(ids(&c.db, List::All), ["door"]);
    assert_eq!(c.db.projects(Owner).unwrap().len(), 1);
}

#[test]
fn project_grants_reject_untrusted_scope_and_tampered_snapshots() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::multi(&f, &mut a, "b");
    let mut c = Peer::new(&f, "c");
    create(&mut a, "safe", "private");
    assert!(matches!(
        a.grant_projects(Agent, &[PROJECT, "private"], "other", &["local-agent"]),
        Err(Error::Denied)
    ));
    assert!(
        a.grant_projects(Owner, &[PROJECT, "private"], "c", &["local-owner"])
            .is_err()
    );
    let d = c.poll();
    let mut forged = d.clone();
    forged.route.scope = b.state().route().scope.clone();
    assert!(matches!(answer(&mut a, &forged), Ok(Response::Revoked)));
    let foreign = answer(&mut a, &b.poll()).unwrap();
    assert_eq!(c.db.receive_replication(&d, foreign), Err(Error::Denied));
    assert_eq!(c.state().replica().cursor(), None);
    assert!(c.db.detail(Owner, "safe").unwrap().is_none());
    c.receive(&d, answer(&mut a, &d).unwrap());
    assert_eq!(c.state().replica().cursor(), Some(head(&a.0)));
}

#[test]
fn reopening_single_project_stores_keeps_pending_work_and_grants() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    create(&mut a, "existing", PROJECT);
    b.step(&mut a);
    b.save(capture("door"));
    drop(a);
    drop(b.db);
    let mut a = Library::open(f.path("a")).unwrap();
    b.db = Library::open(&b.path).unwrap();
    b.restart();
    assert!(b.db.detail(Owner, "door").unwrap().is_some());
    b.drain(&mut a);
    assert_eq!(a.rows(Owner, List::All).unwrap().len(), 2);
}

#[test]
fn scoped_sorting_never_writes_private_slots() {
    use crate::{LibraryWrite, ReorderView, SortMode, SortView};
    let f = Fixture::new();
    let mut a = f.authority();
    create(&mut a, "one", PROJECT);
    create(&mut a, "middle", PROJECT);
    create(&mut a, "secret", "private");
    create(&mut a, "two", PROJECT);
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    let view = SortView::Project(PROJECT.into());
    let cmd = |member: &str| {
        LibraryWrite::ReorderView(ReorderView {
            operation_id: format!("sort-{member}"),
            view: view.clone(),
            source: crate::MoveSource::Selection(vec![member.into(), "one".into()]),
            anchor: "two".into(),
            side: Placement::Before,
            visible: vec!["two".into(), member.into(), "one".into()],
            mode: SortMode::Created,
            grouped: false,
        })
    };
    assert!(b.db.write_library(Owner, cmd("secret"), NOW).is_err());
    assert_eq!(b.db.ordering(Owner).unwrap().mode(&view), SortMode::Created);
    b.db.write_library(Owner, cmd("middle"), NOW).unwrap();
    b.restart();
    let check = |db: &Library| {
        let tasks = db.rows(Access::ProjectReader(PROJECT), List::All).unwrap();
        let mut rows: Vec<_> = tasks.iter().collect();
        db.ordering(Owner).unwrap().sort(&view, &mut rows);
        assert_eq!(
            rows.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["middle", "one", "two"]
        );
    };
    check(&b.db);
    b.drain(&mut a);
    check(&b.db);
    a.set_sort(Owner, view.clone(), SortMode::Custom).unwrap();
    check(&a);
    assert_eq!(ids(&a, List::All), ["two", "secret", "middle", "one"]);
}

#[test]
fn project_catalog_receives_only_the_relative_order_of_granted_projects() {
    use crate::{LibraryWrite, ReorderView, SortMode, SortView};
    let f = Fixture::new();
    let mut a = f.authority();
    a.create_project(
        Owner,
        CreateProject {
            operation_id: "hidden".into(),
            id: "hidden".into(),
            name: "quiet".into(),
            area_id: None,
        },
        NOW,
    )
    .unwrap();
    let mut b = Peer::multi(&f, &mut a, "b");
    b.step(&mut a);
    let order = |db: &Library| {
        let mut projects = db.projects(Owner).unwrap();
        db.ordering(Owner).unwrap().sort_projects(&mut projects);
        projects.into_iter().map(|p| p.id).collect::<Vec<_>>()
    };
    assert_eq!(order(&b.db), ["private", PROJECT]);
    let cmd = LibraryWrite::ReorderView(ReorderView {
        operation_id: "sidebar".into(),
        view: SortView::Projects,
        source: PROJECT.into(),
        anchor: "private".into(),
        side: Placement::Before,
        visible: vec!["private".into(), PROJECT.into()],
        mode: SortMode::Custom,
        grouped: false,
    });
    assert_eq!(
        b.db.write_library(Owner, cmd.clone(), NOW),
        Err(Error::Denied)
    );
    a.write_library(Owner, cmd, NOW).unwrap();
    assert_eq!(order(&a), [PROJECT, "hidden", "private"]);
    b.drain(&mut a);
    assert_eq!(order(&b.db), [PROJECT, "private"]);
}
