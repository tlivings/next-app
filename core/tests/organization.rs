use gtd_core::{Access::*, *};

fn area() -> CreateArea {
    CreateArea {
        operation_id: "add-home".into(),
        id: "home".into(),
        name: " Home ".into(),
    }
}

#[test]
fn area_is_a_filter_and_retries_preserve_identity() {
    let mut db = Library::open(":memory:").unwrap();
    assert_eq!(db.create_area(Denied, area(), 1), Err(Error::Denied));
    let seq = db.create_area(Owner, area(), 1).unwrap();
    assert_eq!(db.create_area(Owner, area(), 2), Ok(seq));
    assert_eq!(
        db.create_area(Agent, area(), 2),
        Err(Error::OperationConflict)
    );
    assert_eq!(
        db.create_area(
            Owner,
            CreateArea {
                name: "Work".into(),
                ..area()
            },
            2
        ),
        Err(Error::OperationConflict)
    );
    assert_eq!(
        db.create_area(
            Owner,
            CreateArea {
                id: "other".into(),
                operation_id: "dup".into(),
                name: "HOME".into()
            },
            2
        ),
        Err(Error::NameTaken)
    );
    assert_eq!(db.areas(Denied), Err(Error::Denied));
    assert_eq!(
        db.areas(Owner).unwrap(),
        [Area {
            assignment: None,
            id: "home".into(),
            name: "Home".into(),
            count: 0
        }]
    );
}

fn project() -> CreateProject {
    CreateProject {
        operation_id: "add-kitchen".into(),
        id: "kitchen".into(),
        name: "Kitchen".into(),
        area_id: Some("home".into()),
    }
}
fn capture(name: &str, next: bool) -> CaptureTask {
    CaptureTask {
        operation_id: name.into(),
        task_id: name.into(),
        title: name.into(),
        next,
    }
}

#[test]
fn projects_inherit_area_and_group_next_without_hiding_unfiled() {
    let mut db = Library::open(":memory:").unwrap();
    assert_eq!(db.create_project(Owner, project(), 1), Err(Error::Missing));
    db.create_area(Owner, area(), 2).unwrap();
    let seq = db.create_project(Owner, project(), 3).unwrap();
    assert_eq!(db.create_project(Owner, project(), 4), Ok(seq));
    db.create_project(
        Owner,
        CreateProject {
            operation_id: "garden".into(),
            id: "garden".into(),
            name: "Garden".into(),
            area_id: None,
        },
        4,
    )
    .unwrap();
    let kitchen = Location::Project("kitchen".into());
    db.capture_in(Owner, capture("Measure", true), kitchen.clone(), 5)
        .unwrap();
    db.capture_in(Owner, capture("Order", false), kitchen, 6)
        .unwrap();
    assert_eq!(
        db.capture(Owner, capture("Order", false), 7),
        Err(Error::OperationConflict)
    );
    db.capture(Owner, capture("Loose", true), 8).unwrap();
    let projects = db.projects(Owner).unwrap();
    assert_eq!(projects[0].area_id, None);
    assert_eq!((projects[1].count, projects[1].next_count), (2, 1));
    let all = db.rows(Owner, List::All).unwrap();
    let next = db.rows(Owner, List::Next).unwrap();
    assert_eq!(all[0].location(), Location::Unfiled);
    assert_eq!(
        projects[1]
            .sections(&all, &next)
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["Measure", "Order"]
    );
    assert_eq!(db.areas(Owner).unwrap()[0].count, 2);
}

fn relocate(op: &str, expected: Location, destination: Location) -> Update {
    Update {
        operation_id: op.into(),
        task_id: "Measure".into(),
        edit: Edit::MoveTask {
            expected,
            destination,
        },
    }
}

