use gtd_core::{
    Access::*, CaptureTask, CreateProject, Error, Library, Location, ProjectEventKind::*, TaskWrite,
};

#[test]
fn event_batches_only_identify_new_items_visible_in_the_open_project() {
    let mut db = Library::open(":memory:").unwrap();
    let scope = ProjectReader("kitchen");
    assert_eq!(db.project_event_head(scope), Err(Error::Denied));
    for id in ["private", "kitchen"] {
        db.create_project(
            Owner,
            CreateProject {
                id: id.into(),
                name: id.into(),
                area_id: None,
                operation_id: format!("create-{id}"),
            },
            1,
        )
        .unwrap();
    }
    let start = db.project_event_head(scope).unwrap();
    for index in 0..34 {
        let project = if index == 1 { "private" } else { "kitchen" };
        db.write_task(
            Owner,
            None,
            TaskWrite::Capture {
                input: CaptureTask {
                    task_id: format!("task-{index}"),
                    operation_id: format!("op-{index}"),
                    title: "Private text".into(),
                    next: false,
                },
                location: Location::Project(project.into()),
                reminder: None,
                assignment: None,
            },
            1000,
        )
        .unwrap();
    }
    let batch = db.project_events(scope, Capture, start).unwrap();
    assert_eq!(batch.len(), 32);
    assert!(
        batch
            .iter()
            .all(|e| e.task_id != "task-1" && e.source_id == e.task_id)
    );
    assert_eq!(batch[0].timestamp, "1970-01-01T00:00:01.000Z");
    let more = db
        .project_events(scope, Capture, batch.last().unwrap().sequence)
        .unwrap();
    assert_eq!(more.len(), 1);
    assert_eq!(more[0].task_id, "task-33");
    assert!(db.project_events(scope, Note, start).unwrap().is_empty());
    assert!(db.project_events(scope, Mention, start).unwrap().is_empty());
    assert!(db.project_events(Denied, Capture, start).is_err());
    assert!(db.unseen(Owner).unwrap().is_empty());
}
