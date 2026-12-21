use super::*;
use crate::{
    Access::{Agent, Owner},
    AreaEdit, ChangeArea, CloseProject, CorrectNote, CreateArea, LibraryWrite, Management,
    ReviewCommand, ReviewDecision, SetInactivityPolicy, SetProjectArea, TaskWrite,
};

fn peer(f: &Fixture, a: &mut Library, name: &str) -> Peer {
    let route = a.grant_owner_replica(Owner, name).unwrap();
    let path = f.path(name);
    let mut db = Library::open(&path).unwrap();
    db.initialize_owner_replica(
        Owner,
        route,
        &handoff::public(1),
        Policy {
            timeout_ms: 10,
            retry_ms: 1,
            max_delay_ms: 5,
            max_attempts: 5,
        },
    )
    .unwrap();
    let mut p = Peer { db, path };
    p.step(a);
    p
}

fn converge(a: &mut Library, p: &mut Peer, seed: usize) {
    let mut pushes = 0;
    for _ in 0..BUDGET * 4 {
        p.db.tick_replication(6).unwrap();
        let d = p.poll();
        let push = matches!(d.request, Request::Push(_));
        if push {
            pushes += 1;
            if (seed + pushes).is_multiple_of(4) {
                p.receive(&d, Response::NotDelivered { jitter_ms: 2 });
                continue;
            }
        }
        let reply = answer(a, &d).unwrap();
        if push && (seed + pushes) % 4 == 1 {
            reopen(a);
            p.restart();
            assert!(!p.receive(&d, reply));
            continue;
        }
        assert!(p.receive(&d, reply.clone()));
        assert!(!p.receive(&d, reply));
        let state = p.state();
        if matches!(d.request, Request::Pull(Read::Changes { .. }))
            && state.sync.mode() == &Mode::Ready
            && state.sync.stage.is_none()
            && state
                .sync
                .edits
                .iter()
                .all(|e| matches!(state.status(&e.intent.key()), Some(Status::Settled(_))))
        {
            p.restart();
            assert_eq!(p.state().sync.cursor(), Some(head(&a.0)));
            assert_eq!(
                OwnerSnapshot::read(&p.db.0).unwrap(),
                OwnerSnapshot::read(&a.0).unwrap()
            );
            return;
        }
    }
    panic!("owner recovery exhausted")
}

#[test]
fn idle_tick_and_unchanged_pass_skip_base_but_advance_a_send() {
    let f = Fixture::new();
    let mut a = f.authority();
    assert!(matches!(a.tick_replication(1), Err(Error::Denied)));
    let mut p = peer(&f, &mut a, "owner-b");
    // Shadow the base so an accidental snapshot load fails.
    p.db.0
        .execute_batch("CREATE TEMP TABLE sync_base(unreadable)")
        .unwrap();
    let before = p.db.0.total_changes();
    p.db.tick_replication(10).unwrap();
    assert_eq!(p.db.0.total_changes(), before);
    let mut pass = p.db.start_replication_pass().unwrap();
    let progress = pass.run(&mut p.db, 4, |d| answer(&mut a, d)).unwrap();
    assert!(matches!(progress, SyncProgress::Complete(_)));
    p.db.0.execute_batch("DROP TABLE temp.sync_base").unwrap();
    let sent = p.poll();
    p.db.tick_replication(10).unwrap();
    assert!(!p.receive(&sent, answer(&mut a, &sent).unwrap()));
    p.restart();
    converge(&mut a, &mut p, 0);
}

#[test]
fn shared_history_stays_with_its_task_and_grant() {
    let f = Fixture::new();
    let mut a = f.authority();
    for (id, project) in [
        ("door", PROJECT),
        ("window", PROJECT),
        ("hidden", "private"),
    ] {
        a.write_task(
            Owner,
            None,
            task(id, Location::Project(project.into())),
            NOW,
        )
        .unwrap();
        let Command::AppendV1(input) = note(id).command else {
            unreachable!()
        };
        a.append(Agent, input, NOW).unwrap();
    }
    let sequence = a
        .unseen(Owner)
        .unwrap()
        .into_iter()
        .find(|e| e.task_id == "door")
        .unwrap()
        .sequence;
    // An unrelated granted task would fail decoding if either snapshot read its notes.
    a.0.execute_batch(
        "CREATE TEMP VIEW note_history AS
        SELECT id,body,actor,CASE WHEN task_id='window' THEN 'invalid' ELSE sources END AS sources,
               revision,at_ms,task_id,sequence FROM main.note_history",
    )
    .unwrap();
    assert!(shared_rows(&a.0, None).is_err());
    owner(&mut a, "door", Edit::AcknowledgeEvent { sequence }).unwrap();
    a.0.execute_batch("DROP VIEW temp.note_history").unwrap();
    let shared = shared_rows(&a.0, None).unwrap();
    assert_eq!(shared.len(), 2);
    for id in ["door", "window"] {
        let task = &shared[id];
        assert_eq!(task.notes.len(), 1);
        assert_eq!(task.notes[0].body, format!("Width {id}"));
        assert_eq!(task.details.events[0].kind, "CaptureTask");
        assert_eq!(
            task.details.events[1].note_id.as_ref(),
            Some(&task.notes[0].id)
        );
    }
    assert!(shared["door"].details.seen_events.contains(&sequence));
    assert!(shared["window"].details.seen_events.is_empty());
}

#[test]
fn reopen_is_owner_only_and_converges_after_offline_recompletion() {
    use crate::{Error, Interactive, PriorDisposition};
    let f = Fixture::new();
    let mut a = f.authority();
    a.write_task(
        Owner,
        None,
        task("again", Location::Project(PROJECT.into())),
        NOW,
    )
    .unwrap();
    owner(&mut a, "again", Edit::CompleteTask { result: None }).unwrap();
    let revision = a.detail(Owner, "again").unwrap().unwrap().revision;
    let command = Update {
        operation_id: "reopen-again".into(),
        task_id: "again".into(),
        edit: Edit::ReopenTask {
            revision,
            prior: PriorDisposition::Next,
            reminder: None,
            inherit_assignment: true,
        },
    };
    assert_eq!(a.update(Agent, command.clone(), NOW), Err(Error::Denied));
    let mut b = peer(&f, &mut a, "reopening");
    b.db.execute(Owner, TaskWrite::Update(command.clone()).into(), NOW)
        .unwrap();
    b.restart();
    assert!(b.db.detail(Owner, "again").unwrap().unwrap().next);
    converge(&mut a, &mut b, 1);
    assert!(a.detail(Owner, "again").unwrap().unwrap().next);
    owner(&mut a, "again", Edit::CompleteTask { result: None }).unwrap();
    assert_eq!(
        a.update(
            Owner,
            Update {
                operation_id: "old-reopen".into(),
                ..command
            },
            NOW
        ),
        Err(Error::Stale)
    );
    converge(&mut a, &mut b, 0);
    assert_eq!(
        b.db.rows(Owner, List::History)
            .unwrap()
            .iter()
            .filter(|t| t.id == "again")
            .count(),
        1
    );
}

#[test]
fn conversion_restores_only_a_live_reminder_and_rejects_later_edits() {
    use crate::{Conversion, Error, Interactive, Reminder};
    let f = Fixture::new();
    let mut a = f.authority();
    let TaskWrite::Capture { mut input, .. } = task("alarm", Location::Unfiled) else {
        unreachable!()
    };
    input.next = true;
    a.capture_with_reminder(
        Owner,
        input,
        Location::Unfiled,
        Some(Reminder::At(NOW + 10000)),
        NOW,
    )
    .unwrap();
    let convert = |db: &mut Library, op: &str| {
        let task = db.detail(Owner, "alarm").unwrap().unwrap();
        let command = Conversion::note(op.into(), &task, &[]);
        db.execute(Owner, LibraryWrite::Convert(command.clone()), NOW)
            .unwrap();
        assert!(db.detail(Owner, "alarm").unwrap().is_none());
        LibraryWrite::Convert(command.undo(format!("undo-{op}")).unwrap())
    };
    let undo = convert(&mut a, "first");
    a.execute(Owner, undo, NOW + 1).unwrap();
    let task = a.detail(Owner, "alarm").unwrap().unwrap();
    assert!(task.next);
    assert_eq!(task.reminder_ms, Some(NOW + 10000));
    let undo = convert(&mut a, "second");
    assert_eq!(
        a.execute(Owner, undo.clone(), NOW + 10000),
        Err(Error::Stale)
    );
    a.correct(
        Owner,
        CorrectNote {
            operation_id: "fix".into(),
            note_id: "converted:second".into(),
            revision: 1,
            body: "Changed".into(),
        },
        NOW + 10001,
    )
    .unwrap();
    assert_eq!(a.execute(Owner, undo, NOW + 10002), Err(Error::Stale));
    assert_eq!(
        a.note(Owner, "converted:second").unwrap().unwrap().body,
        "Changed"
    );
}

