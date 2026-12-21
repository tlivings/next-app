#[path = "parity/editing.rs"]
mod editing;
#[path = "support/focus.rs"]
mod focus;
#[path = "support/headless.rs"]
mod headless;
#[path = "support/mechanics.rs"]
mod mechanics;
#[path = "support/pair.rs"]
mod pairing;
#[path = "parity/replicas.rs"]
mod replicas;

use gtd_core::{
    Access::{Agent, Owner, ProjectReader},
    Admission::{Accepted, Pending},
    task_view::Filter,
    *,
};
use headless::{Client, NOW};
use std::{fs, path::PathBuf};

struct Installation(PathBuf);

impl Installation {
    fn new() -> Self {
        let nonce: [u8; 16] = ring::rand::generate(&ring::rand::SystemRandom::new())
            .unwrap()
            .expose();
        let root =
            std::env::temp_dir().join(format!("gtd-parity-{:032x}", u128::from_be_bytes(nonce)));
        fs::create_dir(&root).unwrap();
        let db = Self(root);
        Library::open(db.path()).unwrap();
        db
    }

    fn path(&self) -> PathBuf {
        self.0.join("tasks.db")
    }

    fn read(&self) -> Library {
        Library::open_current(self.path()).unwrap()
    }

    fn launch(&self) -> Client<Library> {
        let mut db = self.read();
        if db.replica_status(Owner).unwrap().is_some() {
            db.restart_replication().unwrap();
        }
        Client::launch(db)
    }
}

impl Drop for Installation {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn ids<'a>(tasks: impl IntoIterator<Item = &'a Task>) -> Vec<&'a str> {
    tasks.into_iter().map(|t| t.id.as_str()).collect()
}

fn context(list: List, location: Location) -> Option<CaptureDefaults> {
    Some(CaptureDefaults::for_view(list, Some(&location), None, None, false).unwrap())
}

fn project() -> Location {
    Location::Project("p".into())
}

fn create_project(app: &mut impl Interactive, area_id: Option<String>) {
    app.execute(
        Owner,
        LibraryWrite::CreateProject(CreateProject {
            id: "p".into(),
            name: "Project".into(),
            operation_id: "create-p".into(),
            area_id,
        }),
        NOW,
    )
    .unwrap();
}

fn create_places(app: &mut impl Interactive) {
    for area in ["Home", "Work"] {
        app.execute(
            Owner,
            LibraryWrite::CreateArea(CreateArea {
                id: area.into(),
                name: area.into(),
                operation_id: format!("create-{area}"),
            }),
            NOW,
        )
        .unwrap();
    }
    create_project(app, Some("Work".into()));
}

#[test]
fn cap_01_contextual_and_quick_capture() {
    let host = Installation::new();
    let mut client = host.launch();
    create_places(&mut client.app);
    client.begin("Quote", context(List::All, project()));
    assert!(matches!(client.save("a"), Ok(Accepted { .. })));
    client.begin("Call", None);
    client.save("b").unwrap();
    let draft = client.begin("Shop", None);
    draft.edit(CaptureFields {
        location: Location::Area("Home".into()),
        ..draft.fields().clone()
    });
    client.save("c").unwrap();
    assert_eq!(client.begin("", None).fields(), &CaptureFields::default());
    drop(client);
    let db = host.read();
    let a = db.detail(Owner, "a").unwrap().unwrap();
    assert_eq!(a.location(), project());
    assert_eq!(a.area_id.as_deref(), Some("Work"));
    assert_eq!(
        db.detail(Owner, "b").unwrap().unwrap().location(),
        Location::Unfiled
    );
    assert_eq!(
        db.detail(Owner, "c").unwrap().unwrap().location(),
        Location::Area("Home".into())
    );
    assert_eq!(ids(&db.rows(ProjectReader("p"), List::All).unwrap()), ["a"]);
}

#[test]
fn cap_02_storage_failure_retry_and_cancel() {
    let host = Installation::new();
    let mut client = host.launch();
    client.begin("Call Sam", None);
    let mut blocker = rusqlite::Connection::open(host.path()).unwrap();
    let lock = blocker
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    assert!(matches!(client.save("sam"), Err(Error::Storage(_))));
    let mut retry = client.draft.clone().unwrap();
    assert_eq!(retry.fields().title, "Call Sam");
    assert_eq!(retry.attempt().unwrap().task_id, "sam");
    lock.rollback().unwrap();
    assert!(host.read().rows(Owner, List::All).unwrap().is_empty());

    let first = client.save("must-not-replace").unwrap();
    assert_eq!(
        client
            .app
            .submit_capture(Owner, &mut retry, NOW + 1)
            .unwrap(),
        first
    );
    client.begin("Discard", None);
    client.checkpoint();
    client.cancel();
    drop(client);
    let mut db = host.read();
    assert!(db.recover_capture(Owner).unwrap().is_none());
    assert_eq!(ids(&db.rows(Owner, List::All).unwrap()), ["sam"]);
}

