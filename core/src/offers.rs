//! Borrowed snapshots of legal task commands. Submission still checks live state.
use crate::*;

#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskDisposition {
    Active,
    Next,
    MaybeLater,
    AutoShelved,
    Dropped,
    Completed,
}

impl TaskDisposition {
    pub fn editable(self) -> bool {
        !matches!(self, Self::Completed | Self::Dropped)
    }
    pub fn schedulable(self) -> bool {
        matches!(self, Self::Active | Self::Next)
    }
}

#[derive(Copy, Clone, PartialEq)]
pub enum Audience {
    Owner,
    AgentEditor,
    Reader,
}

/// The collection binds the destination even when it has no rows.
pub struct CaptureOffer {
    location: Location,
}

impl CaptureOffer {
    pub fn for_collection(audience: Audience, project: Option<&str>) -> Option<Self> {
        (audience != Audience::Reader).then(|| Self {
            location: project.map_or(Location::Unfiled, |p| Location::Project(p.into())),
        })
    }

    pub fn command(self, input: CaptureTask, assignment: Option<String>) -> TaskWrite {
        TaskWrite::Capture {
            input,
            location: self.location,
            reminder: None,
            assignment,
        }
    }
}

pub struct TaskProjection<'a> {
    pub task: &'a Task,
    pub disposition: TaskDisposition,
    pub offers: TaskOffers<'a>,
}

pub struct TaskOffers<'a> {
    pub finish: Option<Offer<'a, Ready<'a>>>,
    pub preview_delete: Option<DeletePreview<'a>>,
    pub toggle_next: Option<Offer<'a, Ready<'a>>>,
    pub restore: Option<Offer<'a, Ready<'a>>>,
    pub drop_task: Option<Offer<'a, Ready<'a>>>,
    pub toggle_later: Option<Offer<'a, Ready<'a>>>,
    pub schedule: Option<Offer<'a, Schedule>>,
    pub settle: Option<Offer<'a, Settle>>,
    pub rename: Option<Offer<'a, Rename<'a>>>,
    pub assign: Option<Offer<'a, Assign>>,
    pub reopen: Option<Offer<'a, Reopen>>,
    pub complete: Option<Offer<'a, Complete>>,
    pub append_note: Option<Offer<'a, Append>>,
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct Offer<'a, T> {
    pub task_id: &'a str,
    #[serde(flatten)]
    pub args: T,
}

