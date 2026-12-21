#[path = "ios_engine/activity.rs"]
mod activity;
#[path = "../tests/support/headless.rs"]
mod headless;
#[path = "../tests/support/mechanics.rs"]
mod mechanics;
#[path = "../tests/support/pair.rs"]
mod pairing;

use gtd_core::{
    Access::{Agent, Owner},
    Admission, CaptureDefaults, CloseProject, CommandStatus, CreateArea, CreateProject, Error,
    Interactive, Library, LibraryWrite, List, Location, TaskWrite,
};
use headless::{Client, NOW};
use rusqlite::{Connection, TransactionBehavior};
use std::{env, fs, panic, path::Path};

fn schema_checks(root: &Path) {
    let path = root.join("legacy.db");
    let old = Connection::open(&path).unwrap();
    old.execute_batch("CREATE TABLE tasks(title TEXT); INSERT INTO tasks VALUES('Legacy'); PRAGMA user_version=35;").unwrap();
    drop(old);
    assert!(matches!(Library::open(&path), Err(Error::OlderSchema)));

    let future = root.join("future.db");
    Connection::open(&future)
        .unwrap()
        .execute_batch("PRAGMA user_version=999")
        .unwrap();
    assert!(matches!(Library::open(&future), Err(Error::NewerSchema)));
}

fn capture(client: &mut Client<Library>) {
    client
        .app
        .execute(
            Owner,
            LibraryWrite::CreateArea(CreateArea {
                id: "work".into(),
                name: "Work".into(),
                operation_id: "area".into(),
            }),
            NOW,
        )
        .unwrap();
    client.begin("Call Sam", None);
    let saved = client
        .save_outcome("sam")
        .unwrap()
        .project(|| client.app.detail(Owner, "sam"));
    assert_eq!(saved.operation_id, "save-sam");
    assert!(matches!(saved.admission, Admission::Accepted { .. }));
    assert!(matches!(saved.changes, gtd_core::Changes::Records { tasks, .. } if tasks == ["sam"]));
    assert_eq!(
        saved.projection.unwrap().unwrap().unwrap().title,
        "Call Sam"
    );
    let context = CaptureDefaults::for_view(List::Next, None, None, Some("work"), false);
    client.begin("Draft proposal", context);
    client.save("proposal").unwrap();
    assert!(matches!(
        client.rename("proposal", "rename", "Review proposal"),
        Admission::Accepted { .. }
    ));
    client.begin("Resume me", None);
    client.checkpoint();
}

fn verify_saved(db: &Library) {
    let all = db.rows(Owner, List::All).unwrap();
    assert_eq!(
        all.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["proposal", "sam"]
    );
    assert_eq!(all[1].location(), Location::Unfiled);
    assert_eq!(all[1].title, "Call Sam");
    let next = db.rows(Owner, List::Next).unwrap();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].id, "proposal");
    assert_eq!(next[0].location(), Location::Area("work".into()));
    assert_eq!(
        db.detail(Owner, "proposal").unwrap().unwrap().title,
        "Review proposal"
    );
    let hits = db.search(Owner, "proposal", None, None, 10).unwrap().hits;
    assert!(
        hits.iter()
            .any(|hit| hit.id == "proposal" && hit.title.as_deref() == Some("Review proposal"))
    );
    for operation in ["save-sam", "save-proposal", "rename"] {
        assert_eq!(
            db.command_status(Owner, operation).unwrap(),
            Some(CommandStatus::Confirmed)
        );
    }
}

fn check_focus(client: &Client<Library>, path: &Path) {
    let before = client.app.activity(Owner, "", None, None, 50).unwrap();
    let unseen = client.app.unseen(Owner).unwrap();
    let snapshot = client.snapshot();
    let mut view = snapshot.view(List::All);
    view.focus = Some("work");
    assert_eq!(
        view.visible().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["proposal"]
    );
    let db = Library::open_current(path).unwrap();
    assert_eq!(db.activity(Owner, "", None, None, 50).unwrap(), before);
    assert_eq!(db.unseen(Owner).unwrap(), unseen);
}

fn locked_save(client: &mut Client<Library>, path: &Path) {
    check_focus(client, path);
    verify_saved(&Library::open_current(path).unwrap());
    assert_eq!(client.draft.as_ref().unwrap().fields().title, "Resume me");
    assert_eq!(client.app.recover_capture(Agent), Err(Error::Denied));
    assert_eq!(
        client.app.checkpoint_capture(Agent, None),
        Err(Error::Denied)
    );
    let mut other = Connection::open(path).unwrap();
    let lock = other
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    assert!(matches!(client.save("resume"), Err(Error::Storage(_))));
    lock.rollback().unwrap();
    verify_saved(&Library::open_current(path).unwrap());
}

