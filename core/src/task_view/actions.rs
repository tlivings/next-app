use super::*;
use std::collections::HashSet;

/// Build the inverse from the task as it was displayed before the change.
/// The caller offers it only while the resulting revision is still current.
pub fn disposition_undo(task: &Task, input: &Update) -> Option<(&'static str, Vec<Edit>)> {
    let revision = task.revision + 1;
    let prior = if task.next {
        Edit::SetNext(true)
    } else {
        Edit::SetMaybeLater {
            revision,
            later: task.maybe_later,
        }
    };
    match input.edit {
        Edit::DropTask { .. } => {
            let mut edits = vec![Edit::RestoreTask {
                drop_id: input.operation_id.clone(),
                make_next: task.next,
            }];
            if task.maybe_later {
                edits.push(Edit::SetMaybeLater {
                    revision: revision + 1,
                    later: true,
                });
            }
            Some(("Moved to Dropped", edits))
        }
        Edit::SetMaybeLater { later: true, .. } if !task.maybe_later => {
            let mut edits = vec![prior];
            let expected_version = task.reminder_version + 1;
            if let Some(day) = &task.reminder_day {
                edits.push(Edit::SetReminderDay {
                    expected_version,
                    day: day.clone(),
                });
            } else if let Some(at_ms) = task.reminder_ms {
                edits.push(Edit::SetReminder {
                    expected_version,
                    at_ms: Some(at_ms),
                });
            }
            Some(("Moved to Maybe Later", edits))
        }
        Edit::SetMaybeLater { later: false, .. } if task.maybe_later => {
            Some(("Restored to All tasks", vec![prior]))
        }
        Edit::SetNext(true) if !task.next && task.maybe_later => {
            Some(("Moved to Next", vec![prior]))
        }
        Edit::SetNext(true) if !task.next => Some((
            "Moved to Next",
            vec![Edit::PutBack {
                revision,
                body: None,
            }],
        )),
        Edit::SetNext(false) if task.next => Some(("Removed from Next", vec![prior])),
        _ => None,
    }
}

// Bind only the facts needed by a selection. All buttons share one copy.
#[derive(Clone)]
pub struct EditableSelection(std::sync::Arc<[Target]>);

struct Target {
    id: String,
    revision: i64,
    location: Location,
    drop_id: Option<String>,
}

impl EditableSelection {
    pub fn is_single(&self) -> bool {
        self.0.len() == 1
    }

    pub fn matches(&self, selected: &HashSet<String>) -> bool {
        self.0.len() == selected.len() && self.0.iter().all(|t| selected.contains(&t.id))
    }

    fn updates(
        &self,
        mut id: impl FnMut() -> String,
        edit: impl Fn(&Target) -> Edit,
    ) -> Vec<Update> {
        self.0
            .iter()
            .map(|t| Update {
                operation_id: id(),
                task_id: t.id.clone(),
                edit: edit(t),
            })
            .collect()
    }

    pub fn assign(&self, assignment: Option<String>, id: impl FnMut() -> String) -> Vec<Update> {
        self.updates(id, |t| Edit::SetAssignment {
            revision: t.revision,
            assignment: assignment.clone(),
        })
    }

    pub fn move_to(&self, destination: Location, id: impl FnMut() -> String) -> Vec<Update> {
        self.updates(id, |t| Edit::MoveTask {
            expected: t.location.clone(),
            destination: destination.clone(),
        })
    }
}

enum BatchEdit {
    Next(bool),
    Later(bool),
    Restore,
    Drop,
    Complete,
}

pub struct BatchOffer {
    targets: EditableSelection,
    edit: BatchEdit,
}

impl BatchOffer {
    pub fn returns_from_later(&self) -> bool {
        matches!(self.edit, BatchEdit::Later(false))
    }

    pub fn commands(
        &self,
        selected: &HashSet<String>,
        id: impl FnMut() -> String,
    ) -> Result<Vec<Update>> {
        if !self.targets.matches(selected) {
            return Err(Error::Stale);
        }
        Ok(self.targets.updates(id, |t| match self.edit {
            BatchEdit::Next(next) if t.drop_id.is_none() => Edit::SetNext(next),
            BatchEdit::Next(_) | BatchEdit::Restore => Edit::RestoreTask {
                drop_id: t
                    .drop_id
                    .clone()
                    .expect("only dropped selections offer restore"),
                make_next: matches!(self.edit, BatchEdit::Next(true)),
            },
            BatchEdit::Later(later) => Edit::SetMaybeLater {
                revision: t.revision,
                later,
            },
            BatchEdit::Drop => Edit::DropTask {
                revision: t.revision,
            },
            BatchEdit::Complete => Edit::CompleteTask { result: None },
        }))
    }
}

#[derive(Default)]
pub struct SelectionOffers {
    pub edit: Option<EditableSelection>,
    pub restore: Option<BatchOffer>,
    pub make_next: Option<BatchOffer>,
    pub remove_next: Option<BatchOffer>,
    pub later: Option<BatchOffer>,
    pub complete: Option<BatchOffer>,
    pub drop_tasks: Option<BatchOffer>,
}

#[derive(Clone)]
pub struct MoveOffer {
    pub task_id: String,
    pub expected: Location,
}

