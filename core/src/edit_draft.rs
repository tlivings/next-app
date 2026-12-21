use crate::{
    AppendNote, CorrectNote, Edit, Error, NoteRecord, Queries, Reminder, Result, Task, TaskWrite,
    Update,
};

use serde::{Deserialize, Serialize};

// Each editor defines which inputs make a retry identical. Allocate identity
// only after that check and keep the exact prepared command across restarts.
pub(crate) fn attempt<T: Clone>(
    slot: &mut Option<T>,
    same: impl FnOnce(&T) -> bool,
    build: impl FnOnce() -> Result<T>,
) -> Result<T> {
    if let Some(previous) = slot.as_ref().filter(|p| same(p)) {
        return Ok(previous.clone());
    }
    let value = build()?;
    *slot = Some(value.clone());
    Ok(value)
}

#[derive(Clone, Serialize, Deserialize)]
pub enum EditorDraft {
    Title(TitleDraft, String),
    Note(NoteDraft, String),
    Thread(NoteDraft, String),
    Reminder(ReminderDraft, String, bool),
}
impl EditorDraft {
    pub(crate) fn operation(&self) -> Option<&str> {
        match self {
            Self::Title(d, text) => d
                .attempt
                .as_ref()
                .filter(|u| matches!(&u.edit,Edit::RenameTask{title,..} if title==text))
                .map(|u| u.operation_id.as_str()),
            Self::Note(d, text) | Self::Thread(d, text) => d
                .attempt
                .as_ref()
                .filter(|w| match w {
                    TaskWrite::Correct(n) => n.body == *text,
                    TaskWrite::Append(n) | TaskWrite::FileNote(n, _) => n.body == *text,
                    _ => false,
                })
                .map(TaskWrite::operation_id),
            Self::Reminder(d, value, incomplete) => d
                .attempt
                .as_ref()
                .filter(|u| {
                    u.local
                        .as_ref()
                        .is_none_or(|local| !*incomplete && local == value)
                })
                .map(|u| u.operation_id.as_str()),
        }
    }
}

