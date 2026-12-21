use super::*;
use gtd_core::Deletion;

pub enum TaskAction {
    BulkDelete(Vec<Deletion>),
    Menu {
        id: String,
        point: Option<(f32, f32)>,
    },
    Confirm {
        title: String,
        command: Deletion,
    },
}

impl Home {
    pub fn task_menu(&mut self, id: String, x: f32, y: f32, tx: &mut Tx) {
        if self.pending || self.editing() || self.lift.is_some() {
            return;
        }
        if !self.selection.ids.contains(&id) {
            self.selection.replace(id.clone());
            self.journal.selected = None;
        }
        tx.blur();
        if self.selection.bulk() || self.journal.browsing {
            self.controls.menu = Some(controls::Menu::Context(x, y));
            return;
        }
        self.task_action = Some(TaskAction::Menu {
            id,
            point: Some((x, y)),
        });
    }

    pub fn inspector_menu(&mut self, tx: &mut Tx) {
        if let Some(task) = self.detail() {
            tx.blur();
            self.task_action = Some(TaskAction::Menu {
                id: task.id.clone(),
                point: None,
            });
        }
    }

    pub fn rename_from_menu(&mut self, tx: &mut Tx) {
        let Some(TaskAction::Menu { id, .. }) = self.task_action.take() else {
            return;
        };
        self.select(id, tx);
        self.begin_rename(tx);
    }
    pub fn preview_delete(&mut self, tx: &mut Tx) {
        let key = match self.task_action.take() {
            Some(TaskAction::Menu { id, .. }) => id,
            None if !self.editing() && !self.pending => match self.selection.single().cloned() {
                Some(id) => id,
                None => return,
            },
            _ => return,
        };
        let Some(task) = self.action_target(&key) else {
            return;
        };
        let Some(preview) = self.task_view().projection(task).offers.preview_delete else {
            return;
        };
        self.task_action = Some(TaskAction::Confirm {
            title: task.title.clone(),
            command: preview.confirm(id(), &self.journal.records),
        });
        tx.focus_when_shown("cancel-delete", false);
    }
    pub fn preview_delete_note(&mut self, tx: &mut Tx) {
        let Some(note) = self.note_detail() else {
            return;
        };
        if self.pending {
            return;
        }
        let revision = match &self.journal.composer {
            Some(d) if d.edit.conflict.is_some() => return,
            Some(d) => d.edit.correction.as_ref().unwrap().1,
            None => note.revision,
        };
        self.task_action = Some(TaskAction::Confirm {
            title: note.body.clone(),
            command: Deletion::Note {
                operation_id: id(),
                note_id: note.id.clone(),
                revision,
            },
        });
        tx.focus_when_shown("cancel-delete", false);
    }

    pub fn dismiss_task_action(&mut self) {
        if !self.pending {
            self.task_action = None;
        }
    }
    pub fn confirm_delete(&mut self) {
        if let Some(TaskAction::BulkDelete(items)) = &self.task_action {
            self.send_batch(bulk::Batch::Delete(items.clone()));
            return;
        }
        let Some(TaskAction::Confirm { command, .. }) = &self.task_action else {
            return;
        };
        if self.pending {
            return;
        }
        self.pending = self.worker.send(Request::Delete(command.clone())).is_ok();
        if !self.pending {
            self.task_action = None;
            self.status = Some("Library unavailable. Restart to retry.");
        }
    }
    pub fn deleted(&mut self, result: Result<Admission, Error>) {
        self.pending = false;
        if matches!(result, Ok(Admission::Pending)) {
            self.task_action = None;
            return;
        }
        if matches!(
            self.task_action.take(),
            Some(TaskAction::Confirm {
                command: Deletion::Note { .. },
                ..
            })
        ) {
            match result {
                Ok(_) => {
                    self.cancel_note();
                    self.close_note();
                }
                Err(e) => {
                    let message = match e {
                        Error::Stale | Error::Missing => {
                            "The saved note changed or was deleted. Discard and review it again."
                        }
                        _ => "Couldn’t delete the note. Try again.",
                    };
                    if let Some(d) = &mut self.journal.composer {
                        d.error = Some(message);
                    } else {
                        self.status = Some(message);
                    }
                }
            }
            return;
        }
        self.kept
            .retain(|k| self.data.history.iter().any(|t| t.id == k.id));
        if self.detail().is_none() {
            self.close();
        }
        match result {
            Ok(_) => {}
            Err(Error::Stale) => {
                self.status =
                    Some("The task or its notes changed. Review them before deleting again.")
            }
            Err(Error::Missing) => self.status = Some("The task is no longer available."),
            Err(_) => self.status = Some("Couldn’t delete the task. Refresh and try again."),
        }
    }
}