#[test]
fn conversion_checks_history_and_survives_offline_undo() {
    use crate::{Conversion, Error, Interactive};
    let f = Fixture::new();
    let mut a = f.authority();
    a.write_task(
        Owner,
        None,
        task("paper", Location::Project(PROJECT.into())),
        NOW,
    )
    .unwrap();
    let t = a.detail(Owner, "paper").unwrap().unwrap();
    let mut b = peer(&f, &mut a, "owner-b");
    let convert = Conversion::note("file".into(), &t, &[]);
    let undo = convert.undo("undo".into()).unwrap();
    let run = |db: &mut Library, c| db.execute(Owner, LibraryWrite::Convert(c), NOW);
    run(&mut b.db, convert.clone()).unwrap();
    b.restart();
    assert!(b.db.detail(Owner, "paper").unwrap().is_none());
    assert_eq!(b.db.search_notes(Owner, "").unwrap()[0].body, t.title);
    converge(&mut a, &mut b, 1);
    assert!(a.rows(Owner, crate::List::All).unwrap().is_empty());
    assert!(
        a.search_notes(Access::ProjectReader(PROJECT), "")
            .unwrap()
            .is_empty()
    );
    run(&mut a, convert).unwrap();
    run(&mut b.db, undo).unwrap();
    converge(&mut a, &mut b, 2);
    let t = a.detail(Owner, "paper").unwrap().unwrap();
    assert_eq!(t.note_count, 0);
    let outdated = Conversion::note("old".into(), &t, &[]);
    let append = |id: &str| AppendNote {
        operation_id: format!("add-{id}"),
        note_id: id.into(),
        task_id: Some("paper".into()),
        body: id.into(),
        sources: vec![],
    };
    for id in ["alpha", "beta"] {
        a.append(Owner, append(id), NOW).unwrap();
    }
    assert_eq!(run(&mut a, outdated), Err(Error::Stale));
    let entries = a.task_notes(Owner, "paper").unwrap();
    let c = Conversion::note("again".into(), &t, &entries);
    run(&mut a, c.clone()).unwrap();
    assert!(a.append(Owner, append("gamma"), NOW).is_err());
    let notes = a.search_notes(Owner, "").unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].sequence, entries[0].sequence);
    assert!(notes.iter().all(|n| n.task_id.is_none()));
    run(&mut a, c.undo("back".into()).unwrap()).unwrap();
    assert_eq!(a.task_notes(Owner, "paper").unwrap(), entries);
}

