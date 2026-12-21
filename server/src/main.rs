mod access;
mod gateway;
mod tools;
use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
};
use gtd_core::agents::{Permission, Registry};
use gtd_core::{Access::ProjectReader, Library};
use rmcp::{
    ServiceExt,
    transport::{
        stdio,
        streamable_http_server::{
            StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
        },
    },
};
use std::env;
use subtle::ConstantTimeEq;
use tools::Server;

const USAGE: &str = "Set GTD_DB to an existing library. Run gtd-server PROJECT_ID [--write] [--http PORT] [--key-file PATH] [--register NAME] [--bind HANDLE]. HTTP requires GTD_MCP_TOKEN.";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let project = args.next().filter(|id| !id.is_empty()).ok_or(USAGE)?;
    if matches!(project.as_str(), "--help" | "-h") {
        println!(
            "{USAGE}
Find open project IDs as the local owner with gtd-sync inspect.
Register once: gtd-server PROJECT_ID --register NAME --key-file NEW_PRIVATE_PATH
Launch stdio: gtd-server PROJECT_ID --key-file PATH
Registration starts read-only. Editing requires Edit permission and --write at launch.
Use get_access to check scope. See server/README.md for invitations and HTTP."
        );
        return Ok(());
    }
    let mut write = false;
    let mut port = None;
    let mut key_file = None;
    let mut register = None;
    let mut bind = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => bind = Some(args.next().ok_or(USAGE)?),
            "--register" => register = Some(args.next().ok_or(USAGE)?),
            "--key-file" => key_file = Some(std::path::PathBuf::from(args.next().ok_or(USAGE)?)),
            "--write" => write = true,
            "--http" => port = Some(args.next().ok_or(USAGE)?.parse::<u16>()?),
            _ => return Err(USAGE.into()),
        }
    }
    let path = std::path::PathBuf::from(env::var_os("GTD_DB").ok_or(USAGE)?);
    let mut db = Library::open_current(&path)
        .map_err(|_| "Cannot open current schema. Check GTD_DB and open the library in the latest Next build to upgrade.")?;
    if db
        .projects(ProjectReader(&project))
        .map_err(|_| "Cannot read projects")?
        .is_empty()
    {
        return Err("Open project required. Local owner: run gtd-sync inspect against the same GTD_DB for open project IDs.".into());
    }
    let paired = db
        .is_paired_project()
        .map_err(|_| "Cannot verify library role")?;
    if paired && key_file.is_none() {
        return Err("A paired project requires a registered agent key.".into());
    }
    let registry = Registry::open(&path).map_err(|_| "Cannot open device access settings")?;
    if register.is_some() || bind.is_some() {
        if port.is_some() {
            return Err(USAGE.into());
        }
        let key = key_file.ok_or(USAGE)?;
        let target = bind.as_deref().or(register.as_deref()).ok_or(USAGE)?;
        let handle = gtd_core::participant_handle(target);
        if handle.is_empty() {
            return Err(USAGE.into());
        }
        let existing = db
            .participants(gtd_core::Access::Owner)
            .map_err(|_| "Cannot read directory")?
            .into_iter()
            .find(|p| p.handle == handle);
        if paired && !existing.as_ref().is_some_and(|p| p.agent) {
            return Err("Agent was not approved for this installation.".into());
        }
        if let Some(name) = &register {
            access::register(&registry, &project, name, &key, write)?;
        }
        let credential = std::fs::read_to_string(&key)?;
        registry
            .link_agent(gtd_core::Access::Owner, &project, &credential, &handle)
            .map_err(|_| "Check the project and key. An existing binding cannot be changed.")?;
        if !existing.as_ref().is_some_and(|p| p.agent) {
            let name = existing
                .map(|p| p.name)
                .or(register)
                .unwrap_or_else(|| handle.clone());
            db.save_participant(gtd_core::Access::Owner,gtd_core::Participant{handle:handle.clone(),name,agent:true})
                .map_err(|_|"Credential linked. Retry --bind with the same key and handle on a writable library.")?;
        }
        eprintln!("Linked @{handle} for this project.");
        return Ok(());
    }
    let credential = key_file.map(std::fs::read_to_string).transpose()?;
    let permission = registry
        .permission(&project, credential.as_deref())
        .map_err(|_| "Cannot check agent access")?;
    if permission == Permission::Off {
        return Err(
            "Access denied. Check the project and Settings → This device → Agent access.".into(),
        );
    }
    let identity = credential
        .as_deref()
        .map(|key| db.bind_agent(&registry, &project, key))
        .transpose()
        .map_err(|_| "Unable to verify agent identity")?
        .flatten();
    if paired && identity.is_none() {
        return Err("A paired project requires an approved agent.".into());
    }
    if port.is_some() && !write && env::var("GTD_AGENT_GATEWAY").as_deref() == Ok("1") {
        return Err("The agent gateway requires explicit --write opt-in.".into());
    }
    let server = Server::new(
        identity,
        db,
        project,
        tools::Launch::Local { write },
        permission,
        registry,
        credential,
    );
    if let Some(port) = port {
        http(server, port).await?;
    } else {
        server.serve(stdio()).await?.waiting().await?;
    }
    Ok(())
}

