use gtd_core::{Access::*, CaptureTask, Edit::*, Error, Library, Update};
fn seed(db: &mut Library, id: &str) {
    db.capture(
        Owner,
        CaptureTask {
            operation_id: id.into(),
            task_id: id.into(),
            title: id.into(),
            next: false,
        },
        1,
    )
    .unwrap();
}
fn edit(op: &str, edit: gtd_core::Edit) -> Update {
    Update {
        operation_id: op.into(),
        task_id: "Sam".into(),
        edit,
    }
}
#[test]
fn next_preserves_order_and_replay_cannot_reverse_a_later_choice() {
    let mut db = Library::open(":memory:").unwrap();
    seed(&mut db, "Sam");
    seed(&mut db, "Tea");
    let set = edit("set", SetNext(true));
    assert_eq!(db.update(Denied, set.clone(), 2), Err(Error::Denied));
    let change = db.update(Owner, set.clone(), 2).unwrap();
    assert_eq!(change.sequence, 3);
    assert_eq!(db.rows(Owner, gtd_core::List::Next).unwrap()[0].id, "Sam");
    assert_eq!(db.rows(Owner, gtd_core::List::All).unwrap()[0].id, "Tea");
    assert_eq!(
        db.update(Owner, edit("set", SetNext(false)), 3),
        Err(Error::OperationConflict)
    );
    db.update(Owner, edit("unset", SetNext(false)), 4).unwrap();
    assert_eq!(db.update(Owner, set, 5).unwrap(), change);
    assert!(db.rows(Owner, gtd_core::List::Next).unwrap().is_empty());
    assert_eq!(db.detail(Owner, "Sam").unwrap().unwrap().revision, 3);
}

#[test]
fn completion_wins_and_result_requires_matching_snapshot() {
    use gtd_core::{CompletionResult, List};
    for with_result in [false, true] {
        let mut db = Library::open(":memory:").unwrap();
        seed(&mut db, "Sam");
        db.update(Owner, edit("next", SetNext(true)), 2).unwrap();
        let complete = |revision| CompleteTask {
            result: with_result.then(|| CompletionResult {
                revision,
                next: true,
                body: "Booked".into(),
            }),
        };
        if with_result {
            assert_eq!(
                db.update(Owner, edit("old", complete(1)), 3),
                Err(Error::Stale)
            );
            assert_eq!(db.rows(Owner, gtd_core::List::Next).unwrap().len(), 1);
        }
        let done = edit("done", complete(2));
        let receipt = db.update(Owner, done.clone(), 4).unwrap();
        assert_eq!(db.update(Owner, done, 5).unwrap(), receipt);
        assert_eq!(
            db.update(Owner, edit("late", SetNext(true)), 6),
            Err(Error::Completed)
        );
        assert!(db.rows(Owner, gtd_core::List::All).unwrap().is_empty());
        let history = db.rows(Owner, List::History).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].completed_ms, Some(4));
        assert_eq!(
            history[0].result.as_deref(),
            with_result.then_some("Booked")
        );
        assert!(!history[0].next);
    }
}

#[test]
fn rename_checks_title_only_and_updates_search_atomically() {
    let mut db = Library::open(":memory:").unwrap();
    seed(&mut db, "Sam");
    let rename = |op: &str, title: &str| {
        edit(
            op,
            RenameTask {
                expected: "Sam".into(),
                title: title.into(),
            },
        )
    };
    db.update(Owner, edit("next", SetNext(true)), 2).unwrap();
    let receipt = db.update(Owner, rename("edit", "Call Pat"), 3).unwrap();
    assert_eq!(
        db.update(Owner, rename("edit", "Call Pat"), 4).unwrap(),
        receipt
    );
    assert_eq!(
        db.update(Owner, rename("edit", "Call Lee"), 4),
        Err(Error::OperationConflict)
    );
    assert_eq!(
        db.update(Owner, rename("other", "Call Lee"), 4),
        Err(Error::TitleConflict("Call Pat".into()))
    );
    assert_eq!(
        db.update(Owner, rename("empty", " "), 4),
        Err(Error::Invalid)
    );
    assert_eq!(
        db.update(Owner, rename("same", "Call Pat"), 4)
            .unwrap()
            .revision,
        3
    );
    assert_eq!(db.search_titles(Denied, "Pat"), Err(Error::Denied));
    assert!(db.search_titles(Owner, "Sam").unwrap().is_empty());
    let found = db.search_titles(Owner, "pat").unwrap();
    assert_eq!(found, db.rows(Owner, gtd_core::List::Next).unwrap());
    assert_eq!(found[0].id, "Sam");
    assert_eq!(found[0].title, "Call Pat");
}

