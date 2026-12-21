use gtd_core::{Access::*, Management::*, *};

fn setup() -> Library {
    let mut db = Library::open(":memory:").unwrap();
    db.create_area(
        Owner,
        CreateArea {
            id: "a".into(),
            name: "Home".into(),
            operation_id: "area".into(),
        },
        1,
    )
    .unwrap();
    db.create_project(
        Owner,
        CreateProject {
            id: "p".into(),
            name: "Kitchen".into(),
            area_id: Some("a".into()),
            operation_id: "project".into(),
        },
        2,
    )
    .unwrap();
    db
}

fn capture() -> CaptureTask {
    CaptureTask {
        task_id: "t".into(),
        title: "Window".into(),
        next: true,
        operation_id: "capture".into(),
    }
}

fn assign(revision: i64, name: Option<&str>) -> Update {
    Update {
        task_id: "t".into(),
        operation_id: format!("assign{revision}"),
        edit: Edit::SetAssignment {
            revision,
            assignment: name.map(str::to_owned),
        },
    }
}

#[test]
fn agents_cannot_be_defaults_or_bulk_targets() {
    let mut db = setup();
    db.save_participant(
        Owner,
        Participant {
            handle: "bot".into(),
            name: "Reviewer".into(),
            agent: true,
        },
    )
    .unwrap();
    for target in [Location::Project("p".into()), Location::Area("a".into())] {
        for name in ["@BOT", " bot "] {
            let change = SetDefaultAssignment {
                target: target.clone(),
                expected: None,
                assignment: Some(name.into()),
            };
            assert_eq!(db.manage(Owner, "forbidden", change, 3), Err(Error::Denied));
        }
    }
    db.capture_in(Owner, capture(), Location::Project("p".into()), 4)
        .unwrap();
    let mut second = capture();
    second.task_id = "other".into();
    second.operation_id = "second".into();
    db.capture_in(Owner, second, Location::Project("p".into()), 5)
        .unwrap();
    let mut other = assign(1, Some("@bot"));
    other.task_id = "other".into();
    other.operation_id = "other-assignment".into();
    let updates = vec![assign(1, Some("Sam")), other];
    assert_eq!(
        db.update_many(Owner, updates.clone(), 6),
        Err(Error::Denied)
    );
    assert!(matches!(
        db.execute_batch(
            Owner,
            updates.into_iter().map(TaskWrite::Update).collect(),
            6
        ),
        Err(Error::Denied)
    ));
    for id in ["t", "other"] {
        assert_eq!(db.detail(Owner, id).unwrap().unwrap().assigned_to, None);
    }
}

#[test]
fn defaults_follow_filing_and_explicit_clear_is_distinct_from_inherit() {
    let mut db = setup();
    let project = Location::Project("p".into());
    db.capture_in(Owner, capture(), project.clone(), 3).unwrap();
    let default = |target, name: &str| SetDefaultAssignment {
        target,
        expected: None,
        assignment: Some(name.into()),
    };
    let area = default(Location::Area("a".into()), "Sam");
    assert_eq!(db.manage(Agent, "sam", area.clone(), 4), Err(Error::Denied));
    db.manage(Owner, "sam", area, 4).unwrap();
    let task = |db: &Library| db.detail(ProjectReader("p"), "t").unwrap().unwrap();
    assert_eq!(task(&db).assigned_to.as_deref(), Some("Sam"));
    assert!(db.detail(ProjectReader("other"), "t").unwrap().is_none());
    db.manage(Owner, "codex", default(project.clone(), "codex"), 5)
        .unwrap();
    assert_eq!(task(&db).assigned_to.as_deref(), Some("codex"));
    assert_eq!(task(&db).assignment_source.as_deref(), Some("Project"));
    assert_eq!(task(&db).last_activity_ms, 3);
    let first = db.update(Agent, assign(1, Some("  Alex  ")), 6).unwrap();
    assert_eq!(task(&db).assigned_to.as_deref(), Some("Alex"));
    assert_eq!(db.unseen(Owner).unwrap()[0].detail.as_deref(), Some("Alex"));
    db.update(Owner, assign(2, Some("")), 7).unwrap();
    assert_eq!(task(&db).assigned_to, None);
    assert_eq!(
        db.update(Agent, assign(1, Some("  Alex  ")), 8).unwrap(),
        first
    );
    assert_eq!(
        db.update(Owner, assign(2, None), 8),
        Err(Error::OperationConflict)
    );
    let mut stale = assign(2, None);
    stale.operation_id = "stale".into();
    assert_eq!(db.update(Owner, stale, 8), Err(Error::Stale));
    db.update(Owner, assign(3, None), 9).unwrap();
    assert_eq!(task(&db).assigned_to.as_deref(), Some("codex"));
    db.update(
        Owner,
        Update {
            operation_id: "move".into(),
            task_id: "t".into(),
            edit: Edit::MoveTask {
                expected: project,
                destination: Location::Area("a".into()),
            },
        },
        10,
    )
    .unwrap();
    let moved = db.rows(Owner, List::Next).unwrap().pop().unwrap();
    assert_eq!(moved.assigned_to.as_deref(), Some("Sam"));
    assert!(db.rows(ProjectReader("p"), List::All).unwrap().is_empty());
}

