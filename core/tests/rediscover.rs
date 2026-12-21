use gtd_core::{Access::*, ReviewCommand::*, ReviewDecision::*, *};

const DAY: i64 = 86_400_000;
const NOW: i64 = 13 * DAY + 1;

fn add(db: &mut Library, id: &str, next: bool) {
    db.capture(
        Owner,
        CaptureTask {
            operation_id: format!("add-{id}"),
            task_id: id.into(),
            title: id.into(),
            next,
        },
        1,
    )
    .unwrap();
}
fn apply(db: &mut Library, op: &str, cmd: ReviewCommand) -> Result<i64, Error> {
    db.review(Owner, None, op, cmd, NOW, || 0)
}
fn item(db: &Library) -> ReviewItem {
    db.rediscover(Owner, NOW)
        .unwrap()
        .remove(0)
        .current
        .unwrap()
}
fn edit(db: &mut Library, id: &str, op: &str, edit: Edit) {
    db.update(
        Owner,
        Update {
            operation_id: op.into(),
            task_id: id.into(),
            edit,
        },
        50,
    )
    .unwrap();
}
#[test]
fn resume_keep_retry_and_undo() {
    let path = std::env::temp_dir().join(format!("rediscover-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    add(&mut db, "a", false);
    add(&mut db, "b", false);
    add(&mut db, "chosen", true);
    assert_eq!(db.rediscover(Agent, NOW), Err(Error::Denied));
    assert_eq!(
        db.review(Agent, None, "denied", PrepareRediscover, 1, || 0),
        Err(Error::Denied)
    );
    apply(&mut db, "start", PrepareRediscover).unwrap();
    let old = item(&db);
    assert_eq!(old.task_id, "a");
    drop(db);
    let mut db = Library::open(&path).unwrap();
    let a = item(&db);
    assert_eq!(a, old);
    assert_eq!(a.task_id, "a");
    let before = db.detail(Owner, "a").unwrap();
    let keep = DecideReviewItem(a.clone(), Keep);
    let seq = apply(&mut db, "keep", keep.clone()).unwrap();
    assert_eq!(apply(&mut db, "keep", keep.clone()), Ok(seq));
    assert_eq!(
        apply(&mut db, "keep", DecideReviewItem(a, Drop)),
        Err(Error::OperationConflict)
    );
    assert_eq!(before, db.detail(Owner, "a").unwrap());
    assert_eq!(item(&db).task_id, "b");
    apply(&mut db, "undo", UndoReviewDecision("keep".into())).unwrap();
    assert_eq!(item(&db).task_id, "a");
    assert_eq!(apply(&mut db, "late", keep), Err(Error::Stale));
    let current = item(&db);
    apply(&mut db, "drop", DecideReviewItem(current, Drop)).unwrap();
    assert!(
        db.rows(Owner, List::Next)
            .unwrap()
            .iter()
            .all(|t| t.id != "a")
    );
    apply(&mut db, "back", UndoReviewDecision("drop".into())).unwrap();
    assert!(!db.detail(Owner, "a").unwrap().unwrap().next);
    assert_eq!(item(&db).task_id, "b");
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn undo_restores_maybe_later_and_review_skips_reminders() {
    let mut db = Library::open(":memory:").unwrap();
    add(&mut db, "later", false);
    add(&mut db, "reminder", false);
    edit(
        &mut db,
        "later",
        "shelve",
        Edit::SetMaybeLater {
            revision: 1,
            later: true,
        },
    );
    edit(
        &mut db,
        "reminder",
        "schedule",
        Edit::SetReminder {
            expected_version: 0,
            at_ms: Some(500000),
        },
    );
    apply(&mut db, "start", PrepareRediscover).unwrap();
    let later = item(&db);
    assert_eq!(later.task_id, "later");
    assert_eq!(db.rediscover(Owner, NOW).unwrap()[0].later_since_ms["later"], 50);
    apply(&mut db, "drop", DecideReviewItem(later, Drop)).unwrap();
    apply(&mut db, "undo", UndoReviewDecision("drop".into())).unwrap();
    assert!(db.detail(Owner, "later").unwrap().unwrap().maybe_later);
    let current = item(&db);
    apply(&mut db, "keep", DecideReviewItem(current, Keep)).unwrap();
    assert!(db.rediscover(Owner, NOW).unwrap()[0].current.is_none());
    assert_eq!(
        db.detail(Owner, "reminder").unwrap().unwrap().reminder_ms,
        Some(500000)
    );
    edit(&mut db, "later", "change", Edit::SetNext(true));
    assert_eq!(
        apply(&mut db, "stale", UndoReviewDecision("keep".into())),
        Err(Error::Stale)
    );
    assert!(db.detail(Owner, "later").unwrap().unwrap().next);
}

#[test]
fn bounded_review_skips_invalidated_items_without_inventing_decisions() {
    let mut db = Library::open(":memory:").unwrap();
    for i in 0..18 {
        add(&mut db, &format!("task-{i:02}"), false);
    }
    apply(&mut db, "start", PrepareRediscover).unwrap();
    let old = item(&db);
    edit(
        &mut db,
        &old.task_id,
        "done",
        Edit::CompleteTask { result: None },
    );
    assert_eq!(
        apply(&mut db, "no", DecideReviewItem(old, Drop)),
        Err(Error::Stale)
    );
    assert!(db.rediscover(Owner, NOW).unwrap()[0].undo.is_none());
    let mut seen = std::collections::HashSet::new();
    while let Some(current) = db.rediscover(Owner, NOW).unwrap().remove(0).current {
        assert!(seen.insert(current.task_id.clone()));
        apply(
            &mut db,
            &format!("keep-{}", seen.len()),
            DecideReviewItem(current, Keep),
        )
        .unwrap();
    }
    assert_eq!(seen.len(), 11);
    apply(&mut db, "more", PrepareRediscover).unwrap();
    assert!(!seen.contains(&item(&db).task_id));
}

#[test]
fn review_rechecks_the_sweep_window_and_recent_activity() {
    let mut db = Library::open(":memory:").unwrap();
    add(&mut db, "a", false);
    add(&mut db, "next", true);
    db.review(Owner, None, "early", PrepareRediscover, NOW - 1, || 0)
        .unwrap();
    assert!(db.rediscover(Owner, NOW - 1).unwrap()[0].current.is_none());
    apply(&mut db, "due", PrepareRediscover).unwrap();
    let old = item(&db);
    assert_eq!(old.task_id, "a");
    db.append(
        Agent,
        AppendNote {
            operation_id: "note".into(),
            note_id: "n".into(),
            task_id: Some("a".into()),
            body: "Progress".into(),
            sources: vec![],
        },
        NOW,
    )
    .unwrap();
    assert!(db.rediscover(Owner, NOW).unwrap()[0].current.is_none());
    assert_eq!(
        apply(&mut db, "late", DecideReviewItem(old, Drop)),
        Err(Error::Stale)
    );
}

#[test]
fn one_day_policy_leaves_fresh_work_alone_and_disabling_shelving_keeps_only_later() {
    let mut db = Library::open(":memory:").unwrap();
    add(&mut db, "next", true);
    add(&mut db, "active", false);
    add(&mut db, "later", false);
    edit(
        &mut db,
        "later",
        "shelve",
        Edit::SetMaybeLater {
            revision: 1,
            later: true,
        },
    );
    let policy = |op: &str, expected_revision, later_days| SetInactivityPolicy {
        operation_id: op.into(),
        expected_revision,
        next_days: Some(3),
        later_days,
    };
    db.set_inactivity_policy(Owner, policy("short", 0, Some(1)), 60)
        .unwrap();
    db.review(Owner, None, "window", PrepareRediscover, DAY / 2 + 1, || 0)
        .unwrap();
    let current = |db: &Library, time| {
        db.rediscover(Owner, time)
            .unwrap()
            .remove(0)
            .current
            .unwrap()
            .task_id
    };
    assert_eq!(current(&db, DAY / 2), "later");
    assert_eq!(current(&db, DAY / 2 + 1), "active");
    db.set_inactivity_policy(Owner, policy("off", 1, None), DAY)
        .unwrap();
    assert_eq!(current(&db, NOW), "later");
}

#[test]
fn review_availability_uses_the_focused_area_before_a_window_exists() {
    let mut db = Library::open(":memory:").unwrap();
    db.create_area(Owner, CreateArea {
        operation_id: "create-work".into(), id: "work".into(), name: "Work".into(),
    }, 1).unwrap();
    add(&mut db, "unfiled-next", true);
    add(&mut db, "candidate", false);
    edit(&mut db, "candidate", "file", Edit::SetTaskArea {
        revision: 1, area: Some("work".into()),
    });
    assert_eq!(db.available_review_scopes(Owner, 100).unwrap(), [Some("work".into())]);
    edit(&mut db, "candidate", "protect", Edit::SetReminder {
        expected_version: 0, at_ms: Some(NOW),
    });
    assert!(db.available_review_scopes(Owner, 100).unwrap().is_empty());
    assert_eq!(db.available_review_scopes(Agent, 100), Err(Error::Denied));
}

#[test]
fn empty_next_admits_recent_work_without_losing_the_rest_after_a_pick() {
    let mut db = Library::open(":memory:").unwrap();
    assert!(db.available_review_scopes(Owner, 100).unwrap().is_empty());
    for id in ["a", "b", "c", "scheduled"] {
        add(&mut db, id, false);
    }
    edit(
        &mut db,
        "scheduled",
        "schedule",
        Edit::SetReminder {
            expected_version: 0,
            at_ms: Some(NOW),
        },
    );
    assert_eq!(db.available_review_scopes(Owner, 100).unwrap(), [None]);
    assert!(db.rediscover(Owner, 100).unwrap().is_empty());
    db.review(Owner, None, "open", PrepareRediscover, 100, || 0)
        .unwrap();
    let window = db.rediscover(Owner, 100).unwrap().remove(0);
    assert_eq!(window.items.len(), 3);
    let b = window.items[1].clone();
    let pick = DecideReviewItem(b.clone(), SendToNext);
    let seq = db
        .review(Owner, None, "pick", pick.clone(), 101, || 0)
        .unwrap();
    assert_eq!(db.review(Owner, None, "pick", pick, 102, || 0), Ok(seq));
    assert_eq!(db.rows(Owner, List::Next).unwrap()[0].id, b.task_id);
    let fresh = db.rediscover(Owner, 102).unwrap().remove(0);
    assert_eq!(fresh.items.len(), 2);
    assert_eq!(fresh.current.as_ref().unwrap().task_id, "a");
    assert_eq!(
        apply(
            &mut db,
            "stale",
            DecideReviewItem(window.items[0].clone(), Drop)
        ),
        Err(Error::Stale)
    );
    db.review(
        Owner,
        None,
        "keep",
        DecideReviewItem(fresh.items[1].clone(), Keep),
        103,
        || 0,
    )
    .unwrap();
    db.review(
        Owner,
        None,
        "return",
        ReturnReviewPick("pick".into()),
        104,
        || 0,
    )
    .unwrap();
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    let restored = db.rediscover(Owner, 105).unwrap().remove(0);
    assert_eq!(restored.items.len(), 2);
    assert_eq!(restored.items[1].task_id, b.task_id);
    assert_eq!(
        db.detail(Owner, &b.task_id)
            .unwrap()
            .unwrap()
            .last_activity_ms,
        1
    );
}

#[test]
fn undo_next_restores_shelving_and_protects_new_activity() {
    let mut db = Library::open(":memory:").unwrap();
    add(&mut db, "chosen", true);
    add(&mut db, "later", false);
    edit(
        &mut db,
        "later",
        "shelve",
        Edit::SetMaybeLater {
            revision: 1,
            later: true,
        },
    );
    apply(&mut db, "start", PrepareRediscover).unwrap();
    let first = item(&db);
    apply(&mut db, "pick", DecideReviewItem(first, SendToNext)).unwrap();
    apply(&mut db, "undo", UndoReviewDecision("pick".into())).unwrap();
    assert!(db.detail(Owner, "later").unwrap().unwrap().maybe_later);
    let again = item(&db);
    apply(&mut db, "again", DecideReviewItem(again, SendToNext)).unwrap();
    db.append(
        Agent,
        AppendNote {
            operation_id: "progress".into(),
            note_id: "n".into(),
            task_id: Some("later".into()),
            body: "New progress".into(),
            sources: vec![],
        },
        NOW + 2,
    )
    .unwrap();
    assert_eq!(
        apply(&mut db, "late", UndoReviewDecision("again".into())),
        Err(Error::Stale)
    );
    assert_eq!(
        apply(&mut db, "return", ReturnReviewPick("again".into())),
        Err(Error::Stale)
    );
    assert!(db.detail(Owner, "later").unwrap().unwrap().next);
}
