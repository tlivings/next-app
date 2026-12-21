use crate::*;
use rusqlite::Transaction;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TaskWrite {
    Capture {
        input: CaptureTask,
        location: Location,
        reminder: Option<Reminder>,
        assignment: Option<String>,
    },
    Append(AppendNote),
    FileNote(AppendNote, NoteTarget),
    Correct(CorrectNote),
    Reorder(ReorderView),
    Update(Update),
    Delete(Deletion),
}

#[derive(Debug, PartialEq)]
pub struct WriteReceipt {
    pub state: SaveResult,
    pub sequence: Option<i64>,
    pub revision: Option<i64>,
}

impl WriteReceipt {
    pub(crate) fn accepted(sequence: i64, revision: i64) -> Self {
        Self {
            state: SaveResult::Accepted,
            sequence: Some(sequence),
            revision: Some(revision),
        }
    }
    pub fn saved(&self) -> Result<()> {
        self.admission().map(drop)
    }

    pub(crate) fn admission(&self) -> Result<Admission> {
        match self.state {
            SaveResult::Accepted => Ok(Admission::Accepted {
                sequence: self.sequence,
                revision: self.revision,
            }),
            SaveResult::Pending => Ok(Admission::Pending),
            SaveResult::Denied => Err(Error::Denied),
            SaveResult::Conflict => Err(Error::Stale),
            SaveResult::Uncertain => Err(Error::Uncertain),
        }
    }
}

impl Update {
    pub(crate) fn assigns_agent(&self, tx: &Transaction) -> Result<bool> {
        match &self.edit {
            Edit::SetAssignment { assignment, .. } => {
                participants::is_agent(tx, assignment.as_deref())
            }
            _ => Ok(false),
        }
    }
}

impl TaskWrite {
    pub(crate) fn assigns_agent(&self, tx: &Transaction) -> Result<bool> {
        match self {
            Self::Capture { assignment, .. } => participants::is_agent(tx, assignment.as_deref()),
            Self::Update(input) => input.assigns_agent(tx),
            _ => Ok(false),
        }
    }

    pub fn operation_id(&self) -> &str {
        match self {
            Self::Capture { input, .. } => &input.operation_id,
            Self::Append(n) | Self::FileNote(n, _) => &n.operation_id,
            Self::Correct(n) => &n.operation_id,
            Self::Reorder(r) => &r.operation_id,
            Self::Update(u) => &u.operation_id,
            Self::Delete(Deletion::Task(d)) => &d.operation_id,
            Self::Delete(Deletion::Note { operation_id, .. }) => operation_id,
        }
    }

    pub(crate) fn set_operation(&mut self, op: String) {
        match self {
            Self::Capture { input, .. } => input.operation_id = op,
            Self::Append(n) | Self::FileNote(n, _) => n.operation_id = op,
            Self::Correct(n) => n.operation_id = op,
            Self::Reorder(r) => r.operation_id = op,
            Self::Update(u) => u.operation_id = op,
            Self::Delete(Deletion::Task(d)) => d.operation_id = op,
            Self::Delete(Deletion::Note { operation_id, .. }) => *operation_id = op,
        }
    }

    pub(crate) fn task_id(&self) -> Option<&str> {
        match self {
            Self::Capture { input, .. } => Some(&input.task_id),
            Self::Append(n) => n.task_id.as_deref(),
            Self::FileNote(..) => None,
            Self::Correct(_) => None,
            Self::Reorder(r) => r.source.ids().first().map(String::as_str),
            Self::Update(u) => Some(&u.task_id),
            Self::Delete(Deletion::Task(d)) => Some(&d.task_id),
            Self::Delete(Deletion::Note { .. }) => None,
        }
    }

    pub(crate) fn validate_replication(&self) -> Result<()> {
        if self.operation_id().trim().is_empty() {
            return Err(Error::Invalid);
        }
        match self {
            Self::Capture {
                input,
                location: Location::Project(_),
                ..
            } => input.validate(),
            Self::Append(n) if n.task_id.is_some() => n.validate(),
            Self::Reorder(r) if r.view != SortView::Projects && !r.visible.is_empty() => Ok(()),
            Self::Correct(n) if !n.body.trim().is_empty() => Ok(()),
            Self::Update(u) => {
                if matches!(u.edit, Edit::SetTaskArea { .. }) {
                    return Err(Error::Denied);
                }
                if let Edit::ReorderTask { list, .. } = u.edit {
                    list.rank()?;
                }
                Ok(())
            }
            Self::Delete(_) => Ok(()),
            _ => Err(Error::Denied),
        }
    }

