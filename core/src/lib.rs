mod capture_draft;
pub mod copy;
pub mod edit_draft;
pub mod task_view;
pub use capture_draft::{CaptureDefaults, CaptureDraft, CaptureFields};
mod project_events;
pub use project_events::{ProjectEvent, ProjectEventKind};
mod participants;
pub use participants::{Mention, Participant, assignment_value, participant_handle};
mod library_write;
pub use library_write::LibraryWrite;
mod task_write;
pub use task_write::{TaskWrite, WriteReceipt};
mod interactive;
pub use interactive::{Admission, AgentCommands, Changes, CommandStatus, Interactive, Outcome};
mod application;
pub use application::{
    Application, Command, Commands, HostCommands, Intent, Key, Queries, SaveResult, Snapshots,
};
pub mod agents;
pub mod replication;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::Path;
mod search;
pub use search::{SearchGroup, SearchHit, SearchKind, SearchPage};
mod rediscover;
pub use rediscover::{ReviewCommand, ReviewDecision, ReviewItem, ReviewUndo, ReviewWindow};
mod retention;
pub use retention::{Dropped, PriorDisposition, RetentionPolicy, RetentionPreview};
mod inactivity;
mod maintenance;
pub use inactivity::{ApplyInactivity, InactivityAction, InactivityPolicy, SetInactivityPolicy};
mod activity;
pub mod alerts;
pub use activity::{Activity, AutomationSummary, CleanupRun, TaskEvent};
mod deletion;
pub use deletion::{DeleteTask, Deletion};
pub mod offers;
use offers::{Audience, TaskDisposition, TaskProjection};
mod conversion;
mod edit;
mod edit_effects;
mod notes;
pub use conversion::Conversion;
pub use notes::{AppendNote, CorrectNote, NoteReceipt, NoteRecord, NoteSubject, NoteTarget};
mod organization;
pub use organization::*;
mod order;
mod reminders;
pub use edit::{Change, CompletionResult, Edit, Update};
pub use order::Placement;
mod sorting;
pub use reminders::{
    DeliverReminder, Delivery, NativeReminders, Notification, Reminder, Reminders, reminders,
};
pub use sorting::{MoveSource, Ordering, ReorderView, SortMode, SortView};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CaptureTask {
    pub operation_id: String,
    pub task_id: String,
    pub title: String,
    pub next: bool,
}

impl CaptureTask {
    fn validate(&self) -> Result<()> {
        if [&self.title, &self.task_id, &self.operation_id]
            .iter()
            .any(|s| s.trim().is_empty())
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Receipt {
    pub command: CaptureTask,
    pub actor: String,
    pub revision: i64,
    pub sequence: i64,
}

#[derive(Debug, Default, PartialEq)]
pub struct Task {
    pub mentioned: Vec<String>,
    pub assignee_id: Option<String>,
    pub assigned_to: Option<String>,
    pub assignment: Option<String>,
    pub assignment_source: Option<String>,
    pub id: String,
    pub title: String,
    pub next: bool,
    pub revision: i64,
    pub actor: String,
    pub created_ms: i64,
    pub last_activity_ms: i64,
    pub activity_sequence: i64,
    pub created_local: String,
    pub reminder_ms: Option<i64>,
    pub maybe_later: bool,
    pub auto_shelved: bool,
    pub reminder_day: Option<String>,
    pub reminder_local: Option<String>,
    pub reminder_version: i64,
    pub delivery: Option<Delivery>,
    pub dropped: Option<Dropped>,
    pub completed_local: Option<String>,
    pub completed_ms: Option<i64>,
    pub result: Option<String>,
    pub project_id: Option<String>,
    pub area_id: Option<String>,
    pub note_count: usize,
}

#[derive(Debug, PartialEq)]
pub enum Error {
    PayloadTooLarge,
    Denied,
    Invalid,
    OperationConflict,
    Uncertain,
    TaskExists,
    NameTaken,
    NoteExists,
    OlderSchema,
    NewerSchema,
    BrokenReference,
    Missing,
    Completed,
    OpenTasks,
    ProjectClosed,
    Stale,
    TitleConflict(String),
    NoteConflict { current: String, revision: i64 },
    Storage(String),
}

impl Error {
    // Only fixed labels and the source location belong in diagnostics. Even
    // SQLite messages can contain user data, paths or SQL.
    #[track_caller]
    pub fn diagnose(&self, operation: &'static str) {
        use std::io::Write;
        let Some(kind) = self.diagnostic_kind() else {
            return;
        };
        let site = std::panic::Location::caller();
        let file = site.file().rsplit('/').next().unwrap_or("unknown");
        let _ = writeln!(
            std::io::stderr(),
            "next operation={operation} error={kind} site={file}:{}",
            site.line()
        );
    }

    fn diagnostic_kind(&self) -> Option<&'static str> {
        match self {
            Self::Invalid => Some("invalid"),
            Self::Storage(_) => Some("storage"),
            _ => None,
        }
    }
}

#[test]
fn diagnostics_exclude_payloads() {
    assert_eq!(Error::Invalid.diagnostic_kind(), Some("invalid"));
    assert_eq!(
        Error::Storage("private".into()).diagnostic_kind(),
        Some("storage")
    );
    assert_eq!(
        Error::TitleConflict("private".into()).diagnostic_kind(),
        None
    );
}

impl From<rusqlite::Error> for Error {
    #[track_caller]
    fn from(error: rusqlite::Error) -> Self {
        if let Some(failure) = error.sqlite_error() {
            use std::io::Write;
            let site = std::panic::Location::caller();
            let file = site.file().rsplit('/').next().unwrap_or("unknown");
            let _ = writeln!(
                std::io::stderr(),
                "next error=sqlite code={} site={file}:{}",
                failure.extended_code,
                site.line()
            );
        }
        Self::Storage(error.to_string())
    }
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy)]
pub enum Access<'a> {
    ProjectReader(&'a str),
    Owner,
    Agent,
    Denied,
}

