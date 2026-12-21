use gtd_core::{Access::*, Edit::*, *};

fn capture(db: &mut Library, id: &str) {
    let receipt = db
        .capture(
            Owner,
            CaptureTask {
                operation_id: format!("capture-{id}"),
                task_id: id.into(),
                title: id.into(),
                next: false,
            },
            10,
        )
        .unwrap();
    assert_eq!(attention(db, id), (10, receipt.sequence));
}

fn library() -> Library {
    let mut db = Library::open(":memory:").unwrap();
    capture(&mut db, "tea");
    db
}

fn attention(db: &Library, id: &str) -> (i64, i64) {
    let task = db.detail(Owner, id).unwrap().unwrap();
    (task.last_activity_ms, task.activity_sequence)
}

fn edit(op: &str, edit: Edit) -> Update {
    Update {
        operation_id: op.into(),
        task_id: "tea".into(),
        edit,
    }
}

#[test]
fn agent_edits_count_but_reads_review_and_replays_do_not() {
    let mut db = library();
    let rename = edit(
        "rename",
        RenameTask {
            expected: "tea".into(),
            title: "Buy tea".into(),
        },
    );
    let renamed = db.update(Agent, rename.clone(), 20).unwrap();
    assert_eq!(attention(&db, "tea"), (20, renamed.sequence));

    let policy = db.inactivity_policy(Owner).unwrap();
    let due = 20 + 14 * 86_400_000;
    let eligibility = |db: &Library| {
        db.detail(Owner, "tea")
            .unwrap()
            .unwrap()
            .inactivity_action(policy, due)
    };
    assert_eq!(eligibility(&db), Some(InactivityAction::Shelve));
    assert_eq!(db.rows(Agent, List::All).unwrap().len(), 1);
    assert_eq!(db.search_titles(Agent, "tea").unwrap().len(), 1);
    assert_eq!(db.detail(Agent, "tea").unwrap().unwrap().title, "Buy tea");
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
    db.update(
        Owner,
        edit(
            "review",
            AcknowledgeActivity {
                through: renamed.sequence,
            },
        ),
        due,
    )
    .unwrap();
    assert!(db.unseen(Owner).unwrap().is_empty());
    db.update(Owner, edit("unchanged", SetNext(false)), due)
        .unwrap();
    assert_eq!(attention(&db, "tea"), (20, renamed.sequence));
    assert_eq!(eligibility(&db), Some(InactivityAction::Shelve));

    let selected = db
        .update(Owner, edit("select", SetNext(true)), due)
        .unwrap();
    assert_eq!(db.update(Agent, rename, due + 1).unwrap(), renamed);
    assert_eq!(attention(&db, "tea"), (due, selected.sequence));
    assert_eq!(eligibility(&db), None);
}

#[test]
fn linked_note_changes_advance_attention_independently_of_task_revision() {
    let mut db = library();
    let append = AppendNote {
        operation_id: "write".into(),
        note_id: "note".into(),
        task_id: Some("tea".into()),
        body: "Green".into(),
        sources: vec![],
    };
    let written = db.append(Owner, append.clone(), 20).unwrap();
    assert_eq!(attention(&db, "tea"), (20, written.sequence));
    let correction = |op: &str, revision, body: &str| CorrectNote {
        operation_id: op.into(),
        note_id: "note".into(),
        revision,
        body: body.into(),
    };
    let corrected = db
        .correct(Agent, correction("correct", written.revision, "Black"), 20)
        .unwrap();
    assert!(corrected.sequence > written.sequence);
    assert_eq!(attention(&db, "tea"), (20, corrected.sequence));
    assert_eq!(db.detail(Owner, "tea").unwrap().unwrap().revision, 1);
    assert_eq!(db.append(Owner, append, 30).unwrap(), written);
    let unchanged = db
        .correct(Agent, correction("same", corrected.revision, "Black  "), 40)
        .unwrap();
    assert_eq!(db.search_notes(Agent, "Black").unwrap().len(), 1);
    assert_eq!(db.task_notes(Agent, "tea").unwrap().len(), 1);
    assert_eq!(attention(&db, "tea"), (20, corrected.sequence));

    let deletion = |revision| Deletion::Note {
        operation_id: "delete".into(),
        note_id: "note".into(),
        revision,
    };
    assert_eq!(
        db.delete(Owner, deletion(written.revision), 45),
        Err(Error::Stale)
    );
    assert_eq!(attention(&db, "tea"), (20, corrected.sequence));
    let delete = deletion(unchanged.revision);
    let deleted = db.delete(Owner, delete.clone(), 50).unwrap();
    assert_eq!(db.delete(Owner, delete, 60).unwrap(), deleted);
    assert_eq!(attention(&db, "tea"), (50, deleted));
}