#[test]
fn result_failure_rolls_back_completion() {
    use gtd_core::{CompletionResult, List};
    let path = std::env::temp_dir().join(format!("gtd-upgrade-{}.db", std::process::id()));
    let probe = rusqlite::Connection::open(&path).unwrap();
    let mut db = Library::open(&path).unwrap();
    seed(&mut db, "Sam");
    assert_eq!(db.rows(Owner, gtd_core::List::All).unwrap()[0].title, "Sam");
    let command = edit(
        "complete",
        CompleteTask {
            result: Some(CompletionResult {
                revision: 1,
                next: false,
                body: "Done".into(),
            }),
        },
    );
    probe.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    assert!(matches!(
        db.update(Owner, command.clone(), 2),
        Err(Error::Storage(_))
    ));
    assert_eq!(db.rows(Owner, gtd_core::List::All).unwrap()[0].revision, 1);
    assert!(db.rows(Owner, List::History).unwrap().is_empty());
    probe.execute_batch("DROP TRIGGER interrupt").unwrap();
    assert_eq!(db.update(Owner, command, 3).unwrap().sequence, 2);
    let first = db
        .capture(
            Owner,
            CaptureTask {
                operation_id: "Sam".into(),
                task_id: "Sam".into(),
                title: "Sam".into(),
                next: false,
            },
            4,
        )
        .unwrap();
    assert_eq!(first.sequence, 1);
    assert!(db.rows(Owner, gtd_core::List::All).unwrap().is_empty());
    drop((db, probe));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reorder_is_scoped_durable_and_replay_safe() {
    use gtd_core::{List::*, Placement::*};
    let path = std::env::temp_dir().join(format!("gtd-order-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    for id in ["Sam", "Tea", "Pat"] {
        seed(&mut db, id);
        if id != "Tea" {
            db.update(
                Owner,
                Update {
                    task_id: id.into(),
                    ..edit(&format!("add-{id}"), SetNext(true))
                },
                2,
            )
            .unwrap();
        }
    }
    let order = |db: &Library, list| {
        db.rows(Owner, list)
            .unwrap()
            .into_iter()
            .map(|task| task.title)
            .collect::<Vec<_>>()
    };
    let move_to = |op: &str, list, anchor: &str, side| {
        edit(
            op,
            ReorderTask {
                list,
                anchor: anchor.into(),
                side,
            },
        )
    };
    let promote = move_to("move", Next, "Pat", Before);
    assert_eq!(db.update(Denied, promote.clone(), 3), Err(Error::Denied));
    let receipt = db.update(Owner, promote.clone(), 3).unwrap();
    assert_eq!(order(&db, All), ["Pat", "Tea", "Sam"]);
    assert_eq!(order(&db, Next), ["Sam", "Pat"]);
    assert_eq!(
        db.update(Owner, move_to("move", All, "Pat", Before), 4),
        Err(Error::OperationConflict)
    );
    assert_eq!(
        db.update(Owner, move_to("missing", Next, "Tea", Before), 4),
        Err(Error::Stale)
    );
    assert_eq!(
        db.update(Owner, move_to("history", History, "Pat", Before), 4),
        Err(Error::Invalid)
    );
    db.update(Owner, move_to("up", All, "Pat", Before), 5)
        .unwrap();
    db.update(Owner, move_to("down", Next, "Pat", After), 6)
        .unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.update(Owner, promote, 7).unwrap(), receipt);
    seed(&mut db, "New");
    assert_eq!(order(&db, All), ["New", "Sam", "Pat", "Tea"]);
    assert_eq!(order(&db, Next), ["Pat", "Sam"]);
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn put_back_checks_next_snapshot_and_commits_optional_note_once() {
    for body in [None, Some(String::from("Waiting on specs"))] {
        let mut db = Library::open(":memory:").unwrap();
        seed(&mut db, "Sam");
        seed(&mut db, "Tea");
        let put = |revision| {
            edit(
                "back",
                PutBack {
                    revision,
                    body: body.clone(),
                },
            )
        };
        assert_eq!(db.update(Owner, put(1), 1), Err(Error::Stale));
        db.update(Owner, edit("next", SetNext(true)), 2).unwrap();
        assert_eq!(db.update(Owner, put(1), 3), Err(Error::Stale));
        assert!(db.detail(Owner, "Sam").unwrap().unwrap().next);
        assert!(db.task_notes(Owner, "Sam").unwrap().is_empty());
        let change = db.update(Owner, put(2), 4).unwrap();
        assert!(db.rows(Owner, gtd_core::List::Next).unwrap().is_empty());
        let rows = db.rows(Owner, gtd_core::List::All).unwrap();
        assert_eq!(rows[1].id, "Sam");
        assert!(rows[1].result.is_none());
        db.update(Owner, edit("again", SetNext(true)), 5).unwrap();
        assert_eq!(db.update(Owner, put(2), 6).unwrap(), change);
        assert!(db.detail(Owner, "Sam").unwrap().unwrap().next);
        let notes = db.task_notes(Owner, "Sam").unwrap();
        assert_eq!(notes.len(), usize::from(body.is_some()));
        assert_eq!(notes.first().map(|e| &e.body), body.as_ref());
    }
}

#[test]
fn only_owner_can_review_through_a_shown_change_even_after_completion() {
    let path = std::env::temp_dir().join(format!("review-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    seed(&mut db, "Sam");
    seed(&mut db, "Tea");
    let add = |op: &str| gtd_core::AppendNote {
        operation_id: op.into(),
        note_id: op.into(),
        task_id: Some("Sam".into()),
        body: op.into(),
        sources: vec![],
    };
    let first = db.append(Agent, add("Report"), 2).unwrap().sequence;
    db.append(Owner, add("Thanks"), 3).unwrap();
    db.detail(Agent, "Sam").unwrap();
    let seen = |op, through| edit(op, AcknowledgeActivity { through });
    assert_eq!(db.update(Agent, seen("read", first), 4), Err(Error::Denied));
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
    let second = db
        .update(Agent, edit("done", CompleteTask { result: None }), 5)
        .unwrap();
    let mut wrong = seen("wrong", first);
    wrong.task_id = "Tea".into();
    assert_eq!(db.update(Owner, wrong, 6), Err(Error::Invalid));
    assert_eq!(
        db.update(Owner, seen("future", second.sequence + 1), 6),
        Err(Error::Invalid)
    );
    let receipt = db.update(Owner, seen("read", first), 6).unwrap();
    assert_eq!(receipt.revision, second.revision);
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.update(Owner, seen("read", first), 7).unwrap(), receipt);
    let pending = db.unseen(Owner).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, "CompleteTask");
    db.update(Owner, seen("new", second.sequence), 8).unwrap();
    db.update(Owner, seen("old", first), 9).unwrap();
    assert!(db.unseen(Owner).unwrap().is_empty());
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn history_orders_by_completion_time_and_uses_the_local_calendar() {
    let mut db = Library::open(":memory:").unwrap();
    let today = 1_800_000_000_000;
    for (id, time) in [("Sam", today), ("Tea", today - 172_800_000), ("Pat", today)] {
        seed(&mut db, id);
        db.update(
            Owner,
            Update {
                operation_id: format!("done-{id}"),
                task_id: id.into(),
                edit: CompleteTask { result: None },
            },
            time,
        )
        .unwrap();
    }
    let rows = db.rows(Owner, gtd_core::List::History).unwrap();
    assert_eq!(
        rows.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["Pat", "Sam", "Tea"]
    );
    let day = db.local_date(today).unwrap();
    assert_eq!(rows[0].created_local, db.local_date(1).unwrap());
    assert!(rows[0].completed_local.as_ref().unwrap().starts_with(&day));
    assert!(!rows[2].completed_local.as_ref().unwrap().starts_with(&day));
}

fn reminder(op: &str, expected_version: i64, at_ms: Option<i64>) -> Update {
    edit(
        op,
        SetReminder {
            expected_version,
            at_ms,
        },
    )
}

#[test]
fn reminders_surface_by_time_without_changing_work_selection() {
    use gtd_core::{List, reminders};
    let mut db = Library::open(":memory:").unwrap();
    seed(&mut db, "Sam");
    seed(&mut db, "Tea");
    let first = reminder("first", 0, Some(100));
    assert_eq!(db.update(Denied, first.clone(), 2), Err(Error::Denied));
    assert_eq!(
        db.update(Owner, reminder("bad", 0, Some(-1)), 2),
        Err(Error::Invalid)
    );
    let receipt = db.update(Owner, first.clone(), 3).unwrap();
    assert_eq!(
        db.update(Owner, reminder("first", 0, None), 4),
        Err(Error::OperationConflict)
    );
    let rows = db.rows(Owner, List::All).unwrap();
    assert_eq!(rows[0].id, "Tea");
    assert_eq!(reminders(rows.iter(), 99).upcoming[0].id, "Sam");
    assert_eq!(
        reminders(rows.iter(), 100).surfaced[0].revision,
        receipt.revision
    );
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    db.update(Owner, edit("next", SetNext(true)), 101).unwrap();
    db.update(Agent, reminder("later", 1, Some(200)), 102)
        .unwrap();
    assert_eq!(db.unseen(Owner).unwrap()[0].kind, "SetReminder");
    assert_eq!(
        db.update(Owner, reminder("clear", 1, None), 103),
        Err(Error::Stale)
    );
    assert_eq!(db.update(Owner, first, 104).unwrap(), receipt);
    assert_eq!(
        db.search_titles(Owner, "Sam").unwrap()[0].reminder_ms,
        Some(200)
    );
    db.update(Owner, reminder("clear", 2, None), 105).unwrap();
    assert_eq!(
        db.update(Owner, reminder("old", 0, Some(100)), 106),
        Err(Error::Stale)
    );
    let chosen = db.rows(Owner, List::Next).unwrap();
    assert_eq!(chosen[0].reminder_ms, None);
    db.update(Owner, reminder("again", 3, Some(200)), 107)
        .unwrap();
    db.update(Owner, edit("done", CompleteTask { result: None }), 108)
        .unwrap();
    assert_eq!(db.rows(Owner, List::History).unwrap()[0].reminder_ms, None);
    assert_eq!(
        db.update(Owner, reminder("late", 4, Some(300)), 109),
        Err(Error::Completed)
    );
}

#[test]
fn reminder_rollback_and_replay_after_restart() {
    let path = std::env::temp_dir().join(format!("gtd-reminder-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    seed(&mut db, "Sam");
    let probe = rusqlite::Connection::open(&path).unwrap();
    let command = reminder(
        "save",
        0,
        Some(db.local_reminder_ms("2030-01-15 09:30").unwrap()),
    );
    for invalid in ["2030-02-30 09:30", "2030-01-15 25:00", "tomorrow", ""] {
        assert_eq!(db.local_reminder_ms(invalid), Err(Error::Invalid));
    }
    probe.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON changes BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    assert!(matches!(
        db.update(Owner, command.clone(), 2),
        Err(Error::Storage(_))
    ));
    assert_eq!(
        probe
            .query_row(
                "SELECT reminder_ms,reminder_version,revision FROM task_detail",
                [],
                |r| Ok((
                    r.get::<_, Option<i64>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?
                ))
            )
            .unwrap(),
        (None, 0, 1)
    );
    probe.execute_batch("DROP TRIGGER interrupt").unwrap();
    let receipt = db.update(Owner, command.clone(), 3).unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.update(Owner, command, 4).unwrap(), receipt);
    assert_eq!(
        db.detail(Owner, "Sam")
            .unwrap()
            .unwrap()
            .reminder_local
            .as_deref(),
        Some("2030-01-15 09:30")
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn all_and_maybe_later_stay_disjoint_across_restart_and_restore() {
    use gtd_core::List;
    let path = std::env::temp_dir().join(format!("gtd-later-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    seed(&mut db, "Sam");
    seed(&mut db, "Tea");
    let saved = db
        .update(
            Owner,
            edit(
                "shelve",
                SetMaybeLater {
                    revision: 1,
                    later: true,
                },
            ),
            2,
        )
        .unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    let titles = |db: &Library, list| {
        db.rows(Owner, list)
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(&db, List::All), ["Tea"]);
    assert_eq!(titles(&db, List::MaybeLater), ["Sam"]);
    assert_eq!(db.rows(Denied, List::MaybeLater), Err(Error::Denied));
    assert!(
        db.rows(ProjectReader("other"), List::MaybeLater)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        db.update(
            Owner,
            edit(
                "move",
                ReorderTask {
                    list: List::All,
                    anchor: "Tea".into(),
                    side: gtd_core::Placement::Before
                }
            ),
            3
        ),
        Err(Error::Stale)
    );
    db.update(
        Owner,
        edit(
            "restore",
            SetMaybeLater {
                revision: saved.revision,
                later: false,
            },
        ),
        4,
    )
    .unwrap();
    assert_eq!(titles(&db, List::All), ["Tea", "Sam"]);
    assert!(titles(&db, List::MaybeLater).is_empty());
    drop(db);
    std::fs::remove_file(path).unwrap();
}