fn retry(client: &mut Client<Library>) {
    let mut same = client.draft.clone().unwrap();
    assert_eq!(same.attempt().unwrap().operation_id, "save-resume");
    let first = client.save("replacement").unwrap();
    assert_eq!(
        client
            .app
            .submit_capture(Owner, &mut same, NOW + 1)
            .unwrap(),
        first
    );

    client.begin("Committed before cleanup", None);
    client.prepare("commit");
    client.checkpoint();
    let input = client.draft.as_ref().unwrap().attempt().unwrap().clone();
    client
        .app
        .execute(
            Owner,
            TaskWrite::Capture {
                input,
                location: Location::Unfiled,
                assignment: None,
                reminder: None,
            }
            .into(),
            NOW,
        )
        .unwrap();
}

fn stale_destination(client: &mut Client<Library>, path: &Path) {
    assert!(client.draft.is_none());
    client
        .app
        .execute(
            Owner,
            LibraryWrite::CreateProject(CreateProject {
                id: "p".into(),
                name: "Project".into(),
                area_id: None,
                operation_id: "create".into(),
            }),
            NOW,
        )
        .unwrap();
    client.begin(
        "Keep draft",
        CaptureDefaults::for_view(List::All, None, Some("p"), None, false),
    );
    Library::open_current(path)
        .unwrap()
        .execute(
            Owner,
            LibraryWrite::CloseProject(CloseProject {
                project_id: "p".into(),
                operation_id: "close".into(),
            }),
            NOW,
        )
        .unwrap();
    assert_eq!(client.save("stale"), Err(Error::ProjectClosed));
}

fn run(root: &Path, phase: &str) {
    let path = root.join("tasks.db");
    let db = if phase == "capture" {
        fs::create_dir(root).unwrap();
        schema_checks(root);
        Library::open(&path).unwrap()
    } else {
        Library::open_current(&path).unwrap()
    };
    assert_eq!(db.replica_status(Owner).unwrap(), None);
    assert!(db.can_run_shared_jobs().unwrap());
    let mut client = Client::launch(db);
    match phase {
        "capture" => capture(&mut client),
        "locked" => locked_save(&mut client, &path),
        "retry" => retry(&mut client),
        "stale" => stale_destination(&mut client, &path),
        "cancel" => {
            let fields = client.draft.as_ref().unwrap().fields();
            assert_eq!(fields.title, "Keep draft");
            assert_eq!(fields.location, Location::Project("p".into()));
            client.cancel();
        }
        "verify" => {
            assert!(client.draft.is_none());
            let db = Library::open_current(&path).unwrap();
            for id in ["resume", "commit"] {
                assert_eq!(
                    db.command_status(Owner, &format!("save-{id}")).unwrap(),
                    Some(CommandStatus::Confirmed)
                );
                assert_eq!(db.task_events(Owner, id, None).unwrap().len(), 1);
            }
            assert_eq!(client.snapshot().view(List::All).visible().len(), 4);
        }
        _ => panic!("unknown phase"),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn next_engine_check() {
    let Ok(phase) = env::var("NEXT_PHASE") else {
        return;
    };
    let root = diagnostic_root();
    let library = root.join("library");
    match phase.as_str() {
        "queue" => mechanics::queue(&library),
        "reconcile" => mechanics::reconcile(&library),
        "reopen" => mechanics::verify(&library),
        _ => run(&library, &phase),
    }
    fs::write(
        root.join(format!("{phase}.ok")),
        std::process::id().to_string(),
    )
    .unwrap();
}

fn diagnostic_root() -> std::path::PathBuf {
    let root = Path::new(&env::var_os("HOME").unwrap())
        .join("Library/Application Support")
        .join(env::var("NEXT_RUN").unwrap());
    fs::create_dir_all(&root).unwrap();
    let failure = root.join("failure.txt");
    panic::set_hook(Box::new(move |info| {
        fs::write(&failure, info.to_string()).unwrap();
    }));
    root
}

#[unsafe(no_mangle)]
unsafe extern "C" fn next_platform_step(directory: *const std::ffi::c_char, step: i32) {
    let directory = unsafe { std::ffi::CStr::from_ptr(directory) };
    activity::check(Path::new(directory.to_str().unwrap()), step);
}
