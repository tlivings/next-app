use super::*;
use crate::{Library, Owner};
use gtd_core::{
    CaptureTask, Location,
    agents::{Permission, Registry},
};
use gtd_sync::DeviceAction;
use serde_json::{Value, json};
use std::{net::TcpListener, os::unix::net::UnixListener};
use tungstenite::Message;

fn root() -> PathBuf {
    use std::os::unix::fs::DirBuilderExt;
    let path = PathBuf::from("/tmp").join(id());
    fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
    path
}

fn fixture(path: &Path) -> Library {
    let mut db = Library::open(path).unwrap();
    for project in ["scope", "other"] {
        db.create_project(
            Owner,
            gtd_core::CreateProject {
                operation_id: id(),
                id: project.into(),
                name: project.into(),
                area_id: None,
            },
            now_ms(),
        )
        .unwrap();
    }
    db.save_participant(
        Owner,
        gtd_core::Participant {
            handle: "codex".into(),
            name: "Codex".into(),
            agent: true,
        },
    )
    .unwrap();
    let registry = Registry::open(path).unwrap();
    let mut key = String::new();
    registry
        .enroll(Owner, "scope", "Local Codex", Permission::Read, |secret| {
            key.push_str(secret);
            Ok(())
        })
        .unwrap();
    registry.link_agent(Owner, "scope", &key, "codex").unwrap();
    db
}

fn capture(db: &mut Library, project: &str, task: &str) {
    db.capture_assigned(
        Owner,
        CaptureTask {
            task_id: task.into(),
            operation_id: id(),
            title: "Untrusted title".into(),
            next: false,
        },
        Location::Project(project.into()),
        None,
        Some("@codex".into()),
        now_ms(),
    )
    .unwrap();
}

fn fake_codex(listener: UnixListener, interrupt: bool, ready: mpsc::Sender<()>) {
    let (socket, _) = listener.accept().unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut ws = tungstenite::accept(socket).unwrap();
    for method in [
        "initialize",
        "initialized",
        "thread/start",
        "thread/name/set",
        "turn/start",
    ] {
        let request: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(request["method"], method);
        let params = &request["params"];
        let result = match method {
            "initialized" => continue,
            "thread/start" => {
                assert_eq!(params["sandbox"], "read-only");
                assert_eq!(params["environments"], json!([]));
                assert_eq!(params["config"]["mcp_servers.gtd.enabled"], false);
                json!({"thread":{"id":"thread"}})
            }
            "thread/name/set" => {
                assert_eq!(params["name"], "Next · Untrusted title");
                json!({})
            }
            "turn/start" => {
                assert!(!params.to_string().contains("Untrusted"));
                assert!(
                    params["input"][0]["text"]
                        .as_str()
                        .unwrap()
                        .contains("task-1")
                );
                json!({"turn":{"id":"turn"}})
            }
            _ => json!({}),
        };
        ws.send(Message::text(
            json!({"id":request["id"],"result":result}).to_string(),
        ))
        .unwrap();
    }
    ready.send(()).unwrap();
    if interrupt {
        let msg: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(msg["method"], "turn/interrupt");
        assert_eq!(msg["params"]["turnId"], "turn");
    } else {
        for (method, params) in [
            (
                "item/completed",
                json!({"threadId":"thread","turnId":"turn","item":{"type":"agentMessage","text":"You assigned me this task in Next. Should I work on it?"}}),
            ),
            (
                "turn/completed",
                json!({"threadId":"thread","turn":{"id":"turn","status":"completed"}}),
            ),
        ] {
            ws.send(Message::text(
                json!({"method":method,"params":params}).to_string(),
            ))
            .unwrap();
        }
    }
}