    pub(crate) fn check_input(
        &self,
        tx: &Transaction,
        access: Access,
        project: Option<&str>,
    ) -> Result<()> {
        access.authorize()?;
        if matches!(self, Self::FileNote(..))
            && (!matches!(access, Access::Owner) || project.is_some())
        {
            return Err(Error::Denied);
        }
        if matches!(access, Access::Agent)
            && ((project.is_none() && !crate::participants::is_library_agent(tx)?)
                || matches!(self, Self::Correct(_) | Self::Delete(_) | Self::Reorder(_))
                || matches!(self, Self::Update(u) if !u.edit.agent_allowed()))
        {
            return Err(Error::Denied);
        }
        match self {
            Self::Capture {
                reminder: Some(r), ..
            } => r.validate(tx)?,
            Self::Update(u) => {
                if let Some(r) = u.edit.reminder() {
                    r.validate(tx)?;
                }
            }
            _ => (),
        }
        Ok(())
    }

    pub(crate) fn check_scope(
        &self,
        tx: &Transaction,
        access: Access,
        project: Option<&str>,
    ) -> Result<()> {
        self.check_input(tx, access, project)?;
        if let Some(project) = project {
            let valid = match self {
                Self::Capture { location, .. } => {
                    matches!(location, Location::Project(id) if id == project)
                }
                Self::Correct(CorrectNote { note_id, .. })
                | Self::Delete(Deletion::Note { note_id, .. }) => tx
                    .prepare(
                        "SELECT 1 FROM note_history n JOIN tasks t ON t.id=n.task_id
                         WHERE n.id=? AND t.project_id=?",
                    )?
                    .exists(params![note_id, project])?,
                _ => tx
                    .prepare("SELECT 1 FROM tasks WHERE id=? AND project_id=?")?
                    .exists(params![self.task_id(), project])?,
            };
            if !valid {
                return Err(Error::Missing);
            }
        }
        Ok(())
    }

    pub(crate) fn execute(
        self,
        tx: &Transaction,
        access: Access,
        now: i64,
        project: Option<&str>,
    ) -> Result<(WriteReceipt, Changes)> {
        let mut changes = self.targets();
        let receipt = match self {
            Self::Capture {
                input,
                location,
                reminder,
                assignment,
            } => {
                let r =
                    Library::capture_one(tx, access, input, location, reminder, assignment, now)?;
                WriteReceipt::accepted(r.sequence, r.revision)
            }
            Self::Reorder(r) => {
                if !matches!(access, Access::Owner)
                    || r.view == SortView::Projects
                    || r.visible.is_empty()
                {
                    return Err(Error::Denied);
                }
                if let Some(scope) = project {
                    let mut check =
                        tx.prepare("SELECT 1 FROM tasks WHERE id=? AND project_id=?")?;
                    for id in &r.visible {
                        if !check.exists(params![id, scope])? {
                            return Err(Error::Stale);
                        }
                    }
                }
                WriteReceipt {
                    state: SaveResult::Accepted,
                    sequence: Some(r.apply(tx, now)?),
                    revision: None,
                }
            }
            Self::Update(u) => {
                let (r, refresh) = Library::update_scoped(tx, access, u, now, project)?;
                if !refresh {
                    changes = Changes::Unchanged;
                }
                WriteReceipt::accepted(r.sequence, r.revision)
            }
            Self::FileNote(n, target) => {
                let r = Library::append_to(tx, access, n, now, project, Some(target))?;
                WriteReceipt::accepted(r.sequence, r.revision)
            }
            Self::Append(n) => {
                let r = Library::append_one(tx, access, n, now, None)?;
                WriteReceipt::accepted(r.sequence, r.revision)
            }
            Self::Delete(input) => WriteReceipt {
                state: SaveResult::Accepted,
                sequence: Some(Library::delete_one(tx, access, input, now)?),
                revision: None,
            },
            Self::Correct(n) => {
                let r = Library::correct_one(tx, access, n, now)?;
                WriteReceipt::accepted(r.sequence, r.revision)
            }
        };
        Ok((receipt, changes))
    }
}