impl<T> Offer<'_, T> {
    fn update(&self, operation_id: String, edit: Edit) -> TaskWrite {
        TaskWrite::Update(Update {
            operation_id,
            task_id: self.task_id.into(),
            edit,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Reopen {
    revision: i64,
}

impl Offer<'_, Reopen> {
    pub fn edit(self, slot: &task_view::Checked) -> Option<Edit> {
        if slot.id != self.task_id || slot.revision != self.args.revision {
            return None;
        }
        Some(Edit::ReopenTask {
            revision: self.args.revision,
            prior: slot.prior.clone(),
            reminder: slot.reminder.clone(),
            inherit_assignment: slot.inherit_assignment,
        })
    }
}

#[derive(Clone, Copy)]
pub enum Ready<'a> {
    Complete,
    Next(bool),
    Restore(&'a Dropped, bool),
    Drop(i64),
    Later(i64, bool),
}

impl Offer<'_, Ready<'_>> {
    pub fn edit(self) -> Edit {
        match self.args {
            Ready::Complete => Edit::CompleteTask { result: None },
            Ready::Next(next) => Edit::SetNext(next),
            Ready::Restore(saved, next) => saved.restore(next),
            Ready::Drop(revision) => Edit::DropTask { revision },
            Ready::Later(revision, later) => Edit::SetMaybeLater { revision, later },
        }
    }
    pub fn command(self, operation_id: String) -> TaskWrite {
        self.update(operation_id, self.edit())
    }
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct Rename<'a> {
    pub expected: &'a str,
}
impl Rename<'_> {
    pub fn edit(self, title: String) -> Edit {
        Edit::RenameTask {
            expected: self.expected.into(),
            title,
        }
    }
}
impl Offer<'_, Rename<'_>> {
    pub fn command(self, operation_id: String, title: String) -> TaskWrite {
        self.update(operation_id, self.args.edit(title))
    }
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct Assign {
    pub revision: i64,
}
impl Offer<'_, Assign> {
    pub fn command(self, operation_id: String, assignment: Option<String>) -> TaskWrite {
        self.update(
            operation_id,
            Edit::SetAssignment {
                revision: self.args.revision,
                assignment,
            },
        )
    }
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct Complete {
    pub revision: i64,
    pub next: bool,
}
impl Offer<'_, Complete> {
    pub fn command(self, operation_id: String, body: String) -> TaskWrite {
        self.update(
            operation_id,
            Edit::CompleteTask {
                result: Some(CompletionResult {
                    revision: self.args.revision,
                    next: self.args.next,
                    body,
                }),
            },
        )
    }
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct Append;
impl Offer<'_, Append> {
    pub fn command(
        self,
        operation_id: String,
        note_id: String,
        body: String,
        sources: Vec<String>,
    ) -> TaskWrite {
        TaskWrite::Append(AppendNote {
            operation_id,
            note_id,
            task_id: Some(self.task_id.into()),
            body,
            sources,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Schedule {
    pub expected_version: i64,
}
impl Offer<'_, Schedule> {
    pub fn command(self, operation_id: String, reminder: Option<Reminder>) -> TaskWrite {
        self.update(operation_id, self.edit(reminder))
    }
    pub fn edit(self, reminder: Option<Reminder>) -> Edit {
        let expected_version = self.args.expected_version;
        match reminder {
            Some(Reminder::Day(day)) => Edit::SetReminderDay {
                expected_version,
                day,
            },
            other => Edit::SetReminder {
                expected_version,
                at_ms: other.and_then(|r| r.fields().0),
            },
        }
    }
}
#[derive(Clone, Copy)]
pub struct Settle {
    pub expected_version: i64,
}
impl Offer<'_, Settle> {
    pub fn command(self, operation_id: String, make_next: bool) -> TaskWrite {
        self.update(operation_id, self.edit(make_next))
    }
    pub fn edit(self, make_next: bool) -> Edit {
        Edit::AcknowledgeReminder {
            expected_version: self.args.expected_version,
            make_next,
        }
    }
}

pub struct DeletePreview<'a>(&'a Task);

impl DeletePreview<'_> {
    pub fn confirm(self, operation_id: String, notes: &[NoteRecord]) -> Deletion {
        Deletion::Task(DeleteTask::preview(operation_id, self.0, notes))
    }
}

impl NoteRecord {
    pub fn delete_offer(&self, operation_id: String) -> Deletion {
        Deletion::Note {
            operation_id,
            note_id: self.id.clone(),
            revision: self.revision,
        }
    }
}

impl Task {
    pub fn disposition(&self) -> TaskDisposition {
        use TaskDisposition::*;
        if self.completed_ms.is_some() {
            Completed
        } else if self.dropped.is_some() {
            Dropped
        } else if self.maybe_later {
            if self.auto_shelved {
                AutoShelved
            } else {
                MaybeLater
            }
        } else if self.next {
            Next
        } else {
            Active
        }
    }

    pub(crate) fn reminder_due(&self, now_ms: i64) -> bool {
        self.reminder_ms.is_some_and(|at| at <= now_ms)
    }

    fn offer<T>(&self, args: T) -> Offer<'_, T> {
        Offer {
            task_id: &self.id,
            args,
        }
    }

    pub(crate) fn next_offer(&self) -> Offer<'_, Ready<'_>> {
        self.offer(match &self.dropped {
            Some(saved) => Ready::Restore(saved, true),
            None => Ready::Next(!self.next),
        })
    }

    pub fn projection(&self, audience: Audience, now_ms: i64) -> TaskProjection<'_> {
        let disposition = self.disposition();
        use crate::edit::EditRule;
        let due = self.reminder_due(now_ms);
        let allows =
            |rule: EditRule| rule.offered_to(audience) && rule.check(disposition, due).is_ok();
        let open = allows(EditRule::Open);
        let restore = self.dropped.as_ref().filter(|_| allows(EditRule::Restore));
        let revision = self.revision;
        let expected_version = self.reminder_version;
        TaskProjection {
            task: self,
            disposition,
            offers: TaskOffers {
                finish: open.then(|| self.offer(Ready::Complete)),
                preview_delete: (audience == Audience::Owner).then_some(DeletePreview(self)),
                reopen: allows(EditRule::Reopen).then(|| self.offer(Reopen { revision })),
                toggle_next: (open || restore.is_some()).then(|| self.next_offer()),
                restore: restore.map(|d| self.offer(Ready::Restore(d, false))),
                drop_task: open.then(|| self.offer(Ready::Drop(revision))),
                toggle_later: open.then(|| self.offer(Ready::Later(revision, !self.maybe_later))),
                schedule: allows(EditRule::Schedule)
                    .then(|| self.offer(Schedule { expected_version })),
                settle: allows(EditRule::Settle).then(|| self.offer(Settle { expected_version })),
                rename: allows(EditRule::Rename).then(|| {
                    self.offer(Rename {
                        expected: &self.title,
                    })
                }),
                assign: allows(EditRule::Assign).then(|| self.offer(Assign { revision })),
                complete: allows(EditRule::CompleteWithResult).then(|| {
                    self.offer(Complete {
                        revision,
                        next: self.next,
                    })
                }),
                append_note: (audience != Audience::Reader).then(|| self.offer(Append)),
            },
        }
    }
}