#[test]
fn move_revokes_old_project_reads_without_losing_notes_or_next() {
    let mut db = Library::open(":memory:").unwrap();
    db.create_area(Owner, area(), 1).unwrap();
    db.create_project(Owner, project(), 2).unwrap();
    let kitchen = Location::Project("kitchen".into());
    let reader = ProjectReader("kitchen");
    db.capture_in(Owner, capture("Measure", true), kitchen.clone(), 3)
        .unwrap();
    db.append(
        Owner,
        AppendNote {
            operation_id: "note".into(),
            note_id: "depth".into(),
            task_id: Some("Measure".into()),
            body: "42 cm".into(),
            sources: vec![],
        },
        4,
    )
    .unwrap();
    assert_eq!(db.search_notes(reader, "42").unwrap().len(), 1);
    assert_eq!(db.search_titles(reader, "Measure").unwrap().len(), 1);
    let move_task = relocate("move", kitchen.clone(), Location::Area("home".into()));
    assert_eq!(db.update(reader, move_task.clone(), 5), Err(Error::Denied));
    assert_eq!(
        db.update(
            Owner,
            relocate("bad", kitchen.clone(), Location::Project("missing".into())),
            5
        ),
        Err(Error::Missing)
    );
    let receipt = db.update(Owner, move_task.clone(), 5).unwrap();
    assert_eq!(db.projects(reader).unwrap()[0].count, 0);
    assert_eq!(db.areas(Owner).unwrap()[0].count, 1);
    assert!(db.rows(reader, List::Next).unwrap().is_empty());
    assert!(db.detail(reader, "Measure").unwrap().is_none());
    assert!(db.note(reader, "depth").unwrap().is_none());
    assert!(db.search_titles(reader, "Measure").unwrap().is_empty());
    assert!(db.task_notes(reader, "Measure").unwrap().is_empty());
    assert!(db.search_notes(reader, "42").unwrap().is_empty());
    assert_eq!(
        db.update(Owner, relocate("stale", kitchen, Location::Unfiled), 6),
        Err(Error::Stale)
    );
    db.update(
        Owner,
        relocate("clear", Location::Area("home".into()), Location::Unfiled),
        7,
    )
    .unwrap();
    assert_eq!(db.update(Owner, move_task, 8).unwrap(), receipt);
    let next = db.rows(Owner, List::Next).unwrap();
    assert_eq!(next[0].location(), Location::Unfiled);
    assert_eq!(next[0].note_count, 1);
    assert_eq!(db.areas(Owner).unwrap()[0].count, 0);
}

#[test]
fn project_transfer_switches_inherited_area_and_keeps_history_context() {
    let mut db = Library::open(":memory:").unwrap();
    db.create_area(Owner, area(), 1).unwrap();
    db.create_project(Owner, project(), 2).unwrap();
    db.create_project(
        Owner,
        CreateProject {
            operation_id: "new".into(),
            id: "garden".into(),
            name: "Garden".into(),
            area_id: None,
        },
        3,
    )
    .unwrap();
    let from = Location::Project("kitchen".into());
    let to = Location::Project("garden".into());
    db.capture_in(Owner, capture("Measure", true), from.clone(), 4)
        .unwrap();
    db.update(Owner, relocate("transfer", from, to.clone()), 5)
        .unwrap();
    assert_eq!(db.areas(Owner).unwrap()[0].count, 0);
    assert_eq!(db.projects(Owner).unwrap()[0].next_count, 1);
    assert!(
        db.detail(ProjectReader("kitchen"), "Measure")
            .unwrap()
            .is_none()
    );
    db.update(
        Owner,
        Update {
            task_id: "Measure".into(),
            operation_id: "complete".into(),
            edit: Edit::CompleteTask { result: None },
        },
        6,
    )
    .unwrap();
    assert_eq!(db.projects(Owner).unwrap()[0].count, 0);
    assert_eq!(
        db.rows(ProjectReader("garden"), List::History).unwrap()[0].location(),
        to
    );
    assert_eq!(
        db.update(Owner, relocate("late", to, Location::Unfiled), 7),
        Err(Error::Completed)
    );
}

