use gtd_core::{Access::Owner, CaptureTask, CreateProject, Library, List, Location};
use std::process::Command;

#[test]
fn one_library_across_owner_and_agent_processes() {
    let path = std::env::temp_dir().join(format!("gtd-agent-{}.db", std::process::id()));
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_agent"))
            .env("GTD_DB", &path)
            .args(args)
            .output()
            .unwrap()
    };
    assert!(!run(&["project", "list"]).status.success());
    assert!(!path.exists());
    let mut db = Library::open(&path).unwrap();
    db.create_project(
        Owner,
        CreateProject {
            id: "project".into(),
            operation_id: "project".into(),
            name: "App".into(),
            area_id: None,
        },
        1,
    )
    .unwrap();
    for (id, location) in [
        ("selection", Location::Project("project".into())),
        ("unfiled", Location::Unfiled),
    ] {
        db.capture_in(
            Owner,
            CaptureTask {
                task_id: id.into(),
                operation_id: id.into(),
                title: id.into(),
                next: true,
            },
            location,
            2,
        )
        .unwrap();
    }
    db.manage(
        Owner,
        "default",
        gtd_core::Management::SetDefaultAssignment {
            target: Location::Project("project".into()),
            expected: None,
            assignment: Some("Codex".into()),
        },
        3,
    )
    .unwrap();
    let assigned = run(&["project", "assigned", "codex"]);
    assert!(assigned.status.success());
    let matches = String::from_utf8(assigned.stdout).unwrap();
    assert!(matches.contains("selection") && !matches.contains("unfiled"));
    assert!(
        !String::from_utf8(run(&["project", "assigned", "Sam"]).stdout)
            .unwrap()
            .contains("selection")
    );
    let list = run(&["project", "list"]);
    let text = String::from_utf8(list.stdout).unwrap();
    assert!(text.contains("selection") && !text.contains("unfiled"));
    assert!(
        !run(&["project", "note", "unfiled", "foreign", "Wrong task"])
            .status
            .success()
    );
    assert!(
        !run(&[
            "project",
            "complete",
            "unfiled",
            "foreign",
            "1",
            "true",
            "Wrong task"
        ])
        .status
        .success()
    );
    let note = [
        "project",
        "note",
        "selection",
        "progress",
        "Checked keyboard",
    ];
    assert!(run(&note).status.success());
    assert!(run(&note).status.success());
    assert_eq!(db.task_notes(Owner, "selection").unwrap().len(), 1);
    assert!(
        !run(&[
            "project",
            "complete",
            "selection",
            "finish",
            "99",
            "true",
            "Done"
        ])
        .status
        .success()
    );
    let results = run(&["project", "search", "keyb"]);
    assert!(results.status.success());
    assert!(
        String::from_utf8(results.stdout)
            .unwrap()
            .contains("Checked keyboard")
    );
    assert!(run(&["project", "search", "unfiled"]).stdout.is_empty());
    let done = [
        "project",
        "complete",
        "selection",
        "finish",
        "1",
        "true",
        "Done",
    ];
    assert!(run(&done).status.success());
    assert!(run(&done).status.success());
    let history = db.rows(Owner, List::History).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].result.as_deref(), Some("Done"));
    let notes = db.task_notes(Owner, "selection").unwrap();
    assert_eq!(notes.len(), 2);
    assert!(notes.iter().all(|note| note.actor == "local-agent"));
    assert_eq!(db.unseen(Owner).unwrap().len(), 2);
    assert!(run(&["project", "show", "selection"]).status.success());
    let capture = ["project", "capture", "review", "true", "Build Rediscover"];
    assert!(run(&capture).status.success());
    assert!(run(&capture).status.success());
    assert!(
        !run(&["missing", "capture", "bad", "false", "No project"])
            .status
            .success()
    );
    let rows = db
        .rows(gtd_core::Access::ProjectReader("project"), List::Next)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Build Rediscover");
    assert_eq!(rows[0].actor, "local-agent");
    let renamed = run(&[
        "project",
        "rename",
        "agent-review",
        "change",
        "Build Rediscover",
        "Ship Review",
    ]);
    assert!(renamed.status.success());
    let output = String::from_utf8(renamed.stdout).unwrap();
    assert!(output.contains("Ship Review"));
    let offers = run(&["project", "offers", "agent-review"]);
    assert!(output.ends_with(&String::from_utf8(offers.stdout).unwrap()));
    assert_eq!(
        db.detail(Owner, "agent-review").unwrap().unwrap().title,
        "Ship Review"
    );
    drop(db);
    std::fs::remove_file(path).unwrap();
}