#[test]
fn cap_03_filtered_next_and_reminders() {
    let host = Installation::new();
    let mut client = host.launch();
    create_places(&mut client.app);
    client.begin(
        "Call",
        CaptureDefaults::for_view(List::Next, None, None, Some("Work"), false),
    );
    client.save("call").unwrap();
    client.begin(
        "Quote",
        CaptureDefaults::for_view(List::Reminders, None, Some("p"), None, false),
    );
    client.save("quote").unwrap();
    client.begin("Unfiled", None);
    client.save("quick").unwrap();
    drop(client);

    let db = host.read();
    let next = db.rows(Owner, List::Next).unwrap();
    assert_eq!(ids(&next), ["call"]);
    assert_eq!(next[0].location(), Location::Area("Work".into()));
    let reminders = db.rows(Owner, List::Reminders).unwrap();
    assert_eq!(ids(&reminders), ["quote"]);
    assert_eq!(reminders[0].location(), project());
    assert_eq!(reminders[0].reminder_day, Some(db.local_date(NOW).unwrap()));
    assert_eq!(
        db.detail(Owner, "quick").unwrap().unwrap().location(),
        Location::Unfiled
    );
}

#[test]
fn cap_04_closed_project_requires_explicit_retargeting() {
    let host = Installation::new();
    let mut client = host.launch();
    create_project(&mut client.app, None);
    client.begin("Measure", context(List::All, project()));
    host.read()
        .execute(
            Owner,
            LibraryWrite::CloseProject(CloseProject {
                operation_id: "close".into(),
                project_id: "p".into(),
            }),
            NOW,
        )
        .unwrap();
    assert_eq!(client.save("original"), Err(Error::ProjectClosed));
    drop(client);
    assert!(host.read().rows(Owner, List::All).unwrap().is_empty());
    let mut client = host.launch();
    let draft = client.draft.as_mut().unwrap();
    assert_eq!(draft.fields().location, project());
    assert_eq!(draft.fields().title, "Measure");
    draft.edit(CaptureFields {
        title: draft.fields().title.clone(),
        ..Default::default()
    });
    client.save("retargeted").unwrap();
    drop(client);
    let rows = host.read().rows(Owner, List::All).unwrap();
    assert_eq!(ids(&rows), ["retargeted"]);
    assert_eq!(rows[0].location(), Location::Unfiled);
}

#[test]
fn cap_05_interrupted_entry_resumes_without_submitting() {
    let host = Installation::new();
    let mut client = host.launch();
    create_project(&mut client.app, None);
    let draft = client.begin("Order glass", None);
    let fields = CaptureFields {
        location: project(),
        assignee: "Sam".into(),
        local_reminder: Some("2030-04-08 12:30".into()),
        ..draft.fields().clone()
    };
    draft.edit(fields.clone());
    client.checkpoint();
    drop(client);
    let mut client = host.launch();
    assert_eq!(
        client
            .begin("", context(List::Next, Location::Unfiled))
            .fields(),
        &fields
    );
    assert!(host.read().rows(Owner, List::All).unwrap().is_empty());
    client.save("glass").unwrap();
    client.begin("Discard", context(List::Next, project()));
    client.checkpoint();
    drop(client);
    let mut client = host.launch();
    let resumed = client.begin("", None).fields();
    assert!(resumed.next && resumed.contextual);
    assert_eq!(resumed.location, project());
    client.cancel();
    drop(client);
    let mut db = host.read();
    assert!(db.recover_capture(Owner).unwrap().is_none());
    let rows = db.rows(Owner, List::All).unwrap();
    assert_eq!(ids(&rows), ["glass"]);
    assert_eq!(rows[0].title, "Order glass");
    assert_eq!(rows[0].assigned_to.as_deref(), Some("Sam"));
    assert_eq!(
        rows[0].reminder_ms,
        Some(db.local_reminder_ms("2030-04-08 12:30").unwrap())
    );
    assert_eq!(rows[0].location(), project());
    assert!(!rows[0].next);
}

