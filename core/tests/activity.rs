use gtd_core::{Access::*, Edit::*, *};

#[test]
fn destination_alerts_are_opt_in_and_never_acknowledge() {
    use alerts::*;
    let mut db = fixture();
    let prefs = Preferences {
        mask: 7,
        handle: "sam".into(),
    };
    let blank = Cursor::default();
    assert_eq!(
        db.alert_batch(Agent, &blank, prefs.clone(), 1),
        Err(Error::Denied)
    );
    let (start, bits) = db.alert_batch(Owner, &blank, prefs.clone(), 1).unwrap();
    assert_eq!(bits, 0);
    for (n, access, body) in [
        (2, Owner, "@sam"),
        (3, Agent, "a@sam @sammy"),
        (4, Agent, "Hi @Sam!"),
    ] {
        db.append(
            access,
            AppendNote {
                operation_id: format!("add{n}"),
                note_id: format!("n{n}"),
                task_id: Some("window".into()),
                body: body.into(),
                sources: vec![],
            },
            n,
        )
        .unwrap();
        let (_, bits) = db.alert_batch(Owner, &start, prefs.clone(), n).unwrap();
        assert_eq!(bits, if n == 4 { MENTION } else { 0 });
    }
    let (next, _) = db.alert_batch(Owner, &start, prefs.clone(), 4).unwrap();
    change(&mut db, Agent, CompleteTask { result: None }, 5);
    let unseen = db.unseen(Owner).unwrap();
    let (end, bits) = db.alert_batch(Owner, &next, prefs.clone(), 5).unwrap();
    assert_eq!(bits, COMPLETION);
    assert_eq!(db.alert_batch(Owner, &end, prefs.clone(), 6).unwrap().1, 0);
    assert_eq!(db.alert_batch(Owner, &blank, prefs, 6).unwrap().1, 0);
    assert_eq!(db.unseen(Owner).unwrap(), unseen);
}

fn fixture() -> Library {
    let mut db = Library::open(":memory:").unwrap();
    db.capture(
        Owner,
        CaptureTask {
            task_id: "window".into(),
            operation_id: "capture".into(),
            title: "Window".into(),
            next: false,
        },
        1,
    )
    .unwrap();
    db
}
fn change(db: &mut Library, access: Access, edit: Edit, time: i64) -> i64 {
    db.update(
        access,
        Update {
            operation_id: time.to_string(),
            task_id: "window".into(),
            edit,
        },
        time,
    )
    .unwrap()
    .sequence
}
#[test]
fn history_contains_effective_changes_and_keeps_the_seen_boundary() {
    let mut db = fixture();
    change(&mut db, Owner, SetNext(false), 2);
    let seq = change(
        &mut db,
        Agent,
        RenameTask {
            expected: "Window".into(),
            title: "Sill".into(),
        },
        3,
    );
    change(&mut db, Agent, SetNext(true), 4);
    change(&mut db, Owner, AcknowledgeActivity { through: seq }, 5);
    change(&mut db, Agent, SetNext(true), 6);
    let search = |access, query: &str, limit| {
        db.search(access, query, None, Some(SearchGroup::Activity), limit)
    };
    for access in [Agent, ProjectReader("kitchen"), Denied] {
        assert_eq!(search(access, "", 10), Err(Error::Denied));
    }
    let page = search(Owner, "", 2).unwrap();
    assert!(page.more);
    let newest = page.hits[0].event.as_ref().unwrap();
    assert_eq!(newest.action, "moved to Next");
    assert_eq!(newest.at_ms, 4);
    assert_eq!(db.unseen(Owner).unwrap(), [newest.clone()]);
    let old = search(Owner, "AGENT window renamed", 10).unwrap();
    assert_eq!(old.hits.len(), 1);
    assert_eq!(old.hits[0].excerpt.as_deref(), Some("Window → Sill"));
    assert!(!old.hits[0].event.as_ref().unwrap().unseen);
    assert_eq!(search(Owner, "", 10).unwrap().hits.len(), 3);
    assert_eq!(db.detail(Owner, "window").unwrap().unwrap().revision, 3);
}

