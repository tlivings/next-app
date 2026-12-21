use super::*;
use axum::{Json, extract::State, response::IntoResponse, routing::post};
use std::path::PathBuf;
use tower::ServiceExt;

#[derive(Clone)]
struct Gateway {
    path: PathBuf,
    host: String,
    local: String,
    config: StreamableHttpServerConfig,
}

fn bearer(request: &Request) -> Option<String> {
    let value = request
        .headers()
        .get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")?;
    (value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())).then(|| value.to_owned())
}

async fn handle(State(g): State<Gateway>, request: Request) -> Result<Response, StatusCode> {
    let host = request.headers().get("host").and_then(|h| h.to_str().ok());
    if request.headers().contains_key("origin")
        || !matches!(host,Some(h) if h==g.host || h==g.local)
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let secret = bearer(&request).ok_or(StatusCode::UNAUTHORIZED)?;
    let claim = request.uri().path() == "/agents/claim";
    let path = g.path;
    let result = tokio::task::spawn_blocking(move || -> Result<_, gtd_core::Error> {
        let mut db = Library::open_current(&path)?;
        let registry = Registry::open_existing(&path)?;
        if claim {
            let response = registry.claim_invitation(&db, &secret, tools::now())?;
            return Ok(Err(response));
        }
        let (project, key, permission) = registry.invited_agent(&db, &secret)?;
        let handle = db
            .bind_agent(&registry, &project, &key)?
            .ok_or(gtd_core::Error::Denied)?;
        Ok(Ok(Server::new(
            Some(handle),
            db,
            project,
            tools::Launch::Invitation,
            permission,
            registry,
            Some(key),
        )))
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|_| StatusCode::UNAUTHORIZED)?;
    let server = match result {
        Err(ticket) => return Ok(([("Cache-Control", "no-store")], Json(ticket)).into_response()),
        Ok(server) => server,
    };
    let request = match validate_event_header(request).await {
        Ok(r) => r,
        Err(r) => return Ok(r),
    };
    let service: StreamableHttpService<Server, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(server.clone()), Default::default(), g.config);
    Ok(service.oneshot(request).await.unwrap().into_response())
}

pub fn routes(local: String) -> Result<Router, Box<dyn std::error::Error>> {
    let path = PathBuf::from(env::var_os("GTD_DB").ok_or(USAGE)?);

    let host = env::var("GTD_MCP_HOST")
        .map(|h| proxy_host(&h).map(|a| a.to_string()))
        .unwrap_or_else(|_| Ok(local.clone()))?;
    build(path, host, local)
}

fn build(path: PathBuf, host: String, local: String) -> Result<Router, Box<dyn std::error::Error>> {
    let endpoint = if host == local {
        format!("http://{local}/agents")
    } else {
        format!("https://{host}/agents")
    };
    let db = Library::open_current(&path).map_err(|_| "Library unavailable")?;
    Registry::open(&path)
        .and_then(|r| r.publish_gateway(&db, &endpoint))
        .map_err(|_| "Active authority required")?;
    let mut config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true);
    config.allowed_hosts.push(host.clone());
    Ok(Router::new()
        .route("/agents/claim", post(handle))
        .route("/agents/mcp", axum::routing::any(handle))
        .with_state(Gateway {
            path,
            host,
            local,
            config,
        }))
}

