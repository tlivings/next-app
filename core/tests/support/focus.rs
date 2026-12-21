use gtd_core::{
    Access::Owner, AppendNote, CaptureTask, CreateArea, CreateProject, Library, Location, Update,
};

pub fn seed(db: &mut Library) {
    let mut sequence = 0;
    let mut id = || {
        sequence += 1;
        format!("focus-{sequence}")
    };
    for name in ["Home", "Work"] {
        db.create_area(
            Owner,
            CreateArea {
                operation_id: id(),
                id: name.into(),
                name: name.into(),
            },
            1,
        )
        .unwrap();
    }
    db.create_project(
        Owner,
        CreateProject {
            operation_id: id(),
            id: "Kitchen".into(),
            name: "Kitchen".into(),
            area_id: Some("Home".into()),
        },
        2,
    )
    .unwrap();
    for (name, target) in [
        ("Tea", Location::Unfiled),
        ("Window", Location::Project("Kitchen".into())),
        ("Tiles", Location::Project("Kitchen".into())),
        ("Brief", Location::Area("Work".into())),
    ] {
        db.capture_in(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: name.into(),
                title: name.into(),
                next: true,
            },
            target,
            3,
        )
        .unwrap();
        db.append(
            Owner,
            AppendNote {
                note_id: id(),
                operation_id: id(),
                body: name.into(),
                task_id: Some(name.into()),
                sources: vec![],
            },
            4,
        )
        .unwrap();
    }
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Brief".into(),
            edit: gtd_core::Edit::CompleteTask { result: None },
        },
        5,
    )
    .unwrap();
}