#[test]
fn only_the_deliberately_reordered_task_gets_attention() {
    let mut db = library();
    capture(&mut db, "milk");
    let other = attention(&db, "milk");
    let reorder = |op| {
        edit(
            op,
            ReorderTask {
                list: List::All,
                anchor: "milk".into(),
                side: Placement::Before,
            },
        )
    };
    let moved = db.update(Owner, reorder("move"), 20).unwrap();
    assert_eq!(db.rows(Owner, List::All).unwrap()[0].id, "tea");
    db.update(Owner, reorder("same-position"), 30).unwrap();
    assert_eq!(attention(&db, "tea"), (20, moved.sequence));
    assert_eq!(attention(&db, "milk"), other);
}

#[test]
fn task_filing_and_effective_area_changes_count_but_area_renaming_does_not() {
    let mut db = library();
    capture(&mut db, "milk");
    let unrelated = attention(&db, "milk");
    db.create_area(
        Owner,
        CreateArea {
            operation_id: "create-home".into(),
            id: "home".into(),
            name: "Home".into(),
        },
        11,
    )
    .unwrap();
    db.create_project(
        Owner,
        CreateProject {
            operation_id: "create-shop".into(),
            id: "shop".into(),
            name: "Shopping".into(),
            area_id: None,
        },
        12,
    )
    .unwrap();
    let home = Location::Area("home".into());
    let shop = Location::Project("shop".into());
    let file = |op, expected, destination| {
        edit(
            op,
            MoveTask {
                expected,
                destination,
            },
        )
    };
    let filed = db
        .update(Owner, file("file", Location::Unfiled, home.clone()), 20)
        .unwrap();
    assert_eq!(attention(&db, "tea"), (20, filed.sequence));
    let moved = db
        .update(Agent, file("move", home, shop.clone()), 30)
        .unwrap();
    db.update(Owner, file("same", shop.clone(), shop), 31)
        .unwrap();
    assert_eq!(attention(&db, "tea"), (30, moved.sequence));

    let assign = SetProjectArea {
        operation_id: "assign".into(),
        project_id: "shop".into(),
        expected: None,
        destination: Some("home".into()),
    };
    let assigned = db.set_project_area(Owner, assign.clone(), 40).unwrap();
    let area = |op: &str, name: &str, edit| ChangeArea {
        operation_id: op.into(),
        area_id: "home".into(),
        expected_name: name.into(),
        edit,
    };
    db.change_area(
        Owner,
        area("rename", "Home", AreaEdit::Rename("Personal".into())),
        50,
    )
    .unwrap();
    assert_eq!(attention(&db, "tea"), (40, assigned));
    let delete = area(
        "delete",
        "Personal",
        AreaEdit::Delete {
            projects: ["shop".into()].into(),
            tasks: ["tea".into()].into(),
        },
    );
    let deleted = db.change_area(Owner, delete, 60).unwrap();
    assert_eq!(db.set_project_area(Owner, assign, 70).unwrap(), assigned);
    assert_eq!(attention(&db, "tea"), (60, deleted));
    assert_eq!(attention(&db, "milk"), unrelated);
}

#[test]
fn scheduling_and_dismissing_count_but_delivery_does_not() {
    let mut db = library();
    let schedule = |op, expected_version| {
        edit(
            op,
            SetReminder {
                expected_version,
                at_ms: Some(100),
            },
        )
    };
    let scheduled = db.update(Owner, schedule("schedule", 0), 20).unwrap();
    db.update(Owner, schedule("same", 1), 30).unwrap();
    let dismiss = edit(
        "dismiss",
        AcknowledgeReminder {
            expected_version: 1,
            make_next: false,
        },
    );
    assert_eq!(db.update(Owner, dismiss.clone(), 99), Err(Error::Stale));
    let due = db.due_reminders(Owner, 100).unwrap();
    let posted = db.deliver_reminder(Owner, &due[0], 100).unwrap().unwrap();
    assert!(db.confirm_delivery(Owner, &posted.id, 101).unwrap());
    assert_eq!(attention(&db, "tea"), (20, scheduled.sequence));
    let dismissed = db.update(Owner, dismiss.clone(), 110).unwrap();
    assert_eq!(db.update(Owner, dismiss, 120).unwrap(), dismissed);
    assert_eq!(attention(&db, "tea"), (110, dismissed.sequence));
}
