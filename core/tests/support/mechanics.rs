use super::{headless::NOW, pairing};
use gtd_core::{
    Access::{Agent, Owner, ProjectReader},
    Admission, AppendNote, CaptureTask, CommandStatus, CorrectNote, CreateProject, Edit, Error,
    Interactive, Library, LibraryWrite, List, Location, ReviewCommand, ReviewDecision, TaskWrite,
    Update,
    replication::{SyncHealth, SyncProgress},
};
use std::path::Path;

const GRANTS: [(&str, bool); 2] = [("owner", true), ("project", false)];
const DAY: i64 = 86_400_000;
const REVIEW: &str = "review.db";
const DUE: &str = "2028-02-29";

fn capture(id: &str) -> TaskWrite {
    TaskWrite::Capture {
        input: CaptureTask {
            operation_id: format!("save-{id}"),
            task_id: id.into(),
            title: id.into(),
            next: false,
        },
        location: Location::Project("p".into()),
        assignment: None,
        reminder: None,
    }
}

fn note(id: &str, parent: Option<&str>) -> TaskWrite {
    TaskWrite::Append(AppendNote {
        operation_id: format!("append-{id}"),
        note_id: id.into(),
        task_id: parent.map(str::to_owned),
        body: format!("Original {id}"),
        sources: vec![],
    })
}

fn batch() -> Vec<TaskWrite> {
    vec![
        TaskWrite::Update(Update {
            operation_id: "rename".into(),
            task_id: "plan".into(),
            edit: Edit::RenameTask {
                expected: "plan".into(),
                title: "Garden".into(),
            },
        }),
        TaskWrite::Update(Update {
            operation_id: "schedule".into(),
            task_id: "plan".into(),
            edit: Edit::SetReminderDay {
                expected_version: 0,
                day: DUE.into(),
            },
        }),
        note("progress", Some("plan")),
        TaskWrite::Correct(CorrectNote {
            operation_id: "correct".into(),
            note_id: "progress".into(),
            revision: 1,
            body: "Measured patio".into(),
        }),
    ]
}

fn review(op: &str, command: ReviewCommand) -> LibraryWrite {
    LibraryWrite::review(None, op.into(), command, || 0)
}

fn seed(path: &Path) -> Library {
    let mut db = Library::open(path).unwrap();
    db.execute(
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
    db.execute_tasks(
        Owner,
        vec![capture("plan"), capture("idle"), note("private", None)],
        NOW,
    )
    .unwrap();
    db
}

fn queue_batch(db: &mut Library, whole: bool) {
    assert_eq!(db.note(Owner, "private").unwrap().is_some(), whole);
    if !whole {
        let prepare = review("start", ReviewCommand::PrepareRediscover);
        assert_eq!(db.execute(Owner, prepare, NOW), Err(Error::Denied));
        assert_eq!(db.command_status(Owner, "start").unwrap(), None);
    }
    for access in [Agent, ProjectReader("p")] {
        assert_eq!(db.execute_tasks(access, batch(), NOW), Err(Error::Denied));
    }
    let mut invalid = batch();
    invalid.push(note("progress", Some("idle")));
    assert_eq!(
        db.execute_tasks(Owner, invalid, NOW),
        Err(Error::OperationConflict)
    );
    for item in batch() {
        assert_eq!(db.command_status(Owner, item.operation_id()).unwrap(), None);
    }
    assert_eq!(db.detail(Owner, "plan").unwrap().unwrap().title, "plan");
    assert!(db.note(Owner, "progress").unwrap().is_none());
    let writes = batch();
    let count = writes.len();
    let results = db.execute_tasks(Owner, writes, NOW).unwrap();
    assert_eq!(results.len(), count);
    assert!(results.iter().all(|result| *result == Admission::Pending));
}

fn rollback(path: &Path) {
    let mut db = seed(path);
    let probe = rusqlite::Connection::open(path).unwrap();
    probe
        .execute_batch(
            "CREATE TRIGGER fail_last BEFORE UPDATE OF body ON notes
         BEGIN SELECT RAISE(ABORT, 'blocked correction'); END;",
        )
        .unwrap();
    assert!(matches!(db.execute_tasks(Owner, batch(), NOW),
        Err(Error::Storage(reason)) if reason.contains("blocked correction")));
    probe.execute_batch("DROP TRIGGER fail_last").unwrap();
}

fn retry_after_rollback(path: &Path) {
    let mut db = Library::open_current(path).unwrap();
    let original = db.detail(Owner, "plan").unwrap().unwrap();
    assert_eq!(original.title, "plan");
    assert_eq!(original.reminder_local, None);
    assert_eq!(original.note_count, 0);
    for item in batch() {
        assert_eq!(db.command_status(Owner, item.operation_id()).unwrap(), None);
    }
    let receipts = db.execute_tasks(Owner, batch(), NOW).unwrap();
    assert_eq!(db.execute_tasks(Owner, batch(), NOW + 1).unwrap(), receipts);
    check_batch(&db, true);
}

fn refuse_stale(db: &mut Library) {
    let rename = TaskWrite::Update(Update {
        operation_id: "stale-title".into(),
        task_id: "plan".into(),
        edit: Edit::RenameTask {
            expected: "plan".into(),
            title: "Discard".into(),
        },
    });
    let clear = TaskWrite::Update(Update {
        operation_id: "stale-clear".into(),
        task_id: "plan".into(),
        edit: Edit::SetReminder {
            expected_version: 0,
            at_ms: None,
        },
    });
    let correction = TaskWrite::Correct(CorrectNote {
        operation_id: "stale-note".into(),
        note_id: "progress".into(),
        revision: 1,
        body: "Discard".into(),
    });
    for (write, error) in [
        (rename, Error::TitleConflict("Garden".into())),
        (clear, Error::Stale),
        (
            correction,
            Error::NoteConflict {
                current: "Measured patio".into(),
                revision: 2,
            },
        ),
    ] {
        let id = write.operation_id().to_owned();
        assert_eq!(db.execute(Owner, write.into(), NOW + 2), Err(error));
        assert_eq!(db.command_status(Owner, &id).unwrap(), None);
    }
}

pub fn queue(root: &Path) {
    rollback(&root.join("batch.db"));
    let mut db = seed(&root.join(REVIEW));
    db.execute(
        Owner,
        review("start", ReviewCommand::PrepareRediscover),
        NOW,
    )
    .unwrap();
    let item = db.rediscover(Owner, NOW).unwrap().remove(0).items[1].clone();
    let pick = review(
        "pick",
        ReviewCommand::DecideReviewItem(item.clone(), ReviewDecision::SendToNext),
    );
    let receipt = db.execute(Owner, pick.clone(), NOW).unwrap();
    assert_eq!(db.execute(Owner, pick, NOW).unwrap(), receipt);
    assert_eq!(db.rows(Owner, List::Next).unwrap()[0].id, item.task_id);

    for (scope, whole) in GRANTS {
        let mut main = seed(&root.join(format!("{scope}-main.db")));
        let mut phone = Library::open(root.join(format!("{scope}-phone.db"))).unwrap();
        pairing::pair(&mut main, &mut phone, whole);
        queue_batch(&mut phone, whole);
    }
}

fn check_batch(db: &Library, whole: bool) {
    let task = db.detail(Owner, "plan").unwrap().unwrap();
    assert_eq!(task.title, "Garden");
    assert_eq!(task.reminder_local.as_deref(), Some(DUE));
    let notes = db.task_notes(Owner, "plan").unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].body, "Measured patio");
    assert_eq!(notes[0].revision, 2);
    assert_eq!(notes[0].actor, "local-owner");
    assert_eq!(notes[0].task_title.as_deref(), Some("Garden"));
    assert_eq!(db.search_notes(Owner, "patio").unwrap(), notes);
    assert_eq!(db.note(Owner, "private").unwrap().is_some(), whole);
}

