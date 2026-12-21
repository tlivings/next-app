use crate::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureDefaults {
    pub location: Location,
    pub next: bool,
    pub reminder: bool,
}

impl CaptureDefaults {
    pub fn for_view(
        list: List,
        scope: Option<&Location>,
        project: Option<&str>,
        area: Option<&str>,
        in_next: bool,
    ) -> Option<Self> {
        if !matches!(list, List::All | List::Next | List::Reminders) {
            return None;
        }
        Some(Self {
            location: scope
                .cloned()
                .or_else(|| project.map(|id| Location::Project(id.into())))
                .or_else(|| area.map(|id| Location::Area(id.into())))
                .unwrap_or_default(),
            next: list == List::Next || in_next,
            reminder: list == List::Reminders,
        })
    }
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureFields {
    pub title: String,
    pub contextual: bool,
    pub location: Location,
    pub next: bool,
    pub assignee: String,
    pub incomplete_time: bool,
    pub local_reminder: Option<String>,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureDraft {
    #[serde(default)]
    note: bool,
    #[serde(default)]
    note_title: String,
    fields: CaptureFields,
    attempt: Option<CaptureTask>,
    assignment: Option<String>,
    reminder: Option<Reminder>,
}

impl CaptureDraft {
    pub fn note_title(&self) -> &str {
        &self.note_title
    }
    pub fn set_note_title(&mut self, title: &str) {
        if title != self.note_title {
            self.note_title = title.to_owned();
            self.attempt = None;
        }
    }
    pub fn is_note(&self) -> bool {
        self.note
    }

    pub fn set_note(&mut self, note: bool) {
        if self.note != note {
            self.note = note;
            self.attempt = None;
            self.reminder = None;
            self.assignment = None;
        }
    }

    pub fn fields(&self) -> &CaptureFields {
        &self.fields
    }

    pub fn attempt(&self) -> Option<&CaptureTask> {
        self.attempt.as_ref()
    }

    pub fn has_text(&self) -> bool {
        !self.fields.title.is_empty()
            || !self.fields.assignee.is_empty()
            || !self.note_title.is_empty()
    }

    pub fn edit(&mut self, fields: CaptureFields) {
        if self.fields != fields {
            *self = Self {
                fields,
                note: self.note,
                note_title: self.note_title.clone(),
                ..Self::default()
            };
        }
    }

    pub fn prepare(
        &mut self,
        make_next: bool,
        people: &[Participant],
        mut id: impl FnMut() -> String,
    ) -> Result<()> {
        if !self.note && self.fields.incomplete_time {
            return Err(Error::Invalid);
        }
        let next = !self.note && (self.fields.next || make_next);
        edit_draft::attempt(
            &mut self.attempt,
            |c| c.next == next,
            || {
                let input = CaptureTask {
                    operation_id: id(),
                    task_id: id(),
                    title: self.fields.title.clone(),
                    next,
                };
                input.validate()?;
                let value = self.fields.assignee.trim();
                self.assignment =
                    (!self.note && !value.is_empty()).then(|| assignment_value(people, value));
                Ok(input)
            },
        )?;
        Ok(())
    }
}

fn storage(err: impl std::fmt::Display) -> Error {
    Error::Storage(err.to_string())
}

impl Library {
    fn draft_path(&self, access: Access) -> Result<PathBuf> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let path = self
            .0
            .path()
            .filter(|p| !p.is_empty())
            .ok_or(Error::Missing)?;
        let key: String =
            self.0
                .query_row("SELECT hex(library)||'-'||hex(name) FROM host", [], |row| {
                    row.get(0)
                })?;
        let hash = ring::digest::digest(&ring::digest::SHA256, key.as_bytes());
        let suffix = hash.as_ref()[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        Ok(Path::new(path).with_added_extension(format!("{suffix}.capture")))
    }

    pub fn checkpoint_capture(
        &mut self,
        access: Access,
        draft: Option<&CaptureDraft>,
    ) -> Result<()> {
        self.write_draft(self.draft_path(access)?, draft)
    }

    pub fn checkpoint_editors(
        &mut self,
        access: Access,
        drafts: &[edit_draft::EditorDraft],
    ) -> Result<()> {
        self.write_draft(
            self.draft_path(access)?.with_extension("editors"),
            (!drafts.is_empty()).then_some(drafts),
        )
    }

    pub fn recover_editors(&mut self, access: Access) -> Result<Vec<edit_draft::EditorDraft>> {
        let path = self.draft_path(access)?.with_extension("editors");
        let bytes = match fs::read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            result => result.map_err(storage)?,
        };
        let saved: Vec<edit_draft::EditorDraft> =
            serde_json::from_slice(&bytes).map_err(storage)?;
        let mut drafts = vec![];
        for draft in saved {
            if let Some(op) = draft.operation()
                && self.draft_saved(access, op)?
            {
                continue;
            }
            drafts.push(draft);
        }
        self.checkpoint_editors(access, &drafts)?;
        Ok(drafts)
    }

    fn draft_saved(&self, access: Access, op: &str) -> Result<bool> {
        Ok(matches!(
            self.command_status(access, op)?,
            Some(
                CommandStatus::Pending
                    | CommandStatus::Reconciling
                    | CommandStatus::AwaitingProjection
                    | CommandStatus::Confirmed
                    | CommandStatus::Reviewed
            )
        ))
    }

    fn write_draft<T: Serialize + ?Sized>(&self, path: PathBuf, draft: Option<&T>) -> Result<()> {
        let temp = path.with_added_extension("tmp");
        if temp.try_exists().map_err(storage)? {
            fs::remove_file(&temp).map_err(storage)?;
        }
        let Some(draft) = draft else {
            return match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result.map_err(storage),
            };
        };
        let bytes = serde_json::to_vec(draft).map_err(storage)?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp).map_err(storage)?;
        let result = file
            .write_all(&bytes)
            .and_then(|_| file.sync_all())
            .and_then(|_| fs::rename(&temp, path));
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result.map_err(storage)
    }

    pub fn recover_capture(&mut self, access: Access) -> Result<Option<CaptureDraft>> {
        let bytes = match fs::read(self.draft_path(access)?) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result.map_err(storage)?,
        };
        let draft: CaptureDraft = serde_json::from_slice(&bytes).map_err(storage)?;
        if let Some(input) = draft.attempt()
            && self.draft_saved(access, &input.operation_id)?
        {
            self.checkpoint_capture(access, None)?;
            return Ok(None);
        }
        Ok(Some(draft))
    }

    pub fn submit_capture(
        &mut self,
        access: Access,
        draft: &mut CaptureDraft,
        now: i64,
    ) -> Result<Admission> {
        self.capture_outcome(access, draft, now)
            .map(|r| r.admission)
    }

    pub fn capture_outcome(
        &mut self,
        access: Access,
        draft: &mut CaptureDraft,
        now: i64,
    ) -> Result<Outcome> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let input = draft.attempt.clone().ok_or(Error::Invalid)?;
        if !draft.note
            && draft.reminder.is_none()
            && let Some(value) = &draft.fields.local_reminder
        {
            draft.reminder = Some(Reminder::from_local(self, value)?);
        }
        self.checkpoint_capture(access, Some(draft))?;
        let write = if draft.note {
            let location = draft.fields.location.clone();
            TaskWrite::FileNote(
                AppendNote {
                    operation_id: input.operation_id,
                    note_id: input.task_id,
                    task_id: None,
                    body: input.title,
                    sources: vec![],
                },
                NoteTarget::Independent {
                    location,
                    title: Some(draft.note_title.clone()),
                },
            )
        } else {
            TaskWrite::Capture {
                input,
                location: draft.fields.location.clone(),
                reminder: draft.reminder.clone(),
                assignment: draft.assignment.clone(),
            }
        };
        let outcome = self.execute_outcome(access, write.into(), now)?;
        let _ = self.checkpoint_capture(access, None);
        Ok(outcome)
    }
}
