use super::*;
use gtd_core::replication::{ReplicaStatus, SyncHealth};
use std::ffi::CString;

#[path = "../../../../sync/ios.rs"]
mod bridge;
fn other(device: &gtd_sync::Device, command: &str, input: &[u8]) -> gtd_sync::Result<()> {
    if command == "push" {
        return device.register_push(input);
    }
    Err("Unknown action".into())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn next_replica(
    directory: *const c_char,
    public_key: *const [u8; 32],
    private_key: *const [u8; 32],
    command: *const c_char,
    ticket: *const c_char,
    cancelled: extern "C" fn() -> bool,
) -> i32 {
    unsafe {
        bridge::perform(
            other,
            directory,
            public_key,
            private_key,
            command,
            ticket,
            cancelled,
        )
    }
}

pub type Callback = extern "C" fn(u64, *const c_char);
#[derive(Default)]
pub(super) struct Platform {
    pub callback: Option<Callback>,
    pub generation: u64,
    pub replica: bool,
    pub sync: Option<SyncHealth>,
    pub status: String,
    pub claim: String,
    pub alerts: String,
    pub alert_mask: u8,
    pub alert_handle: String,
    pub push_status: String,
    pub appearance: String,
    pub last_sync: String,
    pub resolve_from_settings: bool,
    pub project_only: bool,
    pub pull_start: Option<String>,
    pub pull_height: f32,
    pub pull_message: Option<&'static str>,
    pub refreshing: bool,
    pub pull_timer: u64,
    pub routing: Option<(String, i64)>,
    pub read: Read,
}

#[derive(Default)]
pub(super) struct Read {
    pub can_edit_policies: bool,
    pub policy: gtd_core::RetentionPolicy,
    pub aging: gtd_core::InactivityPolicy,
    pub people: Vec<gtd_core::Participant>,
    pub replica: Option<ReplicaStatus>,
    pub project_only: bool,
    pub activity: Vec<gtd_core::Activity>,
    pub activity_task: Option<String>,
    pub more_activity: bool,
    pub reviews: Vec<gtd_core::ReviewWindow>,
    pub available_review_scopes: Vec<Option<String>>,
    pub conflicts: Vec<gtd_core::replication::Conflict>,
    pub automation: gtd_core::AutomationSummary,
}

impl Platform {
    pub(super) fn sync_sheet(&self) -> Sheet {
        Sheet::Sync {
            from_settings: self.resolve_from_settings,
        }
    }

    pub fn call(&self, value: &str) {
        if let (Some(f), Ok(s)) = (self.callback, CString::new(value)) {
            f(self.generation, s.as_ptr());
        }
    }
    pub fn label(&self) -> &'static str {
        match self.sync {
            Some(SyncHealth::Synced) => "Synced",
            Some(SyncHealth::Syncing) => "Syncing",
            Some(SyncHealth::Failed) => "Sync failed",
            Some(SyncHealth::NotSynced) => "Out of date",
            None => "On iPhone",
        }
    }
}

