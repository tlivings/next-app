use gtd_core::{Access::*, InactivityAction::*, *};

const DAY: i64 = 86_400_000;

fn setting() -> SetInactivityPolicy {
    SetInactivityPolicy {
        operation_id: "policy".into(),
        expected_revision: 0,
        next_days: None,
        later_days: Some(7),
    }
}

fn capture(db: &mut Library, next: bool, reminder: Option<Reminder>) -> Task {
    db.capture_with_reminder(
        Owner,
        CaptureTask {
            operation_id: "capture".into(),
            task_id: "tea".into(),
            title: "Buy tea".into(),
            next,
        },
        Location::Unfiled,
        reminder,
        100,
    )
    .unwrap();
    db.detail(Owner, "tea").unwrap().unwrap()
}

#[test]
fn settings_require_the_owner_and_positive_intervals() {
    let mut db = Library::open(":memory:").unwrap();
    for access in [Denied, Agent, ProjectReader("tea")] {
        assert_eq!(db.inactivity_policy(access), Err(Error::Denied));
        assert_eq!(
            db.set_inactivity_policy(access, setting(), 0),
            Err(Error::Denied)
        );
    }
    for invalid in [
        SetInactivityPolicy {
            next_days: Some(0),
            ..setting()
        },
        SetInactivityPolicy {
            later_days: Some(0),
            ..setting()
        },
        SetInactivityPolicy {
            operation_id: " ".into(),
            ..setting()
        },
    ] {
        assert_eq!(
            db.set_inactivity_policy(Owner, invalid, 0),
            Err(Error::Invalid)
        );
    }
    assert_eq!(
        db.inactivity_policy(Owner).unwrap(),
        InactivityPolicy::default()
    );
}

