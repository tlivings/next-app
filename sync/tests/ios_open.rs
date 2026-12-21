#[path = "../ios.rs"]
mod bridge;

use gtd_core::{Access::Owner, Library, replication::outbox::Policy};
use gtd_sync::{Device, Result, checked, random_id};
use std::{ffi::CString, fs};

#[test]
fn selected_phone_replica_upgrades_before_the_worker_starts() -> Result<()> {
    let root = std::env::temp_dir().join(random_id()?);
    fs::create_dir(&root)?;
    let path = root.join("replica.db");
    let public = [7; 32];
    let private = [9; 32];
    let device = Device::open_with_key(path.clone(), public, private)?;
    let mut main = checked(Library::open(":memory:"))?;
    let peer = device.public_key()?;
    let route = checked(main.grant_owner_replica(Owner, &peer))?;
    let state_path = device.dir.join("state");
    let mut state: serde_json::Value = serde_json::from_slice(&fs::read(&state_path)?)?;
    state["remote"] = serde_json::json!({
        "library": route.library, "public": vec![1; 32], "project": "", "address": "127.0.0.1:1"
    });
    fs::write(&state_path, serde_json::to_vec(&state)?)?;
    let mut db = checked(Library::open(&path))?;
    let policy = Policy {
        timeout_ms: 10,
        retry_ms: 1,
        max_delay_ms: 5,
        max_attempts: 5,
    };
    checked(db.initialize_owner_replica(Owner, route, &[1; 32], policy))?;
    let sent = checked(db.poll_replication())?.unwrap();
    let response = checked(main.replication_request(&peer, &sent, 1))?;
    checked(db.receive_replication(&sent, response))?;
    drop(db);
    let sql = rusqlite::Connection::open(&path)?;
    sql.execute_batch("UPDATE sync_base SET body=cast('[1,0,null,null]' AS BLOB) WHERE id='13:[1]'; PRAGMA user_version=36;")?;
    let directory = CString::new(root.as_os_str().as_encoded_bytes())?;
    extern "C" fn cancelled() -> bool {
        false
    }
    let open = |key: &[u8; 32]| unsafe {
        bridge::perform(
            |_, _, _| unreachable!(),
            directory.as_ptr(),
            key,
            &private,
            c"open".as_ptr(),
            c"".as_ptr(),
            cancelled,
        )
    };
    assert_eq!(open(&[8; 32]), -1);
    assert_eq!(
        sql.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
        36
    );
    assert_eq!(open(&public), 0);
    assert_eq!(open(&public), 0);
    assert!(sql.prepare("SELECT 1 FROM sync_base WHERE id='13:[1]' AND json_extract(cast(body as text),'$._v')=1")?.exists([])?);
    assert_eq!(device.join_state()?, gtd_sync::JoinState::Ready);
    drop(sql);
    fs::remove_dir_all(root)?;
    Ok(())
}