#[test]
fn project_area_changes_follow_inherited_tasks_and_replay_safely() {
    let mut db = Library::open(":memory:").unwrap();
    db.create_area(Owner, area(), 1).unwrap();
    db.create_area(
        Owner,
        CreateArea {
            operation_id: "add-work".into(),
            id: "work".into(),
            name: "Work".into(),
        },
        1,
    )
    .unwrap();
    db.create_project(Owner, project(), 2).unwrap();
    let kitchen = Location::Project("kitchen".into());
    db.capture_in(Owner, capture("Measure", true), kitchen.clone(), 3)
        .unwrap();
    let cmd = SetProjectArea {
        operation_id: "move".into(),
        project_id: "kitchen".into(),
        expected: Some("home".into()),
        destination: Some("work".into()),
    };
    assert_eq!(
        db.set_project_area(ProjectReader("kitchen"), cmd.clone(), 4),
        Err(Error::Denied)
    );
    let seq = db.set_project_area(Owner, cmd.clone(), 4).unwrap();
    assert_eq!(
        db.areas(Owner)
            .unwrap()
            .iter()
            .map(|a| a.count)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        db.rows(Owner, List::Next).unwrap()[0].area_id.as_deref(),
        Some("work")
    );
    assert_eq!(
        db.set_project_area(
            Owner,
            SetProjectArea {
                operation_id: "race".into(),
                ..cmd.clone()
            },
            5
        ),
        Err(Error::Stale)
    );
    db.set_project_area(
        Owner,
        SetProjectArea {
            operation_id: "clear".into(),
            expected: cmd.destination.clone(),
            destination: None,
            ..cmd.clone()
        },
        6,
    )
    .unwrap();
    assert_eq!(db.set_project_area(Owner, cmd, 7), Ok(seq));
    let task = db.detail(Owner, "Measure").unwrap().unwrap();
    assert_eq!(task.location(), kitchen);
    assert_eq!(task.area_id, None);
}