fn sync(main: &mut Library, phone: &mut Library, now: i64) {
    let mut pass = phone.replication_state().unwrap().start_pass();
    let progress = pass
        .run(phone, 32, |d| main.replication_request("peer", d, now))
        .unwrap();
    assert!(
        matches!(progress, SyncProgress::Complete(_)),
        "{progress:?}"
    );
    assert_eq!(progress.health(), SyncHealth::Synced, "{progress:?}");
}

pub fn reconcile(root: &Path) {
    retry_after_rollback(&root.join("batch.db"));
    let mut db = Library::open_current(root.join(REVIEW)).unwrap();
    let window = db.rediscover(Owner, NOW).unwrap().remove(0);
    assert_eq!(window.picks.len(), 1);
    assert_eq!(window.picks[0].operation_id, "pick");
    db.execute(
        Owner,
        review("return", ReviewCommand::ReturnReviewPick("pick".into())),
        NOW,
    )
    .unwrap();

    for (scope, whole) in GRANTS {
        let mut main = Library::open_current(root.join(format!("{scope}-main.db"))).unwrap();
        let mut phone = Library::open_current(root.join(format!("{scope}-phone.db"))).unwrap();
        phone.restart_replication().unwrap();
        check_batch(&phone, whole);
        assert!(main.note(Owner, "progress").unwrap().is_none());
        for item in batch() {
            assert_eq!(
                phone.command_status(Owner, item.operation_id()).unwrap(),
                Some(CommandStatus::Pending)
            );
        }
        sync(&mut main, &mut phone, NOW + 1);
        refuse_stale(&mut main);
        check_batch(&main, true);
        let deadline = NOW + 14 * DAY;
        assert_eq!(phone.run_maintenance(Owner, deadline, 10).unwrap(), 0);
        assert_eq!(
            main.run_maintenance(Agent, deadline, 10),
            Err(Error::Denied)
        );
        assert_eq!(main.run_maintenance(Owner, deadline - 1, 10).unwrap(), 0);
        assert_eq!(main.run_maintenance(Owner, deadline, 10).unwrap(), 1);
        assert_eq!(main.run_maintenance(Owner, deadline, 10).unwrap(), 0);
        sync(&mut main, &mut phone, deadline);
    }
}

pub fn verify(root: &Path) {
    check_batch(&Library::open_current(root.join("batch.db")).unwrap(), true);
    let db = Library::open_current(root.join(REVIEW)).unwrap();
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    let window = db.rediscover(Owner, NOW).unwrap().remove(0);
    assert!(window.picks.is_empty());
    assert_eq!(window.items.len(), 2);
    for scope in ["project", "owner"] {
        for role in ["main", "phone"] {
            let db = Library::open_current(root.join(format!("{scope}-{role}.db"))).unwrap();
            check_batch(&db, role == "main" || scope == "owner");
            assert!(db.detail(Owner, "idle").unwrap().unwrap().maybe_later);
            assert!(!db.detail(Owner, "plan").unwrap().unwrap().maybe_later);
            let midnight = db.local_reminder_ms("2028-02-29 00:00").unwrap();
            let rows = db.rows(Owner, List::All).unwrap();
            assert_eq!(
                gtd_core::reminders(rows.iter(), midnight - 1)
                    .upcoming
                    .len(),
                1
            );
            assert_eq!(gtd_core::reminders(rows.iter(), midnight).surfaced.len(), 1);
            if role == "phone" {
                for item in batch() {
                    assert_eq!(
                        db.command_status(Owner, item.operation_id()).unwrap(),
                        Some(CommandStatus::Confirmed)
                    );
                }
            }
        }
    }
}
