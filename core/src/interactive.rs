use crate::*;

#[derive(Debug, PartialEq)]
pub enum Admission {
    Pending,
    Accepted {
        sequence: Option<i64>,
        revision: Option<i64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandStatus {
    Pending,
    Reconciling,
    AwaitingProjection,
    Confirmed,
    Conflict,
    Reviewed,
    Denied,
    Uncertain,
}

impl From<TaskWrite> for LibraryWrite {
    fn from(write: TaskWrite) -> Self {
        Self::Task {
            project: None,
            write,
        }
    }
}

/// Authorized refresh hints. Pending targets may still be visible. A replay
/// may name the original targets, so these are never evidence of delivery.
#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Changes {
    Unchanged,
    Records {
        tasks: Vec<String>,
        notes: Vec<String>,
        deletion: bool,
    },
    Snapshot,
}

impl TaskWrite {
    pub(crate) fn targets(&self) -> Changes {
        let mut tasks = Vec::new();
        let mut notes = Vec::new();
        match self {
            Self::Capture { input, .. } => tasks.push(input.task_id.clone()),
            Self::Update(u) => {
                if matches!(u.edit, Edit::ReorderTask { .. }) {
                    return Changes::Snapshot;
                }
                tasks.push(u.task_id.clone());
                if let Some((prefix, _)) = u.edit.note_effect() {
                    notes.push(format!("{prefix}:{}", u.operation_id));
                }
            }
            Self::Append(n) | Self::FileNote(n, _) => {
                tasks.extend(n.task_id.iter().cloned());
                notes.push(n.note_id.clone());
            }
            Self::Correct(n) => notes.push(n.note_id.clone()),
            Self::Delete(Deletion::Task(d)) => {
                tasks.push(d.task_id.clone());
                notes.extend(d.notes.iter().map(|(id, _)| id.clone()));
            }
            Self::Delete(Deletion::Note { note_id, .. }) => notes.push(note_id.clone()),
            Self::Reorder(_) => return Changes::Snapshot,
        }
        Changes::Records {
            tasks,
            notes,
            deletion: matches!(self, Self::Delete(_)),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Outcome<P = ()> {
    pub operation_id: String,
    pub admission: Admission,
    pub changes: Changes,
    pub projection: Option<P>,
}

impl Outcome {
    /// The write has committed. A failed read must never replace its admission.
    pub fn project<P>(self, read: impl FnOnce() -> Result<P>) -> Outcome<Result<P>> {
        Outcome {
            operation_id: self.operation_id,
            admission: self.admission,
            changes: self.changes,
            projection: Some(read()),
        }
    }
}

pub(crate) struct Submission {
    pub operation_id: String,
    pub receipt: WriteReceipt,
    pub changes: Changes,
}

impl Submission {
    fn outcome(self) -> Result<Outcome> {
        Ok(Outcome {
            operation_id: self.operation_id,
            admission: self.receipt.admission()?,
            changes: self.changes,
            projection: None,
        })
    }
}

/// Scope is bound by the host. The transaction still checks the actor, grant
/// and current target. None requires a registered library agent.
pub struct AgentCommands<'a> {
    db: &'a mut Library,
    project: Option<&'a str>,
}

impl Library {
    pub fn agent_commands<'a>(&'a mut self, project: Option<&'a str>) -> AgentCommands<'a> {
        AgentCommands { db: self, project }
    }
}

impl AgentCommands<'_> {
    pub fn manage_project(self, write: LibraryWrite, now: i64) -> Result<Outcome> {
        if self.project.is_some() || !write.project_management() {
            return Err(Error::Denied);
        }
        // Library invitations are verified on the active authority.
        self.db.check_authority()?;
        self.db.dispatch(Access::Agent, write, now)
    }

    pub fn acknowledge_mention(self, id: &str) -> Result<()> {
        self.db
            .acknowledge_mention(self.project.unwrap_or(agents::LIBRARY_SCOPE), id)
    }

    /// Read through the same grant, including on replay. A task may have left
    /// scope since the write. Never substitute an unrestricted lookup.
    pub fn execute_projected(
        self,
        write: TaskWrite,
        now: i64,
    ) -> Result<Outcome<Result<Option<Task>>>> {
        let id = write.task_id().ok_or(Error::Invalid)?.to_owned();
        let scope = self.project.map_or(Access::Agent, Access::ProjectReader);
        let saved = self.db.agent_commands(self.project).execute(write, now)?;
        Ok(saved.project(|| self.db.detail(scope, &id)))
    }

    pub fn execute(self, write: TaskWrite, now: i64) -> Result<Outcome> {
        self.db.dispatch(
            Access::Agent,
            LibraryWrite::Task {
                project: self.project.map(str::to_owned),
                write,
            },
            now,
        )
    }
}

impl Library {
    fn dispatch(&mut self, access: Access, write: LibraryWrite, now: i64) -> Result<Outcome> {
        self.write_batch(access, vec![write], now)
            .inspect_err(|e| e.diagnose("dispatch"))?
            .remove(0)
            .outcome()
    }
}

/// Resolve the displayed offer once. Keep the operation ID and the original
/// command for retries. A projection failure leaves the admission intact.
///
/// ```
/// use gtd_core::{Access::Owner, Error, Interactive, Outcome, Task};
///
/// fn rename(client: &mut dyn Interactive, shown: &Task, op: String,
///           title: String, now: i64) -> Result<Outcome<Result<Option<Task>, Error>>, Error> {
///     let offer = shown.projection(gtd_core::offers::Audience::Owner, now)
///         .offers.rename.ok_or(Error::Stale)?;
///     let write = offer.command(op, title);
///     let saved = client.execute_outcome(Owner, write.into(), now)?;
///     Ok(saved.project(|| client.detail(Owner, &shown.id)))
/// }
/// ```
pub trait Interactive: Queries {
    fn execute_outcome(
        &mut self,
        access: Access,
        command: LibraryWrite,
        now: i64,
    ) -> Result<Outcome>;
    fn execute_batch(
        &mut self,
        access: Access,
        commands: Vec<TaskWrite>,
        now: i64,
    ) -> Result<Vec<Outcome>>;
    fn resolve_conflict(
        &mut self,
        access: Access,
        key: &Key,
        choice: replication::Resolution,
        now: i64,
    ) -> Result<()>;
    fn execute(&mut self, access: Access, command: LibraryWrite, now: i64) -> Result<Admission> {
        self.execute_outcome(access, command, now)
            .map(|result| result.admission)
    }
    fn execute_tasks(
        &mut self,
        access: Access,
        commands: Vec<TaskWrite>,
        now: i64,
    ) -> Result<Vec<Admission>> {
        Ok(self
            .execute_batch(access, commands, now)?
            .into_iter()
            .map(|r| r.admission)
            .collect())
    }
}

impl Interactive for Library {
    fn resolve_conflict(
        &mut self,
        access: Access,
        key: &Key,
        choice: replication::Resolution,
        now: i64,
    ) -> Result<()> {
        self.resolve_replication(access, key, choice, now)
    }

    fn execute_outcome(
        &mut self,
        access: Access,
        command: LibraryWrite,
        now: i64,
    ) -> Result<Outcome> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.dispatch(access, command, now)
    }

    fn execute_batch(
        &mut self,
        access: Access,
        commands: Vec<TaskWrite>,
        now: i64,
    ) -> Result<Vec<Outcome>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.write_batch(access, commands.into_iter().map(Into::into).collect(), now)
            .inspect_err(|e| e.diagnose("batch"))?
            .into_iter()
            .map(Submission::outcome)
            .collect()
    }
}
