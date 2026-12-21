use gtd_core::{Access::*, AppendNote, CaptureTask, Edit, Error, Library, List, Update};
use std::sync::{Arc, Barrier};

fn note(id: &str) -> AppendNote {
    AppendNote {
        operation_id: format!("op-{id}"),
        note_id: id.into(),
        task_id: Some("kitchen".into()),
        body: format!("Measure {id}"),
        sources: vec!["https://example.org/sketch".into(), "Notebook p. 8".into()],
    }
}
fn capture(db: &mut Library) {
    db.capture(
        Owner,
        CaptureTask {
            operation_id: "capture".into(),
            task_id: "kitchen".into(),
            title: "Kitchen window".into(),
            next: true,
        },
        1,
    )
    .unwrap();
}

#[test]
fn independent_writers_recover_without_duplicate_notes() {
    let path = std::env::temp_dir().join(format!("gtd-concurrent-notes-{}.db", std::process::id()));
    capture(&mut Library::open(&path).unwrap());
    let barrier = Arc::new(Barrier::new(2));
    let writers = ["height", "width"].map(|id| {
        let b = barrier.clone();
        let mut db = Library::open(&path).unwrap();
        std::thread::spawn(move || {
            b.wait();
            db.append(Owner, note(id), 2).unwrap()
        })
    });
    let receipts = writers.map(|w| w.join().unwrap());
    let mut db = Library::open(&path).unwrap();
    for receipt in receipts {
        let request = note(&receipt.note_id);
        assert_eq!(db.append(Denied, request.clone(), 3), Err(Error::Denied));
        assert_eq!(db.append(Owner, request.clone(), 3).unwrap(), receipt);
        assert_eq!(
            db.append(
                Owner,
                AppendNote {
                    sources: vec![],
                    ..request
                },
                3
            ),
            Err(Error::OperationConflict)
        );
        let e = db.note(Owner, &receipt.note_id).unwrap().unwrap();
        assert_eq!(
            (e.actor.as_str(), e.at_ms, e.revision),
            ("local-owner", 2, 1)
        );
    }
    let stream = db.task_notes(Owner, "kitchen").unwrap();
    assert_eq!(stream.len(), 2);
    assert_ne!(stream[0].id, stream[1].id);
    let task = &db.rows(Owner, List::Next).unwrap()[0];
    assert_eq!((task.note_count, task.revision), (2, 1));
    db.update(
        Owner,
        Update {
            operation_id: "rename".into(),
            task_id: "kitchen".into(),
            edit: Edit::RenameTask {
                expected: "Kitchen window".into(),
                title: "Window frame".into(),
            },
        },
        3,
    )
    .unwrap();
    assert_eq!(db.search_notes(Owner, "FRAME").unwrap().len(), 2);
    assert_eq!(db.search_notes(Owner, "p. 8").unwrap().len(), 2);
    db.update(
        Owner,
        Update {
            operation_id: "done".into(),
            task_id: "kitchen".into(),
            edit: Edit::CompleteTask { result: None },
        },
        4,
    )
    .unwrap();
    db.append(Owner, note("clearance"), 5).unwrap();
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
    assert_eq!(db.rows(Owner, List::History).unwrap()[0].note_count, 3);
    assert_eq!(db.task_notes(Owner, "kitchen").unwrap()[0].id, "clearance");
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn standalone_notes_and_failed_appends_leave_tasks_alone() {
    let path = std::env::temp_dir().join(format!("gtd-notes-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    let input = AppendNote {
        task_id: None,
        ..note("depth")
    };
    assert_eq!(db.append(Owner, note("depth"), 1), Err(Error::Missing));
    assert_eq!(
        db.append(
            Owner,
            AppendNote {
                body: "  ".into(),
                ..input.clone()
            },
            1
        ),
        Err(Error::Invalid)
    );
    let probe = rusqlite::Connection::open(&path).unwrap();
    probe.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT,'interrupt'); END;").unwrap();
    assert!(matches!(
        db.append(Owner, input.clone(), 1),
        Err(Error::Storage(_))
    ));
    assert_eq!(
        probe
            .query_row("SELECT COUNT(*) FROM changes", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    probe.execute_batch("DROP TRIGGER interrupt").unwrap();
    db.append(Owner, input.clone(), 2).unwrap();
    assert_eq!(
        db.append(
            Owner,
            AppendNote {
                operation_id: "new".into(),
                ..input.clone()
            },
            3
        ),
        Err(Error::NoteExists)
    );
    assert_eq!(
        db.append(Owner, note("depth"), 4),
        Err(Error::OperationConflict)
    );
    assert_eq!(db.note(Denied, "depth"), Err(Error::Denied));
    assert_eq!(db.search_notes(Denied, ""), Err(Error::Denied));
    assert_eq!(db.task_notes(Denied, "kitchen"), Err(Error::Denied));
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
    let found = db.search_notes(Owner, "SKETCH").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].sources, input.sources);
    assert!(found[0].task_id.is_none());
    drop((db, probe));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn corrections_preserve_reference_attribution_and_sources_and_detect_races() {
    for parent in [None, Some("kitchen".to_string())] {
        let mut db = Library::open(":memory:").unwrap();
        capture(&mut db);
        let original = AppendNote {
            task_id: parent,
            ..note("depth")
        };
        let first = db.append(Owner, original.clone(), 2).unwrap();
        let fix = gtd_core::CorrectNote {
            operation_id: "fix".into(),
            note_id: "depth".into(),
            revision: 1,
            body: "82 cm".into(),
        };
        assert_eq!(db.correct(Denied, fix.clone(), 3), Err(Error::Denied));
        let receipt = db.correct(Owner, fix.clone(), 3).unwrap();
        assert_eq!(receipt.revision, 2);
        assert_eq!(db.correct(Owner, fix.clone(), 4).unwrap(), receipt);
        assert_eq!(
            db.correct(
                Owner,
                gtd_core::CorrectNote {
                    body: "other".into(),
                    ..fix.clone()
                },
                4
            ),
            Err(Error::OperationConflict)
        );
        assert_eq!(
            db.correct(
                Owner,
                gtd_core::CorrectNote {
                    operation_id: "race".into(),
                    ..fix
                },
                4
            ),
            Err(Error::NoteConflict {
                current: "82 cm".into(),
                revision: 2
            })
        );
        assert_eq!(db.append(Owner, original.clone(), 5).unwrap(), first);
        assert!(db.search_notes(Owner, "Measure depth").unwrap().is_empty());
        let note = db.note(Owner, "depth").unwrap().unwrap();
        assert_eq!(note.sources, original.sources);
        assert_eq!(note.at_ms, 2);
        assert_eq!(note.actor, "local-owner");
        assert_eq!(db.search_notes(Owner, "82").unwrap(), [note]);
    }
}

#[test]
fn correcting_a_result_updates_history_and_preserves_unseen_versions() {
    let mut db = Library::open(":memory:").unwrap();
    capture(&mut db);
    db.update(
        Agent,
        Update {
            operation_id: "finish".into(),
            task_id: "kitchen".into(),
            edit: Edit::CompleteTask {
                result: Some(gtd_core::CompletionResult {
                    revision: 1,
                    next: true,
                    body: "\n80 cm  \n".into(),
                }),
            },
        },
        2,
    )
    .unwrap();
    for (actor, revision, body) in [(Agent, 1, "81 cm"), (Owner, 2, "82 cm")] {
        db.correct(
            actor,
            gtd_core::CorrectNote {
                operation_id: format!("fix-{revision}"),
                note_id: "result:finish".into(),
                revision,
                body: body.into(),
            },
            revision + 2,
        )
        .unwrap();
    }
    let history = db.rows(Owner, List::History).unwrap();
    assert_eq!(history[0].result.as_deref(), Some("82 cm"));
    assert_eq!(history[0].note_count, 1);
    let events = db.unseen(Owner).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].body.as_deref(), Some("80 cm"));
    assert_eq!(events[1].body.as_deref(), Some("81 cm"));
}

