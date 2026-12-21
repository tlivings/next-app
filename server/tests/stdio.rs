use gtd_core::{
    Access::Owner,
    CreateProject, Library,
    agents::{Change, Permission, Registry},
    replication::{SyncProgress, SyncReport, client::Response, outbox::Request},
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
};

fn fixture() -> (PathBuf, Library) {
    let path = std::env::temp_dir().join(format!(
        "gtd-mcp-{}-{}.db",
        std::process::id(),
        std::thread::current().name().unwrap()
    ));
    let mut db = Library::open(&path).unwrap();
    db.create_project(
        Owner,
        CreateProject {
            id: "p".into(),
            name: "Test".into(),
            area_id: None,
            operation_id: "project".into(),
        },
        1,
    )
    .unwrap();
    (path, db)
}

#[test]
fn startup_fails_closed() {
    let (path, db) = fixture();
    for args in [
        vec!["missing"],
        vec!["p", "--http", "0"],
        vec!["p", "--unknown"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_gtd-server"))
            .env("GTD_DB", &path)
            .env_remove("GTD_MCP_TOKEN")
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn stdio_reopens_shared_library_and_replays_capture_once() {
    let (path, db) = fixture();
    for write in [false, true, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gtd-server"));
        cmd.env("GTD_DB", &path).arg("p");
        if write {
            cmd.arg("--write");
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut request = |msg: Value| {
            writeln!(input, "{msg}").unwrap();
            if msg.get("id").is_none() {
                return Value::Null;
            }
            serde_json::from_str::<Value>(&output.next().unwrap().unwrap()).unwrap()
        };
        let init = request(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        );
        assert!(init["result"]["capabilities"]["tools"].is_object());
        request(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        assert!(init["result"]["capabilities"]["resources"].is_object());
        let access = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_access","arguments":{}}});
        let summary = request(access.clone())["result"]["structuredContent"].clone();
        assert_eq!(summary["can_edit"], write);
        assert_eq!(summary["project_id"], "p");
        assert_eq!(summary["owner_step"].is_null(), write);
        let resources = request(json!({"jsonrpc":"2.0","id":4,"method":"resources/list"}));
        assert_eq!(resources["result"]["resources"][0]["uri"], summary["guide"]);
        let read = json!({"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":summary["guide"]}});
        let guide = request(read.clone());
        assert!(
            guide["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("get_access")
        );
        let mut missing = read.clone();
        missing["params"]["uri"] = json!("next://guide/missing");
        assert!(request(missing)["error"].is_object());
        let result = request(
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"capture_task","arguments":{"operation_id":"trial","title":"Check","assigned_to":"Codex","next":true}}}),
        );
        if write {
            assert_eq!(
                result["result"]["structuredContent"]["task_id"],
                "agent-trial"
            );
        } else {
            assert!(result["error"].is_object() || result["result"]["isError"] == true);
        }
        let registry = Registry::open(&path).unwrap();
        registry.apply(Owner, Change::SetEnabled(false)).unwrap();
        let stopped = request(access);
        assert_eq!(stopped["result"]["isError"], true);
        assert_eq!(stopped["result"]["structuredContent"]["access"], "paused");
        assert!(request(read)["error"].is_object());
        if write {
            let refused = request(
                json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{
                    "name":"rename_task","arguments":{"task_id":"agent-trial","expected":"Check","title":"Unexpected","operation_id":"paused"}
                }}),
            );
            let error = &refused["result"]["structuredContent"];
            assert_eq!(error["recovery"], "owner_action");
            assert!(error.get("task").is_none());
        }
        registry.apply(Owner, Change::SetEnabled(true)).unwrap();
        drop(input);
        assert!(child.wait().unwrap().success());
        assert_eq!(db.unseen(Owner).unwrap().len(), usize::from(write));
    }
    let t = db.detail(Owner, "agent-trial").unwrap().unwrap();
    assert_eq!(t.title, "Check");
    assert_eq!(t.assigned_to.as_deref(), Some("Codex"));
    assert_eq!(t.project_id.as_deref(), Some("p"));
    drop(db);
    std::fs::remove_file(path).unwrap();
}