#[test]
fn codex_lost_response_blocks_replay_until_reviewed() {
    let root = root();
    let paths = Paths {
        db: root.join("local"),
        ledger: root.join("ledger"),
        socket: root.join("socket"),
    };
    let mut db = fixture(&paths.db);
    let device = Device::open(paths.db.clone()).unwrap();
    let clients = device.manage_agents(Manage::List).unwrap().clients;
    let enabled = device
        .manage_agents(clients[0].codex_notifications_offer().unwrap())
        .unwrap();
    let epoch = enabled.clients[0].notification_epoch.as_deref().unwrap();
    capture(&mut db, "scope", "task-1");
    let listener = UnixListener::bind(&paths.socket).unwrap();
    let dropper = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let mut ws = tungstenite::accept(socket).unwrap();
        ws.read().unwrap();
    });
    let cancelled = AtomicBool::new(false);
    assert_eq!(deliver(&paths, epoch, &cancelled).unwrap(), Status::Review);
    dropper.join().unwrap();
    assert_eq!(deliver(&paths, epoch, &cancelled).unwrap(), Status::Review);
    let ledger = Ledger::open(&paths.ledger).unwrap();
    ledger.acknowledge().unwrap();
    assert!(matches!(
        device
            .poll_codex(epoch, ledger.after(epoch).unwrap())
            .unwrap(),
        CodexPoll::Idle(_)
    ));
    assert!(!ledger.pending().unwrap());
    let registry = Registry::open(&paths.db).unwrap();
    registry
        .apply(
            Owner,
            enabled.clients[0]
                .permission_offer(Permission::Off)
                .unwrap(),
        )
        .unwrap();
    assert_eq!(device.poll_codex(epoch, 0).unwrap(), CodexPoll::Disabled);
    fs::remove_dir_all(root).unwrap();
}

