use gtd_core::{Access::Owner, Error, Library};
use rusqlite::Connection;

#[test]
fn unsupported_libraries_are_refused_without_changes() {
    let path = std::env::temp_dir().join(format!("next-schema-{}.db", std::process::id()));
    for (version, expected) in [
        (0, Error::Invalid),
        (1, Error::OlderSchema),
        (35, Error::OlderSchema),
        (38, Error::NewerSchema),
    ] {
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE sentinel(value TEXT); INSERT INTO sentinel VALUES('keep');")
            .unwrap();
        db.pragma_update(None, "user_version", version).unwrap();
        drop(db);
        let before = std::fs::read(&path).unwrap();
        for result in [
            Library::open(&path).err(),
            Library::open_existing(&path).err(),
            Library::open_current(&path).err(),
            Library::inspect(&path, Owner).err(),
        ] {
            assert_eq!(result.as_ref(), Some(&expected));
        }
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn only_owner_bootstrap_initializes_an_empty_file() {
    let path = std::env::temp_dir().join(format!("next-empty-{}.db", std::process::id()));
    drop(Connection::open(&path).unwrap());
    assert!(matches!(Library::open_existing(&path), Err(Error::Invalid)));
    drop(Library::open(&path).unwrap());
    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        37
    );
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    drop(db);
    drop(Library::open_existing(&path).unwrap());
    Library::inspect(&path, Owner).unwrap();
    std::fs::remove_file(path).unwrap();
}