fn tools(path: &std::path::Path, calls: Vec<(&str, Value)>) -> Vec<Value> {
    tools_as(path, None, calls)
}

fn tools_as(
    path: &std::path::Path,
    key: Option<&std::path::Path>,
    calls: Vec<(&str, Value)>,
) -> Vec<Value> {
    checked_calls(path, key, calls, None)
}

fn checked_calls(
    path: &std::path::Path,
    key: Option<&std::path::Path>,
    calls: Vec<(&str, Value)>,
    expected_error: Option<usize>,
) -> Vec<Value> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_gtd-server"));
    cmd.args(["p", "--write"]);
    if let Some(key) = key {
        cmd.arg("--key-file").arg(key);
    }
    let mut child = cmd
        .env("GTD_DB", path)
        .env_remove("GTD_MCP_TOKEN")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut send = |msg: Value| {
        writeln!(input, "{msg}").unwrap();
        if msg.get("id").is_none() {
            return Value::Null;
        }
        serde_json::from_str::<Value>(&output.next().unwrap().unwrap()).unwrap()
    };
    send(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"offline","version":"1"}}}),
    );
    send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let results=calls.into_iter().enumerate().map(|(id,(name,args))|{
        let response=send(json!({"jsonrpc":"2.0","id":id+2,"method":"tools/call","params":{"name":name,"arguments":args}}));
        assert!(response["error"].is_null(),"{name}: {response}");
        assert_eq!(response["result"]["isError"]==true,expected_error==Some(id),"{name}: {response}");
        response["result"]["structuredContent"].clone()
    }).collect();
    drop(input);
    assert!(child.wait().unwrap().success());
    results
}

#[test]
fn all_five_tools_work_offline_across_sessions_and_converge_once() {
    use gtd_core::replication::{Machine, outbox::Policy};
    let (path, mut a) = fixture();
    let replica = path.with_extension("replica");
    let mut b = Library::open(&replica).unwrap();
    a.create_project(
        Owner,
        CreateProject {
            id: "other".into(),
            name: "Other".into(),
            area_id: None,
            operation_id: "second".into(),
        },
        1,
    )
    .unwrap();
    a.capture_in(
        Owner,
        gtd_core::CaptureTask {
            operation_id: "private".into(),
            task_id: "hidden".into(),
            title: "Invisible".into(),
            next: true,
        },
        gtd_core::Location::Project("other".into()),
        2,
    )
    .unwrap();
    let grant = a
        .grant_projects(Owner, &["p", "other"], "b", &["local-agent", "local-owner"])
        .unwrap();
    b.initialize_projects(
        Owner,
        grant,
        &[7; 32],
        Policy {
            timeout_ms: 10,
            retry_ms: 1,
            max_delay_ms: 4,
            max_attempts: 3,
        },
    )
    .unwrap();
    let snapshot = b.poll_replication().unwrap().unwrap();
    b.receive_replication(&snapshot, a.replication_request("b", &snapshot, 1).unwrap())
        .unwrap();
    let capture = json!({"operation_id":"new","title":"Glass","assigned_to":"Codex","next":true});
    assert!(b.detail(Owner, "hidden").unwrap().is_some());
    let list = tools(&replica, vec![("list_tasks", json!({}))]);
    assert!(list[0]["tasks"].as_array().unwrap().is_empty());
    assert_eq!(list[0]["offers"][0]["tool"], "capture_task");
    assert_eq!(list[0]["offers"][0]["arguments"], json!({}));
    let first = tools(&replica, vec![("capture_task", capture.clone())]);
    assert_eq!(first[0]["status"], "pending");
    drop(b);
    let mut b = Library::open_current(&replica).unwrap();
    b.restart_replication().unwrap();
    exercise_tools(&replica, capture.clone(), "pending");
    assert!(a.detail(Owner, "agent-new").unwrap().is_none());
    let mut pass = b.replication_state().unwrap().start_pass();
    let interrupted = pass
        .run(&mut b, 32, |d| {
            let reply = a.replication_request("b", d, 100)?;
            Ok(if matches!(d.request, Request::Push(_)) {
                Response::Unknown
            } else {
                reply
            })
        })
        .unwrap();
    assert_eq!(interrupted, SyncProgress::Waiting);
    drop(b);
    let mut b = Library::open_current(&replica).unwrap();
    b.restart_replication().unwrap();
    exchange(&mut a, &mut b, 100, 5);
    let state = b.replication_state().unwrap();
    assert_eq!(state.route().installation, "b");
    assert_eq!(state.replica().cursor(), Some(5));
    assert_eq!(
        a.detail(Owner, "agent-new").unwrap(),
        b.detail(Owner, "agent-new").unwrap()
    );
    assert_eq!(
        a.task_notes(Owner, "agent-new").unwrap(),
        b.task_notes(Owner, "agent-new").unwrap()
    );
    assert_eq!(a.unseen(Owner).unwrap().len(), 5);
    assert_eq!(a.unseen(Owner).unwrap(), b.unseen(Owner).unwrap());
    let replay = tools(&replica, vec![("capture_task", capture)]);
    assert_eq!(replay[0]["status"], "accepted");
    review_offline(&mut a, &mut b);
    drop((a, b));
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&replica).unwrap();
    std::fs::remove_file(replica.with_extension("replica.agents")).unwrap();
}

