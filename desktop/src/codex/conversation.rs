use super::*;
use serde_json::{Value, json};
use std::{io::ErrorKind, os::unix::net::UnixStream, time::Instant};
use tungstenite::{Message, WebSocket};

const QUESTION: &str = "You assigned me this task in Next. Should I work on it?";
type Socket = WebSocket<UnixStream>;

pub(super) fn connect(path: &Path) -> Result<Socket> {
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    let (ws, _) =
        tungstenite::client("ws://localhost/", stream).map_err(|_| "Codex handshake failed")?;
    ws.get_ref()
        .set_read_timeout(Some(Duration::from_millis(200)))?;
    Ok(ws)
}

fn send(ws: &mut Socket, id: u8, method: &str, params: Value) -> Result<()> {
    let mut msg = json!({"jsonrpc":"2.0","method":method,"params":params});
    if id != 0 {
        msg["id"] = json!(id);
    }
    ws.send(Message::Text(msg.to_string().into()))?;
    Ok(())
}

pub(super) fn ask(
    mut ws: Socket,
    task: &str,
    title: &str,
    active: impl Fn() -> bool,
    eligible: impl Fn() -> bool,
) -> Result<()> {
    if !active() {
        return Err("Stopped".into());
    }
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut thread = String::new();
    let mut turn: Option<String> = None;
    let mut answer = false;
    let mut expected = 1;
    send(
        &mut ws,
        1,
        "initialize",
        json!({"clientInfo":{"name":"next_mac","version":"1"},"capabilities":{"experimentalApi":true}}),
    )?;
    let result = (|| -> Result<()> {
        while Instant::now() < deadline {
            // After turn/start, wait for the ID needed to interrupt only our own turn.
            if !active() && !(expected == 4 && turn.is_none()) {
                break;
            }
            let message = match ws.read() {
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    continue;
                }
                other => other?,
            };
            let Message::Text(text) = message else {
                continue;
            };
            let msg: Value = serde_json::from_str(&text)?;
            if let Some(method) = msg["method"].as_str() {
                let p = &msg["params"];
                if thread.is_empty() || p["threadId"] != thread {
                    continue;
                }
                if !msg["id"].is_null() {
                    return Err("Unexpected request".into());
                }
                if method == "turn/started" && expected == 4 {
                    turn = Some(p["turn"]["id"].as_str().ok_or("Missing turn")?.into());
                }
                if turn.is_none() {
                    continue;
                }
                if !p["turnId"].is_null() && p["turnId"].as_str() != turn.as_deref() {
                    continue;
                }
                match method {
                    "item/started" | "item/completed" => match p["item"]["type"].as_str() {
                        Some("agentMessage") if method == "item/completed" => {
                            if answer || p["item"]["text"].as_str().map(str::trim) != Some(QUESTION)
                            {
                                return Err("Unexpected answer".into());
                            }
                            answer = true;
                        }
                        Some("userMessage" | "reasoning" | "agentMessage") => (),
                        _ => return Err("Unexpected tool or activity".into()),
                    },
                    "turn/completed" if p["turn"]["id"].as_str() == turn.as_deref() => {
                        turn = None;
                        if answer && p["turn"]["status"] == "completed" {
                            return Ok(());
                        }
                        return Err("Question not verified".into());
                    }
                    _ => (),
                }
                continue;
            }
            if !msg["error"].is_null() || msg["id"] != expected {
                return Err("Unexpected Codex reply".into());
            }
            if expected == 4 {
                turn = Some(
                    msg["result"]["turn"]["id"]
                        .as_str()
                        .ok_or("Missing turn")?
                        .into(),
                );
            }
            if !active() || Instant::now() >= deadline {
                break;
            }
            match expected {
                1 => {
                    send(&mut ws, 0, "initialized", json!({}))?;
                    send(
                        &mut ws,
                        2,
                        "thread/start",
                        json!({
                            "ephemeral":false,"environments":[],"sandbox":"read-only","approvalPolicy":"never",
                            "multiAgentMode":"explicitRequestOnly",
                            "config":{"mcp_servers.gtd.enabled":false,"web_search":"disabled","features.apps":false,
                            "features.shell_tool":false,"features.multi_agent":false}
                        }),
                    )?;
                }
                2 => {
                    thread = msg["result"]["thread"]["id"]
                        .as_str()
                        .ok_or("Missing thread")?
                        .into();
                    let label: String = title
                        .chars()
                        .filter(|c| {
                            !c.is_control()
                                && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                        })
                        .take(90)
                        .collect();
                    send(
                        &mut ws,
                        3,
                        "thread/name/set",
                        json!({"threadId":thread,"name":format!("Next · {label}")}),
                    )?;
                }
                3 => {
                    if !eligible() || !active() || Instant::now() >= deadline {
                        break;
                    }
                    let text = format!(
                        "Next notification only. Task ID {task}. No work is authorized. Do not investigate, use tools or delegate. Wait for explicit approval. Reply only with this exact question: {QUESTION}"
                    );
                    send(
                        &mut ws,
                        4,
                        "turn/start",
                        json!({"threadId":thread,"effort":"low","environments":[],
                        "multiAgentMode":"explicitRequestOnly","input":[{"type":"text","text":text}]}),
                    )?;
                }
                4 => (),
                _ => return Err("Unexpected response".into()),
            }
            expected += 1;
        }
        Err("Stopped or timed out".into())
    })();
    if let Some(id) = turn {
        let _ = send(
            &mut ws,
            5,
            "turn/interrupt",
            json!({"threadId":thread,"turnId":id}),
        );
    }
    let _ = ws.close(None);
    result
}