impl Phone {
    pub(super) fn reminder(&mut self, value: &str, tx: &mut Tx) {
        if !matches!(self.sheet, Some(Sheet::Reminder(_))) || self.busy {
            return;
        }
        let local = (!value.is_empty()).then(|| value.to_owned());
        if let Some(Sheet::Reminder(Reminder::Task { draft, proposed })) = &mut self.sheet {
            *proposed = Some(local.clone());
            let save = draft.prepare(local, id);
            self.busy = true;
            self.send(Request::Reminder(save));
        } else {
            self.change(|f| f.local_reminder = local);
            self.back(tx);
        }
    }
    pub(super) fn publish(&mut self, read: Read) {
        self.host.project_only = read.project_only;
        self.host.read = read;
        if self.host.replica {
            let health = self.host.sync.unwrap_or(SyncHealth::NotSynced);
            let replica = self.host.read.replica.as_ref();
            self.host.sync = Some(
                if health != SyncHealth::Syncing
                    && SyncHealth::observed(replica) == Some(SyncHealth::Failed)
                {
                    SyncHealth::Failed
                } else {
                    health.recheck(replica)
                },
            );
        }
        if let Some(data) = &self.data {
            let mut plan = Vec::new();
            if !self.host.replica {
                for t in &data.data.tasks {
                    if t.reminder_day.is_none()
                        && let Some(ms) = t.reminder_ms
                    {
                        plan.push(
                            serde_json::json!({"id":t.id,"version":t.reminder_version,"ms":ms}),
                        );
                    }
                }
            }
            self.host
                .call(&format!("plan:{}", serde_json::Value::Array(plan)));
            if self.sheet.is_none()
                && let Some((id, version)) = self.host.routing.take()
            {
                if data
                    .data
                    .tasks
                    .iter()
                    .any(|t| t.id == id && t.reminder_version == version && t.reminder_ms.is_some())
                {
                    self.detail = Some(id);
                    self.topic = None;
                } else {
                    self.error = Some("This reminder is no longer current.");
                }
            }
        }
    }

    pub(super) fn sync_now(&mut self) {
        if self.host.sync == Some(SyncHealth::Syncing) {
            return;
        }
        if self.host.replica
            || (!self.host.claim.is_empty() && matches!(self.sheet, Some(Sheet::Sync { .. })))
        {
            self.host.sync = Some(SyncHealth::Syncing);
            self.host.call("sync");
        } else {
            self.send(Request::Refresh);
        }
    }

    pub(super) fn pull_key(&self) -> Option<String> {
        match self.sheet {
            Some(Sheet::Activity | Sheet::Unseen) if self.activity_task.is_none() =>
                Some("fields-Activity".into()),
            None if self.detail.is_none() && self.topic.is_none() => Some(self.list_key()),
            _ => None,
        }
    }

    fn pull_at_top(&self) -> Option<String> {
        self.pull_key().filter(|key| {
            self.scroll_offsets.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(key).copied().unwrap_or_default() <= 0.5
        })
    }

    pub(super) fn finish_pull(&mut self, ok: bool) {
        self.host.refreshing = false;
        self.host.pull_message = Some(if !ok {
            "Refresh failed"
        } else if self.host.replica {
            self.host.label()
        } else {
            "Updated"
        });
        self.host.call(&format!("expire-pull:{}", self.host.pull_timer));
    }

