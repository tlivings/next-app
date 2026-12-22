use gtd_core::{Access::*, *};

#[test]
fn alert_cursor_tracks_due_occurrences_per_destination() {
    use alerts::*;
    let mut db = Library::open(":memory:").unwrap();
    schedule(&mut db, Reminder::At(100)).unwrap();
    let poll = |cursor: &Cursor, now| {
        db.alert_batch(
            Owner,
            cursor,
            Preferences {
                mask: REMINDER,
                handle: String::new(),
            },
            now,
        )
        .unwrap()
    };
    let (before, _) = poll(&Cursor::default(), 99);
    let (after, bits) = poll(&before, 100);
    assert_eq!(bits, REMINDER);
    assert_eq!(poll(&after, 101).1, 0);
    let (rewound, _) = poll(&after, 90);
    assert_eq!(poll(&rewound, 100).1, 0);
    assert_eq!(poll(&Cursor::default(), 101).1, 0);
    assert_eq!(db.due_reminders(Owner, 101).unwrap().len(), 1);
}

fn capture() -> CaptureTask {
    CaptureTask {
        operation_id: "capture".into(),
        task_id: "tea".into(),
        title: "Buy tea".into(),
        next: false,
    }
}

fn schedule(db: &mut Library, reminder: Reminder) -> Result<Receipt, Error> {
    db.capture_with_reminder(Owner, capture(), Location::Unfiled, Some(reminder), 1)
}

fn edit(db: &mut Library, op: &str, edit: Edit) {
    db.update(
        Owner,
        Update {
            task_id: "tea".into(),
            operation_id: op.into(),
            edit,
        },
        10,
    )
    .unwrap();
}

#[test]
fn day_only_capture_is_atomic_and_never_posts_at_midnight() {
    let mut db = Library::open(":memory:").unwrap();
    assert_eq!(
        schedule(&mut db, Reminder::Day("2028-02-30".into())),
        Err(Error::Invalid)
    );
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
    let day = Reminder::Day("2028-02-29".into());
    let saved = schedule(&mut db, day.clone()).unwrap();
    assert_eq!(schedule(&mut db, day).unwrap(), saved);
    assert_eq!(
        db.capture(Owner, capture(), 3),
        Err(Error::OperationConflict)
    );
    assert_eq!(
        schedule(&mut db, Reminder::At(100)),
        Err(Error::OperationConflict)
    );
    edit(&mut db, "next", Edit::SetNext(true));
    let tasks = db.rows(Owner, List::Next).unwrap();
    let start = db.local_reminder_ms("2028-02-29 00:00").unwrap();
    assert_eq!(tasks[0].reminder_local.as_deref(), Some("2028-02-29"));
    assert_eq!(tasks[0].delivery, None);
    assert_eq!(reminders(tasks.iter(), start - 1).upcoming.len(), 1);
    assert_eq!(reminders(tasks.iter(), start).surfaced.len(), 1);
    assert!(db.due_reminders(Owner, start).unwrap().is_empty());
}