impl MoveOffer {
    pub fn requires_confirmation(&self, destination: &Location) -> bool {
        matches!(self.expected, Location::Project(_))
            && !matches!(destination, Location::Project(_))
    }

    pub fn edit(self, destination: Location) -> Edit {
        Edit::MoveTask {
            expected: self.expected,
            destination,
        }
    }
}

#[derive(Clone, Copy)]
pub struct AreaOffer(i64);

impl AreaOffer {
    pub fn edit(self, area: Option<String>) -> Edit {
        Edit::SetTaskArea {
            revision: self.0,
            area,
        }
    }
}

impl<'a> TaskView<'a> {
    pub fn move_offer(&self, task: &Task) -> Option<MoveOffer> {
        task.disposition().editable().then(|| MoveOffer {
            task_id: task.id.clone(),
            expected: task.location(),
        })
    }

    pub fn area_offer(&self, task: &Task) -> Option<AreaOffer> {
        if let Some(id) = &task.project_id
            && self
                .projects
                .iter()
                .find(|p| p.id == *id)?
                .area_id
                .is_some()
        {
            return None;
        }
        task.disposition()
            .editable()
            .then_some(AreaOffer(task.revision))
    }

    pub fn selection_offers(&self, tasks: &[&Task]) -> SelectionOffers {
        let Some(first) = tasks.first() else {
            return SelectionOffers::default();
        };
        let editable = first.disposition().editable();
        let mut seen = HashSet::with_capacity(tasks.len());
        let mut any_next = false;
        for task in tasks {
            let eligible = if editable {
                task.disposition().editable()
            } else {
                self.projection(task).offers.restore.is_some()
            };
            if !eligible || !seen.insert(&task.id) {
                return SelectionOffers::default();
            }
            any_next |= task.next;
        }
        let targets = EditableSelection(
            tasks
                .iter()
                .map(|t| Target {
                    id: t.id.clone(),
                    revision: t.revision,
                    location: t.location(),
                    drop_id: t.dropped.as_ref().map(|d| d.id.clone()),
                })
                .collect(),
        );
        let offer = |edit| BatchOffer {
            targets: targets.clone(),
            edit,
        };
        SelectionOffers {
            restore: (!editable).then(|| offer(BatchEdit::Restore)),
            make_next: Some(offer(BatchEdit::Next(true))),
            remove_next: (editable && any_next).then(|| offer(BatchEdit::Next(false))),
            later: editable.then(|| offer(BatchEdit::Later(self.list != List::MaybeLater))),
            complete: editable.then(|| offer(BatchEdit::Complete)),
            drop_tasks: editable.then(|| offer(BatchEdit::Drop)),
            edit: editable.then_some(targets),
        }
    }

    pub fn projection<'t>(&self, task: &'t Task) -> TaskProjection<'t> {
        task.projection(Audience::Owner, self.clock_ms)
    }

    pub fn selectable(&self, task: &Task) -> bool {
        task.disposition() != TaskDisposition::Completed
            || self.list == List::History
            || self.kept.iter().any(|k| k.id == task.id)
    }

    pub fn can_reorder(&self, task: &Task) -> bool {
        task.disposition().editable()
            && matches!(self.list, List::All | List::Next | List::MaybeLater)
    }

    pub fn same_section(&self, source: &Task, target: &Task) -> bool {
        if self.project().is_some() {
            self.section_later(source) == self.section_later(target)
                && self.section_next(source) == self.section_next(target)
        } else {
            !self.grouped() || source.project_id == target.project_id
        }
    }

    pub fn can_reorder_with(&self, source: &Task, target: &Task) -> bool {
        self.can_reorder(source)
            && self.can_reorder(target)
            && self.same_section(source, target)
            && (!self.data.ordering.project_only || source.project_id == target.project_id)
    }

    pub fn action_target(&self, key: &str) -> Option<&'a Task> {
        self.action_target_in(key, self.visible())
    }

    /// Reuse this view's matching rows when rendering a list and its inspector together.
    pub fn action_target_in(
        &self,
        key: &str,
        mut rows: impl Iterator<Item = &'a Task>,
    ) -> Option<&'a Task> {
        if let Some(task) =
            rows.find(|task| task.id == key && !(self.section_later(task) && self.hides_later()))
        {
            return self.selectable(task).then_some(task);
        }
        if !self.shows_next_reminders() {
            return None;
        }
        let groups = self.reminders();
        groups
            .surfaced
            .into_iter()
            .chain(groups.upcoming.into_iter().filter(|_| self.upcoming_open))
            .find(|t| t.id == key)
    }

    fn shows_next_reminders(&self) -> bool {
        self.list == List::Next && !matches!(self.scope, Some(Location::Project(_)))
    }

    pub fn selectable_tasks(&self) -> Vec<&'a Task> {
        let mut rows: Vec<_> = self.visible().filter(|t| self.selectable(t)).collect();
        if self.shows_next_reminders() {
            let groups = self.reminders();
            rows.splice(0..0, groups.surfaced);
            if self.upcoming_open {
                rows.extend(groups.upcoming);
            }
            let mut seen = HashSet::new();
            rows.retain(|t| seen.insert(&t.id));
        }
        rows
    }
}
