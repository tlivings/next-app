use gtd_core::{Access::Owner, CaptureTask, Edit, Library, Location, Reminder, Update};

const DAY_MS: i64 = 86_400_000;

fn main() -> Result<(), gtd_core::Error> {
    let path = std::env::args_os()
        .nth(1)
        .expect("provide a new library path");
    assert!(!std::path::Path::new(&path).exists());
    let mut db = Library::open(path)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    for (id, title, days, next, reminder) in [
        ("measure", "Measure the study windows", 4, true, None),
        ("shelves", "Sketch a shelf layout", 15, false, None),
        (
            "order",
            "Check the lumber order",
            15,
            false,
            Some(Reminder::At(now + DAY_MS)),
        ),
        ("finish", "Choose a finish", 15, true, None),
    ] {
        db.capture_with_reminder(
            Owner,
            CaptureTask {
                operation_id: format!("create-{id}"),
                task_id: id.into(),
                title: title.into(),
                next,
            },
            Location::Unfiled,
            reminder,
            now - days * DAY_MS,
        )?;
    }
    db.update(
        Owner,
        Update {
            operation_id: "rename-finish".into(),
            task_id: "finish".into(),
            edit: Edit::RenameTask {
                expected: "Choose a finish".into(),
                title: "Compare oak finishes".into(),
            },
        },
        now,
    )?;
    Ok(())
}