#[test]
fn capture_replay_and_project_reopen_are_bound_to_the_reviewed_values() {
    let mut db = setup();
    let rename = RenameProject {
        project: "p".into(),
        expected: "Kitchen".into(),
        name: "Bathroom".into(),
    };
    let seq = db.manage(Owner, "rename", rename.clone(), 3).unwrap();
    assert_eq!(
        db.manage(Owner, "again", rename.clone(), 3),
        Err(Error::Stale)
    );
    assert_eq!(db.manage(Owner, "rename", rename, 4).unwrap(), seq);
    assert_eq!(
        db.search(Owner, "Bathroom", None, None, 10)
            .unwrap()
            .hits
            .len(),
        1
    );
    assert!(
        db.search(Owner, "Kitchen", None, None, 10)
            .unwrap()
            .hits
            .is_empty()
    );
    let close = |op: &str| CloseProject {
        project_id: "p".into(),
        operation_id: op.into(),
    };
    db.close_project(Owner, close("first"), 5).unwrap();
    let reopen = |op: &str| ReopenProject {
        project: "p".into(),
        completion: op.into(),
    };
    db.manage(Owner, "undo", reopen("first"), 6).unwrap();
    db.close_project(Owner, close("second"), 7).unwrap();
    assert_eq!(
        db.manage(Owner, "late", reopen("first"), 8),
        Err(Error::Stale)
    );
    db.manage(Owner, "undo", reopen("first"), 9).unwrap();
    assert!(db.projects(Owner).unwrap().is_empty());
    db.manage(Owner, "open", reopen("second"), 10).unwrap();
    let save = |db: &mut Library, name: &str| {
        db.capture_assigned(
            Owner,
            capture(),
            Location::Project("p".into()),
            Some(Reminder::At(100)),
            Some(name.into()),
            11,
        )
    };
    let saved = save(&mut db, "Alex").unwrap();
    assert_eq!(save(&mut db, "Alex").unwrap(), saved);
    assert_eq!(save(&mut db, "Sam"), Err(Error::OperationConflict));
    let t = db.detail(Owner, "t").unwrap().unwrap();
    assert_eq!(t.assigned_to.as_deref(), Some("Alex"));
    assert_eq!(t.reminder_ms, Some(100));
}

#[test]
fn delegated_updates_recheck_membership_before_replay_and_leave_review_to_owner() {
    let mut db = setup();
    let project = Location::Project("p".into());
    db.capture_in(Owner, capture(), project.clone(), 3).unwrap();
    let assigned = assign(1, Some("Codex"));
    let result = db.update_in_project("p", assigned.clone(), 4).unwrap();
    assert_eq!(db.update_in_project("p", assigned.clone(), 5), Ok(result));
    let unseen = db.unseen(Owner).unwrap();
    assert_eq!(unseen.len(), 1);
    let events = db.task_events(ProjectReader("p"), "t", None).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].actor, "local-agent");
    assert_eq!(
        db.task_events(ProjectReader("p"), "t", Some(events[0].sequence))
            .unwrap(),
        events[1..]
    );
    assert_eq!(db.unseen(Owner).unwrap(), unseen);
    assert_eq!(
        db.update_in_project(
            "p",
            Update {
                operation_id: "seen".into(),
                task_id: "t".into(),
                edit: Edit::AcknowledgeActivity {
                    through: events[0].sequence
                }
            },
            6
        ),
        Err(Error::Denied)
    );
    db.update(
        Owner,
        Update {
            operation_id: "move".into(),
            task_id: "t".into(),
            edit: Edit::MoveTask {
                expected: project,
                destination: Location::Unfiled,
            },
        },
        7,
    )
    .unwrap();
    assert!(
        db.task_events(ProjectReader("p"), "t", None)
            .unwrap()
            .is_empty()
    );
    assert_eq!(db.update_in_project("p", assigned, 8), Err(Error::Missing));
    assert_eq!(
        db.update_in_project("p", assign(3, Some("Other")), 9),
        Err(Error::Missing)
    );
    assert_eq!(
        db.detail(Owner, "t")
            .unwrap()
            .unwrap()
            .assigned_to
            .as_deref(),
        Some("Codex")
    );
}

