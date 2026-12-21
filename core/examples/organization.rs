use gtd_core::{Access::Owner, CaptureTask, CreateArea, CreateProject, Library, Location};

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
    const DAY_MS: i64 = 86_400_000;
    let created = now - 2 * DAY_MS;
    for (key, name) in [("home", "Home"), ("work", "Work")] {
        db.create_area(
            Owner,
            CreateArea {
                operation_id: format!("create-{key}"),
                id: key.into(),
                name: name.into(),
            },
            created,
        )?;
    }
    for (key, name, parent) in [
        ("kitchen", "Kitchen remodel", Some("home")),
        ("release", "Spring launch", Some("work")),
        ("rust", "Learn Rust", None),
    ] {
        db.create_project(
            Owner,
            CreateProject {
                operation_id: format!("create-{key}"),
                id: key.into(),
                name: name.into(),
                area_id: parent.map(String::from),
            },
            created,
        )?;
    }
    for (key, title, next, project) in [
        ("tiles", "Choose tile samples", false, Some("kitchen")),
        (
            "quote",
            "Compare installation quotes",
            false,
            Some("kitchen"),
        ),
        ("call", "Call the cabinet maker", true, Some("kitchen")),
        (
            "window",
            "Measure the kitchen window",
            true,
            Some("kitchen"),
        ),
        ("notes", "Draft release notes", false, Some("release")),
        ("tea", "Buy jasmine tea", false, None),
    ] {
        db.capture_in(
            Owner,
            CaptureTask {
                operation_id: format!("create-{key}"),
                task_id: key.into(),
                title: title.into(),
                next,
            },
            project
                .map(|id| Location::Project(id.into()))
                .unwrap_or_default(),
            created,
        )?;
    }
    for (key, title, age) in [
        ("hinges", "Check the hinge clearance", 2),
        ("shop", "Visit the tile showroom", 1),
    ] {
        db.capture_in(
            Owner,
            CaptureTask {
                operation_id: format!("create-{key}"),
                task_id: key.into(),
                title: title.into(),
                next: false,
            },
            Location::Project("kitchen".into()),
            created,
        )?;
        db.update(
            Owner,
            gtd_core::Update {
                operation_id: format!("done-{key}"),
                task_id: key.into(),
                edit: gtd_core::Edit::CompleteTask { result: None },
            },
            now - age * DAY_MS,
        )?;
    }
    Ok(())
}