async fn http(server: Server, port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let token = env::var("GTD_MCP_TOKEN")
        .ok()
        .filter(|s| s.len() >= 32 && s.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or("Set GTD_MCP_TOKEN to a random secret of at least 32 ASCII characters")?;
    let expected = format!("Bearer {token}");
    let mut config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true);
    if let Ok(host) = env::var("GTD_MCP_HOST") {
        config.allowed_hosts.push(proxy_host(&host)?.to_string());
    }
    let service: StreamableHttpService<Server, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(server.clone()), Default::default(), config);
    let router = Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn(move |req: Request, next: Next| {
            let authorized = req
                .headers()
                .get("authorization")
                .is_some_and(|h| bool::from(h.as_bytes().ct_eq(expected.as_bytes())));
            async move {
                if req.headers().contains_key("origin") {
                    return Err(StatusCode::FORBIDDEN);
                }
                if !authorized {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                let req = match validate_event_header(req).await {
                    Ok(req) => req,
                    Err(response) => return Ok(response),
                };
                Ok::<Response, StatusCode>(next.run(req).await)
            }
        }));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let router = if env::var("GTD_AGENT_GATEWAY").as_deref() == Ok("1") {
        router.merge(gateway::routes(listener.local_addr()?.to_string())?)
    } else {
        router
    };
    eprintln!("Listening on http://{}/mcp", listener.local_addr()?);
    axum::serve(listener, router).await?;
    Ok(())
}

async fn validate_event_header(req: Request) -> Result<Request, Response> {
    use axum::{
        Json,
        body::{Body, to_bytes},
        response::IntoResponse,
    };
    use serde_json::{Value, json};
    if !req
        .headers()
        .get("Mcp-Method")
        .is_some_and(|v| v == "events/stream")
    {
        return Ok(req);
    }
    let (parts, body) = req.into_parts();
    let bytes = to_bytes(body, 64 * 1024)
        .await
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE.into_response())?;
    if let Ok(msg) = serde_json::from_slice::<Value>(&bytes) {
        let mut names = parts.headers.get_all("Mcp-Name").iter();
        let name = names.next().and_then(|v| v.to_str().ok());
        if name.is_none() || names.next().is_some() || name != msg["params"]["name"].as_str() {
            return Err((StatusCode::BAD_REQUEST,Json(json!({"jsonrpc":"2.0","id":msg["id"],"error":{"code":-32020,"message":"HeaderMismatch"}}))).into_response());
        }
    }
    Ok(Request::from_parts(parts, Body::from(bytes)))
}

fn proxy_host(host: &str) -> Result<axum::http::uri::Authority, &'static str> {
    const INVALID: &str = "GTD_MCP_HOST must be an exact hostname:port";
    let authority = host
        .parse::<axum::http::uri::Authority>()
        .map_err(|_| INVALID)?;
    if host.contains(['*', '@']) || authority.host().is_empty() || authority.port_u16().is_none() {
        return Err(INVALID);
    }
    Ok(authority)
}

#[test]
fn proxy_requires_explicit_host_and_port() {
    assert_eq!(
        proxy_host("trial.example:8787").unwrap(),
        "trial.example:8787"
    );
    for invalid in [
        "",
        "*:8787",
        "trial.example",
        "user@trial.example:8787",
        "https://trial.example:8787/mcp",
    ] {
        assert!(proxy_host(invalid).is_err());
    }
}
