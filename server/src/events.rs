use super::{Error, ProjectReader, Server, Value, json};
use gtd_core::{ProjectEventKind, Queries, Snapshots};
use rmcp::{
    ErrorData, RoleServer,
    model::{CustomNotification, CustomRequest, CustomResult, ErrorCode, ServerNotification},
    service::RequestContext,
};
use std::time::{Duration, Instant};

pub(super) const EXTENSION: &str = "io.modelcontextprotocol/events";
const SUBSCRIPTION: &str = "io.modelcontextprotocol/subscriptionId";
const INTERVAL: Duration = Duration::from_millis(150);
const EVENTS: [(&str, &str, ProjectEventKind); 4] = [
    (
        "task.captured",
        "A task was captured in this project.",
        ProjectEventKind::Capture,
    ),
    (
        "note.appended",
        "A note was appended to a project task.",
        ProjectEventKind::Note,
    ),
    (
        "mention.received",
        "This agent was mentioned on a project task or note.",
        ProjectEventKind::Mention,
    ),
    (
        "task.assigned",
        "The owner assigned you one task. Assignment alone does not authorize conversations or work. Verify the owner's separate notification opt-in before asking whether to start.",
        ProjectEventKind::Assignment,
    ),
];

type AssignmentStream = Option<(String, i64)>;

fn cursor(stream: &AssignmentStream, sequence: i64) -> Option<String> {
    stream
        .as_ref()
        .map(|(epoch, _)| format!("{epoch}:{sequence}"))
}

pub(super) fn forbidden() -> ErrorData {
    ErrorData::new(ErrorCode(-32024), "Forbidden", None)
}

async fn notify(ctx: &RequestContext<RoleServer>, method: &str, mut params: Value) -> bool {
    params["_meta"] = json!({(SUBSCRIPTION):ctx.id});
    let notification =
        CustomNotification::new(format!("notifications/events/{method}"), Some(params));
    tokio::select! {
        _=ctx.ct.cancelled()=>false,
        result=ctx.peer.send_notification(ServerNotification::CustomNotification(notification))=>result.is_ok(),
    }
}

// Shared only by subscriptions on the same bound store. Each stream still
// checks access and owns its filter, progress and delivery.
#[derive(Default)]
pub(super) struct Monitor {
    sample: Option<(Instant, i64)>,
}

impl Monitor {
    fn head(&mut self, db: &dyn Queries, project: &str, start: bool) -> Result<i64, Error> {
        if !start
            && let Some((at, head)) = self.sample
            && at.elapsed() < INTERVAL
        {
            return Ok(head);
        }
        let at = Instant::now();
        let head = db.project_event_head(ProjectReader(project))?;
        self.sample = Some((at, head));
        Ok(head)
    }
}

struct Subscription {
    after: i64,
    last: Instant,
}

enum Progress {
    Empty(i64),
    Delivered(i64),
    Heartbeat,
}

impl Subscription {
    fn update(&mut self, progress: Progress, now: Instant) {
        match progress {
            Progress::Empty(head) => self.after = self.after.max(head),
            Progress::Delivered(sequence) => {
                self.after = self.after.max(sequence);
                self.last = now;
            }
            Progress::Heartbeat => self.last = now,
        }
    }
}

#[test]
fn filtered_polls_do_not_postpone_heartbeats_or_rewind_delivery() {
    let start = Instant::now();
    let mut stream = Subscription {
        after: 5,
        last: start,
    };
    let later = start + INTERVAL;
    stream.update(Progress::Empty(7), later);
    assert_eq!((stream.after, stream.last), (7, start));
    stream.update(Progress::Delivered(8), later);
    stream.update(Progress::Empty(6), later);
    assert_eq!((stream.after, stream.last), (8, later));
}