#[test]
fn filed_notes_survive_owner_replay_without_extending_project_access() {
    use crate::{Interactive, NoteSubject, NoteTarget::*};
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner-b");
    let add = |id: &str, target| {
        TaskWrite::FileNote(
            AppendNote {
                note_id: id.into(),
                operation_id: format!("op-{id}"),
                body: format!("Reference {id}"),
                task_id: None,
                sources: vec![],
            },
            target,
        )
    };
    let direct = add("one", Project(PROJECT.into()));
    let topic = add(
        "two",
        Independent {
            location: Location::Project(PROJECT.into()),
            title: Some("Specifications".into()),
        },
    );
    for write in [
        direct.clone(),
        topic.clone(),
        add("three", Reply("two".into())),
        add("four", Project(PROJECT.into())),
    ] {
        assert_eq!(
            b.db.execute(Owner, write.into(), NOW).unwrap(),
            crate::Admission::Pending
        );
    }
    b.restart();
    assert_eq!(b.db.search_notes(Owner, "Specifications").unwrap().len(), 2);
    converge(&mut a, &mut b, 0);
    let records = a.search_notes(Owner, "").unwrap();
    assert_eq!(records.len(), 4);
    assert_eq!(records[0].subject, NoteSubject::Project(PROJECT.into()));
    assert_eq!(records[1].subject, NoteSubject::Independent("two".into()));
    assert_eq!(records, b.db.search_notes(Owner, "").unwrap());
    assert!(
        a.search_notes(Access::ProjectReader(PROJECT), "")
            .unwrap()
            .is_empty()
    );
    assert!(
        a.search(Access::ProjectReader(PROJECT), "Reference", None, None, 10)
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(a.execute(Owner, direct.into(), NOW).is_ok());
    assert_eq!(
        a.execute(Owner, add("one", Reply("two".into())).into(), NOW),
        Err(crate::Error::OperationConflict)
    );
    assert!(a.write_task(Agent, Some(PROJECT), topic, NOW).is_err());
    assert!(
        a.execute(Owner, add("bad", Reply("missing".into())).into(), NOW)
            .is_err()
    );
    assert!(a.note(Owner, "bad").unwrap().is_none());
    let command = LibraryWrite::Convert(crate::Conversion::task(
        "work".into(),
        "two".into(),
        &records,
    ));
    b.db.execute(Owner, command.clone(), NOW).unwrap();
    b.restart();
    converge(&mut a, &mut b, 3);
    a.execute(Owner, command, NOW).unwrap();
    a.execute(Owner, add("three", Reply("two".into())).into(), NOW)
        .unwrap();
    let t = a.detail(Owner, "task:work").unwrap().unwrap();
    assert_eq!(t.title, "Specifications");
    assert_eq!(t.note_count, 2);
    assert_eq!(
        a.task_notes(Owner, "task:work").unwrap(),
        b.db.task_notes(Owner, "task:work").unwrap()
    );
    assert_eq!(
        a.search_notes(Access::ProjectReader(PROJECT), "")
            .unwrap()
            .len(),
        2
    );
    let command =
        crate::Conversion::note("retain".into(), &t, &a.task_notes(Owner, &t.id).unwrap());
    a.execute(Owner, LibraryWrite::Convert(command), NOW)
        .unwrap();
    a.close_project(
        Owner,
        CloseProject {
            operation_id: "close-filed".into(),
            project_id: PROJECT.into(),
        },
        NOW,
    )
    .unwrap();
    assert_eq!(a.search_notes(Owner, "Reference").unwrap().len(), 4);
    assert_eq!(
        a.execute(Owner, add("closed", Project(PROJECT.into())).into(), NOW),
        Err(crate::Error::ProjectClosed)
    );
    assert!(a.note(Owner, "closed").unwrap().is_none());
}

#[test]
fn owner_only_publication_advances_without_project_rows() {
    let f = Fixture::new();
    let mut a = f.authority();
    a.revoke_replication(Owner, "b").unwrap();
    a.revoke_replication(Owner, "c").unwrap();
    let mut p = peer(&f, &mut a, "owner-b");
    let before = head(&a.0);
    a.write_task(
        Owner,
        None,
        task("private", Location::Project(PROJECT.into())),
        NOW,
    )
    .unwrap();
    assert!(head(&a.0) > before);
    assert!(shared_rows(&a.0, None).unwrap().is_empty());
    converge(&mut a, &mut p, 0);
    assert_eq!(p.db.rows(Owner, crate::List::All).unwrap()[0].id, "private");
}

fn area() -> CreateArea {
    CreateArea {
        operation_id: "area".into(),
        id: "home".into(),
        name: "Home".into(),
    }
}
fn task(id: &str, location: Location) -> TaskWrite {
    let Command::CaptureV1(mut input) = capture(id).command else {
        unreachable!()
    };
    input.next = false;
    TaskWrite::Capture {
        input,
        location,
        reminder: None,
        assignment: None,
    }
}
fn write(db: &mut Library, w: TaskWrite) {
    assert_eq!(
        db.write_task(Owner, None, w, NOW).unwrap().state,
        crate::SaveResult::Pending
    );
}

#[test]
fn pending_rename_patch_matches_rebuild_for_related_and_unrelated_changes() {
    for remote in ["other", "mine"] {
        let f = Fixture::new();
        let mut a = f.authority();
        for id in ["mine", "other"] {
            a.write_task(Owner, None, task(id, Location::Unfiled), NOW)
                .unwrap();
        }
        let mut b = peer(&f, &mut a, "owner-b");
        let change = |id: &str, title: &str| {
            TaskWrite::Update(Update {
                operation_id: title.into(),
                task_id: id.into(),
                edit: rename(&format!("Measure {id}"), title),
            })
        };
        write(&mut b.db, change("mine", "Local"));
        a.write_task(Owner, None, change(remote, "Remote"), NOW)
            .unwrap();
        let old = b.state().sync;
        let mut new = old.clone();
        new.owner = Some(OwnerSnapshot::read(&a.0).unwrap());
        let compare = |base: &sync::Replica, patch: bool| {
            let tx = b.db.0.unchecked_transaction().unwrap();
            if patch {
                tx.execute_batch("CREATE TEMP TRIGGER forbid_rebuild BEFORE DELETE ON projects BEGIN SELECT RAISE(ABORT,'rebuild'); END;").unwrap();
            }
            owner::project(&tx, base, &new).unwrap();
            let rows = OwnerSnapshot::read(&tx).unwrap();
            let hits =
                b.db.search(Owner, "Local", None, Some(crate::SearchGroup::Tasks), 10)
                    .unwrap();
            let pending = b.db.replica_status(Owner).unwrap();
            tx.rollback().unwrap();
            (rows, hits, pending)
        };
        let mut full = sync::Replica::new(b.state().route().clone());
        full.edits.clone_from(&old.edits);
        assert_eq!(compare(&old, true), compare(&full, false));
    }
}

#[test]
fn rename_conflicts_survive_restart_and_resolve_in_both_scopes() {
    use crate::{CommandStatus, Interactive};
    for whole_library in [true, false] {
        for keep_main in [false, true] {
            let f = Fixture::new();
            let mut a = f.authority();
            let location = if whole_library {
                Location::Unfiled
            } else {
                Location::Project(PROJECT.into())
            };
            a.write_task(Owner, None, task("t", location), NOW).unwrap();
            let mut b = if whole_library {
                peer(&f, &mut a, "owner-b")
            } else {
                let mut b = Peer::new(&f, "b");
                b.step(&mut a);
                b
            };
            let change = |title: &str| {
                TaskWrite::Update(Update {
                    operation_id: title.into(),
                    task_id: "t".into(),
                    edit: rename("Measure t", title),
                })
            };
            b.db.execute(Owner, change("local").into(), NOW).unwrap();
            a.write_task(Owner, None, change("main"), NOW).unwrap();
            let mut sync = |b: &mut Peer| {
                let mut pass = b.state().start_pass();
                assert!(matches!(
                    pass.run(&mut b.db, BUDGET, |d| answer(&mut a, d)).unwrap(),
                    SyncProgress::Complete(_)
                ));
                b.restart();
            };
            sync(&mut b);
            assert_eq!(
                b.db.command_status(Owner, "local").unwrap(),
                Some(CommandStatus::Conflict)
            );
            let conflicts =
                crate::Snapshots::read_snapshot(&b.db, |q| q.replication_conflicts(Owner)).unwrap();
            assert_eq!(conflicts.len(), 1);
            let conflict = &conflicts[0];
            assert_eq!(conflict.proposed_title(), Some("local"));
            assert_eq!(conflict.current_title.as_deref(), Some("main"));
            let resolve = |expected: &str| Resolution::Rename {
                operation_id: "merge".into(),
                expected: expected.into(),
                title: "resolved".into(),
            };
            assert_eq!(
                b.db.resolve_conflict(Owner, &conflict.key, resolve("old"), NOW),
                Err(Error::Stale)
            );
            b.restart();
            let choice = if keep_main {
                Resolution::KeepServer
            } else {
                conflict
                    .offers
                    .replace
                    .as_ref()
                    .unwrap()
                    .command("merge".into(), "resolved".into())
            };
            b.db.resolve_conflict(Owner, &conflict.key, choice, NOW)
                .unwrap();
            b.restart();
            assert_eq!(
                b.db.command_status(Owner, "local").unwrap(),
                Some(CommandStatus::Reviewed)
            );
            let expected = if keep_main { "main" } else { "resolved" };
            assert_eq!(b.db.detail(Owner, "t").unwrap().unwrap().title, expected);
            sync(&mut b);
            assert!(b.db.replication_conflicts(Owner).unwrap().is_empty());
            for db in [&a, &b.db] {
                assert_eq!(db.detail(Owner, "t").unwrap().unwrap().title, expected);
            }
        }
    }
}

fn organize(b: &mut Library) {
    b.create_area(Owner, area(), NOW).unwrap();
    b.change_area(
        Owner,
        ChangeArea {
            area_id: "home".into(),
            operation_id: "rename".into(),
            expected_name: "Home".into(),
            edit: AreaEdit::Rename("House".into()),
        },
        NOW,
    )
    .unwrap();
    b.create_project(
        Owner,
        CreateProject {
            operation_id: "new".into(),
            id: "build".into(),
            name: "Build".into(),
            area_id: None,
        },
        NOW,
    )
    .unwrap();
    b.set_project_area(
        Owner,
        SetProjectArea {
            operation_id: "file".into(),
            project_id: "build".into(),
            expected: None,
            destination: Some("home".into()),
        },
        NOW,
    )
    .unwrap();
    b.manage(
        Owner,
        "rename-project",
        Management::RenameProject {
            project: "build".into(),
            expected: "Build".into(),
            name: "Renovate".into(),
        },
        NOW,
    )
    .unwrap();
    b.close_project(
        Owner,
        CloseProject {
            operation_id: "close".into(),
            project_id: "build".into(),
        },
        NOW,
    )
    .unwrap();
    assert_eq!(b.completed_projects(Owner).unwrap().len(), 1);
    b.manage(
        Owner,
        "open",
        Management::ReopenProject {
            project: "build".into(),
            completion: "close".into(),
        },
        NOW,
    )
    .unwrap();
    b.manage(
        Owner,
        "assign",
        Management::SetDefaultAssignment {
            target: Location::Area("home".into()),
            expected: None,
            assignment: Some("Morgan".into()),
        },
        NOW,
    )
    .unwrap();
    write(b, task("door", Location::Unfiled));
    write(b, task("roof", Location::Area("home".into())));
    write(
        b,
        TaskWrite::Update(Update {
            operation_id: "move".into(),
            task_id: "door".into(),
            edit: Edit::MoveTask {
                expected: Location::Unfiled,
                destination: Location::Project("build".into()),
            },
        }),
    );
    assert_eq!(
        b.detail(Owner, "door")
            .unwrap()
            .unwrap()
            .assigned_to
            .as_deref(),
        Some("Morgan")
    );
    let Command::AppendV1(mut n) = note("private").command else {
        unreachable!()
    };
    n.task_id = None;
    write(b, TaskWrite::Append(n));
    write(
        b,
        TaskWrite::Correct(CorrectNote {
            operation_id: "fix".into(),
            note_id: "n-private".into(),
            body: "Confidential".into(),
            revision: 1,
        }),
    );
    let plan = b.preview_retention(Owner, Some(7), NOW).unwrap();
    b.save_policies(
        Owner,
        SetInactivityPolicy {
            operation_id: "policy".into(),
            expected_revision: 0,
            next_days: Some(4),
            later_days: Some(20),
        },
        Some(("keep", &plan)),
        NOW,
    )
    .unwrap();
}

#[test]
fn owner_operations_survive_offline_restart_lost_replies_and_duplicates() {
    for seed in 0..4 {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut b = peer(&f, &mut a, "owner-b");
        let mut c = peer(&f, &mut a, "owner-c");
        organize(&mut b.db);
        b.restart();
        assert_eq!(b.db.search_notes(Owner, "Confidential").unwrap().len(), 1);
        assert!(a.areas(Owner).unwrap().is_empty());
        assert!(c.db.areas(Owner).unwrap().is_empty());
        converge(&mut a, &mut b, seed);
        converge(&mut a, &mut c, seed);
        assert_eq!(c.db.areas(Owner).unwrap()[0].name, "House");
        assert_eq!(c.db.inactivity_policy(Owner).unwrap().later_days, Some(20));
        assert_eq!(c.db.retention_days(Owner).unwrap(), Some(7));
        assert_eq!(c.db.search_notes(Owner, "Confidential").unwrap().len(), 1);
        assert_eq!(
            c.db.detail(Owner, "door")
                .unwrap()
                .unwrap()
                .project_id
                .as_deref(),
            Some("build")
        );
        write(
            &mut b.db,
            TaskWrite::Delete(Deletion::Note {
                operation_id: "erase".into(),
                note_id: "n-private".into(),
                revision: 2,
            }),
        );
        assert!(b.db.deletion_pending(Owner).unwrap());
        assert!(b.db.note(Owner, "n-private").unwrap().is_some());
        b.db.change_area(
            Owner,
            ChangeArea {
                operation_id: "remove".into(),
                area_id: "home".into(),
                expected_name: "House".into(),
                edit: AreaEdit::Delete {
                    projects: ["build".into()].into(),
                    tasks: ["door".into(), "roof".into()].into(),
                },
            },
            NOW,
        )
        .unwrap();
        converge(&mut a, &mut b, seed);
        converge(&mut a, &mut c, seed);
        assert!(c.db.search_notes(Owner, "Confidential").unwrap().is_empty());
        assert!(c.db.areas(Owner).unwrap().is_empty());
        assert!(
            c.db.detail(Owner, "roof")
                .unwrap()
                .unwrap()
                .area_id
                .is_none()
        );
    }
}

#[test]
fn rediscover_keep_drop_and_undo_survive_recovery() {
    use ReviewCommand::*;
    for seed in 0..4 {
        let f = Fixture::new();
        let mut a = f.authority();
        for id in ["one", "two", "three"] {
            a.write_task(
                Owner,
                None,
                task(id, Location::Unfiled),
                NOW - 13 * 86_400_000,
            )
            .unwrap();
        }
        let mut b = peer(&f, &mut a, "owner");
        let apply = |db: &mut Library, op: &str, c| {
            db.review(Owner, None, op, c, NOW, || seed as u64).unwrap()
        };
        let current = |db: &Library| {
            db.rediscover(Owner, NOW)
                .unwrap()
                .remove(0)
                .current
                .unwrap()
        };
        apply(&mut b.db, "prepare", PrepareRediscover);
        let first = current(&b.db);
        apply(
            &mut b.db,
            "keep",
            DecideReviewItem(first.clone(), ReviewDecision::Keep),
        );
        assert_ne!(current(&b.db), first);
        apply(&mut b.db, "undo", UndoReviewDecision("keep".into()));
        let next = current(&b.db);
        apply(
            &mut b.db,
            "drop",
            DecideReviewItem(next, ReviewDecision::Drop),
        );
        b.restart();
        assert_eq!(b.db.rows(Owner, List::Dropped).unwrap().len(), 1);
        apply(&mut b.db, "restore", UndoReviewDecision("drop".into()));
        assert!(b.db.rows(Owner, List::Dropped).unwrap().is_empty());
        let remaining = current(&b.db);
        assert_eq!(remaining.task_id, first.task_id);
        converge(&mut a, &mut b, seed);
        assert_eq!(current(&a), remaining);
        assert!(a.rows(Owner, List::Dropped).unwrap().is_empty());
    }
}

#[test]
fn only_owner_grants_receive_private_data_and_revocation_clears_the_view() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let mut c = Peer::new(&f, "c");
    c.step(&mut a);
    assert!(a.grant_owner_replica(Agent, "other").is_err());
    assert!(a.grant_owner_replica(Owner, "c").is_err());
    assert!(a.grant_projects(Owner, &[PROJECT], "owner", &[]).is_err());
    assert_eq!(c.db.create_area(Owner, area(), NOW), Err(Error::Denied));
    assert_eq!(b.db.create_area(Agent, area(), NOW), Err(Error::Denied));
    assert_eq!(
        b.db.write_task(Agent, Some(PROJECT), task("secret", Location::Unfiled), NOW),
        Err(Error::Missing)
    );
    write(&mut b.db, task("secret", Location::Unfiled));
    let mut d = b.poll();
    let saved = d.route.clone();
    d.route = c.state().route().clone();
    assert!(matches!(
        answer(&mut a, &d),
        Ok(Response::Decision(Decision::Denied))
    ));
    d.route = saved;
    b.receive(&d, answer(&mut a, &d).unwrap());
    converge(&mut a, &mut b, 1);
    c.drain(&mut a);
    assert!(c.db.search_titles(Owner, "secret").unwrap().is_empty());
    let read = b.poll();
    let delayed = answer(&mut a, &read).unwrap();
    a.revoke_replication(Owner, "owner").unwrap();
    b.receive(&read, answer(&mut a, &read).unwrap());
    assert!(!b.receive(&read, delayed));
    b.restart();
    assert!(b.db.projects(Owner).unwrap().is_empty());
    assert!(b.db.search_titles(Owner, "secret").unwrap().is_empty());
    assert!(b.db.poll_replication().unwrap().is_none());
}