#[tokio::test]
async fn concurrent_gateway_requests_keep_their_own_grants() {
    use axum::body::{Body, to_bytes};
    use gtd_core::{
        Access::Owner,
        CreateProject,
        agents::{Change, Manage},
    };
    use serde_json::{Value, json};

    let dir = env::temp_dir().join(format!("gateway-{}-{}", std::process::id(), tools::now()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("main.db");
    let mut db = Library::open(&path).unwrap();
    db.create_project(
        Owner,
        CreateProject {
            operation_id: "create".into(),
            id: "p".into(),
            name: "Project".into(),
            area_id: None,
        },
        0,
    )
    .unwrap();
    let host = "localhost:8787";
    let router = build(path.clone(), host.into(), host.into()).unwrap();
    let check = axum::http::Request::post("/agents/claim")
        .header("host", host)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.clone().oneshot(check).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let mut registry = Registry::open_existing(&path).unwrap();
    let mut enroll = |handle: &str, edit| {
        let invite = Manage::Invite {
            project: "p".into(),
            handle: handle.into(),
            edit,
        };
        let issued = registry.manage_agents(&mut db, Owner, invite, 0).unwrap();
        let ticket: Value = serde_json::from_str(&issued.ticket.unwrap()).unwrap();
        let claim = registry
            .claim_invitation(&db, ticket["secret"].as_str().unwrap(), 1)
            .unwrap();
        let approve = Manage::Approve {
            id: issued.pending[0].id.clone(),
            code: claim.code,
        };
        registry.manage_agents(&mut db, Owner, approve, 2).unwrap();
        claim.token
    };
    let reader = enroll("reader", false);
    let writer = enroll("writer", true);
    let call = |token: &str, tool: &str| {
        let msg = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":tool,"arguments":{}}});
        let req = axum::http::Request::post("/agents/mcp")
            .header("host", host)
            .header("authorization", format!("Bearer {token}"))
            .header("accept", "application/json, text/event-stream")
            .header("content-type", "application/json")
            .body(Body::from(msg.to_string()))
            .unwrap();
        router.clone().oneshot(req)
    };
    let (a, b) = tokio::join!(call(&reader, "get_access"), call(&writer, "get_access"));
    for (result, name, edit) in [(a, "reader", false), (b, "writer", true)] {
        let response = result.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        let access = &body["result"]["structuredContent"];
        assert_eq!(access["handle"], name);
        assert_eq!(access["can_edit"], edit);
    }
    let (a, b) = tokio::join!(call(&reader, "list_mentions"), call(&writer, "list_tasks"));
    assert_eq!(a.unwrap().status(), StatusCode::OK);
    assert_eq!(b.unwrap().status(), StatusCode::OK);
    let clients = registry.clients(Owner).unwrap();
    for (name, tool) in [("reader", "list_mentions"), ("writer", "list_tasks")] {
        let client = clients.iter().find(|c| c.name == name).unwrap();
        assert!(client.last_use.as_deref().unwrap().starts_with(tool));
    }
    assignment_trial(&router, &reader, &writer, &mut registry, &mut db).await;
    registry.apply(Owner, Change::SetEnabled(false)).unwrap();
    assert_eq!(
        call(&writer, "list_tasks").await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    drop((registry, db));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
async fn assignment_trial(
    router: &Router,
    reader: &str,
    writer: &str,
    registry: &mut Registry,
    db: &mut Library,
) {
    use axum::body::{Body, HttpBody, to_bytes};
    use gtd_core::{Access::Owner, CaptureTask, Edit, Location, Update};
    use serde_json::{Value, json};

    async fn frame(body: &mut Body, method: &str) -> Value {
        let read = async {
            loop {
                let frame =
                    std::future::poll_fn(|cx| std::pin::Pin::new(&mut *body).poll_frame(cx))
                        .await
                        .unwrap()
                        .unwrap()
                        .into_data()
                        .unwrap();
                let chunk = std::str::from_utf8(&frame).unwrap();
                if let Some(data) = chunk.lines().find_map(|s| s.strip_prefix("data:"))
                    && !data.trim().is_empty()
                {
                    let message: Value = serde_json::from_str(data).unwrap();
                    assert_eq!(
                        message["method"],
                        format!("notifications/events/{method}"),
                        "{message}"
                    );
                    return message["params"].clone();
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(4), read)
            .await
            .unwrap()
    }

    let request = |token: &str, method: &str, cursor: Value| {
        let version = "2026-07-28";
        let mut params = json!({"_meta":{
            "io.modelcontextprotocol/protocolVersion":version,
            "io.modelcontextprotocol/clientInfo":{"name":"trial","version":"1"},
            "io.modelcontextprotocol/clientCapabilities":{"extensions":{"io.modelcontextprotocol/events":{}}}
        }});
        let mut req = axum::http::Request::post("/agents/mcp")
            .header("host", "localhost:8787")
            .header("authorization", format!("Bearer {token}"))
            .header("accept", "application/json, text/event-stream")
            .header("content-type", "application/json")
            .header("MCP-Protocol-Version", version)
            .header("Mcp-Method", method);
        if method == "events/stream" {
            params["name"] = json!("task.assigned");
            params["cursor"] = cursor;
            req = req.header("Mcp-Name", "task.assigned");
        }
        let msg = json!({"jsonrpc":"2.0","id":7,"method":method,"params":params});
        router
            .clone()
            .oneshot(req.body(Body::from(msg.to_string())).unwrap())
    };
    let discover = async |token: &str| {
        let response = request(token, "events/list", Value::Null).await.unwrap();
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        let list: Value = serde_json::from_slice(&bytes).unwrap();
        list["result"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["name"] == "task.assigned")
    };
    assert!(!discover(reader).await);
    let toggle = |registry: &mut Registry, db: &mut Library| {
        let clients = registry.clients(Owner).unwrap();
        let client = clients.iter().find(|c| c.name == "reader").unwrap();
        registry
            .manage_agents(db, Owner, client.assignment_events_offer(), 3)
            .unwrap();
    };
    toggle(registry, db);
    assert!(discover(reader).await);
    assert!(!discover(writer).await);
    let connect = async |cursor| {
        request(reader, "events/stream", cursor)
            .await
            .unwrap()
            .into_body()
    };
    let mut stream = connect(Value::Null).await;
    let cursor = frame(&mut stream, "active").await["cursor"].clone();
    assert!(cursor.is_string());
    drop(stream);
    let capture = |db: &mut Library, actor, id: &str, target: &str| {
        db.capture_assigned(
            actor,
            CaptureTask {
                task_id: id.into(),
                title: "Private".into(),
                next: false,
                operation_id: id.into(),
            },
            Location::Project("p".into()),
            None,
            Some(target.into()),
            4,
        )
        .unwrap();
    };
    let assign = |db: &mut Library, actor, op: &str, revision, target: &str| {
        db.update(
            actor,
            Update {
                task_id: "one".into(),
                operation_id: op.into(),
                edit: Edit::SetAssignment {
                    revision,
                    assignment: Some(target.into()),
                },
            },
            5,
        )
        .unwrap();
    };
    use gtd_core::Access::Agent;
    capture(db, Agent, "agent-capture", "@reader");
    capture(db, Owner, "one", "@reader");
    assign(db, Owner, "away", 1, "@writer");
    assign(db, Agent, "agent-back", 2, "@reader");
    capture(db, Owner, "two", "@reader");
    let mut stream = connect(cursor.clone()).await;
    assert_eq!(frame(&mut stream, "active").await["cursor"], cursor);
    let first = frame(&mut stream, "event").await;
    assert_eq!(first["data"], json!({"taskId":"two","sourceId":"two"}));
    drop(stream);
    assign(db, Owner, "clear", 3, "");
    assign(db, Owner, "back", 4, "@reader");
    assign(db, Owner, "same", 5, "@reader");
    assign(db, Owner, "alias", 5, "@READER");
    let mut stream = connect(first["cursor"].clone()).await;
    frame(&mut stream, "active").await;
    assert_eq!(
        frame(&mut stream, "event").await["eventId"],
        "task.assigned/back"
    );
    let writer_offer = registry
        .clients(Owner)
        .unwrap()
        .into_iter()
        .find(|c| c.name == "writer")
        .unwrap()
        .assignment_events_offer();
    registry.manage_agents(db, Owner, writer_offer, 6).unwrap();
    assert!(discover(writer).await);
    registry
        .manage_agents(db, Owner, gtd_core::agents::Manage::StopAssignmentEvents, 7)
        .unwrap();
    assert!(!discover(writer).await);
    assert_eq!(
        frame(&mut stream, "terminated").await["error"]["code"],
        -32024
    );
    assert!(!discover(reader).await);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires Node and server/codex dependencies, explicit live flag creates one conversation"]
async fn codex_notification() {
    use gtd_core::{Access::Owner, CaptureTask, CreateProject, Location, agents::Manage};
    use std::{
        io::{BufRead, BufReader},
        os::unix::fs::OpenOptionsExt,
        process::{Command, Stdio},
    };
    let now = tools::now();
    // Keep the mock socket path within sockaddr_un on macOS.
    use std::os::unix::fs::DirBuilderExt;
    let dir = PathBuf::from("/tmp").join(format!("wake-{}-{now}", std::process::id()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let path = dir.join("test.db");
    let mut db = Library::open(&path).unwrap();
    db.create_project(
        Owner,
        CreateProject {
            operation_id: "create".into(),
            id: "p".into(),
            name: "Test".into(),
            area_id: None,
        },
        now,
    )
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = listener.local_addr().unwrap().to_string();
    let router = build(path.clone(), host.clone(), host.clone()).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut registry = Registry::open_existing(&path).unwrap();
    let issued = registry
        .manage_agents(
            &mut db,
            Owner,
            Manage::Invite {
                project: "p".into(),
                handle: "codex".into(),
                edit: false,
            },
            now,
        )
        .unwrap();
    let ticket: serde_json::Value = serde_json::from_str(&issued.ticket.unwrap()).unwrap();
    let claim = registry
        .claim_invitation(&db, ticket["secret"].as_str().unwrap(), now)
        .unwrap();
    registry
        .manage_agents(
            &mut db,
            Owner,
            Manage::Approve {
                id: issued.pending[0].id.clone(),
                code: claim.code,
            },
            now,
        )
        .unwrap();
    let offer = registry.clients(Owner).unwrap()[0].assignment_events_offer();
    registry.manage_agents(&mut db, Owner, offer, now).unwrap();
    let (_, key_id, _) = registry.invited_agent(&db, &claim.token).unwrap();
    assert!(
        registry
            .notification_stream(&db, &key_id, true)
            .unwrap()
            .is_none()
    );
    let offer = registry.clients(Owner).unwrap()[0]
        .codex_notifications_offer()
        .unwrap();
    assert!(
        registry
            .manage_agents(&mut db, gtd_core::Access::Agent, offer.clone(), now)
            .is_err()
    );
    registry.manage_agents(&mut db, Owner, offer, now).unwrap();
    let key = dir.join("credential");
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&key)
        .unwrap();
    serde_json::to_writer(
        file,
        &serde_json::json!({"url":format!("http://{host}/agents/mcp"),"token":claim.token}),
    )
    .unwrap();
    let mut cmd = Command::new("node");
    cmd.current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap());
    if env::var("NEXT_LIVE_CODEX").as_deref() != Ok("one-question") {
        cmd.env("HOME", &dir)
            .args(["--import", "./server/codex/mock.mjs"]);
    }
    let mut child = cmd
        .args(["server/codex/wake.mjs", "once"])
        .arg(&key)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    std::fs::remove_file(key).unwrap();
    assert!(line.starts_with("Listening"), "{line}");
    let id = format!("wake-test-{now}");
    db.capture_assigned(
        Owner,
        CaptureTask {
            task_id: id.clone(),
            title: "Test notification · no work needed".into(),
            next: false,
            operation_id: id.clone(),
        },
        Location::Project("p".into()),
        None,
        Some("@codex".into()),
        now,
    )
    .unwrap();
    let before = db.project_event_head(ProjectReader("p")).unwrap();
    let lines = output.lines().collect::<Result<Vec<_>, _>>().unwrap();
    println!("{lines:?}");
    assert!(child.wait().unwrap().success());
    assert_eq!(
        lines
            .iter()
            .filter(|s| s.starts_with("Question delivered"))
            .count(),
        1
    );
    assert_eq!(db.project_event_head(ProjectReader("p")).unwrap(), before);
    assert_eq!(db.detail(Owner, &id).unwrap().unwrap().revision, 1);
    server.abort();
    std::fs::remove_dir_all(dir).unwrap();
}
