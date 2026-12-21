use gtd_core::{Access::*, SearchGroup::*, *};

fn fixture(db: &mut Library) {
    db.create_area(
        Owner,
        CreateArea {
            operation_id: "a".into(),
            id: "a".into(),
            name: "Home".into(),
        },
        1,
    )
    .unwrap();
    db.create_project(
        Owner,
        CreateProject {
            operation_id: "p".into(),
            id: "p".into(),
            name: "Kitchen".into(),
            area_id: Some("a".into()),
        },
        2,
    )
    .unwrap();
    for (id, title) in [("t", "Measure kitchen window"), ("b", "Choose tiles")] {
        db.capture_in(
            Owner,
            CaptureTask {
                operation_id: id.into(),
                task_id: id.into(),
                title: title.into(),
                next: false,
            },
            Location::Project("p".into()),
            3,
        )
        .unwrap();
    }
    for (id, parent, body) in [
        ("n", Some("t"), "Café window 48 × 36"),
        ("s", None, "Kitchen secret"),
    ] {
        db.append(
            Agent,
            AppendNote {
                operation_id: id.into(),
                note_id: id.into(),
                task_id: parent.map(String::from),
                body: body.into(),
                sources: vec![],
            },
            4,
        )
        .unwrap();
    }
}
fn db() -> Library {
    let mut db = Library::open(":memory:").unwrap();
    fixture(&mut db);
    db
}
fn find(db: &Library, q: &str) -> Vec<SearchHit> {
    db.search(Owner, q, None, None, 50).unwrap().hits
}
fn edit(db: &mut Library, id: &str, op: &str, edit: Edit) {
    db.update(
        Owner,
        Update {
            operation_id: op.into(),
            task_id: id.into(),
            edit,
        },
        5,
    )
    .unwrap();
}
#[test]
fn scoped_ranked_prefixes_and_snippets_are_read_only() {
    let db = db();
    let before = db.detail(Owner, "t").unwrap();
    let unseen = db.unseen(Owner).unwrap();
    let hits = find(&db, "kitchen");
    assert_eq!(hits.len(), 5);
    assert_eq!(hits[0].id, "p");
    assert_eq!(hits[1].id, "t");
    assert_eq!(
        find(&db, "CAFE 48")[0].excerpt.as_deref(),
        Some("Café window 48 × 36")
    );
    assert_eq!(find(&db, "agent").len(), 2);
    assert_eq!(find(&db, "kitch til")[0].id, "b");
    assert_eq!(
        db.search(Owner, "kitch", Some("a"), None, 10)
            .unwrap()
            .hits
            .len(),
        4
    );
    assert_eq!(
        db.search(ProjectReader("p"), "kitch", None, Some(Notes), 10)
            .unwrap()
            .hits
            .len(),
        1
    );
    assert_eq!(db.search(Denied, "", None, None, 10), Err(Error::Denied));
    let page = db.search(Agent, "kitch", None, None, 2).unwrap();
    assert!(page.more);
    assert_eq!(page.hits, &hits[..2]);
    for q in [
        "*",
        "",
        "OR 1=1",
        "title:secret",
        "NEAR()",
        "a\" OR secret*",
    ] {
        assert!(find(&db, q).is_empty());
    }
    assert_eq!(db.detail(Owner, "t").unwrap(), before);
    assert_eq!(db.unseen(Owner).unwrap(), unseen);
}
#[test]
fn rename_move_correction_and_deletion_replace_old_evidence() {
    let mut db = db();
    db.change_area(
        Owner,
        ChangeArea {
            operation_id: "rename".into(),
            area_id: "a".into(),
            expected_name: "Home".into(),
            edit: AreaEdit::Rename("Loft".into()),
        },
        6,
    )
    .unwrap();
    assert!(find(&db, "home").is_empty());
    assert_eq!(find(&db, "loft").len(), 4);
    edit(
        &mut db,
        "t",
        "rename-task",
        Edit::RenameTask {
            expected: "Measure kitchen window".into(),
            title: "Measure latch".into(),
        },
    );
    assert_eq!(find(&db, "latch").len(), 2);
    db.correct(
        Agent,
        CorrectNote {
            operation_id: "fix".into(),
            note_id: "n".into(),
            revision: 1,
            body: "Revised size".into(),
        },
        7,
    )
    .unwrap();
    assert!(find(&db, "window").is_empty());
    edit(
        &mut db,
        "t",
        "move",
        Edit::MoveTask {
            expected: Location::Project("p".into()),
            destination: Location::Unfiled,
        },
    );
    assert!(
        db.search(ProjectReader("p"), "revised", None, None, 10)
            .unwrap()
            .hits
            .is_empty()
    );
    assert_eq!(find(&db, "loft").len(), 2);
    db.set_project_area(
        Owner,
        SetProjectArea {
            operation_id: "detach".into(),
            project_id: "p".into(),
            expected: Some("a".into()),
            destination: None,
        },
        8,
    )
    .unwrap();
    assert!(find(&db, "loft").is_empty());
    let task = db.detail(Owner, "t").unwrap().unwrap();
    let preview = DeleteTask::preview("del".into(), &task, &db.task_notes(Owner, "t").unwrap());
    db.delete(Owner, Deletion::Task(preview), 9).unwrap();
    assert!(find(&db, "revised").is_empty());
    assert!(find(&db, "latch").is_empty());
    db.delete(
        Owner,
        Deletion::Note {
            operation_id: "remove".into(),
            note_id: "s".into(),
            revision: 1,
        },
        10,
    )
    .unwrap();
    assert!(find(&db, "secret").is_empty());
}
#[test]
fn disposition_history_and_completion_result_are_distinct() {
    let mut db = db();
    edit(
        &mut db,
        "b",
        "later",
        Edit::SetMaybeLater {
            revision: 1,
            later: true,
        },
    );
    assert!(find(&db, "tiles")[0].later);
    edit(&mut db, "b", "drop", Edit::DropTask { revision: 2 });
    assert!(find(&db, "tiles")[0].dropped);
    edit(
        &mut db,
        "t",
        "finish",
        Edit::CompleteTask {
            result: Some(CompletionResult {
                revision: 1,
                next: false,
                body: "Custom fitting".into(),
            }),
        },
    );
    db.close_project(
        Owner,
        CloseProject {
            operation_id: "close".into(),
            project_id: "p".into(),
        },
        7,
    )
    .unwrap();
    let history = db
        .search(Owner, "kitchen", None, Some(Completed), 10)
        .unwrap();
    assert_eq!(history.hits.len(), 2);
    assert_eq!(find(&db, "fitting")[0].group, Notes);
    assert_eq!(find(&db, "tiles")[0].group, Tasks);
}

#[test]
fn indexes_survive_reopen_and_rolled_back_writes_leave_no_hits() {
    let path = std::env::temp_dir().join(format!("search-{}.db", std::process::id()));
    let mut old = Library::open(&path).unwrap();
    fixture(&mut old);
    drop(old);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(find(&db, "kitchen").len(), 5);
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.execute_batch(
        "CREATE TRIGGER fail BEFORE INSERT ON changes BEGIN SELECT raise(ABORT,'abort'); END;",
    )
    .unwrap();
    assert!(
        db.capture(
            Owner,
            CaptureTask {
                task_id: "new".into(),
                operation_id: "new".into(),
                title: "Transient".into(),
                next: false
            },
            8
        )
        .is_err()
    );
    drop((sql, db));
    let db = Library::open(&path).unwrap();
    assert!(find(&db, "transient").is_empty());
    assert_eq!(find(&db, "cafe").len(), 1);
    drop(db);
    std::fs::remove_file(path).unwrap();
}