    fn event(&mut self, event: &str, tx: &mut Tx) {
        if let Some(token) = event.strip_prefix("expire-undo:") {
            if matches!(self.undo, Some(Undo::Visible(_, generation)) if token.parse() == Ok(generation)) {
                self.undo = None;
            }
            return;
        }
        if let Some(token) = event.strip_prefix("expire-pull:") {
            if token.parse() == Ok(self.host.pull_timer) {
                self.host.pull_message = None;
                self.host.pull_height = 0.;
                self.animate_panel(tx);
            }
            return;
        }
        if let Some(distance) = event.strip_prefix("pull-distance:") {
            if self.host.pull_start.is_none() {
                tx.live_only();
                return;
            }
            let Ok(distance) = distance.parse::<u16>() else { return };
            if distance >= 60 && self.host.pull_message.is_none() && !self.busy
                && self.host.sync != Some(SyncHealth::Syncing)
            {
                self.host.call("pull-haptic");
            }
            self.host.pull_message = (distance >= 60).then_some("Release to refresh");
            self.host.pull_height = f32::from(distance.min(60)) * (56. / 60.)
                + f32::from(distance.saturating_sub(60)) * 0.15;
            tx.instant();
            return;
        }
        if let Some(code) = event.strip_prefix("claim:") {
            self.host.claim = code.into();
            if code != "Approved" && self.sheet.is_none() {
                self.sheet = Some(Sheet::Sync {
                    from_settings: false,
                });
            }
            self.host.status = if code == "Approved" {
                "Sync now to open the shared library."
            } else {
                "Compare the code on the approving device."
            }
            .into();
        } else if let Some(value) = event.strip_prefix("alert-options:") {
            if let Some((mask, handle)) = value.split_once(':') {
                self.host.alert_mask = mask.parse().unwrap_or_default();
                self.host.alert_handle = handle.into();
            }
        } else if let Some(status) = event.strip_prefix("push-status:") {
            self.host.push_status = status.into();
        } else if let Some(status) = event.strip_prefix("alerts:") {
            self.host.alerts = status.into();
        } else if let Some(appearance) = event.strip_prefix("appearance:") {
            self.host.appearance = appearance.into();
        } else if let Some(time) = event.strip_prefix("last-sync:") {
            self.host.last_sync = time.into();
        } else if let Some(message) = event.strip_prefix("notice:") {
            self.host.status = message.into();
            if self.sheet.is_none() {
                self.sheet = Some(Sheet::Sync {
                    from_settings: false,
                });
            }
        } else if let Some(message) = event.strip_prefix("error:") {
            self.host.status = message.into();
            self.host.sync = Some(SyncHealth::Failed);
        } else if let Some(route) = event.strip_prefix("route:") {
            if let Some((id, version)) = route.rsplit_once(':')
                && let Ok(v) = version.parse()
            {
                self.host.routing = Some((id.into(), v));
                self.send(Request::Refresh);
            }
        } else if let Some(value) = event.strip_prefix("date:") {
            self.reminder(value, tx);
        } else if let Some(value) = event.strip_prefix("capture-date:") {
            if matches!(self.sheet, Some(Sheet::Capture)) && !self.busy {
                if !value.is_empty() {
                    self.change(|fields| fields.local_reminder = Some(value.to_owned()));
                }
                tx.focus("editor", false);
            }
        } else {
            match event {
                "quick-entry" => self.quick_entry(tx),
                "drag" if !self.host.refreshing && self.row_drag.is_none() => {
                    self.host.pull_start = self.pull_at_top();
                    if self.host.pull_start.is_some() {
                        self.host.pull_timer += 1;
                        self.host.pull_message = None;
                        self.host.pull_height = 0.;
                    }
                }
                "pull" | "cancel-pull" if self.host.pull_start.is_some() => {
                    let released = self.host.pull_start.take() == self.pull_at_top() && event == "pull" && !self.busy;
                    if !released && self.host.pull_height == 0. {
                        return;
                    }
                    self.host.pull_message = None;
                    self.host.pull_height = 0.;
                    self.animate_panel(tx);
                    if released {
                        self.host.refreshing = true;
                        self.host.pull_height = 56.;
                        self.host.pull_message = Some(if self.host.replica { "Syncing…" } else { "Refreshing…" });
                        self.sync_now();
                    }
                }
                "foreground" => {
                    self.send(Request::Refresh);
                    if self.host.replica {
                        self.sync_now();
                    }
                }
                "syncing" => self.host.sync = Some(SyncHealth::Syncing),
                "synced" | "pending" | "failed" | "offline" | "approval" | "stopped" => {
                    let status = match event {
                        "offline" => "Cannot reach the authority. Changes stay on this phone.",
                        "approval" => "Waiting for approval. Compare the code, then retry.",
                        "failed" => "Review pending changes and access.",
                        "stopped" => "Sync stopped. Retry to check for changes.",
                        _ => "",
                    }
                    .into();
                    self.send(Request::Reconcile(
                        match event {
                            "synced" => SyncHealth::Synced,
                            "failed" => SyncHealth::Failed,
                            _ => SyncHealth::NotSynced,
                        },
                        status,
                    ));
                }
                _ => {}
            }
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn next_event(handle: *mut c_void, event: *const c_char) {
    let Ok(value) = unsafe { CStr::from_ptr(event) }.to_str() else {
        return;
    };
    let value = value.to_owned();
    unsafe { &*handle.cast::<AppHandle<Phone>>() }.update(move |s, tx| s.event(&value, tx));
}
