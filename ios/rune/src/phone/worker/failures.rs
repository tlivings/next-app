//! Only linked in the disposable simulator test bundle.
use super::*;
use gtd_core::{Access::Agent, CloseProject};
use rusqlite::Connection;
use std::{fs::OpenOptions, io::Write, time::Instant};

pub(super) fn measure<T>(path: &str, label: &str, action: impl FnOnce() -> T) -> T {
    if std::env::var("NEXT_FAULT").as_deref() != Ok("performance") {
        return action();
    }
    let start = Instant::now();
    let value = action();
    let milliseconds = start.elapsed().as_secs_f64() * 1000.;
    let trace = std::path::Path::new(path).with_file_name("worker-performance.tsv");
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(trace)
        .unwrap();
    writeln!(file, "{label}\t{milliseconds:.3}").unwrap();
    value
}

pub(super) fn seed(db: &mut Library) -> Result<(), Error> {
    let fixture = std::env::var("NEXT_FAULT");
    let review_fixture = fixture.as_deref() == Ok("review-performance");
    if review_fixture || fixture.as_deref() == Ok("performance-seed") {
        let start = now() - 1000;
        for number in 1..=320 {
            let key = format!("performance-task-{number}");
            let title = if number == 320 {
                "Performance task 320 Qzx".into()
            } else {
                format!("Performance task {number:03}")
            };
            db.capture_in(
                Owner,
                gtd_core::CaptureTask {
                    operation_id: format!("performance-capture-{number}"),
                    task_id: key.clone(),
                    title,
                    next: !review_fixture,
                },
                Location::Unfiled,
                start + number,
            )?;
            if number <= 96 {
                db.append(
                    Owner,
                    gtd_core::AppendNote {
                        operation_id: format!("performance-append-{number}"),
                        note_id: format!("performance-note-{number}"),
                        task_id: Some(key),
                        body: format!("Fixture note {number:03} with a short piece of history."),
                        sources: vec![],
                    },
                    start + number,
                )?;
            }
        }
        return Ok(());
    }
    if fixture.as_deref() == Ok("capture-destinations") && db.projects(Owner)?.is_empty() {
        for (key, name) in [("home", "Home"), ("work", "Work")] {
            db.execute_outcome(
                Owner,
                LibraryWrite::CreateArea(CreateArea {
                    operation_id: id(),
                    id: key.into(),
                    name: name.into(),
                }),
                now(),
            )?;
        }
        for (key, name, area_id) in [
            ("atlas", "Atlas", None),
            ("studio", "Studio", Some("work".into())),
        ] {
            db.execute_outcome(
                Owner,
                LibraryWrite::CreateProject(CreateProject {
                    operation_id: id(),
                    id: key.into(),
                    name: name.into(),
                    area_id,
                }),
                now(),
            )?;
        }
    }
    if fixture.as_deref() == Ok("write-recovery") && db.detail(Owner, "batch-first")?.is_none() {
        let time = now();
        for (index, (key, title)) in [
            ("batch-last", "Batch B"),
            ("batch-first", "Batch A"),
            ("replace-reminder", "Replace a reminder"),
            ("clear-reminder", "Clear a reminder"),
        ]
        .into_iter()
        .enumerate()
        {
            db.capture_in(
                Owner,
                gtd_core::CaptureTask {
                    operation_id: id(),
                    task_id: key.into(),
                    title: title.into(),
                    next: false,
                },
                Location::Unfiled,
                time + index as i64,
            )?;
            if key.ends_with("-reminder") {
                set_day(db, key, "2035-06-10")?;
            }
        }
    }
    if fixture.as_deref() == Ok("navigation") {
        for n in 1..=45 {
            let mut draft = CaptureDraft::default();
            draft.edit(CaptureFields {
                title: format!("Row {n:02}"),
                next: true,
                ..Default::default()
            });
            draft.prepare(false, &[], id)?;
            db.capture_outcome(Owner, &mut draft, now())?;
        }
    }
    let detail = fixture.as_deref() == Ok("task-detail");
    if (detail || fixture.as_deref() == Ok("parity")) && db.projects(Owner)?.is_empty() {
        for (key, name) in [("work", "Work"), ("home", "Home")] {
            db.execute_outcome(
                Owner,
                LibraryWrite::CreateArea(CreateArea {
                    operation_id: id(),
                    id: key.into(),
                    name: name.into(),
                }),
                now(),
            )?;
        }
        db.execute_outcome(
            Owner,
            LibraryWrite::CreateProject(CreateProject {
                operation_id: id(),
                id: "team".into(),
                name: if detail { "Winter’s Veil Shopping" } else { "Team" }.into(),
                area_id: Some(if detail { "home" } else { "work" }.into()),
            }),
            now(),
        )?;
        let titles: &[&str] = if detail { &["Pick up supplies"] } else { &["D", "C", "B", "A"] };
        for &title in titles {
            let mut draft = CaptureDraft::default();
            draft.edit(CaptureFields {
                title: title.into(),
                next: detail,
                location: Location::Project("team".into()),
                ..Default::default()
            });
            draft.prepare(false, &[], id)?;
            db.capture_outcome(Owner, &mut draft, now())?;
        }
    }
    let long_thread = fixture.as_deref() == Ok("thread-seen");
    if (long_thread || fixture.as_deref() == Ok("attention")) && db.detail(Owner, "window")?.is_none() {
        let before = now() - 30 * 24 * 60 * 60 * 1000;
        for (key, name) in [("window", "Window"), ("door", "Door"), ("wall", "Wall")] {
            db.capture_in(
                Owner,
                gtd_core::CaptureTask {
                    operation_id: id(),
                    task_id: key.into(),
                    title: name.into(),
                    next: false,
                },
                Location::Unfiled,
                before,
            )?;
        }
        db.append(
            Owner,
            gtd_core::AppendNote {
                operation_id: id(),
                note_id: "older".into(),
                task_id: Some("window".into()),
                body: "Original note".into(),
                sources: vec![],
            },
            before,
        )?;
        if long_thread {
            for n in 1..=12 {
                db.append(Owner, gtd_core::AppendNote {
                    operation_id: id(),
                    note_id: format!("history-{n}"),
                    task_id: Some("window".into()),
                    body: format!("Earlier note {n}"),
                    sources: vec![],
                }, before + n)?;
            }
        }
        for (n, body) in ["First update", "Middle update", "Final update"]
            .into_iter()
            .enumerate()
        {
            db.append(
                Agent,
                gtd_core::AppendNote {
                    operation_id: id(),
                    note_id: format!("update-{n}"),
                    task_id: Some("window".into()),
                    body: body.into(),
                    sources: vec![],
                },
                before + n as i64 + 13,
            )?;
        }
        db.execute_outcome(
            Owner,
            LibraryWrite::CreateArea(CreateArea {
                operation_id: id(),
                id: "work".into(),
                name: "Work".into(),
            }),
            now(),
        )?;
        for (key, title) in [("desk", "Desk"), ("lamp", "Lamp")] {
            db.capture_in(
                Owner,
                gtd_core::CaptureTask {
                    operation_id: id(),
                    task_id: key.into(),
                    title: title.into(),
                    next: false,
                },
                Location::Area("work".into()),
                now(),
            )?;
            db.append(
                Agent,
                gtd_core::AppendNote {
                    operation_id: id(),
                    note_id: format!("{key}-update"),
                    task_id: Some(key.into()),
                    body: format!("{title} update"),
                    sources: vec![],
                },
                now(),
            )?;
        }
    }
    Ok(())
}

