use crate::{AppendNote, CorrectNote, Edit, Error, Result, Task, notes::trim_body};

pub(crate) struct TaskEffect<'a> {
    pub dropped_from: Option<crate::PriorDisposition>,
    pub task: Task,
    pub changed: bool,
    pub review: bool,
    pub note: Option<(&'static str, &'a str)>,
}

impl Edit {
    pub(crate) fn note_effect(&self) -> Option<(&'static str, &str)> {
        match self {
            Self::CompleteTask {
                result: Some(result),
            } => Some(("result", trim_body(&result.body))),
            Self::PutBack {
                body: Some(body), ..
            } => Some(("putback", trim_body(body))),
            _ => None,
        }
    }

    pub(crate) fn decide(&self, current: Task, now_ms: i64) -> Result<TaskEffect<'_>> {
        let before = current.revision;
        let dropped_from = if matches!(self, Self::DropTask { .. }) {
            use crate::{PriorDisposition as Prior, offers::TaskDisposition as State};
            match current.disposition() {
                State::Next => Some(Prior::Next),
                State::AutoShelved => Some(Prior::AutoShelved),
                State::MaybeLater => Some(Prior::MaybeLater),
                State::Active => Some(Prior::Active),
                State::Dropped | State::Completed => None,
            }
        } else {
            None
        };
        let task = self.apply(current, now_ms)?;
        let changed = task.revision != before;
        let note = self.note_effect();
        Ok(TaskEffect {
            dropped_from,
            task,
            changed,
            note,
            review: changed && !matches!(self, Self::ReorderTask { .. }),
        })
    }
}

impl AppendNote {
    pub(crate) fn decide(&self, parent_exists: bool, occupied: bool) -> Result<&str> {
        self.validate()?;
        if self.task_id.is_some() && !parent_exists {
            return Err(Error::Missing);
        }
        if occupied {
            return Err(Error::NoteExists);
        }
        Ok(trim_body(&self.body))
    }
}

pub(crate) struct Correction<'a> {
    pub body: &'a str,
    pub revision: i64,
    pub changed: bool,
}

impl CorrectNote {
    pub(crate) fn decide(&self, current: &str, revision: i64) -> Result<Correction<'_>> {
        if self.body.trim().is_empty() || self.operation_id.trim().is_empty() {
            return Err(Error::Invalid);
        }
        if self.revision != revision {
            return Err(Error::NoteConflict {
                current: current.to_owned(),
                revision,
            });
        }
        let body = trim_body(&self.body);
        Ok(Correction {
            body,
            revision: revision + 1,
            changed: current != body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminder_effect_uses_the_supplied_instant_and_occurrence() {
        let task = || Task {
            reminder_ms: Some(50),
            reminder_version: 2,
            revision: 7,
            ..Task::default()
        };
        let dismiss = Edit::AcknowledgeReminder {
            expected_version: 2,
            make_next: false,
        };
        let offered = |now| {
            task()
                .projection(crate::Audience::Owner, now)
                .offers
                .settle
                .is_some()
        };
        assert!(!offered(49));
        assert!(matches!(dismiss.decide(task(), 49), Err(Error::Stale)));
        assert!(offered(50));
        let effect = dismiss.decide(task(), 50).unwrap();
        assert!(effect.changed && effect.review);
        assert_eq!(effect.task.reminder_ms, None);
        assert_eq!(effect.task.reminder_version, 3);
        assert_eq!(effect.task.revision, 8);
        assert!(matches!(dismiss.decide(effect.task, 51), Err(Error::Stale)));
        let same = Edit::SetReminder {
            expected_version: 2,
            at_ms: Some(50),
        }
        .decide(task(), 49)
        .unwrap();
        assert!(!same.changed && !same.review);
        assert_eq!(same.task, task());
    }

    #[test]
    fn satisfied_title_needs_no_activity_or_review() {
        let task = Task {
            title: "Done".into(),
            revision: 3,
            ..Task::default()
        };
        let rename = Edit::RenameTask {
            expected: "Old".into(),
            title: "Done".into(),
        };
        let effect = rename.decide(task, 100).unwrap();
        assert!(!effect.changed && !effect.review);
        assert_eq!(effect.task.revision, 3);
        assert_eq!(effect.note, None);
    }
}
