use super::{Error, Owner, Request, id, mpsc};
use gtd_core::agents::{Change, Client, Directory, LIBRARY_SCOPE, Manage, Registry};
use gtd_core::{InactivityPolicy, RetentionPolicy, SetInactivityPolicy};

#[derive(Clone, Copy, PartialEq)]
pub enum Scope {
    Device,
    Agents,
    Sync,
    Library,
}

pub struct DeviceAccess {
    pub enabled: bool,
    pub clients: Vec<(Client, String)>,
}

#[derive(Clone, Copy)]
pub enum Rule {
    Next,
    Later,
    Retention,
    Completed,
}

impl Rule {
    pub fn days(
        self,
        policy: InactivityPolicy,
        retention: gtd_core::RetentionPolicy,
    ) -> Option<u32> {
        match self {
            Self::Next => policy.next_days,
            Self::Later => policy.later_days,
            Self::Retention => retention.dropped,
            Self::Completed => retention.completed,
        }
    }

    pub fn input(self, s: &mut Preferences, key: &str, original: u32) {
        let Some(edit) = s.day_edit.as_ref().filter(|e| e.key == key) else {
            return;
        };
        let days = edit
            .input
            .text
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|v| *v > 0);
        self.set(s, Some(days.unwrap_or(original)));
    }

    pub fn set(self, s: &mut Preferences, days: Option<u32>) {
        s.invalidate_preview();
        match self {
            Self::Next => s.draft.next_days = days,
            Self::Later => s.draft.later_days = days,
            Self::Retention => s.retention_draft.dropped = days,
            Self::Completed => s.retention_draft.completed = days,
        }
        s.status = None;
    }
}

pub struct DayEdit {
    pub key: &'static str,
    pub original: u32,
    pub input: rune::TextEdit,
}

struct Preview {
    policy: RetentionPolicy,
    plan: gtd_core::RetentionPreview,
}

pub struct Preferences {
    pub alerts: gtd_core::alerts::Preferences,
    pub alert_handle: rune::TextEdit,
    pub enable_mentions: bool,
    pub alert_status: Option<&'static str>,
    pub notification_permission: rune_notify::Permission,
    pub listener: crate::codex::Status,
    pub appearance: super::appearance::Appearance,
    pub hotkey: super::hotkey::Hotkey,
    worker: mpsc::Sender<Request>,
    pub scope: Scope,
    pub onboarding: Onboarding,
    pub sync: super::sync::Panel,
    pub access: Option<DeviceAccess>,
    pub replica_status: Result<Option<gtd_core::replication::ReplicaStatus>, Error>,
    pub loading_replica: bool,
    pub loading_clients: bool,
    pub access_status: Option<&'static str>,
    pub saved: Option<InactivityPolicy>,
    pub day_edit: Option<DayEdit>,
    pub draft: InactivityPolicy,
    pub retention_draft: RetentionPolicy,
    pub saved_retention: RetentionPolicy,
    preview: Option<Preview>,
    pub pending: bool,
    pub status: Option<&'static str>,
}

impl Preferences {
    pub fn save_alerts(&mut self, toggle: u8) {
        let mut next = self.alerts.clone();
        next.mask ^= toggle;
        next.handle = self
            .alert_handle
            .text
            .trim()
            .trim_start_matches('@')
            .to_lowercase();
        if !next.valid() {
            self.alert_status = Some("Enter your @handle for mentions.");
            return;
        }
        self.alert_handle = rune::TextEdit::new(next.handle.clone());
        if next == self.alerts {
            self.alert_status = None;
            return;
        }
        self.alerts = next.clone();
        self.alert_status = None;
        let _ = self.worker.send(Request::Alerts(next));
        if toggle != 0 && self.alerts.mask & toggle != 0 {
            crate::notifications::enable(self.worker.clone());
        }
    }
    pub fn edit_days(&mut self, key: &'static str, original: u32) {
        let mut input = rune::TextEdit::new(original.to_string());
        input.anchor = 0;
        self.day_edit = Some(DayEdit {
            key,
            original,
            input,
        });
    }