fn exercise_tools(path: &std::path::Path, capture: Value, status: &str) {
    let results = tools(
        path,
        vec![
            ("capture_task", capture.clone()),
            ("get_task", json!({"task_id":"agent-new"})),
            (
                "rename_task",
                json!({"operation_id":"rename","task_id":"agent-new","expected":"Glass","title":"Glass size"}),
            ),
            (
                "set_assignment",
                json!({"operation_id":"assign","task_id":"agent-new","revision":2,"assignment":"Morgan"}),
            ),
            (
                "append_note",
                json!({"operation_id":"width","task_id":"agent-new","body":"37 inches","sources":["drawing"]}),
            ),
            (
                "complete_task",
                json!({"operation_id":"done","task_id":"agent-new","revision":3,"next":true,"result":"Measured"}),
            ),
            ("get_task", json!({"task_id":"agent-new"})),
        ],
    );
    assert_eq!(results[1]["task"]["assigned_to"], "Codex");
    for i in [0, 2, 3, 4, 5] {
        assert_eq!(results[i]["status"], status);
        assert_eq!(results[i]["sequence"].is_number(), status == "accepted");
    }
    assert_eq!(results[6]["result"], "Measured");
    assert_eq!(
        results[6]["task"]["allowed_actions"],
        json!(["append_note"])
    );
    assert_eq!(
        results[6]["task"]["offers"][0]["arguments"]["task_id"],
        results[6]["task"]["task_id"]
    );
    assert_eq!(results[6]["task"]["assigned_to"], "Morgan");
    assert_eq!(results[6]["task"]["revision"], 4);
    assert_eq!(results[6]["notes"].as_array().unwrap().len(), 2);
}