#[test]
fn saves_trim_blank_edges_without_changing_indentation_or_internal_spacing() {
    let mut db = Library::open(":memory:").unwrap();
    capture(&mut db);
    let request = AppendNote {
        body: "\r\n \t\r\n  Width  \n\n\t82 cm\u{a0}\t\r\n".into(),
        ..note("width")
    };
    let receipt = db.append(Agent, request.clone(), 2).unwrap();
    let expected = "  Width  \n\n\t82 cm";
    assert_eq!(db.note(Owner, "width").unwrap().unwrap().body, expected);
    assert_eq!(db.unseen(Owner).unwrap()[0].body.as_deref(), Some(expected));
    assert_eq!(db.append(Agent, request, 3).unwrap(), receipt);

    db.correct(
        Agent,
        gtd_core::CorrectNote {
            operation_id: "fix".into(),
            note_id: "width".into(),
            revision: 1,
            body: format!("\n{expected}  \n"),
        },
        4,
    )
    .unwrap();
    assert_eq!(db.task_notes(Owner, "kitchen").unwrap()[0].body, expected);
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);

    db.append(
        Owner,
        AppendNote {
            task_id: None,
            body: "\n\nNote  \t".into(),
            ..note("standalone")
        },
        5,
    )
    .unwrap();
    assert_eq!(db.note(Owner, "standalone").unwrap().unwrap().body, "Note");
}
