use gtd_core::{Access::*, *};

fn command(op: &str, edit: Edit) -> Update {
    Update {
        operation_id: op.into(),
        task_id: "tea".into(),
        edit,
    }
}

fn abandon() -> Update {
    command("drop", Edit::DropTask { revision: 1 })
}

fn restore() -> Update {
    command(
        "restore",
        Edit::RestoreTask {
            drop_id: "drop".into(),
            make_next: false,
        },
    )
}

fn capture(db: &mut Library, location: Location, reminder: Option<Reminder>) {
    db.capture_with_reminder(
        Agent,
        CaptureTask {
            operation_id: "capture".into(),
            task_id: "tea".into(),
            title: "Buy tea".into(),
            next: true,
        },
        location,
        reminder,
        1,
    )
    .unwrap();
}

#[test]
fn retry_survives_restart_and_restore_rejects_old_delivery_and_drop_ids() {
    let path = std::env::temp_dir().join(format!("gtd-retention-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    capture(&mut db, Location::Unfiled, Some(Reminder::At(10)));
    let old = db.due_reminders(Owner, 10).unwrap().pop().unwrap();
    let posted = db.deliver_reminder(Owner, &old, 10).unwrap().unwrap();
    let receipt = db.update(Owner, abandon(), 20).unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.update(Owner, abandon(), 86_400_020).unwrap(), receipt);
    assert_eq!(
        db.update(Owner, command("drop", Edit::DropTask { revision: 2 }), 30),
        Err(Error::OperationConflict)
    );
    for list in [
        List::All,
        List::History,
        List::Next,
        List::Reminders,
        List::MaybeLater,
    ] {
        assert!(db.rows(Owner, list).unwrap().is_empty());
    }
    assert!(db.unseen(Owner).unwrap().is_empty());
    assert!(db.due_reminders(Owner, 30).unwrap().is_empty());
    assert_eq!(db.notification_removals(Owner).unwrap(), [posted.id]);
    assert_eq!(db.deliver_reminder(Owner, &old, 30), Err(Error::Stale));
    let tasks = db.rows(Owner, List::Dropped).unwrap();
    assert_eq!(tasks, db.search_titles(Agent, "tea").unwrap());
    assert_eq!(
        tasks[0].dropped,
        Some(Dropped {
            expires_local: None,
            id: "drop".into(),
            at_ms: 20,
            actor: "local-owner".into(),
            expires_ms: None,
            prior: PriorDisposition::Next,
            reminder: Some(Reminder::At(10))
        })
    );
    assert_eq!(
        db.update(
            Owner,
            command("finish", Edit::CompleteTask { result: None }),
            31
        ),
        Err(Error::Stale)
    );
    let restored = db.update(Owner, restore(), 32).unwrap();
    assert!(db.rows(Owner, List::Dropped).unwrap().is_empty());
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    assert_eq!(db.rows(Owner, List::All).unwrap()[0].reminder_ms, Some(10));
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
    assert_eq!(db.deliver_reminder(Owner, &old, 33), Err(Error::Stale));
    assert_eq!(db.due_reminders(Owner, 33).unwrap().len(), 1);
    db.update(Owner, command("again", Edit::DropTask { revision: 3 }), 40)
        .unwrap();
    assert_eq!(db.update(Owner, restore(), 41).unwrap(), restored);
    assert_eq!(
        db.update(
            Owner,
            Update {
                operation_id: "old".into(),
                ..restore()
            },
            42
        ),
        Err(Error::Stale)
    );
    assert_eq!(
        db.rows(Owner, List::Dropped).unwrap()[0]
            .dropped
            .as_ref()
            .unwrap()
            .id,
        "again"
    );
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn owner_only_strict_drop_cannot_supersede_completion_or_an_edit() {
    let mut db = Library::open(":memory:").unwrap();
    capture(&mut db, Location::Unfiled, None);
    for access in [Agent, ProjectReader("p"), Denied] {
        for input in [abandon(), restore()] {
            assert_eq!(db.update(access, input, 2), Err(Error::Denied));
        }
    }
    assert_eq!(db.update(Owner, restore(), 2), Err(Error::Stale));
    db.update(
        Owner,
        command(
            "later",
            Edit::SetMaybeLater {
                revision: 1,
                later: true,
            },
        ),
        3,
    )
    .unwrap();
    assert_eq!(db.update(Owner, abandon(), 4), Err(Error::Stale));
    db.update(Owner, command("drop", Edit::DropTask { revision: 2 }), 4)
        .unwrap();
    db.update(Owner, restore(), 5).unwrap();
    assert!(db.rows(Owner, List::MaybeLater).unwrap().is_empty());
    assert!(!db.rows(Owner, List::All).unwrap()[0].next);
    db.update(
        Owner,
        command("finish", Edit::CompleteTask { result: None }),
        6,
    )
    .unwrap();
    assert_eq!(
        db.update(Owner, command("late", Edit::DropTask { revision: 5 }), 7),
        Err(Error::Completed)
    );
    assert!(db.rows(Owner, List::Dropped).unwrap().is_empty());
}

#[test]
fn restore_from_a_closed_project_keeps_area_and_calendar_day() {
    let mut db = Library::open(":memory:").unwrap();
    db.create_area(
        Owner,
        CreateArea {
            operation_id: "area".into(),
            id: "a".into(),
            name: "Home".into(),
        },
        0,
    )
    .unwrap();
    db.create_project(
        Owner,
        CreateProject {
            operation_id: "project".into(),
            id: "p".into(),
            name: "Kitchen".into(),
            area_id: Some("a".into()),
        },
        0,
    )
    .unwrap();
    capture(
        &mut db,
        Location::Project("p".into()),
        Some(Reminder::Day("2030-05-05".into())),
    );
    db.update(Owner, abandon(), 2).unwrap();
    assert_eq!(db.projects(Owner).unwrap()[0].count, 0);
    assert_eq!(db.areas(Owner).unwrap()[0].count, 0);
    assert!(
        db.rows(ProjectReader("other"), List::Dropped)
            .unwrap()
            .is_empty()
    );
    db.close_project(
        Owner,
        CloseProject {
            operation_id: "close".into(),
            project_id: "p".into(),
        },
        3,
    )
    .unwrap();
    db.update(Owner, restore(), 4).unwrap();
    let task = db.detail(Owner, "tea").unwrap().unwrap();
    assert_eq!(task.location(), Location::Area("a".into()));
    assert_eq!(task.reminder_day.as_deref(), Some("2030-05-05"));
    assert_eq!(db.areas(Owner).unwrap()[0].count, 1);
}

#[test]
fn receipt_failure_rolls_back_both_transitions() {
    let path = std::env::temp_dir().join(format!("gtd-drop-fault-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    capture(&mut db, Location::Unfiled, Some(Reminder::At(10)));
    let sql = rusqlite::Connection::open(&path).unwrap();
    for input in [abandon(), restore()] {
        let before = db.detail(Owner, "tea").unwrap();
        sql.execute_batch(
            "CREATE TRIGGER fault BEFORE INSERT ON changes BEGIN SELECT RAISE(ABORT,'fault'); END;",
        )
        .unwrap();
        assert!(matches!(
            db.update(Owner, input.clone(), 5),
            Err(Error::Storage(_))
        ));
        assert_eq!(db.detail(Owner, "tea").unwrap(), before);
        sql.execute_batch("DROP TRIGGER fault").unwrap();
        db.update(Owner, input, 6).unwrap();
    }
    drop(sql);
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn restore_invalidates_a_prepared_deletion_even_after_another_drop() {
    let mut db = Library::open(":memory:").unwrap();
    capture(&mut db, Location::Unfiled, None);
    db.update(Owner, abandon(), 2).unwrap();
    let task = db.detail(Owner, "tea").unwrap().unwrap();
    let old = Deletion::Task(DeleteTask::preview("old".into(), &task, &[]));
    let later = 90 * 86_400_000;
    assert!(
        db.inactivity_candidates(Owner, later, 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        task.inactivity_action(InactivityPolicy::default(), later),
        None
    );
    db.update(Owner, restore(), 3).unwrap();
    assert_eq!(db.delete(Owner, old.clone(), 4), Err(Error::Stale));
    db.update(Owner, command("again", Edit::DropTask { revision: 3 }), 5)
        .unwrap();
    assert_eq!(db.delete(Owner, old, 6), Err(Error::Stale));
    let current = db.detail(Owner, "tea").unwrap().unwrap();
    let delete = Deletion::Task(DeleteTask::preview("confirmed".into(), &current, &[]));
    db.delete(Owner, delete, 7).unwrap();
    assert!(db.rows(Owner, List::Dropped).unwrap().is_empty());
    assert!(db.search_titles(Owner, "tea").unwrap().is_empty());
    assert_eq!(
        db.update(
            Owner,
            command(
                "too-late",
                Edit::RestoreTask {
                    drop_id: "again".into(),
                    make_next: false
                }
            ),
            8
        ),
        Err(Error::Missing)
    );
}

#[test]
fn promotion_is_one_restore_bound_to_the_displayed_drop_and_destination() {
    let mut db = Library::open(":memory:").unwrap();
    capture(&mut db, Location::Unfiled, None);
    db.update(Owner, command("clear", Edit::SetNext(false)), 2)
        .unwrap();
    db.update(Owner, command("drop", Edit::DropTask { revision: 2 }), 3)
        .unwrap();
    let task = db.detail(Owner, "tea").unwrap().unwrap();
    let promote = command("restore", task.toggle_next());
    assert_eq!(db.update(Agent, promote.clone(), 4), Err(Error::Denied));
    let change = db.update(Owner, promote.clone(), 4).unwrap();
    assert_eq!(change.revision, 4);
    assert_eq!(db.update(Owner, promote, 5).unwrap(), change);
    assert_eq!(
        db.update(Owner, restore(), 6),
        Err(Error::OperationConflict)
    );
    assert_eq!(db.rows(Owner, List::Next).unwrap()[0].id, "tea");
    db.update(Owner, command("again", Edit::DropTask { revision: 4 }), 7)
        .unwrap();
    assert_eq!(
        db.update(Owner, command("late", task.toggle_next()), 8),
        Err(Error::Stale)
    );
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
}

const MONTH: i64 = 30 * 86_400_000;

#[test]
fn retention_rechecks_scope_and_deadline_then_removes_only_dropped_content() {
    let mut db = Library::open(":memory:").unwrap();
    capture(&mut db, Location::Unfiled, None);
    for (key, task_id) in [("linked", Some("tea".into())), ("solo", None)] {
        db.append(
            Owner,
            AppendNote {
                operation_id: format!("add{key}"),
                note_id: key.into(),
                task_id,
                body: key.into(),
                sources: vec![],
            },
            2,
        )
        .unwrap();
    }
    assert_eq!(db.retention_days(Owner).unwrap(), None);
    assert_eq!(db.preview_retention(Agent, Some(30), 3), Err(Error::Denied));
    let empty = db.preview_retention(Owner, Some(30), 3).unwrap();
    db.update(Owner, abandon(), 4).unwrap();
    assert_eq!(
        db.set_retention(Owner, "apply", &empty, 5),
        Err(Error::Stale)
    );
    let plan = db.preview_retention(Owner, Some(30), 6).unwrap();
    assert_eq!((plan.count(), plan.note_count(), plan.due()), (1, 1, 0));
    assert_eq!(
        db.set_retention(Owner, "apply", &plan, 4 + MONTH),
        Err(Error::Stale)
    );
    assert_eq!(db.expire_dropped(Owner, MONTH + 5, 5).unwrap(), 0);
    let due = db.preview_retention(Owner, Some(30), MONTH + 5).unwrap();
    assert_eq!(due.due(), 1);
    let seq = db.set_retention(Owner, "apply", &due, MONTH + 6).unwrap();
    assert_eq!(db.expire_dropped(Agent, MONTH + 6, 5), Err(Error::Denied));
    assert_eq!(db.expire_dropped(Owner, MONTH + 6, 5).unwrap(), 1);
    assert_eq!(
        db.set_retention(Owner, "apply", &due, MONTH + 7).unwrap(),
        seq
    );
    assert_eq!(db.expire_dropped(Owner, MONTH + 7, 5).unwrap(), 0);
    assert!(db.detail(Owner, "tea").unwrap().is_none());
    assert!(
        db.search(Owner, "linked", None, None, 5)
            .unwrap()
            .hits
            .is_empty()
    );
    assert_eq!(db.search_notes(Owner, "").unwrap()[0].id, "solo");
    assert!(db.unseen(Owner).unwrap().is_empty());
    assert!(
        db.activity(Owner, "", None, None, 5)
            .unwrap()
            .hits
            .is_empty()
    );
}

#[test]
fn retention_survives_restart_restore_redrop_and_never() {
    let path = std::env::temp_dir().join(format!("expiry-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    capture(&mut db, Location::Unfiled, None);
    let plan = db.preview_retention(Owner, Some(30), 1).unwrap();
    db.set_retention(Owner, "enable", &plan, 1).unwrap();
    db.update(Owner, abandon(), 2).unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    db.update(Owner, abandon(), 4).unwrap();
    let expiry = |db: &Library| {
        db.rows(Owner, List::Dropped).unwrap()[0]
            .dropped
            .as_ref()
            .unwrap()
            .expires_ms
    };
    assert_eq!(expiry(&db), Some(MONTH + 2));
    db.update(Owner, restore(), 5).unwrap();
    db.update(Owner, command("redrop", Edit::DropTask { revision: 3 }), 8)
        .unwrap();
    assert_eq!(db.expire_dropped(Owner, MONTH + 2, 2).unwrap(), 0);
    assert_eq!(expiry(&db), Some(MONTH + 8));
    let off = db.preview_retention(Owner, None, MONTH + 3).unwrap();
    db.set_retention(Owner, "disable", &off, MONTH + 4).unwrap();
    assert_eq!(expiry(&db), None);
    assert_eq!(db.expire_dropped(Owner, MONTH + 9, 2).unwrap(), 0);
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn completed_cleanup_reviews_linked_notes_and_expires_only_after_confirmation() {
    const DAY: i64 = 86_400_000;
    let path = std::env::temp_dir().join(format!("completed-retention-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    capture(&mut db, Location::Unfiled, None);
    db.update(
        Owner,
        command(
            "done",
            Edit::CompleteTask {
                result: Some(CompletionResult {
                    revision: 1,
                    next: true,
                    body: "Jasmine purchased".into(),
                }),
            },
        ),
        50,
    )
    .unwrap();
    let append = |id: &str, task: Option<&str>| AppendNote {
        operation_id: format!("add-{id}"),
        note_id: id.into(),
        task_id: task.map(String::from),
        body: format!("Jasmine {id}"),
        sources: vec![],
    };
    db.append(Owner, append("permanent", None), 51).unwrap();
    assert_eq!(db.run_maintenance(Owner, DAY + 50, 10).unwrap(), 0);
    assert_eq!(db.retention_policy(Agent), Err(Error::Denied));
    let mut policy = db.retention_policy(Owner).unwrap();
    assert_eq!(policy.completed, None);
    policy.completed = Some(0);
    assert_eq!(db.preview_cleanup(Owner, policy, 52), Err(Error::Invalid));
    policy.completed = Some(1);
    assert_eq!(db.preview_cleanup(Agent, policy, 52), Err(Error::Denied));
    let plan = db.preview_cleanup(Owner, policy, 52).unwrap();
    db.append(Owner, append("linked", Some("tea")), 53).unwrap();
    assert_eq!(
        db.set_retention(Owner, "save", &plan, 54),
        Err(Error::Stale)
    );
    let plan = db.preview_cleanup(Owner, policy, 54).unwrap();
    assert_eq!(plan.completed_count(), 1);
    assert_eq!(plan.completed_note_count(), 2);
    assert_eq!(plan.due(), 0);
    assert_eq!(
        db.set_retention(Owner, "save", &plan, DAY + 50),
        Err(Error::Stale)
    );
    assert_eq!(
        db.preview_cleanup(Owner, policy, DAY + 50)
            .unwrap()
            .due_titles,
        ["Buy tea"]
    );
    let seq = db.set_retention(Owner, "save", &plan, 55).unwrap();
    assert!(matches!(
        db.automation_summary(Access::Agent),
        Err(Error::Denied)
    ));
    let summary = db.automation_summary(Owner).unwrap();
    assert!(summary.completion_expiry.contains_key("tea"));
    assert!(summary.last_cleanup.is_none());
    assert_eq!(db.retention_days(Owner).unwrap(), None);
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.run_maintenance(Owner, DAY + 49, 10).unwrap(), 0);
    assert_eq!(db.run_maintenance(Owner, DAY + 50, 0).unwrap(), 0);
    assert_eq!(db.run_maintenance(Owner, DAY + 50, 1).unwrap(), 1);
    assert_eq!(
        db.set_retention(Owner, "save", &plan, DAY + 51).unwrap(),
        seq
    );
    assert_eq!(db.run_maintenance(Owner, DAY + 51, 1).unwrap(), 0);
    let summary = db.automation_summary(Owner).unwrap();
    assert!(summary.completion_expiry.is_empty());
    let cleanup = summary.last_cleanup.unwrap();
    assert_eq!((cleanup.completed, cleanup.dropped), (1, 0));
    assert!(db.rows(Owner, List::History).unwrap().is_empty());
    assert!(db.detail(Owner, "tea").unwrap().is_none());
    let notes = db.search_notes(Owner, "Jasmine").unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].id, "permanent");
    drop(db);
    std::fs::remove_file(path).unwrap();
}