#[test]
fn rename_from_discovery_and_review_a_stale_offer() {
    let (path, db) = fixture();
    let results = tools(
        &path,
        vec![
            (
                "capture_task",
                json!({"operation_id":"goal","title":"Draft","assigned_to":"Codex","next":true}),
            ),
            ("list_tasks", json!({})),
            ("get_task", json!({"task_id":"agent-goal"})),
        ],
    );
    let task = &results[2]["task"];
    assert_eq!(task["state"], "next");
    assert_eq!(task["offers"], results[1]["tasks"][0]["offers"]);
    let offer = task["offers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["tool"] == "rename_task")
        .unwrap();
    assert_eq!(offer["required_inputs"], json!(["operation_id", "title"]));
    let name = offer["tool"].as_str().unwrap();
    let mut args = offer["arguments"].clone();
    args["operation_id"] = json!("first");
    args["title"] = json!("Approved");
    let mut stale = args.clone();
    stale["operation_id"] = json!("late");
    stale["title"] = json!("Superseded");
    let results = checked_calls(&path, None, vec![(name, args), (name, stale)], Some(1));
    assert_eq!(results[0]["status"], "accepted");
    assert_eq!(results[0]["operation_id"], "first");
    let fresh = tools(
        &path,
        vec![("get_task", results[0]["next_read"]["arguments"].clone())],
    );
    assert_eq!(results[0]["task"], fresh[0]["task"]);
    assert_eq!(results[0]["task"]["title"], "Approved");
    assert_eq!(results[0]["changes"]["tasks"], json!(["agent-goal"]));
    assert!(results[1].get("changes").is_none());
    assert_eq!(results[1]["next_read"], results[0]["next_read"]);
    assert_eq!(results[1]["recovery"], "reread");
    assert_eq!(
        db.detail(Owner, "agent-goal").unwrap().unwrap().title,
        "Approved"
    );
    drop(db);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(path.with_extension("db.agents")).unwrap();
}

#[test]
fn all_five_tools_commit_on_configured_authority() {
    let (path, mut a) = fixture();
    a.grant_replication(Owner, "p", "b", &["local-agent"])
        .unwrap();
    let capture = json!({"operation_id":"new","title":"Glass","assigned_to":"Codex","next":true});
    exercise_tools(&path, capture.clone(), "accepted");
    assert_eq!(
        tools(&path, vec![("capture_task", capture)])[0]["status"],
        "accepted"
    );
    assert_eq!(a.unseen(Owner).unwrap().len(), 5);
    drop(a);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(path.with_extension("db.agents")).unwrap();
}

fn review_offline(a: &mut Library, b: &mut Library) {
    use gtd_core::{CorrectNote, Edit, SaveResult, TaskWrite, Update};
    let through = b
        .unseen(Owner)
        .unwrap()
        .iter()
        .map(|e| e.sequence)
        .max()
        .unwrap();
    let note = b
        .task_notes(Owner, "agent-new")
        .unwrap()
        .into_iter()
        .find(|n| n.body == "37 inches")
        .unwrap();
    let correction = TaskWrite::Correct(CorrectNote {
        operation_id: "fix".into(),
        note_id: note.id,
        revision: 1,
        body: "38 inches".into(),
    });
    let review = TaskWrite::Update(Update {
        operation_id: "review".into(),
        task_id: "agent-new".into(),
        edit: Edit::AcknowledgeActivity { through },
    });
    let saved = b
        .write_tasks(Owner, None, vec![correction, review], 200)
        .unwrap();
    assert!(saved.iter().all(|r| r.state == SaveResult::Pending));
    assert!(b.unseen(Owner).unwrap().is_empty());
    assert_eq!(a.unseen(Owner).unwrap().len(), 5);
    exchange(a, b, 201, 7);
    assert_eq!(b.replication_state().unwrap().replica().cursor(), Some(7));
    assert!(a.unseen(Owner).unwrap().is_empty());
    assert!(b.unseen(Owner).unwrap().is_empty());
    assert_eq!(
        a.task_notes(Owner, "agent-new").unwrap(),
        b.task_notes(Owner, "agent-new").unwrap()
    );
    assert_eq!(
        a.activity(Owner, "", None, Some("agent-new"), 20).unwrap(),
        b.activity(Owner, "", None, Some("agent-new"), 20).unwrap()
    );
}

fn exchange(a: &mut Library, b: &mut Library, now: i64, through: u64) {
    let mut pass = b.replication_state().unwrap().start_pass();
    let progress = pass
        .run(b, 32, |d| a.replication_request("b", d, now))
        .unwrap();
    assert_eq!(
        progress,
        SyncProgress::Complete(SyncReport {
            through,
            ..Default::default()
        })
    );
}

#[test]
fn registered_reader_can_verify_owner_approval_after_reconnect() {
    let (path, _db) = fixture();
    tools(
        &path,
        vec![(
            "capture_task",
            json!({"operation_id":"read","title":"Check","assigned_to":"Scout","next":false}),
        )],
    );
    let key = path.with_extension("key");
    assert!(
        Command::new(env!("CARGO_BIN_EXE_gtd-server"))
            .env("GTD_DB", &path)
            .args(["p", "--register", "Scout", "--key-file"])
            .arg(&key)
            .status()
            .unwrap()
            .success()
    );
    let access = || tools_as(&path, Some(&key), vec![("get_access", json!({}))]).remove(0);
    let before = access();
    assert_eq!(before["can_edit"], false);
    let read = tools_as(&path, Some(&key), vec![("list_tasks", json!({}))]);
    assert_eq!(read[0]["tasks"][0]["offers"], json!([]));
    assert_eq!(read[0]["offers"], json!([]));
    assert!(
        before["owner_step"]
            .as_str()
            .unwrap()
            .contains("Agent access")
    );
    let registry = Registry::open(&path).unwrap();
    let client = registry.clients(Owner).unwrap().remove(0);
    registry
        .apply(
            Owner,
            Change::SetPermission {
                id: client.id,
                revision: client.revision,
                permission: Permission::Edit,
            },
        )
        .unwrap();
    let after = access();
    assert_eq!(after["handle"], "scout");
    assert_eq!(after["project_id"], "p");
    assert_eq!(after["can_edit"], true);
    assert!(after["owner_step"].is_null());
    std::fs::remove_file(key).unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn personal_mentions_are_scoped_and_acknowledged_across_sessions() {
    let (path, db) = fixture();
    let key = path.with_extension("key");
    let other = path.with_extension("other");
    for (name, file) in [("Codex", &key), ("Sam", &other)] {
        assert!(
            Command::new(env!("CARGO_BIN_EXE_gtd-server"))
                .env("GTD_DB", &path)
                .args(["p", "--register", name, "--write", "--key-file"])
                .arg(file)
                .status()
                .unwrap()
                .success()
        );
    }
    let run = |calls| tools_as(&path, Some(&key), calls);
    let first = run(vec![
        (
            "capture_task",
            json!({"operation_id":"ticket","title":"Review","assigned_to":"Codex","next":false}),
        ),
        (
            "append_note",
            json!({"operation_id":"question","task_id":"agent-ticket","body":"@codex what do you think?"}),
        ),
        ("list_mentions", json!({})),
        ("list_tasks", json!({"assigned_to":"me"})),
        ("search", json!({"query":"by:@codex"})),
    ]);
    assert_eq!(first[2]["mentions"][0]["author"], "codex");
    assert_eq!(
        first[2]["mentions"][0]["offers"][0]["tool"],
        "acknowledge_mention"
    );
    assert_eq!(first[3]["tasks"][0]["assignee_id"], "codex");
    assert_eq!(first[4]["hits"].as_array().unwrap().len(), 2);
    let id = first[2]["mentions"][0]["mention_id"].as_str().unwrap();
    assert_eq!(
        tools_as(&path, Some(&other), vec![("list_mentions", json!({}))])[0]["mentions"],
        json!([])
    );
    let registry = gtd_core::agents::Registry::open(&path).unwrap();
    let mut sam = Library::open_current(&path).unwrap();
    sam.bind_agent(&registry, "p", &std::fs::read_to_string(&other).unwrap())
        .unwrap();
    assert_eq!(
        sam.acknowledge_mention("p", id),
        Err(gtd_core::Error::Missing)
    );
    drop((registry, sam));
    let unseen = db.unseen(Owner).unwrap().len();
    let ack = json!({"mention_id":id});
    let second = run(vec![
        ("list_mentions", json!({})),
        ("acknowledge_mention", ack.clone()),
        ("acknowledge_mention", ack),
        ("list_mentions", json!({})),
        ("list_mentions", json!({"unread_only":false})),
    ]);
    assert_eq!(second[0]["mentions"], first[2]["mentions"]);
    assert_eq!(second[3]["mentions"], json!([]));
    assert_eq!(second[4]["mentions"][0]["unread"], false);
    assert_eq!(second[4]["mentions"][0]["offers"], json!([]));
    assert_eq!(db.unseen(Owner).unwrap().len(), unseen);
    drop(db);
    for file in [key, other, path.with_extension("db.agents"), path] {
        std::fs::remove_file(file).unwrap();
    }
}