    pub fn end_days(&mut self, key: &str) {
        if self.day_edit.as_ref().is_some_and(|e| e.key == key) {
            self.day_edit = None;
        }
    }
    pub fn new(
        worker: mpsc::Sender<Request>,
        hotkey: super::hotkey::Hotkey,
        appearance: super::appearance::Appearance,
    ) -> Self {
        let mut settings = Self {
            alerts: Default::default(),
            alert_handle: rune::TextEdit::new(""),
            enable_mentions: false,
            alert_status: None,
            notification_permission: rune_notify::Permission::Unavailable,
            listener: Default::default(),
            appearance,
            hotkey,
            worker,
            access: None,
            onboarding: Onboarding::new(),
            sync: Default::default(),
            replica_status: Ok(None),
            loading_replica: false,
            loading_clients: false,
            access_status: None,
            scope: Scope::Device,
            saved: None,
            day_edit: None,
            draft: InactivityPolicy::default(),
            retention_draft: RetentionPolicy::default(),
            saved_retention: RetentionPolicy::default(),
            preview: None,
            pending: false,
            status: None,
        };
        settings.select(Scope::Device);
        settings
    }

    pub fn sync_action(&mut self, action: super::sync::Action) {
        if self.sync.busy {
            return;
        }
        self.sync.busy = self.worker.send(Request::Sync(action)).is_ok();
        self.sync.message = if self.sync.busy {
            "Working…"
        } else {
            "Library unavailable."
        }
        .into();
    }

    pub fn refresh_replica(&mut self) {
        if self.loading_replica {
            return;
        }
        self.loading_replica = self.worker.send(Request::ReplicaStatus).is_ok();
        if !self.loading_replica {
            self.replica_status = Err(Error::Missing);
        }
    }