fn set_day(db: &mut Library, key: &str, day: &str) -> Result<(), Error> {
    let task = db.detail(Owner, key)?.ok_or(Error::Missing)?;
    db.execute_outcome(
        Owner,
        TaskWrite::Update(gtd_core::Update {
            operation_id: id(),
            task_id: key.into(),
            edit: gtd_core::Edit::SetReminderDay {
                expected_version: task.reminder_version,
                day: day.into(),
            },
        })
        .into(),
        now(),
    )
    .map(|_| ())
}

pub(super) fn before_reminder(path: &str, write: &gtd_core::Update) -> Result<(), Error> {
    if std::env::var("NEXT_FAULT").as_deref() == Ok("write-recovery")
        && matches!(
            write.task_id.as_str(),
            "clear-reminder" | "replace-reminder"
        )
    {
        let mut other = Library::open_current(path)?;
        let task = other.detail(Owner, &write.task_id)?.ok_or(Error::Missing)?;
        if task.reminder_day.as_deref() == Some("2035-06-10") {
            set_day(&mut other, &write.task_id, "2035-06-11")?;
        }
    }
    Ok(())
}

pub(super) fn batch(path: &str, db: &mut Library, commands: Vec<TaskWrite>) -> Result<(), Error> {
    let marker = std::path::Path::new(path).with_file_name("rolled-back-batch.json");
    if std::env::var("NEXT_FAULT").as_deref() != Ok("write-recovery") || marker.exists() {
        return db.execute_batch(Owner, commands, now()).map(|_| ());
    }
    let [TaskWrite::Update(first), TaskWrite::Update(last)] = commands.as_slice() else {
        panic!("Expected the disposable two-task assignment");
    };
    assert_eq!(
        (&*first.task_id, &*last.task_id),
        ("batch-first", "batch-last")
    );
    let operations = [first.operation_id.clone(), last.operation_id.clone()];
    let other = Connection::open(path)?;
    other.execute_batch(
        "
        CREATE TRIGGER reject_last_assignment BEFORE INSERT ON changes
        WHEN NEW.kind = 'SetAssignment' AND NEW.task_id = 'batch-last'
        BEGIN SELECT RAISE(ABORT, 'fixture rejected the final assignment'); END;
    ",
    )?;
    let result = db.execute_batch(Owner, commands, now());
    other.execute_batch("DROP TRIGGER reject_last_assignment")?;
    assert!(
        matches!(&result, Err(Error::Storage(message)) if message.contains("fixture rejected the final assignment"))
    );
    let effects: i64 = other.query_row(
        "SELECT count(*) FROM changes WHERE operation_id IN (?1, ?2)",
        [&operations[0], &operations[1]],
        |row| row.get(0),
    )?;
    let assignments: i64 = other.query_row(
        "SELECT count(*) FROM tasks WHERE id IN ('batch-first','batch-last') AND assignment IS NOT NULL",
        [], |row| row.get(0),
    )?;
    assert_eq!((effects, assignments), (0, 0));
    std::fs::write(marker, serde_json::to_vec(&operations).unwrap())
        .map_err(|error| Error::Storage(error.to_string()))?;
    result.map(|_| ())
}

