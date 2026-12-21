use gtd_core::{Access::*, AppendNote, CaptureTask, Edit, Library, Update};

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
    db.capture(
        Owner,
        CaptureTask {
            operation_id: "create".into(),
            task_id: "order".into(),
            title: "Confirm tea order".into(),
            next: false,
        },
        now,
    )?;
    db.append(
        Owner,
        AppendNote {
            operation_id: "note".into(),
            note_id: "delivery".into(),
            task_id: Some("order".into()),
            body: "Ask about Saturday delivery.".into(),
            sources: vec![],
        },
        now,
    )?;
    db.update(
        Agent,
        Update {
            operation_id: "rename".into(),
            task_id: "order".into(),
            edit: Edit::RenameTask {
                expected: "Confirm tea order".into(),
                title: "Confirm jasmine tea order".into(),
            },
        },
        now,
    )?;
    db.update(
        Agent,
        Update {
            operation_id: "promote".into(),
            task_id: "order".into(),
            edit: Edit::SetNext(true),
        },
        now,
    )?;
    Ok(())
}