impl<'a> Access<'a> {
    fn read_scope(self) -> Result<Option<&'a str>> {
        match self {
            Self::ProjectReader(id) => Ok(Some(id)),
            Self::Owner | Self::Agent => Ok(None),
            Self::Denied => Err(Error::Denied),
        }
    }

    fn authorize(self) -> Result<&'static str> {
        match self {
            Self::Agent => Ok("local-agent"),
            Self::Owner => Ok("local-owner"),
            Self::Denied | Self::ProjectReader(_) => Err(Error::Denied),
        }
    }
}

enum Decision {
    Replay(Receipt),
    Create(Receipt),
}

fn decide(
    actor: &str,
    command: CaptureTask,
    prior: Option<Receipt>,
    exists: bool,
) -> Result<Decision> {
    if let Some(receipt) = prior {
        if receipt.actor != actor || receipt.command != command {
            return Err(Error::OperationConflict);
        }
        return Ok(Decision::Replay(receipt));
    }
    command.validate()?;
    if exists {
        return Err(Error::TaskExists);
    }
    Ok(Decision::Create(Receipt {
        command,
        actor: actor.into(),
        revision: 1,
        sequence: 0,
    }))
}

const TASK_SELECT: &str = "SELECT t.*, dr.drop_id, dr.disposition, dr.prior_ms,dr.prior_day,dr.expires_ms,strftime('%Y-%m-%d %H:%M',dr.expires_ms/1000,'unixepoch','localtime') AS expires_local,dc.at_ms AS dropped_ms,dc.actor AS dropped_by,
    (SELECT confirmed_ms IS NOT NULL FROM reminder_deliveries d
        WHERE d.task_id=t.id AND d.reminder_version=t.reminder_version) AS confirmed,
    coalesce(t.reminder_ms,unixepoch(t.reminder_day,'utc')*1000) AS effective_ms,
    coalesce(t.reminder_day,strftime('%Y-%m-%d %H:%M',t.reminder_ms/1000,'unixepoch','localtime')) AS reminder_local, date(t.created_ms/1000,'unixepoch','localtime') AS created_local FROM task_detail t LEFT JOIN task_drops dr ON dr.task_id=t.id LEFT JOIN changes dc ON dc.operation_id=dr.drop_id";
const SCHEMA_VERSION: i64 = 37;
pub struct Library(Connection, u64);