use std::sync::mpsc;
#[test]
fn codex_settings_start_stop_and_restore_only_this_mac() {
    use crate::{Preferences, SETTINGS};
    use rune::{Env, Runtime};
    fn open(path: &Path) -> Runtime<Preferences> {
        let (_, _, app) = crate::apps_with_sweeps(path.into(), None);
        let mut rt = app.headless_runtime(SETTINGS, Env::default());
        rt.frame(0.);
        press(&mut rt, "settings-agents");
        rt
    }
    fn press(rt: &mut Runtime<Preferences>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        wait(rt, |s| !s.onboarding.busy());
    }
    fn wait(rt: &mut Runtime<Preferences>, done: impl Fn(&Preferences) -> bool) {
        let until = std::time::Instant::now() + Duration::from_secs(7);
        while !done(&rt.state) {
            assert!(
                std::time::Instant::now() < until,
                "listener {:?}, {}",
                rt.state.listener,
                rt.state.onboarding.message
            );
            rt.frame(0.02);
            thread::yield_now();
        }
        rt.frame(0.1);
    }
    let root = root();
    let path = root.join("local");
    let marker = path.with_added_extension("codex-notifications");
    let mut db = fixture(&path);
    let mut rt = open(&path);
    assert_eq!(rt.state.listener, Status::Off);
    assert!(!marker.exists());
    assert!(rt.find("revoke-agent-1").is_none());
    press(&mut rt, "codex-notifications-1");
    wait(&mut rt, |s| s.listener == Status::Connecting);
    assert!(marker.exists());
    drop(rt);
    let home = path.with_added_extension("mock-home");
    fs::create_dir_all(&home).unwrap();
    let mock = UnixListener::bind(home.join("socket")).unwrap();
    let (tx, rx) = mpsc::channel();
    let fake = thread::spawn(move || fake_codex(mock, false, tx));
    capture(&mut db, "scope", "task-1");
    let mut rt = open(&path);
    rx.recv_timeout(Duration::from_secs(6)).unwrap();
    fake.join().unwrap();
    wait(&mut rt, |s| s.listener == Status::Connected);
    press(&mut rt, "codex-notifications-1");
    wait(&mut rt, |s| s.listener == Status::Off);
    assert!(!marker.exists());
    drop(rt);
    let mut rt = open(&path);
    assert_eq!(rt.state.listener, Status::Off);
    assert!(!rt.state.onboarding.directory.as_ref().unwrap().clients[0].codex_notifications);
    press(&mut rt, "codex-notifications-1");
    wait(&mut rt, |s| s.listener == Status::Connecting);
    press(&mut rt, "stop-all-assignment-events");
    wait(&mut rt, |s| s.listener == Status::Off);
    assert!(!marker.exists());
    assert_eq!(db.detail(Owner, "task-1").unwrap().unwrap().revision, 1);
    drop(rt);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn codex_owner_pairing_delivery_and_reconnect() {
    let root = root();
    let path = root.join("main");
    let mut db = fixture(&path);
    let host = Device::open(path.clone()).unwrap();
    let client = Device::open(root.join("mac")).unwrap();
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let ticket = host
        .devices(DeviceAction::Invite(tcp.local_addr().unwrap()))
        .unwrap()
        .invitation
        .unwrap();
    let run = Arc::new(AtomicBool::new(true));
    let active = run.clone();
    let server = thread::spawn(move || {
        gtd_sync::worker::listen(host, tcp, move || active.load(Ordering::Acquire)).unwrap()
    });
    client.join(ticket.as_bytes(), "").unwrap();
    assert!(client.poll_codex("unknown", 0).is_err());
    let owner = Device::open(path.clone()).unwrap();
    let peer = owner.devices(DeviceAction::List).unwrap().pending.unwrap();
    owner.devices(DeviceAction::Approve(peer.clone())).unwrap();
    gtd_sync::worker::run(&client, false).unwrap();
    capture(&mut db, "scope", "before");
    let directory = client.manage_agents(Manage::List).unwrap();
    let c = &directory.clients[0];
    assert!(c.registered_codex && !c.codex_notifications);
    let enabled = client
        .manage_agents(c.codex_notifications_offer().unwrap())
        .unwrap();
    let epoch = enabled.clients[0].notification_epoch.as_deref().unwrap();
    capture(&mut db, "other", "private");
    assert!(matches!(
        client.poll_codex(epoch, 0).unwrap(),
        CodexPoll::Idle(_)
    ));
    capture(&mut db, "scope", "task-1");
    let paths = Paths {
        db: client.db.clone(),
        ledger: root.join("ledger"),
        socket: root.join("socket"),
    };
    let cancelled = AtomicBool::new(false);
    assert_eq!(
        deliver(&paths, epoch, &cancelled).unwrap(),
        Status::CodexClosed
    );
    let listener = UnixListener::bind(&paths.socket).unwrap();
    let (tx, _rx) = mpsc::channel();
    let fake = thread::spawn(move || fake_codex(listener, false, tx));
    assert_eq!(
        deliver(&paths, epoch, &cancelled).unwrap(),
        Status::Connected
    );
    fake.join().unwrap();
    assert!(matches!(
        deliver(&paths, epoch, &cancelled).unwrap(),
        Status::Connected | Status::CodexClosed
    ));
    assert_eq!(db.detail(Owner, "task-1").unwrap().unwrap().revision, 1);
    client.manage_agents(Manage::StopAssignmentEvents).unwrap();
    assert_eq!(client.poll_codex(epoch, 0).unwrap(), CodexPoll::Disabled);
    owner.devices(DeviceAction::Revoke(peer)).unwrap();
    assert!(client.poll_codex(epoch, 0).is_err());
    run.store(false, Ordering::Release);
    server.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn codex_interrupt_stops_the_notification_turn() {
    let root = root();
    let path = root.join("socket");
    let listener = UnixListener::bind(&path).unwrap();
    let (tx, rx) = mpsc::channel();
    let fake = thread::spawn(move || fake_codex(listener, true, tx));
    let ws = conversation::connect(&path).unwrap();
    let stopped = std::cell::Cell::new(false);
    let result = conversation::ask(
        ws,
        "task-1",
        "Untrusted title",
        || {
            if rx.try_recv().is_ok() {
                stopped.set(true);
            }
            !stopped.get()
        },
        || true,
    );
    assert!(result.is_err());
    fake.join().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn codex_attempts_survive_restart_and_enforce_limits() {
    let dir = root();
    let hour = 3600000;
    for i in 0..10 {
        let mut db = Ledger::open(&dir).unwrap();
        let event = format!("task.assigned/{i}");
        assert!(db.reserve(&event, "epoch", i, (i / 3) * hour).unwrap());
        assert!(db.pending().unwrap());
        assert!(db.reserve("overlap", "epoch", 100, i).is_err());
        db.finish(&event).unwrap();
        if i == 2 {
            assert!(!db.reserve("fourth", "epoch", i, hour - 1).unwrap());
        }
    }
    let mut db = Ledger::open(&dir).unwrap();
    assert_eq!(db.after("epoch").unwrap(), 9);
    assert!(!db.reserve("daily", "epoch", 10, 23 * hour).unwrap());
    assert!(
        !db.reserve("task.assigned/0", "epoch", 11, 25 * hour)
            .unwrap()
    );
    assert!(db.reserve("unknown", "epoch", 12, 25 * hour).unwrap());
    db.acknowledge().unwrap();
    assert!(!db.reserve("unknown", "epoch", 13, 25 * hour).unwrap());
    fs::remove_dir_all(dir).unwrap();
}