pub(super) fn before_write(path: &str, write: &LibraryWrite) -> Result<(), Error> {
    let fixture = std::env::var("NEXT_FAULT");
    if fixture.as_deref() == Ok("attention")
        && let LibraryWrite::Task {
            write: TaskWrite::Correct(note),
            ..
        } = write
        && note.note_id == "older"
        && note.revision == 1
    {
        Library::open_current(path)?.correct(
            Owner,
            gtd_core::CorrectNote {
                operation_id: id(),
                note_id: note.note_id.clone(),
                revision: note.revision,
                body: "Version from another writer".into(),
            },
            now(),
        )?;
    }
    if fixture.as_deref() == Ok("parity")
        && let LibraryWrite::Task {
            write: TaskWrite::Delete(gtd_core::Deletion::Task(delete)),
            ..
        } = write
        && delete.notes.is_empty()
    {
        let mut other = Library::open_current(path)?;
        if other
            .detail(Owner, &delete.task_id)?
            .is_some_and(|task| task.title == "Delete sample" && task.note_count == 0)
        {
            other.append(
                Owner,
                gtd_core::AppendNote {
                    operation_id: id(),
                    note_id: "during-preview".into(),
                    task_id: Some(delete.task_id.clone()),
                    body: "Saved while the preview was open".into(),
                    sources: vec![],
                },
                now(),
            )?;
        }
    }
    Ok(())
}

#[cfg(not(target_env = "sim"))]
compile_error!("Failure fixtures are simulator-only");

pub(super) fn before_save(
    path: &str,
    db: &mut Library,
    draft: &CaptureDraft,
) -> Option<Connection> {
    assert!(matches!(db.recover_capture(Agent), Err(Error::Denied)));
    assert!(matches!(
        db.checkpoint_capture(Agent, None),
        Err(Error::Denied)
    ));
    match std::env::var("NEXT_FAULT").as_deref() {
        Ok("locked") => {
            let lock = Connection::open(path).unwrap();
            lock.execute_batch("BEGIN IMMEDIATE").unwrap();
            Some(lock)
        }
        Ok("closed") => {
            if let Location::Project(project) = &draft.fields().location {
                Library::open_current(path)
                    .unwrap()
                    .execute_outcome(
                        Owner,
                        LibraryWrite::CloseProject(CloseProject {
                            operation_id: id(),
                            project_id: project.clone(),
                        }),
                        now(),
                    )
                    .unwrap();
            }
            None
        }
        Ok("cleanup") => {
            let recovered = db.recover_capture(Owner).unwrap().unwrap();
            assert_eq!(recovered.attempt(), draft.attempt());
            None
        }
        _ => None,
    }
}

pub(super) fn after_save(db: &mut Library, draft: &CaptureDraft) {
    if std::env::var("NEXT_FAULT").as_deref() == Ok("cleanup") {
        // Recreate a crash between SQLite commit and removing the prepared sidecar.
        db.checkpoint_capture(Owner, Some(draft)).unwrap();
    }
}