#[test]
fn view_01_focused_listing_is_passive() {
    let host = Installation::new();
    focus::seed(&mut host.read());
    let before = host.read().activity(Owner, "", None, None, 50).unwrap();
    let client = host.launch();
    let snapshot = client.snapshot();
    let mut view = snapshot.view(List::All);
    assert_eq!(ids(view.visible()), ["Tiles", "Window", "Tea"]);
    view.focus = Some("Home");
    view.query = "wind";
    view.filters = &[Filter::Next(true), Filter::Notes(true)];
    assert_eq!(view.count(List::All), 2);
    assert_eq!(ids(view.selectable_tasks()), ["Window"]);
    view.focus = Some("Work");
    assert!(view.visible().next().is_none());
    drop(client);
    let db = host.read();
    assert_eq!(db.activity(Owner, "", None, None, 50).unwrap(), before);
    assert_eq!(
        ids(&db.rows(Owner, List::All).unwrap()),
        ["Tiles", "Window", "Tea"]
    );
}

#[test]
fn task_01_rename_search_and_toggle_next() {
    let host = Installation::new();
    let mut client = host.launch();
    for (id, title) in [("u", "Call"), ("other", "Buy tea")] {
        client.begin(title, None);
        client.save(id).unwrap();
    }
    let before = client.snapshot();
    let history = host.read().task_events(Owner, "u", None).unwrap();
    assert!(!history.is_empty());
    assert_eq!(ids(before.view(List::All).visible()), ["other", "u"]);
    assert!(matches!(
        client.rename("u", "rename", "Phone Sam"),
        Accepted { .. }
    ));
    assert_eq!(
        ids(&client.app.search_titles(Owner, "phone").unwrap()),
        ["u"]
    );
    assert_eq!(
        host.read().detail(Owner, "u").unwrap().unwrap().title,
        "Phone Sam"
    );
    let toggle = client
        .snapshot()
        .view(List::All)
        .action_target("u")
        .unwrap()
        .toggle_next();
    client.edit("u", "add", toggle).unwrap();
    assert_eq!(ids(&host.read().rows(Owner, List::Next).unwrap()), ["u"]);
    let detail = client.app.detail(Owner, "u").unwrap().unwrap();
    client.edit("u", "clear", detail.toggle_next()).unwrap();
    drop(client);
    let db = host.read();
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    assert_eq!(
        ids(&db.rows(Owner, List::All).unwrap()),
        ids(before.view(List::All).visible())
    );
    let events = db.task_events(Owner, "u", None).unwrap();
    assert!(events.ends_with(&history));
    assert_eq!(events.iter().filter(|e| e.kind == "RenameTask").count(), 1);
}

fn interrupted_save(host: &Installation, pending: bool) {
    let mut client = host.launch();
    client.begin("Call Sam", context(List::Next, project()));
    client.prepare("call");
    client.checkpoint();
    drop(client);

    let mut reader = host.read();
    assert_eq!(reader.recover_capture(Agent), Err(Error::Denied));
    assert_eq!(reader.checkpoint_capture(Agent, None), Err(Error::Denied));
    assert!(reader.rows(Owner, List::All).unwrap().is_empty());
    drop(reader);

    let mut client = host.launch();
    let mut attempt = client.draft.clone().unwrap();
    let first = client.save("must-not-replace").unwrap();
    assert_eq!(first == Pending, pending);
    assert_eq!(attempt.attempt().unwrap().operation_id, "save-call");
    assert_eq!(
        client
            .app
            .submit_capture(Owner, &mut attempt, NOW + 1)
            .unwrap(),
        first
    );
    // Recreate the checkpoint left by a crash between admission and cleanup.
    client
        .app
        .checkpoint_capture(Owner, Some(&attempt))
        .unwrap();
    drop(client);

    assert!(host.launch().draft.is_none());
    assert!(host.read().recover_capture(Owner).unwrap().is_none());
    let db = host.read();
    assert_eq!(ids(&db.rows(Owner, List::Next).unwrap()), ["call"]);
    assert_eq!(ids(&db.rows(Owner, List::All).unwrap()), ["call"]);
    let status = if pending {
        CommandStatus::Pending
    } else {
        CommandStatus::Confirmed
    };
    assert_eq!(db.command_status(Owner, "save-call").unwrap(), Some(status));
}

#[test]
fn cap_06_interrupted_local_save() {
    let host = Installation::new();
    create_project(&mut host.read(), None);
    interrupted_save(&host, false);
}

#[test]
fn offline_edits_review_and_maintenance_across_restarts() {
    let host = Installation::new();
    mechanics::queue(&host.0);
    mechanics::reconcile(&host.0);
    mechanics::verify(&host.0);
}