#[test]
fn policy_and_receipt_commit_together_and_replay_preserves_newer_choices() {
    let path = std::env::temp_dir().join(format!("gtd-policy-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    let task = capture(&mut db, true, None);
    let probe = rusqlite::Connection::open(&path).unwrap();
    probe.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON changes BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    assert!(matches!(
        db.set_inactivity_policy(Owner, setting(), 100),
        Err(Error::Storage(_))
    ));
    assert_eq!(
        db.inactivity_policy(Owner).unwrap(),
        InactivityPolicy::default()
    );
    probe.execute_batch("DROP TRIGGER interrupt").unwrap();
    let sequence = db.set_inactivity_policy(Owner, setting(), 101).unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(
        db.inactivity_policy(Owner).unwrap(),
        InactivityPolicy {
            revision: 1,
            next_days: None,
            later_days: Some(7)
        }
    );
    assert_eq!(
        db.set_inactivity_policy(
            Owner,
            SetInactivityPolicy {
                operation_id: "stale".into(),
                ..setting()
            },
            102
        ),
        Err(Error::Stale)
    );
    assert_eq!(
        db.set_inactivity_policy(
            Owner,
            SetInactivityPolicy {
                later_days: None,
                ..setting()
            },
            103
        ),
        Err(Error::OperationConflict)
    );
    db.set_inactivity_policy(
        Owner,
        SetInactivityPolicy {
            operation_id: "same".into(),
            expected_revision: 1,
            ..setting()
        },
        104,
    )
    .unwrap();
    db.set_inactivity_policy(
        Owner,
        SetInactivityPolicy {
            operation_id: "off".into(),
            expected_revision: 1,
            later_days: None,
            ..setting()
        },
        105,
    )
    .unwrap();
    assert_eq!(
        db.set_inactivity_policy(Owner, setting(), 106),
        Ok(sequence)
    );
    assert_eq!(
        db.inactivity_policy(Owner).unwrap(),
        InactivityPolicy {
            revision: 2,
            next_days: None,
            later_days: None
        }
    );
    assert_eq!(db.detail(Owner, "tea").unwrap(), Some(task));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn next_requires_its_own_deadline_even_when_shelving_would_be_due() {
    let mut db = Library::open(":memory:").unwrap();
    let task = capture(&mut db, true, None);
    let policy = InactivityPolicy::default();
    let action = |policy, elapsed| task.inactivity_action(policy, 100 + elapsed);
    assert_eq!(action(policy, 3 * DAY - 1), None);
    assert_eq!(action(policy, 3 * DAY), Some(RemoveNext));
    assert_eq!(action(policy, 14 * DAY - 1), Some(RemoveNext));
    assert_eq!(action(policy, 14 * DAY), Some(Shelve));
    assert_eq!(
        action(
            InactivityPolicy {
                next_days: None,
                ..policy
            },
            30 * DAY
        ),
        None
    );
    assert_eq!(
        action(
            InactivityPolicy {
                later_days: None,
                ..policy
            },
            30 * DAY
        ),
        Some(RemoveNext)
    );
    let short = InactivityPolicy {
        later_days: Some(1),
        ..policy
    };
    assert_eq!(action(short, DAY), None);
    assert_eq!(action(short, 3 * DAY), Some(Shelve));
    assert_eq!(db.detail(Owner, "tea").unwrap(), Some(task));
}

#[test]
fn unresolved_reminders_protect_tasks_before_and_after_surfacing() {
    let policy = InactivityPolicy::default();
    for reminder in [Reminder::Day("2028-01-01".into()), Reminder::At(20 * DAY)] {
        for next in [false, true] {
            let mut db = Library::open(":memory:").unwrap();
            let task = capture(&mut db, next, Some(reminder.clone()));
            for now in [15 * DAY, i64::MAX] {
                assert_eq!(
                    task.inactivity_action(policy, now),
                    next.then_some(RemoveNext)
                );
            }
        }
    }
}

#[test]
fn renaming_advances_attention_once_and_leaves_placement_unchanged() {
    let mut db = Library::open(":memory:").unwrap();
    let task = capture(&mut db, false, None);
    let policy = InactivityPolicy::default();
    let now = 100 + 14 * DAY;
    assert_eq!(task.inactivity_action(policy, now), Some(Shelve));
    let update = Update {
        operation_id: "rename-tea".into(),
        task_id: "tea".into(),
        edit: Edit::RenameTask {
            expected: task.title,
            title: "Buy green tea".into(),
        },
    };
    let receipt = db.update(Owner, update.clone(), now).unwrap();
    assert_eq!(db.update(Owner, update, now + DAY).unwrap(), receipt);
    let active = db.detail(Owner, "tea").unwrap().unwrap();
    assert_eq!(
        (active.last_activity_ms, active.activity_sequence),
        (now, receipt.sequence)
    );
    assert!(!active.next && !active.maybe_later);
    assert_eq!(active.inactivity_action(policy, now + 14 * DAY - 1), None);
    assert_eq!(
        active.inactivity_action(policy, now + 14 * DAY),
        Some(Shelve)
    );
}

fn candidate(db: &Library, now: i64) -> ApplyInactivity {
    db.inactivity_candidates(Owner, now, 1)
        .unwrap()
        .pop()
        .unwrap()
}

fn edit(operation: &str, edit: Edit) -> Update {
    Update {
        operation_id: operation.into(),
        task_id: "tea".into(),
        edit,
    }
}

#[test]
fn automatic_moves_preserve_attention_and_restore_clears_the_reason() {
    let mut db = Library::open(":memory:").unwrap();
    let task = capture(&mut db, true, None);
    let first = 100 + 3 * DAY;
    let later = 100 + 14 * DAY;
    assert!(
        db.inactivity_candidates(Owner, first - 1, 1)
            .unwrap()
            .is_empty()
    );
    let remove = candidate(&db, first);
    assert_eq!(remove.action, RemoveNext);
    assert_eq!(
        db.apply_inactivity(Owner, remove.clone(), later),
        Err(Error::Stale)
    );
    let removed = db.apply_inactivity(Owner, remove.clone(), first).unwrap();
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    let active = db.rows(Owner, List::All).unwrap().pop().unwrap();
    assert!(!active.next && !active.auto_shelved);
    assert_eq!(active.activity_sequence, task.activity_sequence);
    assert_eq!(active.last_activity_ms, task.last_activity_ms);
    let shelve = candidate(&db, later);
    assert_eq!(shelve.action, Shelve);
    let shelved = db.apply_inactivity(Owner, shelve.clone(), later).unwrap();
    let dormant = db.rows(Owner, List::MaybeLater).unwrap().pop().unwrap();
    assert!(dormant.auto_shelved);
    assert_eq!(dormant.activity_sequence, task.activity_sequence);
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
    assert!(db.unseen(Owner).unwrap().is_empty());
    assert!(
        db.inactivity_candidates(Owner, i64::MAX, 1)
            .unwrap()
            .is_empty()
    );
    let restore = db
        .update(
            Owner,
            edit(
                "restore",
                Edit::SetMaybeLater {
                    revision: dormant.revision,
                    later: false,
                },
            ),
            later + 1,
        )
        .unwrap();
    assert_eq!(db.apply_inactivity(Owner, shelve, later + 2), Ok(shelved));
    assert_eq!(db.apply_inactivity(Owner, remove, later + 2), Ok(removed));
    let restored = db.detail(Owner, "tea").unwrap().unwrap();
    assert!(!restored.auto_shelved && !restored.next && !restored.maybe_later);
    assert_eq!(restored.activity_sequence, restore.sequence);
    assert_eq!(restored.last_activity_ms, later + 1);
    db.update(
        Owner,
        edit(
            "manual",
            Edit::SetMaybeLater {
                revision: restored.revision,
                later: true,
            },
        ),
        later + 3,
    )
    .unwrap();
    assert!(!db.detail(Owner, "tea").unwrap().unwrap().auto_shelved);
}

#[test]
fn policy_and_same_millisecond_linked_writes_invalidate_eligible_candidates() {
    let mut db = Library::open(":memory:").unwrap();
    let original = capture(&mut db, false, None);
    let now = 100 + 14 * DAY;
    let old = candidate(&db, now);
    db.append(
        Agent,
        AppendNote {
            operation_id: "note".into(),
            note_id: "note".into(),
            task_id: Some("tea".into()),
            body: "Oolong".into(),
            sources: vec![],
        },
        100,
    )
    .unwrap();
    let after = db.detail(Owner, "tea").unwrap().unwrap();
    assert_eq!(original.last_activity_ms, after.last_activity_ms);
    assert_eq!(original.revision, after.revision);
    assert_eq!(db.apply_inactivity(Owner, old, now), Err(Error::Stale));
    let before_policy = candidate(&db, now);
    db.set_inactivity_policy(Owner, setting(), now).unwrap();
    assert_eq!(
        db.apply_inactivity(Owner, before_policy, now),
        Err(Error::Stale)
    );
    let current = candidate(&db, now);
    assert_eq!(
        db.apply_inactivity(Owner, current.clone(), now - 10 * DAY),
        Err(Error::Stale)
    );
    assert_eq!(db.detail(Owner, "tea").unwrap(), Some(after));
    db.apply_inactivity(Owner, current, now).unwrap();
}

#[test]
fn reminders_block_shelving_on_first_selection_and_during_commit() {
    for reminder in [Reminder::Day("2028-01-01".into()), Reminder::At(30 * DAY)] {
        let mut db = Library::open(":memory:").unwrap();
        capture(&mut db, true, None);
        let now = 100 + 14 * DAY;
        let stale = candidate(&db, now);
        let edit_reminder = match reminder {
            Reminder::At(ms) => Edit::SetReminder {
                expected_version: 0,
                at_ms: Some(ms),
            },
            Reminder::Day(day) => Edit::SetReminderDay {
                expected_version: 0,
                day,
            },
        };
        db.update(Owner, edit("remind", edit_reminder), 100)
            .unwrap();
        assert_eq!(db.apply_inactivity(Owner, stale, now), Err(Error::Stale));
        let remove = candidate(&db, now);
        assert_eq!(remove.action, RemoveNext);
        db.apply_inactivity(Owner, remove, now).unwrap();
        let task = db.rows(Owner, List::Reminders).unwrap().pop().unwrap();
        assert!(!task.next && !task.maybe_later);
        assert!(
            db.inactivity_candidates(Owner, i64::MAX, 1)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn failed_sweep_rolls_back_and_retries_return_the_original_change_across_restart() {
    let path = std::env::temp_dir().join(format!("gtd-sweep-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    let original = capture(&mut db, true, None);
    let now = 100 + 14 * DAY;
    let input = candidate(&db, now);
    assert_eq!(input.action, Shelve);
    for access in [Agent, ProjectReader("tea"), Denied] {
        assert_eq!(db.inactivity_candidates(access, now, 1), Err(Error::Denied));
        assert_eq!(
            db.apply_inactivity(access, input.clone(), now),
            Err(Error::Denied)
        );
    }
    let probe = rusqlite::Connection::open(&path).unwrap();
    probe.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON changes BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    assert!(matches!(
        db.apply_inactivity(Owner, input.clone(), now),
        Err(Error::Storage(_))
    ));
    assert_eq!(db.detail(Owner, "tea").unwrap(), Some(original));
    probe.execute_batch("DROP TRIGGER interrupt").unwrap();
    assert_eq!(candidate(&db, now + 1), input);
    let change = db.apply_inactivity(Owner, input.clone(), now + 1).unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(
        db.apply_inactivity(
            Owner,
            ApplyInactivity {
                action: RemoveNext,
                ..input.clone()
            },
            now + 2
        ),
        Err(Error::OperationConflict)
    );
    assert_eq!(db.apply_inactivity(Owner, input, now + 2), Ok(change));
    assert!(db.detail(Owner, "tea").unwrap().unwrap().auto_shelved);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn batch_limit_counts_only_eligible_tasks_in_stable_oldest_first_order() {
    let mut db = Library::open(":memory:").unwrap();
    capture(&mut db, true, None);
    db.set_inactivity_policy(Owner, setting(), 100).unwrap();
    for (id, time) in [("b", 200), ("a", 200), ("z", 101)] {
        db.capture(
            Owner,
            CaptureTask {
                operation_id: format!("capture-{id}"),
                task_id: id.into(),
                title: id.into(),
                next: false,
            },
            time,
        )
        .unwrap();
    }
    let now = 200 + 7 * DAY;
    assert!(db.inactivity_candidates(Owner, now, 0).unwrap().is_empty());
    let batch = db.inactivity_candidates(Owner, now, 2).unwrap();
    assert_eq!(
        batch
            .iter()
            .map(|input| input.task_id.as_str())
            .collect::<Vec<_>>(),
        ["z", "a"]
    );
    for input in batch {
        db.apply_inactivity(Owner, input, now).unwrap();
    }
    let remaining = db.inactivity_candidates(Owner, now, 2).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].task_id, "b");
}