#[test]
fn project_only_peer_refreshes_names_defaults_closure_and_reopening() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let mut c = Peer::new(&f, "c");
    c.step(&mut a);
    b.db.manage(
        Owner,
        "rename",
        Management::RenameProject {
            project: PROJECT.into(),
            expected: PROJECT.into(),
            name: "Updated".into(),
        },
        NOW,
    )
    .unwrap();
    b.db.manage(
        Owner,
        "default",
        Management::SetDefaultAssignment {
            target: Location::Project(PROJECT.into()),
            expected: None,
            assignment: Some("Morgan".into()),
        },
        NOW,
    )
    .unwrap();
    converge(&mut a, &mut b, 0);
    c.drain(&mut a);
    let projects = c.db.projects(Owner).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].name, "Updated");
    assert_eq!(projects[0].assignment.as_deref(), Some("Morgan"));
    b.db.close_project(
        Owner,
        CloseProject {
            operation_id: "close".into(),
            project_id: PROJECT.into(),
        },
        NOW,
    )
    .unwrap();
    converge(&mut a, &mut b, 1);
    c.drain(&mut a);
    assert_eq!(c.db.completed_projects(Owner).unwrap()[0].name, "Updated");
    a.manage(
        Owner,
        "open",
        Management::ReopenProject {
            project: PROJECT.into(),
            completion: "close".into(),
        },
        NOW,
    )
    .unwrap();
    c.drain(&mut a);
    assert_eq!(c.db.projects(Owner).unwrap().len(), 1);
}

#[test]
fn stale_combined_policy_rolls_back_and_preserves_rejected_intent() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let plan = b.db.preview_retention(Owner, Some(7), NOW).unwrap();
    let write = LibraryWrite::Policies(
        SetInactivityPolicy {
            operation_id: "policy".into(),
            expected_revision: 0,
            next_days: Some(2),
            later_days: Some(9),
        },
        Some(("keep".into(), plan)),
    );
    b.db.write_library(Owner, write, NOW).unwrap();
    let other = a.preview_retention(Owner, Some(20), NOW).unwrap();
    a.set_retention(Owner, "other", &other, NOW).unwrap();
    converge(&mut a, &mut b, 0);
    let key = Key {
        actor: "local-owner".into(),
        operation_id: "policy".into(),
    };
    assert_eq!(
        b.state().status(&key),
        Some(&Status::Settled(Decision::Conflict))
    );
    assert!(b.state().replica().draft(&key).is_some());
    assert_eq!(b.db.retention_days(Owner).unwrap(), Some(20));
    assert_eq!(a.inactivity_policy(Owner).unwrap().revision, 0);
}