impl Server {
    async fn event_read<T: Send + 'static>(
        &self,
        start: bool,
        codex: bool,
        read: impl FnOnce(&dyn Queries, &str, i64, AssignmentStream) -> Result<T, Error>
        + Send
        + 'static,
    ) -> Result<T, ErrorData> {
        let store = self.store.clone();
        let project = self.project.clone();
        let invited = matches!(self.launch, super::Launch::Invitation);
        tokio::task::spawn_blocking(move || {
            let mut store = store.lock().map_err(|_| Error::Denied)?;
            store
                .registry
                .access(&store.db, &project, store.credential.as_deref())?
                .permission()?;
            let assignment = if invited {
                let key = store.credential.as_deref().ok_or(Error::Denied)?;
                store.registry.notification_stream(&store.db, key, codex)?
            } else {
                None
            };
            let super::Store { db, events, .. } = &mut *store;
            db.read_snapshot(|q| {
                let head = events.head(q, &project, start)?;
                read(q, &project, head, assignment)
            })
        })
        .await
        .map_err(|_| ErrorData::internal_error("Event reader unavailable", None))?
        .map_err(|err| match err {
            Error::Denied => forbidden(),
            _ => ErrorData::internal_error("Event reader unavailable", None),
        })
    }

    pub(super) async fn events(
        &self,
        req: CustomRequest,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CustomResult, ErrorData> {
        if ctx.protocol_version().is_some_and(|v| v.has_initialize())
            || !matches!(req.method.as_str(), "events/list" | "events/stream")
        {
            return Err(ErrorData::new(
                ErrorCode::METHOD_NOT_FOUND,
                req.method,
                None,
            ));
        }
        let codex = req.method == "events/stream"
            && req.params.as_ref().is_some_and(|p| {
                p["name"] == "task.assigned"
                    && ctx.meta.get("next/codexNotifications") == Some(&json!(true))
            });
        let (mut after, mut assignment) = self
            .event_read(true, codex, |_, _, head, stream| Ok((head, stream)))
            .await?;
        let events = EVENTS.iter().filter(|(_, _, kind)| match kind {
            ProjectEventKind::Mention => self.identity.is_some(),
            ProjectEventKind::Assignment => assignment.is_some(),
            _ => true,
        });
        if req.method == "events/list" {
            let items=events.map(|(name,description,_)|json!({
                "name":name,"description":format!("{description} Read taskId with get_task for current state and offers."),"delivery":["push"],
                "inputSchema":{"type":"object","properties":{},"additionalProperties":false},
                "payloadSchema":{"type":"object","properties":{"taskId":{"type":"string"},"sourceId":{"type":"string"}},
                    "required":["taskId","sourceId"],"additionalProperties":false}
            })).collect::<Vec<_>>();
            return Ok(CustomResult::new(
                json!({"resultType":"complete","events":items}),
            ));
        }
        let invalid = || {
            ErrorData::invalid_params(
                "Expected event name, empty arguments and null or a saved assignment cursor",
                None,
            )
        };
        let params = req.params.ok_or_else(invalid)?;
        let name = params["name"].as_str().ok_or_else(invalid)?;
        let (_, _, kind) = events
            .into_iter()
            .find(|(n, _, _)| *n == name)
            .ok_or_else(|| {
                ErrorData::new(ErrorCode(-32023), "NotFound", Some(json!({"kind":"event"})))
            })?;
        if !matches!(kind, ProjectEventKind::Assignment) {
            assignment = None;
        }
        if !params["cursor"].is_null() {
            let (epoch, floor) = assignment.as_ref().ok_or_else(invalid)?;
            let (origin, position) = params["cursor"]
                .as_str()
                .and_then(|s| s.split_once(':'))
                .ok_or_else(invalid)?;
            let sequence = position.parse::<i64>().map_err(|_| invalid())?;
            if origin != epoch || !(*floor..=after).contains(&sequence) {
                return Err(invalid());
            }
            after = sequence;
        }
        if params.get("maxAgeMs").is_some_and(|n| n.as_u64().is_none())
            || params.get("arguments").is_some_and(|v| v != &json!({}))
        {
            return Err(invalid());
        }
        let ms = match params.get("heartbeatMs") {
            Some(n) => n
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(invalid)?
                .clamp(1000, 30000),
            None => 30000,
        };
        let mut active =
            json!({"cursor":cursor(&assignment, after),"truncated":false,"heartbeatMs":ms});
        if codex {
            active["codexNotifications"] = json!(true);
        }
        let mut alive = notify(&ctx, "active", active).await;
        let mut stream = Subscription {
            after,
            last: Instant::now(),
        };
        while alive {
            tokio::select! {
                _=ctx.ct.cancelled()=>break,
                _=tokio::time::sleep(INTERVAL)=>()
            }
            let after = stream.after;
            let expected = assignment.clone();
            let batch = self
                .event_read(false, codex, move |db, p, head, current| {
                    if expected.is_some() && current != expected {
                        return Err(Error::Denied);
                    }
                    let rows = if head > after {
                        db.project_events(ProjectReader(p), *kind, after)?
                    } else {
                        Vec::new()
                    };
                    Ok((head, rows))
                })
                .await;
            let (head, rows) = match batch {
                Ok(batch) => batch,
                Err(e) if e.code == ErrorCode(-32024) => {
                    notify(&ctx, "terminated", json!({"error":e})).await;
                    break;
                }
                Err(e) => {
                    alive = notify(&ctx, "error", json!({"error":e})).await;
                    continue;
                }
            };
            if rows.is_empty() {
                stream.update(Progress::Empty(head), Instant::now());
            }
            for row in rows {
                let sequence = row.sequence;
                alive = notify(
                    &ctx,
                    "event",
                    json!({
                        "name":name,"eventId":format!("{name}/{}",row.source_id),
                        "timestamp":row.timestamp,"cursor":cursor(&assignment, sequence),
                        "data":{"taskId":row.task_id,"sourceId":row.source_id}
                    }),
                )
                .await;
                if !alive {
                    break;
                }
                stream.update(Progress::Delivered(sequence), Instant::now());
            }
            if alive && stream.last.elapsed() >= Duration::from_millis(ms) {
                alive = notify(
                    &ctx,
                    "heartbeat",
                    json!({"cursor":cursor(&assignment, stream.after)}),
                )
                .await;
                if alive {
                    stream.update(Progress::Heartbeat, Instant::now());
                }
            }
        }
        Ok(CustomResult::new(
            json!({"resultType":"complete","_meta":{(SUBSCRIPTION):ctx.id}}),
        ))
    }
}