#[test]
fn competing_workers_and_restarts_cannot_dispatch_an_occurrence_twice() {
    let path = std::env::temp_dir().join(format!("gtd-delivery-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    schedule(&mut db, Reminder::At(100)).unwrap();
    let mut other = Library::open(&path).unwrap();
    let command = other.due_reminders(Owner, 100).unwrap().pop().unwrap();
    assert_eq!(db.due_reminders(Agent, 100), Err(Error::Denied));
    assert_eq!(
        db.deliver_reminder(Denied, &command, 100),
        Err(Error::Denied)
    );
    assert_eq!(db.deliver_reminder(Owner, &command, 99), Err(Error::Stale));
    let probe = rusqlite::Connection::open(&path).unwrap();
    probe.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON reminder_deliveries BEGIN SELECT RAISE(ABORT,'interrupt'); END;").unwrap();
    assert!(matches!(
        db.deliver_reminder(Owner, &command, 100),
        Err(Error::Storage(_))
    ));
    probe.execute_batch("DROP TRIGGER fail").unwrap();
    let notification = db.deliver_reminder(Owner, &command, 100).unwrap().unwrap();
    assert_eq!(notification.title, "Buy tea");
    assert_eq!(other.deliver_reminder(Owner, &command, 100).unwrap(), None);
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert!(db.due_reminders(Owner, 101).unwrap().is_empty());
    assert_eq!(
        db.detail(Owner, "tea").unwrap().unwrap().delivery,
        Some(Delivery::Uncertain)
    );
    assert_eq!(
        db.confirm_delivery(Agent, &notification.id, 102),
        Err(Error::Denied)
    );
    assert!(db.confirm_delivery(Owner, &notification.id, 102).unwrap());
    assert!(!db.confirm_delivery(Owner, &notification.id, 103).unwrap());
    assert_eq!(db.deliver_reminder(Owner, &command, 104).unwrap(), None);
    let task = db.detail(Owner, "tea").unwrap().unwrap();
    assert_eq!(task.delivery, Some(Delivery::Confirmed));
    assert_eq!(task.revision, 1);
    assert!(!task.next);
    assert_eq!(
        probe
            .query_row("SELECT confirmed_ms FROM reminder_deliveries", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        102
    );
    db.delete(
        Owner,
        Deletion::Task(DeleteTask::preview("delete".into(), &task, &[])),
        105,
    )
    .unwrap();
    assert_eq!(
        probe
            .query_row("SELECT count(*) FROM reminder_deliveries", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop((db, other, probe));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reconcile_native_withdrawals_after_restart_without_reposting() {
    use NativeReminders::*;
    let path = std::env::temp_dir().join(format!("gtd-host-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    schedule(&mut db, Reminder::At(10)).unwrap();
    let mut ids = vec![];
    db.dispatch_reminders(Owner, 10, &mut |n| {
        ids.push(n.id);
        false
    })
    .unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    for native in [
        Denied,
        Unavailable,
        Observed {
            delivered: vec![],
            requested_removals: vec![],
        },
    ] {
        assert!(!db.reconcile_reminders(Owner, native, 11).unwrap());
    }
    assert!(!db.dispatch_reminders(Owner, 11, &mut |_| panic!()).unwrap());
    edit(
        &mut db,
        "move",
        Edit::SetReminder {
            expected_version: 1,
            at_ms: Some(20),
        },
    );
    let seen = |delivered| Observed {
        delivered,
        requested_removals: ids.clone(),
    };
    assert!(
        db.reconcile_reminders(Owner, seen(ids.clone()), 12)
            .unwrap()
    );
    assert_eq!(db.notification_removals(Owner).unwrap(), ids);
    drop(db);
    let mut db = Library::open(&path).unwrap();
    db.reconcile_reminders(Owner, seen(vec![]), 13).unwrap();
    assert!(db.notification_removals(Owner).unwrap().is_empty());
    assert_eq!(db.due_reminders(Owner, 20).unwrap()[0].reminder_version, 2);
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn stale_delivery_and_late_confirmation_cannot_target_a_replacement() {
    let mut db = Library::open(":memory:").unwrap();
    schedule(&mut db, Reminder::At(10)).unwrap();
    let first = db.due_reminders(Owner, 10).unwrap().pop().unwrap();
    let id = db.deliver_reminder(Owner, &first, 10).unwrap().unwrap().id;
    edit(
        &mut db,
        "later",
        Edit::SetReminder {
            expected_version: 1,
            at_ms: Some(20),
        },
    );
    assert!(db.confirm_delivery(Owner, &id, 21).unwrap());
    assert_eq!(db.deliver_reminder(Owner, &first, 21), Err(Error::Stale));
    assert_eq!(
        db.detail(Owner, "tea").unwrap().unwrap().delivery,
        Some(Delivery::Pending)
    );
    let second = db.due_reminders(Owner, 21).unwrap().pop().unwrap();
    edit(
        &mut db,
        "clear",
        Edit::SetReminder {
            expected_version: 2,
            at_ms: None,
        },
    );
    assert_eq!(db.deliver_reminder(Owner, &second, 22), Err(Error::Stale));
    edit(
        &mut db,
        "again",
        Edit::SetReminder {
            expected_version: 3,
            at_ms: Some(20),
        },
    );
    let third = db.due_reminders(Owner, 23).unwrap().pop().unwrap();
    edit(&mut db, "done", Edit::CompleteTask { result: None });
    assert_eq!(db.deliver_reminder(Owner, &third, 23), Err(Error::Stale));
    assert!(db.due_reminders(Owner, 24).unwrap().is_empty());
}

#[test]
fn only_an_explicit_current_choice_can_shelve_future_work() {
    let mut db = Library::open(":memory:").unwrap();
    schedule(&mut db, Reminder::Day("2030-04-05".into())).unwrap();
    let task = db.rows(Owner, List::Reminders).unwrap().pop().unwrap();
    assert_eq!(
        task.inactivity_action(InactivityPolicy::default(), i64::MAX),
        None
    );
    let manual = Update {
        operation_id: "shelve".into(),
        task_id: task.id,
        edit: Edit::SetMaybeLater {
            revision: task.revision,
            later: true,
        },
    };
    assert_eq!(db.update(Agent, manual.clone(), 100), Err(Error::Denied));
    edit(
        &mut db,
        "replace",
        Edit::SetReminder {
            expected_version: 1,
            at_ms: Some(500),
        },
    );
    assert_eq!(db.update(Owner, manual, 100), Err(Error::Stale));
    let task = db.detail(Owner, "tea").unwrap().unwrap();
    assert_eq!(
        task.inactivity_action(InactivityPolicy::default(), i64::MAX),
        None
    );
    let current = Update {
        operation_id: "manual".into(),
        task_id: task.id,
        edit: Edit::SetMaybeLater {
            revision: task.revision,
            later: true,
        },
    };
    let saved = db.update(Owner, current.clone(), 101).unwrap();
    assert!(db.rows(Owner, List::Reminders).unwrap().is_empty());
    assert!(db.due_reminders(Owner, 501).unwrap().is_empty());
    let task = db.detail(Owner, "tea").unwrap().unwrap();
    assert!(task.maybe_later && task.reminder_local.is_none());
    edit(&mut db, "promote", Edit::SetNext(true));
    assert_eq!(db.update(Owner, current, 502).unwrap(), saved);
    let task = db.rows(Owner, List::Next).unwrap().pop().unwrap();
    assert!(!task.maybe_later && task.reminder_ms.is_none());
}

#[test]
fn completion_and_deletion_withdraw_only_their_own_notifications() {
    let mut db = Library::open(":memory:").unwrap();
    for name in ["done", "delete", "later", "keep"] {
        db.capture_with_reminder(
            Owner,
            CaptureTask {
                operation_id: name.into(),
                task_id: name.into(),
                ..capture()
            },
            Location::Unfiled,
            Some(Reminder::At(10)),
            1,
        )
        .unwrap();
    }
    let mut ids = vec![];
    for cmd in db.due_reminders(Owner, 10).unwrap() {
        let n = db.deliver_reminder(Owner, &cmd, 10).unwrap().unwrap();
        if cmd.task_id != "keep" {
            ids.push(n.id);
        }
    }
    for (name, edit) in [
        ("done", Edit::CompleteTask { result: None }),
        (
            "later",
            Edit::SetMaybeLater {
                revision: 1,
                later: true,
            },
        ),
    ] {
        db.update(
            Owner,
            Update {
                operation_id: format!("edit-{name}"),
                task_id: name.into(),
                edit,
            },
            11,
        )
        .unwrap();
    }
    let deleted = db.detail(Owner, "delete").unwrap().unwrap();
    db.delete(
        Owner,
        Deletion::Task(DeleteTask::preview("remove".into(), &deleted, &[])),
        12,
    )
    .unwrap();
    let tasks = db.rows(Owner, List::Reminders).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, "keep");
    let mut withdrawals = db.notification_removals(Owner).unwrap();
    withdrawals.sort();
    ids.sort();
    assert_eq!(withdrawals, ids);
    db.removal_requested(Owner, &ids).unwrap();
    assert!(db.notification_removals(Owner).unwrap().is_empty());
}

fn acknowledge(operation_id: &str, expected_version: i64, make_next: bool) -> Update {
    Update {
        task_id: "tea".into(),
        operation_id: operation_id.into(),
        edit: Edit::AcknowledgeReminder {
            expected_version,
            make_next,
        },
    }
}

#[test]
fn dismiss_only_a_surfaced_occurrence_and_preserve_next() {
    let mut db = Library::open(":memory:").unwrap();
    schedule(&mut db, Reminder::Day("2030-04-05".into())).unwrap();
    let start = db.local_reminder_ms("2030-04-05 00:00").unwrap();
    let dismiss = acknowledge("dismiss", 1, false);
    assert_eq!(
        db.update(Owner, dismiss.clone(), start - 1),
        Err(Error::Stale)
    );
    assert_eq!(db.update(Agent, dismiss.clone(), start), Err(Error::Denied));
    edit(&mut db, "choose", Edit::SetNext(true));
    db.update(Owner, dismiss, start).unwrap();
    assert!(db.rows(Owner, List::Reminders).unwrap().is_empty());
    let task = db.rows(Owner, List::Next).unwrap().pop().unwrap();
    assert_eq!(task.reminder_day, None);
    assert_eq!(task.reminder_version, 2);
    assert_eq!(
        db.update(Owner, acknowledge("absent", 2, false), start),
        Err(Error::Stale)
    );
    edit(&mut db, "unchoose", Edit::SetNext(false));
    edit(
        &mut db,
        "again",
        Edit::SetReminder {
            expected_version: 2,
            at_ms: Some(20),
        },
    );
    db.update(Owner, acknowledge("dismiss-again", 3, false), 20)
        .unwrap();
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    assert_eq!(db.rows(Owner, List::All).unwrap().len(), 1);
}

#[test]
fn promotion_and_withdrawal_commit_once_and_late_replies_spare_replacements() {
    let path = std::env::temp_dir().join(format!("gtd-ack-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    schedule(&mut db, Reminder::At(10)).unwrap();
    let due = db.due_reminders(Owner, 10).unwrap().pop().unwrap();
    let posted = db.deliver_reminder(Owner, &due, 10).unwrap().unwrap();
    let promote = acknowledge("promote", 1, true);
    let probe = rusqlite::Connection::open(&path).unwrap();
    probe.execute_batch("CREATE TRIGGER fail BEFORE INSERT ON changes BEGIN SELECT RAISE(ABORT,'interrupt'); END;").unwrap();
    assert!(matches!(
        db.update(Owner, promote.clone(), 10),
        Err(Error::Storage(_))
    ));
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    assert_eq!(db.rows(Owner, List::Reminders).unwrap().len(), 1);
    assert!(db.notification_removals(Owner).unwrap().is_empty());
    probe.execute_batch("DROP TRIGGER fail").unwrap();
    let receipt = db.update(Owner, promote.clone(), 11).unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.notification_removals(Owner).unwrap(), [posted.id]);
    assert_eq!(db.rows(Owner, List::Next).unwrap().len(), 1);
    assert!(db.rows(Owner, List::Reminders).unwrap().is_empty());
    assert!(db.due_reminders(Owner, 11).unwrap().is_empty());
    edit(
        &mut db,
        "again",
        Edit::SetReminder {
            expected_version: 2,
            at_ms: Some(20),
        },
    );
    assert_eq!(
        db.update(Owner, acknowledge("late", 1, false), 21),
        Err(Error::Stale)
    );
    assert_eq!(
        db.update(Owner, acknowledge("promote", 1, false), 21),
        Err(Error::OperationConflict)
    );
    assert_eq!(db.update(Agent, promote.clone(), 21), Err(Error::Denied));
    assert_eq!(db.update(Owner, promote, 21).unwrap(), receipt);
    assert_eq!(
        db.rows(Owner, List::Reminders).unwrap()[0].reminder_ms,
        Some(20)
    );
    drop((db, probe));
    std::fs::remove_file(path).unwrap();
}