#[test]
fn maintenance_runs_once_on_authority_and_replicates_shared_outcomes() {
    const DAY: i64 = 86_400_000;
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let plan = b.db.preview_retention(Owner, Some(1), NOW).unwrap();
    b.db.set_retention(Owner, "retention", &plan, NOW).unwrap();
    b.db.set_inactivity_policy(
        Owner,
        SetInactivityPolicy {
            operation_id: "inactive".into(),
            expected_revision: 0,
            next_days: Some(1),
            later_days: Some(2),
        },
        NOW,
    )
    .unwrap();
    for id in ["old", "due", "gone"] {
        write(&mut b.db, task(id, Location::Unfiled));
    }
    let change = |id: &str, op: &str, edit| {
        TaskWrite::Update(Update {
            task_id: id.into(),
            operation_id: op.into(),
            edit,
        })
    };
    write(
        &mut b.db,
        change(
            "due",
            "remind",
            Edit::SetReminder {
                expected_version: 0,
                at_ms: Some(NOW - 1),
            },
        ),
    );
    write(
        &mut b.db,
        change("gone", "drop", Edit::DropTask { revision: 1 }),
    );
    converge(&mut a, &mut b, 1);
    let later = NOW + 3 * DAY;
    assert_eq!(b.db.run_maintenance(Owner, later, 32).unwrap(), 0);
    assert!(
        !b.db
            .dispatch_reminders(Owner, later, &mut |_| panic!())
            .unwrap()
    );
    assert!(b.db.detail(Owner, "gone").unwrap().is_some());
    let mut ids = vec![];
    assert!(
        a.dispatch_reminders(Owner, later, &mut |n| {
            ids.push(n.id);
            true
        })
        .unwrap()
    );
    reopen(&mut a);
    assert!(
        !a.dispatch_reminders(Owner, later, &mut |_| panic!())
            .unwrap()
    );
    assert!(a.confirm_reminders(Owner, &ids, later).unwrap());
    assert!(!a.confirm_reminders(Owner, &ids, later).unwrap());
    assert_eq!(a.run_maintenance(Owner, later, 32).unwrap(), 2);
    assert_eq!(a.run_maintenance(Owner, later, 32).unwrap(), 0);
    converge(&mut a, &mut b, 1);
    assert!(b.db.detail(Owner, "gone").unwrap().is_none());
    assert!(b.db.detail(Owner, "old").unwrap().unwrap().maybe_later);
    write(
        &mut b.db,
        change(
            "due",
            "dismiss",
            Edit::AcknowledgeReminder {
                expected_version: 1,
                make_next: true,
            },
        ),
    );
    converge(&mut a, &mut b, 0);
    let mut removed = vec![];
    a.withdraw_reminders(Owner, &mut |items| {
        removed.extend(items.iter().map(|s| s.to_string()))
    })
    .unwrap();
    assert_eq!(removed, ids);
    a.withdraw_reminders(Owner, &mut |_| panic!()).unwrap();
}

#[test]
fn owner_retry_does_not_redraw_and_an_unrelated_capture_survives_a_dispute() {
    let f = Fixture::new();
    let mut a = f.authority();
    a.write_task(Owner, None, task("ready", Location::Unfiled), NOW)
        .unwrap();
    let mut b = peer(&f, &mut a, "owner");
    b.db.review(
        Owner,
        None,
        "prepare",
        ReviewCommand::PrepareRediscover,
        NOW,
        || 7,
    )
    .unwrap();
    b.restart();
    b.db.review(
        Owner,
        None,
        "prepare",
        ReviewCommand::PrepareRediscover,
        NOW,
        || 8,
    )
    .unwrap();
    converge(&mut a, &mut b, 1);
    b.db.create_area(Owner, area(), NOW).unwrap();
    a.create_area(
        Owner,
        CreateArea {
            id: "other".into(),
            operation_id: "elsewhere".into(),
            ..area()
        },
        NOW,
    )
    .unwrap();
    write(&mut b.db, task("independent", Location::Unfiled));
    converge(&mut a, &mut b, 1);
    assert!(a.detail(Owner, "independent").unwrap().is_some());
    assert_eq!(a.areas(Owner).unwrap()[0].id, "other");
}

#[test]
fn failed_owner_admission_and_install_are_atomic() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    b.db.0.execute_batch("CREATE TEMP TRIGGER fail BEFORE INSERT ON sync_queue BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
    assert!(b.db.create_area(Owner, area(), NOW).is_err());
    b.restart();
    assert!(b.db.areas(Owner).unwrap().is_empty());
    assert!(b.state().sync.edits.is_empty());
    a.create_area(Owner, area(), NOW).unwrap();
    let prior = b.state().replica().cursor();
    let d = b.poll();
    let reply = answer(&mut a, &d).unwrap();
    b.db.0.execute_batch("CREATE TEMP TRIGGER fail BEFORE INSERT ON areas BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
    assert!(b.db.receive_replication(&d, reply).is_err());
    b.restart();
    assert_eq!(b.state().replica().cursor(), prior);
    assert!(b.db.areas(Owner).unwrap().is_empty());
    converge(&mut a, &mut b, 0);
    assert_eq!(b.db.areas(Owner).unwrap().len(), 1);
}

#[test]
fn grant_rotation_disallows_previous_route_and_installs_a_fresh_scope() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut c = Peer::new(&f, "c");
    a.write_task(
        Owner,
        None,
        task("was-shared", Location::Project(PROJECT.into())),
        NOW,
    )
    .unwrap();
    a.write_task(
        Owner,
        None,
        task("other", Location::Project("private".into())),
        NOW,
    )
    .unwrap();
    c.step(&mut a);
    let old = c.poll();
    let delayed = answer(&mut a, &old).unwrap();
    assert!(
        a.replace_project_grant(Agent, &old.route, &["private"], &[])
            .is_err()
    );
    let grant = a
        .replace_project_grant(Owner, &old.route, &["private"], &["local-owner"])
        .unwrap();
    assert!(matches!(answer(&mut a, &old), Ok(Response::Revoked)));
    assert!(matches!(
        a.replace_project_grant(Owner, &old.route, &[PROJECT], &[]),
        Err(Error::Stale)
    ));
    c.db.install_project_grant(Owner, grant).unwrap();
    assert!(!c.receive(&old, delayed));
    c.restart();
    assert!(c.db.detail(Owner, "was-shared").unwrap().is_none());
    c.step(&mut a);
    assert!(c.db.detail(Owner, "other").unwrap().is_some());
    write(
        &mut c.db,
        task("draft", Location::Project("private".into())),
    );
    let route = c.state().route().clone();
    let grant = a
        .replace_project_grant(Owner, &route, &[PROJECT], &["local-owner"])
        .unwrap();
    assert_eq!(c.db.install_project_grant(Owner, grant), Err(Error::Stale));
    c.step(&mut a);
    assert_eq!(c.state().replica().mode(), &Mode::Revoked);
    assert!(c.db.search_titles(Owner, "").unwrap().is_empty());
    assert_eq!(c.state().sync.edits.len(), 1);
}

#[test]
fn concurrent_owner_schedules_preserve_independent_work_and_one_winning_rename() {
    for seed in 0..16 {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut peers = [peer(&f, &mut a, "owner-b"), peer(&f, &mut a, "owner-c")];
        for (i, p) in peers.iter_mut().enumerate() {
            p.db.manage(
                Owner,
                &format!("rename-{i}"),
                Management::RenameProject {
                    project: PROJECT.into(),
                    expected: PROJECT.into(),
                    name: format!("Winner {i}"),
                },
                NOW,
            )
            .unwrap();
            write(&mut p.db, task(&format!("private-{i}"), Location::Unfiled));
            p.restart();
        }
        let winner = seed % 2;
        let other = 1 - winner;
        let first = peers[winner].poll();
        let second = peers[other].poll();
        if seed & 2 != 0 {
            peers[winner].receive(&first, Response::NotDelivered { jitter_ms: 1 });
            peers[winner].db.tick_replication(5).unwrap();
            assert!((0..BUDGET).any(|_| peers[winner].step(&mut a).request == first.request));
        } else {
            let reply = answer(&mut a, &first).unwrap();
            if seed & 4 == 0 {
                peers[winner].receive(&first, reply);
            } else {
                peers[winner].timeout();
            }
        }
        let reply = answer(&mut a, &second).unwrap();
        assert!(
            matches!(reply, Response::Decision(Decision::Conflict)),
            "seed {seed}"
        );
        if seed & 8 != 0 {
            reopen(&mut a);
            peers[other].restart();
            assert!(!peers[other].receive(&second, reply));
        } else {
            peers[other].receive(&second, reply);
        }
        for index in [other, winner, other] {
            converge(&mut a, &mut peers[index], seed);
        }
        for p in peers {
            assert_eq!(
                p.db.projects(Access::ProjectReader(PROJECT)).unwrap()[0].name,
                format!("Winner {winner}"),
                "seed {seed}"
            );
            assert_eq!(
                p.db.search_titles(Owner, "private").unwrap().len(),
                2,
                "seed {seed}"
            );
        }
    }
}