    pub fn start_codex(&mut self, generation: u64, id: i64, directory: &Directory) {
        if generation != self.onboarding.generation {
            return;
        }
        if let Some(epoch) = directory
            .clients
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.notification_epoch.clone())
        {
            let _ = self.worker.send(Request::StartCodex(id, epoch));
        } else {
            self.listener = crate::codex::Status::Paused;
        }
    }

    pub fn stop_codex(&mut self) {
        let _ = self.worker.send(Request::StopCodex);
    }

    pub fn acknowledge_codex(&mut self) {
        let _ = self.worker.send(Request::AcknowledgeCodex);
    }

    pub fn manage_agents(&mut self, action: Manage) {
        if self.onboarding.busy() {
            return;
        }
        self.onboarding.generation += 1;
        self.onboarding.message = if self
            .worker
            .send(Request::AgentAccess(self.onboarding.generation, action))
            .is_ok()
        {
            self.onboarding.request = AgentRequest::Active;
            "Checking main device…"
        } else {
            "Library unavailable."
        }
        .into();
    }

    pub fn agent_reply(
        &mut self,
        generation: u64,
        result: Result<Directory, String>,
        now: i64,
    ) -> Option<String> {
        if generation != self.onboarding.generation {
            return None;
        }
        match std::mem::replace(&mut self.onboarding.request, AgentRequest::Idle) {
            AgentRequest::Active if self.scope == Scope::Agents => {}
            AgentRequest::RefreshAfterDismissal if self.scope == Scope::Agents => {
                self.manage_agents(Manage::List);
                return None;
            }
            _ => return None,
        }
        let ticket = result.as_ref().ok().and_then(Directory::invitation_prompt);
        self.onboarding.receive(result, now);
        ticket
    }

    pub fn agents(&mut self, change: Option<Change>) {
        if self.loading_clients {
            return;
        }
        self.loading_clients = self.worker.send(Request::Clients(change)).is_ok();
        if !self.loading_clients {
            self.access = None;
        }
        self.access_status = (!self.loading_clients).then_some("Can’t reach the library.");
    }

    pub fn received_clients(&mut self, result: Result<DeviceAccess, Error>, changed: bool) {
        self.loading_clients = false;
        self.access = None;
        self.access_status = match result {
            Ok(rows) => {
                self.access = Some(rows);
                changed.then_some("Access updated")
            }
            Err(Error::Stale) => Some("Access changed elsewhere. Refresh and try again."),
            Err(_) => Some("Couldn’t verify agent access. Refresh to retry."),
        };
    }

    pub fn dirty(&self) -> bool {
        self.saved.is_some_and(|saved| {
            saved != self.draft || self.retention_draft != self.saved_retention
        })
    }

    pub fn select(&mut self, scope: Scope) {
        self.hotkey.recording = false;
        self.preview = None;
        self.scope = scope;
        if scope == Scope::Agents {
            if matches!(self.onboarding.request, AgentRequest::Dismissed) {
                self.onboarding.request = AgentRequest::RefreshAfterDismissal;
            }
            self.manage_agents(Manage::List);
        } else {
            self.onboarding.clear_secret();
        }
        if scope == Scope::Sync {
            self.refresh_replica();
        }
        if scope == Scope::Device {
            self.agents(None);
            self.refresh_replica();
        }
        if scope == Scope::Library && !self.dirty() {
            self.request(None);
        }
    }

    pub fn reset(&mut self) {
        self.hotkey.recording = false;
        self.onboarding.clear_secret();
        self.day_edit = None;
        self.preview = None;
        if !self.pending
            && let Some(policy) = self.saved
        {
            self.draft = policy;
            self.retention_draft = self.saved_retention;
            self.status = None;
        }
    }

    pub fn preview(&self) -> Option<&gtd_core::RetentionPreview> {
        self.preview
            .as_ref()
            .filter(|p| p.policy == self.retention_draft)
            .map(|p| &p.plan)
    }

    pub fn invalidate_preview(&mut self) {
        self.preview = None;
    }

    pub fn preview_ready(&mut self, policy: RetentionPolicy, plan: gtd_core::RetentionPreview) {
        if self.scope == Scope::Library && self.retention_draft == policy {
            self.preview = Some(Preview { policy, plan });
        }
    }

    pub fn save(&mut self) {
        if self.retention_draft != self.saved_retention && self.preview().is_none() {
            self.preview_retention();
        } else if self.dirty() {
            self.request(Some(self.draft.save_offer(id())));
        }
    }

    pub fn request(&mut self, input: Option<SetInactivityPolicy>) {
        if self.pending {
            return;
        }
        let saving = input.is_some();
        let plan = self
            .preview
            .take()
            .filter(|p| saving && p.policy == self.retention_draft)
            .and_then(|p| p.plan.confirmation(self.retention_draft, id));
        if saving && self.retention_draft != self.saved_retention && plan.is_none() {
            self.preview_retention();
            return;
        }
        self.pending = self.worker.send(Request::Inactivity(input, plan)).is_ok();
        self.status = Some(if !self.pending {
            "Couldn’t reach the library."
        } else if saving {
            "Saving…"
        } else {
            "Loading…"
        });
    }

    fn preview_retention(&mut self) {
        if self.pending {
            return;
        }
        self.status = None;
        self.pending = self
            .worker
            .send(Request::PreviewRetention(self.retention_draft))
            .is_ok();
        if !self.pending {
            self.status = Some("Library unavailable.");
        }
    }

    pub fn finish(&mut self, result: Result<(InactivityPolicy, bool, RetentionPolicy), Error>) {
        self.pending = false;
        self.status = match result {
            Ok((policy, stale, days)) => {
                self.saved_retention = days;
                self.saved = Some(policy);
                self.draft = policy;
                self.retention_draft = self.saved_retention;
                stale.then_some("Settings changed elsewhere. Review the latest values.")
            }
            Err(_) if self.dirty() => Some("Couldn’t save. Try again."),
            Err(_) => Some("Couldn’t load settings."),
        };
    }
}

pub fn policies(
    db: &impl gtd_core::Snapshots,
    stale: bool,
) -> Result<(InactivityPolicy, bool, RetentionPolicy), Error> {
    db.read_snapshot(|q| {
        Ok((
            q.inactivity_policy(Owner)?,
            stale,
            q.retention_policy(Owner)?,
        ))
    })
}

pub fn clients(db: &impl gtd_core::Queries, registry: &Registry) -> Result<DeviceAccess, Error> {
    let projects = db.projects(Owner)?;
    let clients = registry
        .clients(Owner)?
        .into_iter()
        .map(|client| {
            let name = if client.project == LIBRARY_SCOPE {
                "Entire library".into()
            } else {
                projects
                    .iter()
                    .find(|p| p.id == client.project)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| "Closed project".into())
            };
            (client, name)
        })
        .collect();
    Ok(DeviceAccess {
        enabled: registry.enabled()?,
        clients,
    })
}

#[derive(PartialEq)]
pub enum Confirmation {
    Idle,
    Verify(String),
    Revoke(i64),
}

