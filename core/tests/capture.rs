use gtd_core::{Access::*, CaptureTask, Error, Library};
use rusqlite::Connection;

fn sample() -> CaptureTask {
    CaptureTask {
        operation_id: "op".into(),
        task_id: "sam".into(),
        title: "Call Sam".into(),
        next: true,
    }
}

#[test]
fn lost_reply_replays_once_and_access_precedes_recovery() {
    let path = std::env::temp_dir().join(format!("gtd-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    let receipt = db.capture(Owner, sample(), 100).unwrap();
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.capture(Denied, sample(), 200), Err(Error::Denied));
    assert_eq!(db.detail(Denied, "sam"), Err(Error::Denied));
    assert_eq!(db.rows(Denied, gtd_core::List::All), Err(Error::Denied));
    assert_eq!(db.capture(Owner, sample(), 200).unwrap(), receipt);
    assert_eq!(receipt.sequence, 1);
    assert_eq!(receipt.command, sample());
    for changed in [
        CaptureTask {
            title: "Call Ana".into(),
            ..sample()
        },
        CaptureTask {
            next: false,
            ..sample()
        },
        CaptureTask {
            task_id: "different".into(),
            ..sample()
        },
    ] {
        assert_eq!(
            db.capture(Owner, changed, 200),
            Err(Error::OperationConflict)
        );
    }
    assert_eq!(
        db.capture(
            Owner,
            CaptureTask {
                operation_id: "other".into(),
                ..sample()
            },
            200
        ),
        Err(Error::TaskExists)
    );
    let ordinary = CaptureTask {
        operation_id: "two".into(),
        task_id: "tea".into(),
        title: "Buy tea".into(),
        next: false,
    };
    assert_eq!(db.capture(Owner, ordinary, 100).unwrap().sequence, 2);
    let sam = db.detail(Owner, "sam").unwrap().unwrap();
    assert_eq!(
        (&*sam.title, &*sam.actor, sam.created_ms, sam.revision),
        ("Call Sam", "local-owner", 100, 1)
    );
    let all = db.rows(Owner, gtd_core::List::All).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].id, "tea");
    assert_eq!(all[1], sam);
    assert_eq!(db.rows(Owner, gtd_core::List::Next).unwrap(), [sam]);
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn interrupted_receipt_rolls_back_task_and_allows_retry() {
    let path = std::env::temp_dir().join(format!("gtd-fault-{}.db", std::process::id()));
    let mut db = Library::open(&path).unwrap();
    assert_eq!(
        db.capture(
            Owner,
            CaptureTask {
                title: "  ".into(),
                ..sample()
            },
            100
        ),
        Err(Error::Invalid)
    );
    let probe = Connection::open(&path).unwrap();
    probe.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON changes BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    assert!(matches!(
        db.capture(Owner, sample(), 100),
        Err(Error::Storage(_))
    ));
    drop(db);
    let mut db = Library::open(&path).unwrap();
    assert_eq!(db.detail(Owner, "sam").unwrap(), None);
    assert!(db.rows(Owner, gtd_core::List::All).unwrap().is_empty());
    probe.execute_batch("DROP TRIGGER interrupt").unwrap();
    assert_eq!(db.capture(Owner, sample(), 100).unwrap().sequence, 1);
    drop((probe, db));
    std::fs::remove_file(path).unwrap();
}