#[test]
fn stale_rediscover_drop_keeps_the_next_choice_bound_to_its_original_item() {
    use ReviewCommand::*;
    let f = Fixture::new();
    let mut a = f.authority();
    for id in ["first", "second"] {
        a.write_task(
            Owner,
            None,
            task(id, Location::Unfiled),
            NOW - 13 * 86_400_000,
        )
        .unwrap();
    }
    a.review(Owner, None, "window", PrepareRediscover, NOW, || 0)
        .unwrap();
    let mut b = peer(&f, &mut a, "owner");
    let current = |db: &Library| {
        db.rediscover(Owner, NOW)
            .unwrap()
            .remove(0)
            .current
            .unwrap()
    };
    let first = current(&b.db);
    b.db.review(
        Owner,
        None,
        "drop",
        DecideReviewItem(first.clone(), ReviewDecision::Drop),
        NOW,
        || 0,
    )
    .unwrap();
    b.restart();
    let second = current(&b.db);
    b.db.review(
        Owner,
        None,
        "keep",
        DecideReviewItem(second.clone(), ReviewDecision::Keep),
        NOW,
        || 0,
    )
    .unwrap();
    assert!(b.db.rediscover(Owner, NOW).unwrap()[0].current.is_none());
    owner(&mut a, &first.task_id, Edit::CompleteTask { result: None }).unwrap();
    converge(&mut a, &mut b, 0);
    b.db.review(
        Owner,
        None,
        "keep",
        DecideReviewItem(second.clone(), ReviewDecision::Keep),
        NOW,
        || 0,
    )
    .unwrap();
    let review = a.rediscover(Owner, NOW).unwrap().remove(0);
    assert!(review.current.is_none());
    let undo = review.undo.unwrap();
    assert_eq!(undo.task_id, second.task_id);
    assert_eq!(undo.decision, ReviewDecision::Keep);
    assert_eq!(a.rows(Owner, List::History).unwrap().len(), 1);
}

#[test]
fn legacy_duplicate_review_recovers_only_the_unsent_choices_for_the_accepted_window() {
    use ReviewCommand::*;
    let fixture = Fixture::new();
    let mut main = fixture.authority();
    main.write_task(Owner, None, task("candidate", Location::Unfiled), NOW).unwrap();
    let mut phone = peer(&fixture, &mut main, "owner");
    phone.db.review(Owner, None, "start", PrepareRediscover, NOW, || 0).unwrap();
    converge(&mut main, &mut phone, 1);
    let candidate = phone.db.rediscover(Owner, NOW).unwrap().remove(0).current.unwrap();
    // Construct the old on-disk dependency chain; new submissions reject it.
    let enqueue = |db: &mut Library, op: &str, after: &str, command| {
        let actor = Owner.authorize().unwrap().to_owned();
        let intent = Intent {
            after: Some(Key { actor: actor.clone(), operation_id: after.into() }),
            actor,
            command: Command::LibraryV1(Box::new(LibraryWrite::review(None, op.into(), command, || 0))),
        };
        db.control(|tx| store::apply_in(tx, |c| store::queue(c, intent, NOW, &mut Default::default()))).unwrap();
    };
    enqueue(&mut phone.db, "duplicate", "start", PrepareRediscover);
    converge(&mut main, &mut phone, 1);
    enqueue(&mut phone.db, "extra", "duplicate", PrepareRediscover);
    enqueue(&mut phone.db, "pick", "extra", DecideReviewItem(candidate.clone(), ReviewDecision::SendToNext));
    assert_eq!(phone.db.recover_duplicate_review(Owner, "duplicate", &[]), Err(Error::Stale));
    assert_eq!(phone.db.recover_duplicate_review(Owner, "duplicate", &["other".into()]), Err(Error::Stale));
    phone.db.recover_duplicate_review(Owner, "duplicate", &["pick".into()]).unwrap();
    phone.restart();
    converge(&mut main, &mut phone, 0);
    assert_eq!(main.rows(Owner, List::Next).unwrap()[0].id, candidate.task_id);
    assert!(phone.db.replication_conflicts(Owner).unwrap().is_empty());
}

#[test]
fn exhausted_owner_window_waits_for_authority_to_replenish() {
    use ReviewCommand::*;
    let f = Fixture::new();
    let mut a = f.authority();
    a.write_task(
        Owner,
        None,
        task("one", Location::Unfiled),
        NOW - 13 * 86_400_000,
    )
    .unwrap();
    a.review(Owner, None, "start", PrepareRediscover, NOW, || 0)
        .unwrap();
    let mut b = peer(&f, &mut a, "owner");
    let item =
        b.db.rediscover(Owner, NOW)
            .unwrap()
            .remove(0)
            .current
            .unwrap();
    b.db.review(
        Owner,
        None,
        "keep",
        DecideReviewItem(item, ReviewDecision::Keep),
        NOW,
        || 0,
    )
    .unwrap();
    b.db.review(Owner, None, "refill", PrepareRediscover, NOW, || 0)
        .unwrap();
    b.restart();
    assert!(b.db.rediscover(Owner, NOW).unwrap()[0].current.is_none());
    // Another tap after relaunch must not queue a second refill behind the first.
    assert_eq!(b.db.pending_review_start(Owner, None).unwrap().as_deref(), Some("refill"));
    assert_eq!(
        b.db.review(Owner, None, "second-refill", PrepareRediscover, NOW, || 0),
        Err(Error::Stale)
    );
    assert!(b.db.command_status(Owner, "second-refill").unwrap().is_none());
    b.db.review(Owner, None, "refill", PrepareRediscover, NOW, || 1).unwrap();
    converge(&mut a, &mut b, 1);
    assert_eq!(
        b.db.rediscover(Owner, NOW).unwrap()[0]
            .current
            .as_ref()
            .unwrap()
            .token,
        "refill"
    );
}

#[path = "page_cases.rs"]
mod page_cases;

#[test]
fn custom_orders_survive_lost_replies_and_do_not_replace_device_preferences() {
    use crate::{Placement, ReorderView, SortMode, SortView};
    let f = Fixture::new();
    let mut a = f.authority();
    let project = SortView::Project(PROJECT.into());
    for name in ["first", "second", "third", "fourth"] {
        a.write_task(
            Owner,
            None,
            task(name, Location::Project(PROJECT.into())),
            NOW,
        )
        .unwrap();
    }
    for name in ["third", "fourth"] {
        owner(
            &mut a,
            name,
            Edit::SetMaybeLater {
                revision: 1,
                later: true,
            },
        )
        .unwrap();
    }
    a.set_sort(Owner, project.clone(), SortMode::Updated)
        .unwrap();
    let mut b = peer(&f, &mut a, "sorting");
    let mut c = peer(&f, &mut a, "watching");
    for (view, from, to) in [
        (project.clone(), "first", "second"),
        (SortView::Later, "third", "fourth"),
        (SortView::Projects, PROJECT, "private"),
    ] {
        let cmd = LibraryWrite::ReorderView(ReorderView {
            operation_id: format!("reorder-{from}"),
            view,
            source: from.into(),
            anchor: to.into(),
            side: Placement::Before,
            visible: vec![to.into(), from.into()],
            mode: SortMode::Custom,
            grouped: false,
        });
        for _ in 0..2 {
            assert_eq!(
                b.db.write_library(Owner, cmd.clone(), NOW).unwrap().state,
                crate::SaveResult::Pending
            );
            b.restart();
        }
    }
    converge(&mut a, &mut b, 0);
    converge(&mut a, &mut c, 2);
    assert_eq!(a.ordering(Owner).unwrap().mode(&project), SortMode::Updated);
    assert_eq!(
        b.db.ordering(Owner).unwrap().mode(&project),
        SortMode::Custom
    );
    assert_eq!(
        c.db.ordering(Owner).unwrap().mode(&project),
        SortMode::Created
    );
    for db in [&mut a, &mut b.db, &mut c.db] {
        db.set_sort(Owner, project.clone(), SortMode::Custom)
            .unwrap();
        db.set_sort(Owner, SortView::Later, SortMode::Custom)
            .unwrap();
        let o = db.ordering(Owner).unwrap();
        let mut projects = db.projects(Owner).unwrap();
        o.sort_projects(&mut projects);
        assert_eq!(projects[0].id, PROJECT);
        for (list, view, expected) in [
            (List::All, &project, "first"),
            (List::MaybeLater, &SortView::Later, "third"),
        ] {
            let tasks = db.rows(Owner, list).unwrap();
            let mut rows: Vec<_> = tasks.iter().collect();
            o.sort(view, &mut rows);
            assert_eq!(rows[0].id, expected);
        }
        assert_eq!(db.rows(Owner, List::All).unwrap()[0].id, "second");
    }
}

