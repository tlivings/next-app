use super::*;
use gtd_core::task_view::disposition_undo;

pub struct TaskUndo {
    pub message: String,
    targets: Vec<(String, i64)>,
    changes: Vec<Update>,
}

impl TaskUndo {
    pub fn prepare(home: &Home, inputs: &[Update]) -> Option<Self> {
        let mut targets = Vec::new();
        let mut changes = Vec::new();
        let mut action = None;
        for input in inputs {
            let task = home.task_by_id(&input.task_id)?;
            let (label, edits) = disposition_undo(task, input)?;
            if action.replace(label).is_some_and(|old| old != label) {
                return None;
            }
            targets.push((task.id.clone(), task.revision + 1));
            changes.extend(edits.into_iter().map(|edit| Update {
                operation_id: id(),
                task_id: task.id.clone(),
                edit,
            }));
        }
        let subject = match inputs {
            [one] => home.task_by_id(&one.task_id)?.title.clone(),
            many => format!("{} tasks", many.len()),
        };
        Some(Self {
            message: format!("{} · {subject}", action?),
            targets,
            changes,
        })
    }

    fn current(&self, home: &Home) -> bool {
        self.targets
            .iter()
            .all(|(id, revision)| home.task_by_id(id).is_some_and(|t| t.revision == *revision))
    }
}

impl Home {
    pub fn available_undo(&self) -> Option<&TaskUndo> {
        self.undo.as_ref().filter(|action| {
            !self.pending && !self.editing() && !self.journal.browsing && action.current(self)
        })
    }

    pub fn undo_task(&mut self) {
        if self.available_undo().is_none() {
            return;
        }
        let undo = self.undo.take().unwrap();
        self.send_batch(bulk::Batch::Edit(undo.changes));
    }
}