#[test]
fn note_history_tracks_each_version_and_forgets_deleted_text() {
    let mut db = fixture();
    db.append(
        Owner,
        AppendNote {
            operation_id: "write".into(),
            note_id: "n".into(),
            task_id: Some("window".into()),
            body: "Oak".into(),
            sources: vec![],
        },
        2,
    )
    .unwrap();
    for (revision, body) in [(1, "Pine"), (2, "Pine"), (3, "Maple")] {
        db.correct(
            Agent,
            CorrectNote {
                operation_id: format!("change{revision}"),
                note_id: "n".into(),
                revision,
                body: body.into(),
            },
            revision + 2,
        )
        .unwrap();
    }
    let page = db.activity(Owner, "", None, Some("window"), 20).unwrap();
    assert_eq!(
        page.hits
            .iter()
            .map(|h| h.excerpt.as_deref())
            .collect::<Vec<_>>(),
        [Some("Pine → Maple"), Some("Oak → Pine"), Some("Oak"), None]
    );
    assert_eq!(db.unseen(Owner).unwrap().len(), 2);
    db.delete(
        Owner,
        Deletion::Note {
            operation_id: "delete".into(),
            note_id: "n".into(),
            revision: 4,
        },
        8,
    )
    .unwrap();
    assert!(db.unseen(Owner).unwrap().is_empty());
    assert_eq!(
        db.activity(Owner, "", None, None, 20).unwrap().hits.len(),
        1
    );
}

#[test]
fn history_resolves_locations_and_reminder_changes_in_current_area() {
    let mut db = fixture();
    db.create_area(
        Owner,
        CreateArea {
            id: "a".into(),
            name: "Home".into(),
            operation_id: "home".into(),
        },
        2,
    )
    .unwrap();
    db.create_project(
        Owner,
        CreateProject {
            id: "p".into(),
            name: "Kitchen".into(),
            area_id: Some("a".into()),
            operation_id: "kitchen".into(),
        },
        3,
    )
    .unwrap();
    change(
        &mut db,
        Agent,
        MoveTask {
            expected: Location::Unfiled,
            destination: Location::Project("p".into()),
        },
        4,
    );
    for (expected_version, day) in [(0, "2030-01-01"), (1, "2030-01-02")] {
        change(
            &mut db,
            Agent,
            SetReminderDay {
                expected_version,
                day: day.into(),
            },
            5 + expected_version,
        );
    }
    let page = db
        .activity(Owner, "kitchen HOME agent", Some("a"), None, 10)
        .unwrap();
    assert_eq!(page.hits.len(), 3);
    assert_eq!(
        page.hits[0].excerpt.as_deref(),
        Some("2030-01-01 → 2030-01-02")
    );
    assert_eq!(page.hits[2].excerpt.as_deref(), Some("Unfiled → Kitchen"));
    assert!(
        db.activity(Owner, "", Some("b"), None, 10)
            .unwrap()
            .hits
            .is_empty()
    );
}

#[test]
fn individual_review_is_owner_only_and_preserves_gaps_and_later_arrivals() {
    let mut db = fixture();
    let first = change(&mut db, Agent, SetNext(true), 2);
    let second = change(&mut db, Agent, SetNext(false), 3);
    let review = Update {
        operation_id: "review-second".into(),
        task_id: "window".into(),
        edit: AcknowledgeEvent { sequence: second },
    };
    let before = db.detail(Owner, "window").unwrap();
    assert!(matches!(
        db.update(Agent, review.clone(), 4),
        Err(Error::Denied)
    ));
    assert!(matches!(
        db.update(
            Owner,
            Update {
                edit: AcknowledgeEvent { sequence: 1 },
                ..review.clone()
            },
            4
        ),
        Err(Error::Invalid)
    ));
    let receipt = db.update(Owner, review.clone(), 5).unwrap();
    assert_eq!(
        db.update(Owner, review, 6).unwrap().sequence,
        receipt.sequence
    );
    assert_eq!(db.detail(Owner, "window").unwrap(), before);
    let later = change(&mut db, Agent, SetNext(true), 7);
    let unseen = |db: &Library| {
        db.unseen(Owner)
            .unwrap()
            .into_iter()
            .map(|e| e.sequence)
            .collect::<Vec<_>>()
    };
    assert_eq!(unseen(&db), [first, later]);
    let events = db.activity(Owner, "", None, Some("window"), 20).unwrap();
    assert_eq!(events.hits.len(), 4);
    assert!(!events.hits[1].event.as_ref().unwrap().unseen);
    change(&mut db, Owner, AcknowledgeActivity { through: first }, 8);
    assert_eq!(unseen(&db), [later]);
}