#[test]
fn failed_reorder_rolls_back_mode_and_ranks_and_stale_anchor_cannot_move() {
    use crate::{Placement, ReorderView, SortMode, SortView};
    let f = Fixture::new();
    let mut a = f.authority();
    for name in ["first", "hidden", "second"] {
        a.write_task(Owner, None, task(name, Location::Unfiled), NOW)
            .unwrap();
    }
    let cmd = LibraryWrite::ReorderView(ReorderView {
        operation_id: "sort".into(),
        view: SortView::All,
        source: "first".into(),
        anchor: "second".into(),
        side: Placement::Before,
        visible: vec!["second".into(), "first".into()],
        mode: SortMode::Created,
        grouped: false,
    });
    let mut b = peer(&f, &mut a, "sort");
    b.db.set_sort(Owner, SortView::All, SortMode::Updated)
        .unwrap();
    b.db.0.execute_batch("CREATE TEMP TRIGGER full BEFORE INSERT ON sync_queue BEGIN SELECT raise(ABORT,'full'); END").unwrap();
    assert!(matches!(
        b.db.write_library(Owner, cmd.clone(), NOW),
        Err(Error::Storage(_))
    ));
    b.restart();
    assert_eq!(
        b.db.ordering(Owner).unwrap().mode(&SortView::All),
        SortMode::Updated
    );
    assert_eq!(b.db.rows(Owner, List::All).unwrap()[0].id, "second");
    assert_eq!(a.write_library(Agent, cmd.clone(), NOW), Err(Error::Denied));
    b.db.write_library(Owner, cmd.clone(), NOW).unwrap();
    b.db.set_sort(Owner, SortView::All, SortMode::Created)
        .unwrap();
    b.db.write_library(Owner, cmd.clone(), NOW).unwrap();
    assert_eq!(
        b.db.ordering(Owner).unwrap().mode(&SortView::All),
        SortMode::Created
    );
    assert_eq!(b.db.rows(Owner, List::All).unwrap()[1].id, "hidden");
    owner(&mut a, "second", Edit::CompleteTask { result: None }).unwrap();
    assert_eq!(a.write_library(Owner, cmd, NOW), Err(Error::Stale));
    converge(&mut a, &mut b, 1);
    assert_eq!(b.db.rows(Owner, List::All).unwrap()[0].id, "hidden");
}

#[test]
fn reopen_preserves_existing_grants_manual_ranks_and_offline_edits() {
    use crate::{ReorderView, SortMode, SortView};
    let f = Fixture::new();
    let mut a = f.authority();
    for name in ["earlier", "latest"] {
        a.write_task(
            Owner,
            None,
            task(name, Location::Project(PROJECT.into())),
            NOW,
        )
        .unwrap();
    }
    owner(
        &mut a,
        "earlier",
        Edit::ReorderTask {
            list: List::All,
            anchor: "latest".into(),
            side: Placement::Before,
        },
    )
    .unwrap();
    let mut b = peer(&f, &mut a, "owner");
    write(&mut b.db, task("local", Location::Unfiled));
    drop(a);
    drop(b.db);
    let mut existing = Library::open_existing(f.path("a")).unwrap();
    existing
        .write_task(
            Agent,
            Some(PROJECT),
            task("agent", Location::Project(PROJECT.into())),
            NOW,
        )
        .unwrap();
    drop(existing);
    let mut a = Library::open(f.path("a")).unwrap();
    b.db = Library::open(&b.path).unwrap();
    b.restart();
    assert_eq!(b.db.rows(Owner, List::All).unwrap()[1].id, "earlier");
    converge(&mut a, &mut b, 2);
    let view = SortView::Project(PROJECT.into());
    a.write_library(
        Owner,
        LibraryWrite::ReorderView(ReorderView {
            operation_id: "order".into(),
            view: view.clone(),
            mode: SortMode::Created,
            visible: vec![],
            grouped: false,
            source: "earlier".into(),
            anchor: "agent".into(),
            side: Placement::Before,
        }),
        NOW,
    )
    .unwrap();
    converge(&mut a, &mut b, 3);
    b.db.set_sort(Owner, view.clone(), SortMode::Custom)
        .unwrap();
    let tasks =
        b.db.rows(Access::ProjectReader(PROJECT), List::All)
            .unwrap();
    let mut rows: Vec<_> = tasks.iter().collect();
    b.db.ordering(Owner).unwrap().sort(&view, &mut rows);
    assert_eq!(rows[0].id, "earlier");
    assert!(a.detail(Owner, "local").unwrap().is_some());
}

#[test]
fn offline_selection_replays_once_and_rejects_a_stale_member_as_a_unit() {
    use crate::{MoveSource, Placement, ReorderView, SortMode, SortView};
    let f = Fixture::new();
    let mut a = f.authority();
    for name in ["D", "C", "B", "A"] {
        a.write_task(Owner, None, task(name, Location::Unfiled), NOW)
            .unwrap();
    }
    let mut b = peer(&f, &mut a, "block");
    let mut c = peer(&f, &mut a, "reader");
    let order = |db: &Library| {
        db.rows(Owner, List::All)
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    let mut input = ReorderView {
        operation_id: "block".into(),
        view: SortView::All,
        source: MoveSource::Selection(vec!["B".into(), "D".into()]),
        anchor: "A".into(),
        side: Placement::Before,
        visible: vec![],
        mode: SortMode::Created,
        grouped: false,
    };
    for _ in 0..2 {
        b.db.write_library(Owner, LibraryWrite::ReorderView(input.clone()), NOW)
            .unwrap();
        b.restart();
        assert_eq!(order(&b.db), ["B", "D", "A", "C"]);
    }
    converge(&mut a, &mut b, 0);
    converge(&mut a, &mut c, 2);
    assert_eq!(order(&c.db), ["B", "D", "A", "C"]);
    input.operation_id = "stale-block".into();
    input.anchor = "C".into();
    input.side = Placement::After;
    input.mode = SortMode::Custom;
    b.db.write_library(Owner, LibraryWrite::ReorderView(input), NOW)
        .unwrap();
    assert_eq!(order(&b.db), ["A", "C", "B", "D"]);
    owner(&mut a, "D", Edit::CompleteTask { result: None }).unwrap();
    converge(&mut a, &mut b, 1);
    assert_eq!(order(&b.db), ["B", "A", "C"]);
}

#[cfg(feature = "agent-host")]
#[test]
fn only_single_owner_assignments_survive_the_agent_handoff() {
    use crate::{
        Interactive, Participant, ProjectEventKind,
        agents::{Permission, Registry},
    };
    let f = Fixture::new();
    let mut a = f.authority();
    a.save_participant(
        Owner,
        Participant {
            handle: "bot".into(),
            name: "Reviewer".into(),
            agent: true,
        },
    )
    .unwrap();
    let registry = Registry::open(&f.path("a")).unwrap();
    let mut key = String::new();
    registry
        .enroll(Owner, PROJECT, "bot", Permission::Read, |k| {
            key = k.to_owned();
            Ok(())
        })
        .unwrap();
    registry.link_agent(Owner, PROJECT, &key, "bot").unwrap();
    let events = || {
        let mut reader = Library::open_current(f.path("a")).unwrap();
        reader.bind_agent(&registry, PROJECT, &key).unwrap();
        reader
            .project_events(
                Access::ProjectReader(PROJECT),
                ProjectEventKind::Assignment,
                0,
            )
            .unwrap()
            .into_iter()
            .map(|e| e.task_id)
            .collect::<Vec<_>>()
    };
    let assigned = |id: &str| {
        let mut w = task(id, Location::Project(PROJECT.into()));
        if let TaskWrite::Capture { assignment, .. } = &mut w {
            *assignment = Some("@bot".into());
        }
        w
    };
    let mut b = peer(&f, &mut a, "owner-device");
    assert!(matches!(
        b.db.execute_batch(Owner, vec![assigned("bulk1"), assigned("bulk2")], NOW),
        Err(Error::Denied)
    ));
    assert!(matches!(
        b.db.execute(
            Owner,
            LibraryWrite::Manage(
                "default".into(),
                Management::SetDefaultAssignment {
                    target: Location::Project(PROJECT.into()),
                    expected: None,
                    assignment: Some("@bot".into()),
                }
            ),
            NOW
        ),
        Err(Error::Denied)
    ));
    write(&mut b.db, assigned("direct"));
    b.restart();
    assert!(events().is_empty());
    converge(&mut a, &mut b, 0);
    assert_eq!(events(), ["direct"]);
    assert_eq!(a.rows(Owner, List::All).unwrap().len(), 1);
    let mut older = peer(&f, &mut a, "older");
    write(&mut older.db, assigned("legacy"));
    let mut request = older.poll();
    let Request::Push(intent) = &mut request.request else {
        panic!("expected assignment")
    };
    intent.command = Command::LibraryV1(Box::new(assigned("legacy").into()));
    assert!(matches!(
        answer(&mut a, &request).unwrap(),
        Response::Decision(Decision::Denied)
    ));
    assert_eq!(events(), ["direct"]);
}

#[test]
fn reopening_retires_old_agent_defaults_and_syncs_the_change() {
    let f = Fixture::new();
    let mut a = f.authority();
    a.manage(
        Owner,
        "old",
        Management::SetDefaultAssignment {
            target: Location::Project(PROJECT.into()),
            expected: None,
            assignment: Some("Bot".into()),
        },
        NOW,
    )
    .unwrap();
    a.write_task(
        Owner,
        None,
        task("existing", Location::Project(PROJECT.into())),
        NOW,
    )
    .unwrap();
    a.0.execute("UPDATE participants SET agent=1 WHERE handle='bot'", [])
        .unwrap();
    let mut b = peer(&f, &mut a, "before-upgrade");
    assert_eq!(
        a.detail(Owner, "existing")
            .unwrap()
            .unwrap()
            .assignee_id
            .as_deref(),
        Some("bot")
    );
    a = Library::open(f.path("a")).unwrap();
    converge(&mut a, &mut b, 0);
    for db in [&a, &b.db] {
        assert!(
            db.detail(Owner, "existing")
                .unwrap()
                .unwrap()
                .assignee_id
                .is_none()
        );
    }
}

#[test]
fn directory_and_mentions_converge_after_offline_append_and_rename() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut capture = task("ticket", Location::Project(PROJECT.into()));
    let TaskWrite::Capture {
        input, assignment, ..
    } = &mut capture
    else {
        unreachable!()
    };
    *assignment = Some("Codex".into());
    input.title = "Ask @codex".into();
    a.write_task(Owner, None, capture, NOW).unwrap();
    let mut b = peer(&f, &mut a, "device");
    converge(&mut a, &mut b, 1);
    write(
        &mut b.db,
        TaskWrite::Append(AppendNote {
            operation_id: "question".into(),
            note_id: "question".into(),
            task_id: Some("ticket".into()),
            body: "@codex any thoughts?".into(),
            sources: vec![],
        }),
    );
    assert_eq!(
        b.db.search(Owner, "mentions:@codex", None, None, 50)
            .unwrap()
            .hits
            .len(),
        2
    );
    a.save_participant(
        Owner,
        crate::Participant {
            handle: "codex".into(),
            name: "Reviewer".into(),
            agent: true,
        },
    )
    .unwrap();
    converge(&mut a, &mut b, 3);
    assert_eq!(
        b.db.detail(Owner, "ticket")
            .unwrap()
            .unwrap()
            .assigned_to
            .as_deref(),
        Some("Reviewer")
    );
    assert_eq!(
        b.db.search(Owner, "mentions:@codex", None, None, 50)
            .unwrap()
            .hits
            .len(),
        2
    );
}