fn text(value: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(Error::Invalid);
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TitleDraft {
    pub task_id: String,
    original: String,
    pub conflict: Option<String>,
    attempt: Option<Update>,
}

impl TitleDraft {
    pub fn new(task: &Task) -> Self {
        Self {
            task_id: task.id.clone(),
            original: task.title.clone(),
            conflict: None,
            attempt: None,
        }
    }

    pub fn prepare(&mut self, title: &str, id: impl FnOnce() -> String) -> Result<Update> {
        text(title)?;
        let edit = crate::offers::Rename {
            expected: self.conflict.as_ref().unwrap_or(&self.original),
        }
        .edit(title.into());
        attempt(
            &mut self.attempt,
            |u| u.edit == edit,
            || {
                Ok(Update {
                    task_id: self.task_id.clone(),
                    operation_id: id(),
                    edit: edit.clone(),
                })
            },
        )
    }

    pub fn changed_elsewhere(&mut self, current: String) {
        self.conflict = Some(current);
        self.attempt = None;
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct NoteDraft {
    #[serde(default)]
    pub target: Option<crate::NoteTarget>,
    pub task_id: Option<String>,
    pub correction: Option<(String, i64)>,
    pub conflict: Option<String>,
    attempt: Option<TaskWrite>,
}

impl NoteDraft {
    pub fn operation_id(&self) -> Option<&str> {
        self.attempt.as_ref().map(TaskWrite::operation_id)
    }

    pub fn new(task_id: Option<String>) -> Self {
        Self {
            target: None,
            task_id,
            correction: None,
            conflict: None,
            attempt: None,
        }
    }

    pub fn edit(note: &NoteRecord) -> Self {
        Self {
            correction: Some((note.id.clone(), note.revision)),
            ..Self::new(note.task_id.clone())
        }
    }

    pub fn unchanged(&self, body: &str, records: &[NoteRecord]) -> bool {
        self.correction.as_ref().is_some_and(|(id, revision)| {
            records
                .iter()
                .any(|r| r.id == *id && r.revision == *revision && r.body == body)
        })
    }

    pub fn prepare(
        &mut self,
        body: &str,
        mut id: impl FnMut() -> String,
    ) -> Result<(String, TaskWrite)> {
        text(body)?;
        let write = attempt(
            &mut self.attempt,
            |w| match w {
                TaskWrite::Append(n) => self.target.is_none() && n.body == body,
                TaskWrite::FileNote(n, dest) => {
                    self.target.as_ref() == Some(dest) && n.body == body
                }
                TaskWrite::Correct(n) => n.body == body,
                _ => false,
            },
            || {
                let note_id = self
                    .correction
                    .as_ref()
                    .map(|(key, _)| key.clone())
                    .unwrap_or_else(&mut id);
                let operation_id = id();
                let write = match &self.correction {
                    Some((_, revision)) => TaskWrite::Correct(CorrectNote {
                        note_id: note_id.clone(),
                        revision: *revision,
                        operation_id,
                        body: body.into(),
                    }),
                    None => TaskWrite::Append(AppendNote {
                        note_id: note_id.clone(),
                        operation_id,
                        task_id: self.task_id.clone(),
                        body: body.into(),
                        sources: vec![],
                    }),
                };
                Ok(match (write, self.target.clone()) {
                    (TaskWrite::Append(n), Some(dest)) => TaskWrite::FileNote(n, dest),
                    (write, _) => write,
                })
            },
        )?;
        let id = match &write {
            TaskWrite::Append(n) | TaskWrite::FileNote(n, _) => &n.note_id,
            TaskWrite::Correct(n) => &n.note_id,
            _ => return Err(Error::Invalid),
        };
        Ok((id.clone(), write))
    }

    pub fn changed_elsewhere(&mut self, current: String, revision: i64) {
        if let Some((_, rev)) = &mut self.correction {
            *rev = revision;
            self.conflict = Some(current);
            self.attempt = None;
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ReminderDraft {
    pub task_id: String,
    version: i64,
    pub conflict: Option<Option<String>>,
    attempt: Option<ReminderSave>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReminderSave {
    task_id: String,
    operation_id: String,
    version: i64,
    local: Option<String>,
}

impl ReminderDraft {
    pub fn new(task: &Task) -> Self {
        Self {
            task_id: task.id.clone(),
            version: task.reminder_version,
            conflict: None,
            attempt: None,
        }
    }

    pub fn prepare(&mut self, local: Option<String>, id: impl FnOnce() -> String) -> ReminderSave {
        attempt(
            &mut self.attempt,
            |s| s.local == local,
            || {
                Ok(ReminderSave {
                    task_id: self.task_id.clone(),
                    operation_id: id(),
                    version: self.version,
                    local: local.clone(),
                })
            },
        )
        .expect("constructing a reminder attempt is infallible")
    }

    pub fn changed_elsewhere(&mut self, current: &Task) -> bool {
        if current.id != self.task_id
            || current.maybe_later
            || current.dropped.is_some()
            || current.completed_ms.is_some()
            || current.reminder_version == self.version
        {
            return false;
        }
        self.version = current.reminder_version;
        self.conflict = Some(current.reminder_local.clone());
        self.attempt = None;
        true
    }
}

impl ReminderSave {
    pub fn resolve(self, db: &impl Queries) -> Result<Update> {
        let expected_version = self.version;
        let edit = match self
            .local
            .map(|local| Reminder::from_local(db, &local))
            .transpose()?
        {
            Some(Reminder::Day(day)) => Edit::SetReminderDay {
                expected_version,
                day,
            },
            Some(Reminder::At(ms)) => Edit::SetReminder {
                expected_version,
                at_ms: Some(ms),
            },
            None => Edit::SetReminder {
                expected_version,
                at_ms: None,
            },
        };
        Ok(Update {
            task_id: self.task_id,
            operation_id: self.operation_id,
            edit,
        })
    }
}