impl Library {
    fn write<T>(
        &mut self,
        apply: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let tx = self.begin_write()?;
        let result = apply(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn data_version(&self) -> Result<i64> {
        Ok(self
            .0
            .pragma_query_value(None, "data_version", |row| row.get(0))?)
    }

    pub fn open_existing(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_current(path)
    }

    pub fn open_current(path: impl AsRef<Path>) -> Result<Self> {
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        Self::check_schema(db)
    }

    fn require_current(db: &Connection) -> Result<()> {
        match db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? {
            SCHEMA_VERSION => Ok(()),
            version if version > SCHEMA_VERSION => Err(Error::NewerSchema),
            0 => Err(Error::Invalid),
            _ => Err(Error::OlderSchema),
        }
    }

    fn check_schema(db: Connection) -> Result<Self> {
        Self::require_current(&db)?;
        participants::functions(&db)?;
        db.pragma_update(None, "foreign_keys", true)?;
        Self::from_connection(db)
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::bootstrap(Connection::open(path)?, false)
    }

    /// Open a selected replica without ever creating a replacement library.
    pub fn open_replica(path: impl AsRef<Path>) -> Result<Self> {
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        Self::bootstrap(db, true)
    }

    fn bootstrap(mut db: Connection, replica: bool) -> Result<Self> {
        participants::functions(&db)?;
        db.pragma_update(None, "foreign_keys", true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !replica && version == 0 && !tx.prepare("SELECT 1 FROM sqlite_schema")?.exists([])? {
            tx.execute_batch(include_str!("036.sql"))?;
            participants::install_triggers(&tx)?;
            tx.execute_batch(include_str!("037.sql"))?;
        } else if version == 36 {
            replication::changes::upgrade(&tx)?;
            tx.execute_batch(include_str!("037.sql"))?;
        }
        Self::require_current(&tx)?;
        if replica
            && !tx
                .prepare("SELECT 1 FROM host WHERE role='replica'")?
                .exists([])?
        {
            return Err(Error::Denied);
        }
        tx.commit()?;
        let mut library = Self::from_connection(db)?;
        library.retire_agent_defaults()?;
        Ok(library)
    }

    pub fn capture(
        &mut self,
        access: Access,
        command: CaptureTask,
        now_ms: i64,
    ) -> Result<Receipt> {
        self.capture_in(access, command, Location::Unfiled, now_ms)
    }

    pub fn capture_in(
        &mut self,
        access: Access,
        command: CaptureTask,
        location: Location,
        now_ms: i64,
    ) -> Result<Receipt> {
        self.capture_with_reminder(access, command, location, None, now_ms)
    }

    pub fn capture_with_reminder(
        &mut self,
        access: Access,
        command: CaptureTask,
        location: Location,
        reminder: Option<Reminder>,
        now_ms: i64,
    ) -> Result<Receipt> {
        self.capture_assigned(access, command, location, reminder, None, now_ms)
    }

    pub fn capture_assigned(
        &mut self,
        access: Access,
        command: CaptureTask,
        location: Location,
        reminder: Option<Reminder>,
        assignment: Option<String>,
        now_ms: i64,
    ) -> Result<Receipt> {
        self.write_affected(replication::Affected::task(Some(&command.task_id)), |tx| {
            Self::capture_one(tx, access, command, location, reminder, assignment, now_ms)
        })
    }

    fn capture_one(
        tx: &rusqlite::Transaction<'_>,
        access: Access,
        command: CaptureTask,
        location: Location,
        reminder: Option<Reminder>,
        assignment: Option<String>,
        now_ms: i64,
    ) -> Result<Receipt> {
        let actor = access.authorize()?;
        let assignment = assignment.map(|a| a.trim().to_owned());
        let intent = match &reminder {
            None => location.intent(),
            Some(r) => {
                r.validate(tx)?;
                serde_json::to_string(&(location.intent(), r.fields())).unwrap()
            }
        };
        let intent = match &assignment {
            Some(value) => serde_json::to_string(&(
                location.intent(),
                reminder.as_ref().map(Reminder::fields),
                value,
            ))
            .unwrap(),
            None => intent,
        };
        let prior=tx.query_row(
            "SELECT task_id,title,is_next,actor,revision,sequence,kind,intent FROM changes WHERE operation_id=?",
            [&command.operation_id],
            |row| {
                if row.get::<_,String>(6)?!="CaptureTask" || row.get::<_,String>(7)?!=intent {return Ok(None);}
                Ok(Some(Receipt {
                    command:CaptureTask{operation_id:command.operation_id.clone(),task_id:row.get(0)?,title:row.get(1)?,next:row.get(2)?},
                    actor:row.get(3)?,revision:row.get(4)?,sequence:row.get(5)?,
                }))
            }).optional()?.map(|r|r.ok_or(Error::OperationConflict)).transpose()?;
        let exists = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks WHERE id=?1 UNION ALL SELECT 1 FROM deleted_tasks WHERE id=?1)",
            [&command.task_id],
            |r| r.get(0),
        )?;
        let mut receipt = match decide(actor, command, prior, exists)? {
            Decision::Replay(receipt) => return Ok(receipt),
            Decision::Create(receipt) => receipt,
        };
        location.validate_capture(tx, access)?;
        let (area, project) = location.ids();
        let c = &receipt.command;
        let (at_ms, day) = reminder.as_ref().map(Reminder::fields).unwrap_or_default();
        if let Some(value) = &assignment {
            tx.execute("INSERT INTO participants(handle,name) SELECT participant_handle(?1),?1 WHERE ?1!='' ON CONFLICT DO NOTHING",[value])?;
        }
        tx.execute(
            "INSERT INTO tasks(id,title,is_next,revision,actor,created_ms,area_id,project_id,reminder_ms,reminder_day,reminder_version) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            params![c.task_id, c.title, c.next, receipt.revision, actor, now_ms,area,project,at_ms,day,reminder.is_some()],
        )?;
        if let Some(value) = assignment {
            tx.execute(
                "UPDATE tasks SET assignment=? WHERE id=?",
                params![value, c.task_id],
            )?;
        }
        receipt.sequence = tx.query_row(
            "INSERT INTO changes(operation_id,task_id,title,is_next,revision,actor,version,kind,intent,at_ms) VALUES(?,?,?,?,?,?,1,'CaptureTask',?,?) RETURNING sequence",
            params![c.operation_id,c.task_id,c.title,c.next,receipt.revision,actor,intent,now_ms], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO task_order(task_id,all_rank,next_rank) VALUES(?1,?2,?2)",
            params![c.task_id, receipt.sequence],
        )?;
        inactivity::touch(tx, &c.task_id, receipt.sequence, now_ms)?;
        activity::record(tx, access, receipt.sequence, None)?;
        Ok(receipt)
    }

    pub fn detail(&self, access: Access, id: &str) -> Result<Option<Task>> {
        let scope = access.read_scope()?;
        Ok(self
            .0
            .query_row(
                &format!("{TASK_SELECT} WHERE t.id=? AND (?2 IS NULL OR project_id=?2)"),
                params![id, scope],
                task,
            )
            .optional()?)
    }

    pub fn search_titles(&self, access: Access, query: &str) -> Result<Vec<Task>> {
        let scope = access.read_scope()?;
        let mut stmt = self.0.prepare(&format!(
            "{TASK_SELECT}
            WHERE instr(lower(t.title),lower(?))>0 AND (?2 IS NULL OR project_id=?2) ORDER BY t.created_ms DESC,t.id"
        ))?;
        Ok(stmt
            .query_map(params![query, scope], task)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn local_minute(&self, now_ms: i64) -> Result<String> {
        Ok(self.0.query_row(
            "SELECT strftime('%Y-%m-%d %H:%M', ?1/1000, 'unixepoch', 'localtime')",
            [now_ms],
            |r| r.get(0),
        )?)
    }

    pub fn local_date(&self, now_ms: i64) -> Result<String> {
        Ok(self.local_days(now_ms)?.0)
    }

    pub fn local_days(&self, now_ms: i64) -> Result<(String, String)> {
        Ok(self.0.query_row(
            "SELECT date(?1/1000,'unixepoch','localtime'), date(?1/1000,'unixepoch','localtime','-1 day')",
            [now_ms],
            |r| Ok((r.get(0)?,r.get(1)?)),
        )?)
    }

    pub fn rows(&self, access: Access, list: List) -> Result<Vec<Task>> {
        let scope = access.read_scope()?;
        if list == List::Reminders {
            let mut query = self.0.prepare_cached(&format!(
                "{TASK_SELECT} WHERE t.completed_ms IS NULL AND effective_ms IS NOT NULL
                 AND (?1 IS NULL OR t.project_id=?1) ORDER BY effective_ms,t.id"
            ))?;
            return Ok(query
                .query_map([scope], task)?
                .collect::<rusqlite::Result<_>>()?);
        }
        let order = match list {
            List::Dropped => "dc.at_ms DESC,dc.sequence",
            List::History => "t.completed_ms DESC,c.sequence",
            List::MaybeLater => "all_rank",
            _ => list.rank()?,
        };
        let completion = if list == List::History {
            "LEFT JOIN changes c ON c.sequence=(SELECT max(sequence) FROM changes WHERE task_id=t.id AND kind='CompleteTask')"
        } else {
            ""
        };
        let mut query = self.0.prepare_cached(&format!(
            "{TASK_SELECT} JOIN task_order o ON o.task_id=t.id
             {completion}
             WHERE (t.completed_ms IS NOT NULL)=? AND (NOT ? OR t.is_next) AND (?3 IS NULL OR t.project_id=?3)
             AND (dr.drop_id IS NOT NULL)=?5 AND t.maybe_later=?4 ORDER BY {order} DESC,t.id"
        ))?;
        Ok(query
            .query_map(
                params![
                    list == List::History,
                    list == List::Next,
                    scope,
                    list == List::MaybeLater,
                    list == List::Dropped
                ],
                task,
            )?
            .collect::<rusqlite::Result<_>>()?)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum List {
    All,
    Next,
    Reminders,
    History,
    MaybeLater,
    Dropped,
}

fn optional_text(row: &rusqlite::Row, name: &str) -> rusqlite::Result<Option<String>> {
    match row.get(name) {
        Err(rusqlite::Error::InvalidColumnName(_)) => Ok(None),
        result => result,
    }
}

fn task(row: &rusqlite::Row) -> rusqlite::Result<Task> {
    let reminder_ms = row.get::<_, Option<i64>>("reminder_ms")?;
    let confirmed = row.get::<_, Option<bool>>("confirmed")?;
    Ok(Task {
        mentioned: participants::mentioned(row)?,
        assignee_id: optional_text(row, "assignee_id")?,
        assigned_to: optional_text(row, "assigned_to")?,
        assignment: optional_text(row, "assignment")?,
        assignment_source: optional_text(row, "assignment_source")?,
        id: row.get("id")?,
        title: row.get("title")?,
        next: row.get("is_next")?,
        revision: row.get("revision")?,
        actor: row.get("actor")?,
        created_ms: row.get("created_ms")?,
        last_activity_ms: row.get("last_activity_ms")?,
        activity_sequence: row.get("activity_sequence")?,
        created_local: row.get("created_local")?,
        reminder_ms: row.get("effective_ms")?,
        maybe_later: row.get("maybe_later")?,
        auto_shelved: row.get("auto_shelved")?,
        reminder_day: row.get("reminder_day")?,
        delivery: reminder_ms.map(|_| match confirmed {
            None => Delivery::Pending,
            Some(false) => Delivery::Uncertain,
            Some(true) => Delivery::Confirmed,
        }),
        reminder_local: row.get("reminder_local")?,
        reminder_version: row.get("reminder_version")?,
        dropped: retention::dropped(row)?,
        completed_local: row.get("completed_local")?,
        completed_ms: row.get("completed_ms")?,
        result: row.get("body")?,
        project_id: row.get("project_id")?,
        area_id: row.get("effective_area_id")?,
        note_count: row.get("note_count")?,
    })
}

fn prior_change(
    tx: &Connection,
    operation_id: &str,
    kind: &str,
    intent: &str,
    actor: &str,
) -> Result<Option<i64>> {
    let prior = tx
        .query_row(
            "SELECT sequence,kind=? AND intent=? AND actor=? FROM changes WHERE operation_id=?",
            params![kind, intent, actor, operation_id],
            |r| Ok((r.get(0)?, r.get::<_, bool>(1)?)),
        )
        .optional()?;
    if let Some((seq, same)) = prior {
        return if same {
            Ok(Some(seq))
        } else {
            Err(Error::OperationConflict)
        };
    }
    Ok(None)
}
fn record_change(
    tx: &Connection,
    operation_id: &str,
    kind: &str,
    intent: &str,
    actor: &str,
    now: i64,
) -> Result<i64> {
    let sequence = tx.query_row(
        "INSERT INTO changes(operation_id,kind,intent,revision,actor,version,at_ms)
             VALUES(?,?,?,1,?,1,?) RETURNING sequence",
        params![operation_id, kind, intent, actor, now],
        |r| r.get(0),
    )?;
    Ok(sequence)
}