#[test]
fn dismissed_invitation_never_copies_a_ticket_and_reopens_with_a_read() {
    let (worker, requests) = mpsc::channel();
    let hotkey = super::hotkey::Hotkey::load(std::env::temp_dir().join(id()), Box::new(|_| None));
    let appearance = super::appearance::Appearance::load(std::env::temp_dir().join(id()), |_| {});
    let mut settings = Preferences::new(worker, hotkey, appearance);
    settings.select(Scope::Agents);
    let generation = settings.onboarding.generation;
    settings
        .onboarding
        .confirm(Confirmation::Verify("invite".into()));
    settings.onboarding.code = rune::TextEdit::new("1234");
    settings.onboarding.confirm(Confirmation::Revoke(1));
    assert!(settings.onboarding.code.text.is_empty());
    settings.reset();
    settings.select(Scope::Agents);
    let old = Directory {
        endpoint: None,
        projects: vec![],
        pending: vec![],
        clients: vec![],
        ticket: Some("expired".into()),
        enabled: true,
    };
    assert!(settings.agent_reply(generation, Ok(old), 0).is_none());
    assert!(settings.onboarding.directory.is_none());
    assert!(
        matches!(requests.try_iter().last(), Some(Request::AgentAccess(next, Manage::List)) if next > generation)
    );
    settings.agent_reply(generation, Err("late".into()), 0);
    assert!(settings.onboarding.busy());
}

enum AgentRequest {
    Idle,
    Active,
    Dismissed,
    RefreshAfterDismissal,
}

pub struct Onboarding {
    pub directory: Option<Directory>,
    pub handle: rune::TextEdit,
    pub code: rune::TextEdit,
    pub project: Option<String>,
    pub edit: bool,
    pub confirmation: Confirmation,
    generation: u64,
    request: AgentRequest,
    pub message: String,
}

impl Onboarding {
    fn new() -> Self {
        Self {
            directory: None,
            handle: rune::TextEdit::new(""),
            code: rune::TextEdit::new(""),
            project: None,
            edit: false,
            confirmation: Confirmation::Idle,
            generation: 0,
            request: AgentRequest::Idle,
            message: String::new(),
        }
    }

    pub fn busy(&self) -> bool {
        !matches!(self.request, AgentRequest::Idle)
    }

    pub fn choose_library(&mut self, library: bool) {
        self.project = library.then(|| LIBRARY_SCOPE.to_owned());
        self.edit = false;
    }

    pub fn confirm(&mut self, confirmation: Confirmation) {
        self.code = rune::TextEdit::new("");
        self.confirmation = confirmation;
    }

    fn clear_secret(&mut self) {
        if self.busy() {
            self.request = AgentRequest::Dismissed;
        }
        if let Some(d) = self.directory.as_mut() {
            d.ticket = None;
        }
        self.confirm(Confirmation::Idle);
    }
    fn receive(&mut self, result: Result<Directory, String>, now: i64) {
        match result {
            Ok(mut d) => {
                let previous = self.directory.take();
                self.clear_secret();
                let created = d.ticket.is_some();
                if d.ticket.is_none()
                    && d.pending.iter().any(|i| !i.claimed)
                    && let Some(old) = previous
                    && old
                        .pending
                        .iter()
                        .map(|i| (&i.id, i.claimed))
                        .eq(d.pending.iter().map(|i| (&i.id, i.claimed)))
                {
                    d.ticket = old.ticket;
                }
                if created {
                    self.project = None;
                    self.handle = rune::TextEdit::new("");
                    self.edit = false;
                }
                if self.project.as_deref() != Some(LIBRARY_SCOPE)
                    && !d
                        .projects
                        .iter()
                        .any(|(id, _)| Some(id) == self.project.as_ref())
                {
                    self.project = match d.projects.as_slice() {
                        [(id, _)] => Some(id.clone()),
                        _ => None,
                    };
                }
                if let [invitation] = d.pending.as_slice()
                    && d.approval_offer(invitation, now).is_some()
                {
                    self.confirm(Confirmation::Verify(invitation.id.clone()));
                }
                self.message.clear();
                self.directory = Some(d);
            }
            Err(error) => {
                self.message = error;
                if !matches!(self.confirmation, Confirmation::Verify(_)) {
                    self.directory = None;
                }
            }
        }
    }
}