#[test]
#[ignore = "manual paired Review startup benchmark"]
fn measure_paired_review_start() {
    let f = Fixture::new();
    let mut main = f.authority();
    for n in 0..320 {
        let id = format!("candidate-{n}");
        main.write_task(Owner, None, task(&id, Location::Unfiled), NOW).unwrap();
    }
    let mut phone = peer(&f, &mut main, "phone");
    phone.drain(&mut main);
    let started = std::time::Instant::now();
    phone.db.review(Owner, None, "start", ReviewCommand::PrepareRediscover, NOW, || 0).unwrap();
    let windows = phone.db.rediscover(Owner, NOW).unwrap();
    assert_eq!(windows[0].items.len(), 12);
    eprintln!("Paired prepare and first window: {:?}", started.elapsed());
}

#[test]
fn review_picks_survive_replica_restart_and_return_to_the_same_window() {
    use ReviewCommand::*;
    let f = Fixture::new();
    let mut a = f.authority();
    for id in ["one", "two", "three"] {
        a.write_task(Owner, None, task(id, Location::Unfiled), NOW)
            .unwrap();
    }
    let mut b = peer(&f, &mut a, "owner");
    // Starting from empty Next only needs projected SQLite rows and the outbox.
    b.db.0.execute_batch("CREATE TEMP TABLE sync_base(unreadable)").unwrap();
    b.db.review(Owner, None, "open", PrepareRediscover, NOW, || 0)
        .unwrap();
    b.db.0.execute_batch("DROP TABLE temp.sync_base").unwrap();
    let window = |db: &Library| db.rediscover(Owner, NOW).unwrap().remove(0);
    let selected = window(&b.db).items[2].clone();
    b.db.review(
        Owner,
        None,
        "pick",
        DecideReviewItem(selected.clone(), ReviewDecision::SendToNext),
        NOW,
        || 0,
    )
    .unwrap();
    b.restart();
    assert_eq!(window(&b.db).items.len(), 2);
    converge(&mut a, &mut b, 1);
    assert_eq!(a.rows(Owner, List::Next).unwrap()[0].id, selected.task_id);
    assert_eq!(window(&a), window(&b.db));
    b.db.review(
        Owner,
        None,
        "back",
        ReturnReviewPick("pick".into()),
        NOW,
        || 0,
    )
    .unwrap();
    converge(&mut a, &mut b, 2);
    assert!(a.rows(Owner, List::Next).unwrap().is_empty());
    assert_eq!(window(&a).items.len(), 3);
    assert_eq!(window(&a), window(&b.db));
}

#[test]
fn capture_with_direct_area_and_project_survives_owner_restart() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner-b");
    b.db.create_area(Owner, area(), NOW).unwrap();
    b.db.create_project(
        Owner,
        CreateProject {
            operation_id: "make-loose".into(),
            id: "loose".into(),
            name: "Loose".into(),
            area_id: None,
        },
        NOW,
    )
    .unwrap();
    let capture = task(
        "combined",
        Location::ProjectWithArea {
            project: "loose".into(),
            area: "home".into(),
        },
    );
    let id = capture.task_id().unwrap().to_owned();
    write(&mut b.db, capture);
    b.restart();
    converge(&mut a, &mut b, 0);
    let saved = a.detail(Owner, &id).unwrap().unwrap();
    assert_eq!(saved.project_id.as_deref(), Some("loose"));
    assert_eq!(saved.area_id.as_deref(), Some("home"));
}

#[test]
fn completed_retention_syncs_but_only_the_authority_expires_tasks() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    a.write_task(Owner, None, task("finished", Location::Unfiled), NOW)
        .unwrap();
    owner(&mut a, "finished", Edit::CompleteTask { result: None }).unwrap();
    converge(&mut a, &mut b, 1);
    let mut policy = b.db.retention_policy(Owner).unwrap();
    policy.completed = Some(365);
    let plan = b.db.preview_cleanup(Owner, policy, NOW).unwrap();
    b.db.set_retention(Owner, "cleanup", &plan, NOW).unwrap();
    let later = NOW + 365 * 86_400_000i64;
    assert_eq!(b.db.run_maintenance(Owner, later, 64).unwrap(), 0);
    assert!(b.db.detail(Owner, "finished").unwrap().is_some());
    converge(&mut a, &mut b, 1);
    assert_eq!(a.retention_policy(Owner).unwrap().completed, Some(365));
    let drop_plan = a.preview_retention(Owner, Some(7), NOW).unwrap();
    a.set_retention(Owner, "drops", &drop_plan, NOW).unwrap();
    assert_eq!(a.run_maintenance(Owner, later, 64).unwrap(), 1);
    converge(&mut a, &mut b, 1);
    assert!(b.db.detail(Owner, "finished").unwrap().is_none());
    assert_eq!(b.db.retention_policy(Owner).unwrap().completed, Some(365));
}
