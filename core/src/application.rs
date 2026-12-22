use crate::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq)]
pub enum SaveResult {
    Pending,
    Accepted,
    Conflict,
    Denied,
    Uncertain,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Key {
    pub actor: String,
    pub operation_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    LibraryV1(Box<LibraryWrite>),
    TaskV1(TaskWrite),
    ProjectV1 {
        project: Box<str>,
        write: TaskWrite,
    },
    CaptureV1(CaptureTask),
    AppendV1(AppendNote),
    RenameV1 {
        operation_id: String,
        task_id: String,
        expected: String,
        title: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Intent {
    pub actor: String,
    pub command: Command,
    pub after: Option<Key>,
}

impl Intent {
    pub fn key(&self) -> Key {
        Key {
            actor: self.actor.clone(),
            operation_id: match &self.command {
                Command::LibraryV1(w) => w.operation_id().into(),
                Command::CaptureV1(c) => c.operation_id.clone(),
                Command::TaskV1(w) | Command::ProjectV1 { write: w, .. } => w.operation_id().into(),
                Command::AppendV1(n) => n.operation_id.clone(),
                Command::RenameV1 { operation_id, .. } => operation_id.clone(),
            },
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.actor.trim().is_empty() {
            return Err(Error::Denied);
        }
        match &self.command {
            Command::LibraryV1(w) => {
                if w.operation_id().trim().is_empty() {
                    return Err(Error::Invalid);
                }
            }
            Command::CaptureV1(c) => c.validate()?,
            Command::TaskV1(w) | Command::ProjectV1 { write: w, .. } => w.validate_replication()?,
            Command::RenameV1 {
                operation_id,
                task_id,
                title,
                ..
            } => {
                if [operation_id, task_id, title]
                    .iter()
                    .any(|v| v.trim().is_empty())
                {
                    return Err(Error::Invalid);
                }
            }
            Command::AppendV1(n) => {
                n.validate()?;
                if n.task_id.is_none() {
                    return Err(Error::Invalid);
                }
            }
        }
        Ok(())
    }
}

macro_rules! channel {
    ($name:ident $(: $parent:ident)?, $receiver:ty, { $( $method:ident ( $( $arg:ident : $ty:ty ),* ) -> $out:ty; )* }) => {
        pub trait $name $(: $parent)? {
            $(fn $method(self: $receiver, $( $arg: $ty ),*) -> $out;)*
        }

        impl $name for Library {
            $(fn $method(self: $receiver, $( $arg: $ty ),*) -> $out {
                Library::$method(self, $( $arg ),*)
            })*
        }
    };
}

channel!(Queries, &Self, {
    ordering(access: Access) -> Result<Ordering>;
    replication_conflicts(access: Access) -> Result<Vec<replication::Conflict>>;
    command_status(access: Access, operation_id: &str) -> Result<Option<CommandStatus>>;
    installation_status(access: Access) -> Result<replication::InstallationStatus>;
    replica_status(access: Access) -> Result<Option<replication::ReplicaStatus>>;
    deletion_pending(access: Access) -> Result<bool>;
    can_run_shared_jobs() -> Result<bool>;
    alert_batch(access: Access, prior: &alerts::Cursor, preferences: alerts::Preferences, now: i64) -> Result<(alerts::Cursor,u8)>;
    list_mentions(project: &str, unread_only: bool, offset: usize) -> Result<Vec<Mention>>;
    project_event_head(access: Access) -> Result<i64>;
    project_events(access: Access, kind: ProjectEventKind, after: i64) -> Result<Vec<ProjectEvent>>;
    participants(access: Access) -> Result<Vec<Participant>>;
    data_version() -> Result<i64>;
    detail(access: Access, id: &str) -> Result<Option<Task>>;
    search_titles(access: Access, query: &str) -> Result<Vec<Task>>;
    local_date(now_ms: i64) -> Result<String>;
    local_days(now_ms: i64) -> Result<(String, String)>;
    rows(access: Access, list: List) -> Result<Vec<Task>>;
    note(access: Access, id: &str) -> Result<Option<NoteRecord>>;
    task_notes(access: Access, task_id: &str) -> Result<Vec<NoteRecord>>;
    search_notes(access: Access, query: &str) -> Result<Vec<NoteRecord>>;
    task_events(access: Access, task: &str, before: Option<i64>) -> Result<Vec<TaskEvent>>;
    automation_summary(access: Access) -> Result<AutomationSummary>;
    unseen(access: Access) -> Result<Vec<Activity>>;
    activity(access: Access, query: &str, area: Option<&str>, task: Option<&str>, limit: usize) -> Result<SearchPage>;
    search(access: Access, query: &str, area: Option<&str>, group: Option<SearchGroup>, limit: usize) -> Result<SearchPage>;
    areas(access: Access) -> Result<Vec<Area>>;
    completed_projects(access: Access) -> Result<Vec<CompletedProject>>;
    projects(access: Access) -> Result<Vec<Project>>;
    rediscover(access: Access, now: i64) -> Result<Vec<ReviewWindow>>;
    available_review_scopes(access: Access, now: i64) -> Result<Vec<Option<String>>>;
    local_reminder_ms(value: &str) -> Result<i64>;
    due_reminders(access: Access, now_ms: i64) -> Result<Vec<DeliverReminder>>;
    notification_removals(access: Access) -> Result<Vec<String>>;
    inactivity_policy(access: Access) -> Result<InactivityPolicy>;
    inactivity_candidates(access: Access, now_ms: i64, limit: usize) -> Result<Vec<ApplyInactivity>>;
    retention_policy(access: Access) -> Result<RetentionPolicy>;
    preview_cleanup(access: Access, policy: RetentionPolicy, now: i64) -> Result<RetentionPreview>;
    retention_days(access: Access) -> Result<Option<u32>>;
    preview_retention(access: Access, days: Option<u32>, now: i64) -> Result<RetentionPreview>;
});

// The application worker can run local jobs and manage drafts. Replicated
// owner edits go through Interactive, never an authority-only shortcut.
channel!(HostCommands, &mut Self, {
    checkpoint_capture(access: Access, draft: Option<&CaptureDraft>) -> Result<()>;
    recover_capture(access: Access) -> Result<Option<CaptureDraft>>;
    checkpoint_editors(access: Access, drafts: &[edit_draft::EditorDraft]) -> Result<()>;
    recover_editors(access: Access) -> Result<Vec<edit_draft::EditorDraft>>;
    capture_outcome(access: Access, draft: &mut CaptureDraft, now: i64) -> Result<Outcome>;
    save_participant(access: Access, person: Participant) -> Result<()>;
    set_sort(access: Access, view: SortView, mode: SortMode) -> Result<()>;
    run_maintenance(access: Access, now: i64, limit: usize) -> Result<usize>;
    dispatch_reminders(access: Access, now: i64, post: &mut dyn FnMut(Notification)->bool) -> Result<bool>;
    confirm_reminders(access: Access, ids: &[String], now: i64) -> Result<bool>;
    reconcile_reminders(access: Access, native: NativeReminders, now: i64) -> Result<bool>;
});

channel!(Commands: HostCommands, &mut Self, {
    submit_capture(access: Access, draft: &mut CaptureDraft, now: i64) -> Result<Admission>;
    replace_project_grant(access: Access, current: &replication::Route, projects: &[&str], actors: &[&str]) -> Result<replication::ProjectGrant>;
    install_project_grant(access: Access, grant: replication::ProjectGrant) -> Result<()>;
    resolve_replication(access: Access, key: &Key, resolution: replication::Resolution, now: i64) -> Result<()>;
    revoke_replication(access: Access, device: &str) -> Result<()>;
    withdraw_reminders(access: Access, remove: &mut dyn FnMut(&[&str])) -> Result<()>;
    write_library(access: Access, write: LibraryWrite, now: i64) -> Result<WriteReceipt>;
    write_tasks(access: Access, project: Option<&str>, writes: Vec<TaskWrite>, now: i64) -> Result<Vec<WriteReceipt>>;
    write_task(access: Access, project: Option<&str>, write: TaskWrite, now: i64) -> Result<WriteReceipt>;
    submit(access: Access, project: &str, intent: Intent, now: i64) -> Result<SaveResult>;
    capture(access: Access, command: CaptureTask, now_ms: i64) -> Result<Receipt>;
    capture_in(access: Access, command: CaptureTask, location: Location, now_ms: i64) -> Result<Receipt>;
    capture_with_reminder(access: Access, command: CaptureTask, location: Location, reminder: Option<Reminder>, now_ms: i64) -> Result<Receipt>;
    capture_assigned(access: Access, command: CaptureTask, location: Location, reminder: Option<Reminder>, assignment: Option<String>, now_ms: i64) -> Result<Receipt>;
    update(access: Access, input: Update, now_ms: i64) -> Result<Change>;
    update_in_project(project: &str, input: Update, now_ms: i64) -> Result<Change>;
    update_many(access: Access, inputs: Vec<Update>, now_ms: i64) -> Result<Vec<Change>>;
    append(access: Access, input: AppendNote, now_ms: i64) -> Result<NoteReceipt>;
    append_in_project(access: Access, project_id: &str, input: AppendNote, now_ms: i64) -> Result<NoteReceipt>;
    correct(access: Access, input: CorrectNote, now_ms: i64) -> Result<NoteReceipt>;
    create_area(access: Access, input: CreateArea, now: i64) -> Result<i64>;
    create_project(access: Access, input: CreateProject, now: i64) -> Result<i64>;
    change_area(access: Access, input: ChangeArea, now: i64) -> Result<i64>;
    close_project(access: Access, input: CloseProject, now: i64) -> Result<i64>;
    set_project_area(access: Access, input: SetProjectArea, now: i64) -> Result<i64>;
    manage(access: Access, op: &str, command: Management, now: i64) -> Result<i64>;
    delete(access: Access, input: Deletion, now: i64) -> Result<i64>;
    delete_many(access: Access, inputs: Vec<Deletion>, now: i64) -> Result<Vec<i64>>;
    review(access: Access, area: Option<&str>, op: &str, command: ReviewCommand, now: i64, draw: &mut dyn FnMut() -> u64) -> Result<i64>;
    deliver_reminder(access: Access, command: &DeliverReminder, now_ms: i64) -> Result<Option<Notification>>;
    confirm_delivery(access: Access, id: &str, now_ms: i64) -> Result<bool>;
    removal_requested(access: Access, ids: &[String]) -> Result<()>;
    set_inactivity_policy(access: Access, input: SetInactivityPolicy, now_ms: i64) -> Result<i64>;
    apply_inactivity(access: Access, input: ApplyInactivity, now_ms: i64) -> Result<Change>;
    set_retention(access: Access, op: &str, input: &RetentionPreview, now: i64) -> Result<i64>;
    save_policies(access: Access, policy: SetInactivityPolicy, retention: Option<(&str, &RetentionPreview)>, now: i64) -> Result<()>;
    expire_dropped(access: Access, now: i64, limit: usize) -> Result<usize>;
});

pub trait Application: HostCommands + Interactive + Snapshots {}
impl Application for Library {}

/// A consistent read can only pass query capabilities to its callback.
pub trait Snapshots: Queries {
    fn read_snapshot<T>(&self, read: impl FnOnce(&dyn Queries) -> Result<T>) -> Result<T>;
}

impl Snapshots for Library {
    fn read_snapshot<T>(&self, read: impl FnOnce(&dyn Queries) -> Result<T>) -> Result<T> {
        let tx = self.0.unchecked_transaction()?;
        let result = read(self)?;
        tx.commit()?;
        Ok(result)
    }
}
