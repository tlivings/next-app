use gtd_core::{Access::*, *};

fn capture() -> CaptureTask {
    CaptureTask {
        operation_id: "capture".into(),
        task_id: "task".into(),
        title: "Private title".into(),
        next: true,
    }
}

fn note(key: &str, parent: Option<&str>) -> AppendNote {
    AppendNote {
        operation_id: format!("write-{key}"),
        note_id: key.into(),
        task_id: parent.map(String::from),
        body: "Private body".into(),
        sources: vec!["Private source".into()],
    }
}

fn preview(db: &Library) -> Deletion {
    let task = db.detail(Owner, "task").unwrap().unwrap();
    Deletion::Task(DeleteTask::preview(
        "delete".into(),
        &task,
        &db.search_notes(Owner, "").unwrap(),
    ))
}

#[test]
fn deletion_rechecks_scope_and_replay_cannot_recreate_content() {
    let path = std::env::temp_dir().join(format!("delete-task-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    db.capture(Owner, capture(), 1).unwrap();
    let first = preview(&db);
    db.append(Agent, note("linked", Some("task")), 2).unwrap();
    assert_eq!(db.delete(Owner, first, 3), Err(Error::Stale));
    let before = preview(&db);
    db.correct(
        Agent,
        CorrectNote {
            operation_id: "edit".into(),
            note_id: "linked".into(),
            revision: 1,
            body: "Private correction".into(),
        },
        4,
    )
    .unwrap();
    assert_eq!(db.delete(Owner, before, 5), Err(Error::Stale));
    let before = preview(&db);
    db.update(
        Owner,
        Update {
            operation_id: "next".into(),
            task_id: "task".into(),
            edit: Edit::SetNext(false),
        },
        6,
    )
    .unwrap();
    assert_eq!(db.delete(Owner, before, 7), Err(Error::Stale));
    let cmd = preview(&db);
    assert_eq!(db.delete(Agent, cmd.clone(), 8), Err(Error::Denied));
    let seq = db.delete(Owner, cmd.clone(), 9).unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.delete(Owner, cmd.clone(), 10), Ok(seq));
    assert_eq!(db.delete(Agent, cmd, 10), Err(Error::Denied));
    assert_eq!(
        db.capture(Owner, capture(), 11),
        Err(Error::OperationConflict)
    );
    assert_eq!(
        db.capture(
            Owner,
            CaptureTask {
                operation_id: "retry".into(),
                ..capture()
            },
            11
        ),
        Err(Error::TaskExists)
    );
    assert_eq!(
        db.append(Owner, note("late", Some("task")), 12),
        Err(Error::Missing)
    );
    assert_eq!(
        db.append(
            Owner,
            AppendNote {
                operation_id: "reuse".into(),
                ..note("linked", None)
            },
            12
        ),
        Err(Error::NoteExists)
    );
    assert!(db.search_titles(Owner, "").unwrap().is_empty());
    assert!(db.search_notes(Owner, "").unwrap().is_empty());
    assert!(db.unseen(Owner).unwrap().is_empty());
    for list in [List::All, List::Next, List::History] {
        assert!(db.rows(Owner, list).unwrap().is_empty());
    }
    drop(db);
    let sql = rusqlite::Connection::open(&path).unwrap();
    for query in [
        "PRAGMA foreign_key_check",
        "SELECT 1 FROM changes WHERE title IS NOT NULL OR intent LIKE '%Private%'",
        "SELECT 1 FROM corrections",
        "SELECT 1 FROM review_activity",
    ] {
        assert!(!sql.prepare(query).unwrap().exists([]).unwrap(), "{query}");
    }
    drop(sql);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn deleting_a_note_or_completion_result_keeps_the_task_and_unrelated_notes() {
    let mut db = Library::open(":memory:").unwrap();
    db.capture(Owner, capture(), 1).unwrap();
    db.append(Owner, note("note", None), 2).unwrap();
    db.append(Agent, note("progress", Some("task")), 3).unwrap();
    db.update(
        Owner,
        Update {
            operation_id: "done".into(),
            task_id: "task".into(),
            edit: Edit::CompleteTask {
                result: Some(CompletionResult {
                    next: true,
                    revision: 1,
                    body: "Finished".into(),
                }),
            },
        },
        4,
    )
    .unwrap();
    for key in ["note", "result:done", "progress"] {
        let delete = |revision| Deletion::Note {
            operation_id: format!("delete-{key}"),
            note_id: key.into(),
            revision,
        };
        db.correct(
            Owner,
            CorrectNote {
                operation_id: format!("edit-{key}"),
                note_id: key.into(),
                revision: 1,
                body: "Corrected".into(),
            },
            5,
        )
        .unwrap();
        assert_eq!(db.delete(Owner, delete(1), 6), Err(Error::Stale));
        assert_eq!(db.delete(Agent, delete(2), 6), Err(Error::Denied));
        let receipt = db.delete(Owner, delete(2), 6).unwrap();
        assert_eq!(db.delete(Owner, delete(2), 7), Ok(receipt));
        assert!(db.note(Owner, key).unwrap().is_none());
        let history = db.rows(Owner, List::History).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(
            history[0].note_count,
            match key {
                "note" => 2,
                "result:done" => 1,
                _ => 0,
            }
        );
        if key != "note" {
            assert_eq!(history[0].result, None);
        }
    }
    assert!(db.unseen(Owner).unwrap().is_empty());
    assert!(db.search_notes(Owner, "").unwrap().is_empty());
}

#[test]
fn failed_delete_rolls_back() {
    let path = std::env::temp_dir().join(format!("rollback-delete-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    db.capture(Owner, capture(), 1).unwrap();
    assert_eq!(
        db.rows(Owner, List::Next).unwrap()[0].title,
        "Private title"
    );
    db.append(Agent, note("before", Some("task")), 2).unwrap();
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.execute_batch("CREATE TRIGGER interrupt BEFORE DELETE ON tasks BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    let cmd = preview(&db);
    assert!(matches!(
        db.delete(Owner, cmd.clone(), 3),
        Err(Error::Storage(_))
    ));
    assert_eq!(db.rows(Owner, List::Next).unwrap()[0].note_count, 1);
    assert!(db.note(Owner, "before").unwrap().is_some());
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
    sql.execute_batch("DROP TRIGGER interrupt").unwrap();
    db.delete(Owner, cmd, 4).unwrap();
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    drop((db, sql));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn batches_roll_back_on_a_late_refusal_and_replay_each_receipt() {
    let mut db = Library::open(":memory:").unwrap();
    db.capture(Owner, capture(), 1).unwrap();
    let complete = |key: &str| Update {
        task_id: key.into(),
        operation_id: format!("finish-{key}"),
        edit: Edit::CompleteTask { result: None },
    };
    let edits = [complete("task"), complete("second")];
    assert_eq!(db.update_many(Owner, edits.clone(), 2), Err(Error::Missing));
    assert!(db.rows(Owner, List::History).unwrap().is_empty());
    db.capture(
        Owner,
        CaptureTask {
            task_id: "second".into(),
            operation_id: "capture2".into(),
            ..capture()
        },
        3,
    )
    .unwrap();
    let changes = db.update_many(Owner, edits.clone(), 4).unwrap();
    assert_eq!(db.update_many(Owner, edits, 5).unwrap(), changes);
    let tasks = db.rows(Owner, List::History).unwrap();
    assert_eq!(tasks.len(), 2);
    let deletes = tasks
        .iter()
        .map(|task| {
            Deletion::Task(DeleteTask::preview(
                format!("delete-{}", task.id),
                task,
                &[],
            ))
        })
        .collect::<Vec<_>>();
    db.append(Owner, note("late", Some(&tasks[1].id)), 6)
        .unwrap();
    assert_eq!(
        db.delete_many(Agent, deletes.clone(), 7),
        Err(Error::Denied)
    );
    assert_eq!(db.delete_many(Owner, deletes, 7), Err(Error::Stale));
    assert_eq!(db.rows(Owner, List::History).unwrap().len(), 2);
    let records = db.search_notes(Owner, "").unwrap();
    let fresh = tasks
        .iter()
        .map(|task| {
            Deletion::Task(DeleteTask::preview(
                format!("confirmed-{}", task.id),
                task,
                &records,
            ))
        })
        .collect::<Vec<_>>();
    let receipts = db.delete_many(Owner, fresh.clone(), 8).unwrap();
    assert_eq!(db.delete_many(Owner, fresh, 9).unwrap(), receipts);
    assert!(db.rows(Owner, List::History).unwrap().is_empty());
    assert!(db.search_notes(Owner, "").unwrap().is_empty());
}