#[test]
fn remembered_participants_and_exact_mentions_survive_renames_and_clear() {
    let mut db = setup();
    let mut input = capture();
    input.title = "Ask @Codex, not @codex2".into();
    db.capture_assigned(
        Owner,
        input.clone(),
        Location::Project("p".into()),
        None,
        Some("Codex".into()),
        3,
    )
    .unwrap();
    let search = |db: &Library, q: &str| db.search(Owner, q, None, None, 50).unwrap().hits;
    assert_eq!(search(&db, "@codex").len(), 1);
    assert_eq!(search(&db, "mentions:@codex").len(), 1);
    assert!(search(&db, "@code").is_empty());
    let mut person = db.participants(Owner).unwrap().pop().unwrap();
    assert_eq!(person.handle, "codex");
    person.name = "Code review".into();
    db.save_participant(Owner, person.clone()).unwrap();
    let task = db.detail(Owner, "t").unwrap().unwrap();
    assert_eq!(task.assignee_id.as_deref(), Some("codex"));
    assert_eq!(task.assigned_to.as_deref(), Some("Code review"));
    assert_eq!(task.revision, 1);
    db.update(Owner, assign(1, Some("")), 4).unwrap();
    assert!(search(&db, "assigned:@codex").is_empty());
    assert_eq!(db.participants(Owner).unwrap(), vec![person]);
    for (id, task_id, body) in [
        ("ask", Some("t"), "👋 @codex what do you think? @CODEX"),
        ("private", None, "@codex please check"),
        ("email", Some("t"), "sam@codex.org @codex-other @unknown"),
    ] {
        db.append(
            Owner,
            AppendNote {
                operation_id: format!("op-{id}"),
                note_id: id.into(),
                task_id: task_id.map(str::to_owned),
                body: body.into(),
                sources: vec![],
            },
            5,
        )
        .unwrap();
    }
    assert_eq!(search(&db, "mentions:@codex").len(), 3);
    assert_eq!(search(&db, "mentions:@codex think")[0].id, "ask");
    assert_eq!(
        db.search(ProjectReader("p"), "@codex", None, None, 50)
            .unwrap()
            .hits
            .len(),
        2
    );
    assert!(
        db.search(ProjectReader("other"), "@codex", None, None, 50)
            .unwrap()
            .hits
            .is_empty()
    );
    db.correct(
        Owner,
        CorrectNote {
            operation_id: "correct".into(),
            note_id: "ask".into(),
            revision: 1,
            body: "Resolved".into(),
        },
        6,
    )
    .unwrap();
    assert_eq!(search(&db, "mentions:@codex").len(), 2);
    assert_eq!(db.participants(ProjectReader("p")), Err(Error::Denied));
}

#[test]
fn inherited_assignment_freezes_link_and_display_at_completion() {
    let mut db = setup();
    db.manage(
        Owner,
        "default",
        SetDefaultAssignment {
            target: Location::Project("p".into()),
            expected: None,
            assignment: Some("Sam Miller".into()),
        },
        3,
    )
    .unwrap();
    db.capture_in(Owner, capture(), Location::Project("p".into()), 4)
        .unwrap();
    db.update(
        Owner,
        Update {
            operation_id: "finish".into(),
            task_id: "t".into(),
            edit: Edit::CompleteTask { result: None },
        },
        5,
    )
    .unwrap();
    db.save_participant(
        Owner,
        Participant {
            handle: "sam-miller".into(),
            name: "Sam Jones".into(),
            agent: false,
        },
    )
    .unwrap();
    let task = db.detail(Owner, "t").unwrap().unwrap();
    assert_eq!(task.assigned_to.as_deref(), Some("Sam Miller"));
    assert_eq!(task.assignee_id.as_deref(), Some("sam-miller"));
}