#[test]
fn project_completion_is_explicit_replayable_and_preserves_results() {
    let path = std::env::temp_dir().join(format!("gtd-close-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    db.create_area(Owner, area(), 1).unwrap();
    db.create_project(Owner, project(), 2).unwrap();
    let kitchen = Location::Project("kitchen".into());
    let reader = ProjectReader("kitchen");
    let close = CloseProject {
        operation_id: "close".into(),
        project_id: "kitchen".into(),
    };
    let mut other = Library::open(&path).unwrap();
    other
        .capture_in(Owner, capture("Measure", true), kitchen.clone(), 3)
        .unwrap();
    assert_eq!(
        db.close_project(reader, close.clone(), 4),
        Err(Error::Denied)
    );
    assert_eq!(
        db.close_project(Owner, close.clone(), 4),
        Err(Error::OpenTasks)
    );
    assert_eq!(db.rows(Owner, List::Next).unwrap().len(), 1);
    other
        .append(
            Owner,
            AppendNote {
                operation_id: "note".into(),
                note_id: "depth".into(),
                task_id: Some("Measure".into()),
                body: "42 cm".into(),
                sources: vec![],
            },
            5,
        )
        .unwrap();
    other
        .update(
            Owner,
            Update {
                operation_id: "done".into(),
                task_id: "Measure".into(),
                edit: Edit::CompleteTask { result: None },
            },
            6,
        )
        .unwrap();
    assert_eq!(db.projects(Owner).unwrap()[0].count, 0);
    assert!(db.completed_projects(Owner).unwrap().is_empty());
    let seq = db.close_project(Owner, close.clone(), 7).unwrap();
    assert_eq!(
        other.capture_in(Owner, capture("Late", false), kitchen.clone(), 8),
        Err(Error::ProjectClosed)
    );
    drop((db, other));
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.close_project(Owner, close.clone(), 9), Ok(seq));
    assert_eq!(
        db.close_project(Agent, close.clone(), 9),
        Err(Error::OperationConflict)
    );
    assert_eq!(
        db.close_project(
            Owner,
            CloseProject {
                operation_id: "again".into(),
                ..close
            },
            9
        ),
        Err(Error::Completed)
    );
    assert!(db.projects(Owner).unwrap().is_empty());
    assert!(
        db.completed_projects(ProjectReader("other"))
            .unwrap()
            .is_empty()
    );
    let history = db.completed_projects(reader).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].completed_ms, 7);
    assert_eq!(history[0].area_id.as_deref(), Some("home"));
    assert_eq!(
        db.rows(reader, List::History).unwrap()[0].location(),
        kitchen
    );
    assert_eq!(db.note(reader, "depth").unwrap().unwrap().body, "42 cm");
    assert_eq!(db.search_notes(reader, "42").unwrap().len(), 1);
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn area_changes_guard_the_preview_and_preserve_work_across_restart() {
    let path = std::env::temp_dir().join(format!("area-edit-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    db.create_area(Owner, area(), 1).unwrap();
    db.create_area(
        Owner,
        CreateArea {
            operation_id: "other".into(),
            id: "work".into(),
            name: "Work".into(),
        },
        1,
    )
    .unwrap();
    db.create_project(Owner, project(), 2).unwrap();
    db.capture_in(
        Owner,
        capture("Measure", true),
        Location::Project("kitchen".into()),
        3,
    )
    .unwrap();
    db.append(
        Owner,
        AppendNote {
            operation_id: "note".into(),
            note_id: "width".into(),
            task_id: Some("Measure".into()),
            body: "42 cm".into(),
            sources: vec![],
        },
        4,
    )
    .unwrap();
    db.update(
        Owner,
        Update {
            operation_id: "done".into(),
            task_id: "Measure".into(),
            edit: Edit::CompleteTask { result: None },
        },
        5,
    )
    .unwrap();
    db.close_project(
        Owner,
        CloseProject {
            operation_id: "close".into(),
            project_id: "kitchen".into(),
        },
        6,
    )
    .unwrap();
    let mut rename = ChangeArea {
        operation_id: "rename".into(),
        area_id: "home".into(),
        expected_name: "Home".into(),
        edit: AreaEdit::Rename("work".into()),
    };
    assert_eq!(
        db.change_area(Owner, rename.clone(), 7),
        Err(Error::NameTaken)
    );
    rename.edit = AreaEdit::Rename(" House ".into());
    let seq = db.change_area(Owner, rename.clone(), 7).unwrap();
    assert_eq!(db.areas(Owner).unwrap()[0].name, "House");
    let mut delete = ChangeArea {
        operation_id: "delete".into(),
        expected_name: "House".into(),
        edit: AreaEdit::Delete {
            projects: ["kitchen".into()].into(),
            tasks: ["Measure".into()].into(),
        },
        ..rename.clone()
    };
    db.capture_in(
        Owner,
        capture("Tea", true),
        Location::Area("home".into()),
        8,
    )
    .unwrap();
    assert_eq!(db.change_area(Owner, delete.clone(), 9), Err(Error::Stale));
    assert_eq!(
        db.completed_projects(Owner).unwrap()[0].area_id.as_deref(),
        Some("home")
    );
    if let AreaEdit::Delete { tasks, .. } = &mut delete.edit {
        tasks.insert("Tea".into());
    }
    assert_eq!(
        db.change_area(ProjectReader("kitchen"), delete.clone(), 9),
        Err(Error::Denied)
    );
    let removed = db.change_area(Owner, delete.clone(), 9).unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.change_area(Owner, rename, 10), Ok(seq));
    assert_eq!(db.change_area(Owner, delete.clone(), 10), Ok(removed));
    assert_eq!(
        db.change_area(
            Owner,
            ChangeArea {
                expected_name: "Work".into(),
                ..delete
            },
            10
        ),
        Err(Error::OperationConflict)
    );
    assert_eq!(db.areas(Owner).unwrap()[0].id, "work");
    assert_eq!(db.completed_projects(Owner).unwrap()[0].area_id, None);
    let history = db.rows(Owner, List::History).unwrap();
    assert_eq!(history[0].location(), Location::Project("kitchen".into()));
    assert_eq!(history[0].area_id, None);
    let notes = db.search_notes(Owner, "42").unwrap();
    assert_eq!(notes[0].area_id, None);
    let next = db.rows(Owner, List::Next).unwrap();
    assert_eq!(next[0].id, "Tea");
    assert_eq!(next[0].area_id, None);
    assert_eq!(
        db.create_area(
            Owner,
            CreateArea {
                operation_id: "reuse".into(),
                ..area()
            },
            11
        ),
        Err(Error::Stale)
    );
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn task_area_is_editable_only_until_the_project_supplies_one() {
    let mut db = Library::open(":memory:").unwrap();
    db.create_area(Owner, area(), 1).unwrap();
    db.create_area(
        Owner,
        CreateArea {
            operation_id: "add-work".into(),
            id: "work".into(),
            name: "Work".into(),
        },
        2,
    )
    .unwrap();
    db.create_project(
        Owner,
        CreateProject {
            area_id: None,
            ..project()
        },
        3,
    )
    .unwrap();
    let kitchen = Location::Project("kitchen".into());
    db.capture_in(Owner, capture("Tea", true), kitchen.clone(), 4)
        .unwrap();
    let edit = |op: &str, revision, area: Option<&str>| Update {
        operation_id: op.into(),
        task_id: "Tea".into(),
        edit: Edit::SetTaskArea {
            revision,
            area: area.map(str::to_owned),
        },
    };
    let set = edit("file", 1, Some("work"));
    let receipt = db.update(Owner, set.clone(), 5).unwrap();
    assert_eq!(
        db.update(Owner, edit("stale", 1, None), 6),
        Err(Error::Stale)
    );
    let task = db.detail(Owner, "Tea").unwrap().unwrap();
    assert_eq!(task.area_id.as_deref(), Some("work"));
    assert_eq!(task.location(), kitchen);
    let change = |op: &str, expected: Option<&str>, destination: Option<&str>| SetProjectArea {
        operation_id: op.into(),
        project_id: "kitchen".into(),
        expected: expected.map(str::to_owned),
        destination: destination.map(str::to_owned),
    };
    db.set_project_area(Owner, change("inherit", None, Some("home")), 7)
        .unwrap();
    assert_eq!(db.update(Owner, set, 8), Ok(receipt));
    for value in [None, Some("work")] {
        assert_eq!(
            db.update(Owner, edit("locked", task.revision, value), 9),
            Err(Error::Stale)
        );
    }
    assert_eq!(
        db.detail(Owner, "Tea").unwrap().unwrap().area_id.as_deref(),
        Some("home")
    );
    db.set_project_area(Owner, change("remove", Some("home"), None), 10)
        .unwrap();
    let task = &db.rows(Owner, List::Next).unwrap()[0];
    assert_eq!(task.area_id, None);
    assert_eq!(task.location(), kitchen);
}

#[test]
fn combined_capture_requires_an_open_project_without_an_inherited_area() {
    let mut db = Library::open(":memory:").unwrap();
    db.create_area(Owner, area(), 1).unwrap();
    db.create_project(Owner, project(), 2).unwrap();
    let combined = Location::ProjectWithArea {
        project: "kitchen".into(),
        area: "home".into(),
    };
    let input = capture("combined", false);
    assert_eq!(
        db.capture_in(Owner, input.clone(), combined.clone(), 3),
        Err(Error::Stale)
    );
    assert!(db.detail(Owner, "combined").unwrap().is_none());
    db.set_project_area(
        Owner,
        SetProjectArea {
            operation_id: "detach".into(),
            project_id: "kitchen".into(),
            expected: Some("home".into()),
            destination: None,
        },
        4,
    )
    .unwrap();
    assert_eq!(
        db.capture_in(Agent, input.clone(), combined.clone(), 5),
        Err(Error::Denied)
    );
    let receipt = db
        .capture_in(Owner, input.clone(), combined.clone(), 5)
        .unwrap();
    assert_eq!(
        db.capture_in(Owner, input.clone(), combined, 6),
        Ok(receipt)
    );
    assert_eq!(
        db.capture_in(Owner, input, Location::Project("kitchen".into()), 7),
        Err(Error::OperationConflict)
    );
}
