use super::*;
use gtd_core::{Management, task_view::EditableSelection};

pub enum Target {
    Participant(gtd_core::Participant),
    Rename(String, String),
    Default(Location, Option<String>),
    Tasks(EditableSelection),
    Move(EditableSelection),
}

impl Target {
    pub fn people_only(&self) -> bool {
        matches!(self, Self::Default(..))
            || matches!(self, Self::Tasks(tasks) if !tasks.is_single())
    }
}

pub struct Dialog {
    pub target: Target,
    pub heading: String,
    pub input: TextEdit,
    pub error: Option<&'static str>,
}

impl Home {
    fn management_dialog(&mut self, target: Target, heading: String, value: &str, tx: &mut Tx) {
        if self.pending {
            return;
        }
        self.controls.menu = None;
        let mut input = TextEdit::new(value);
        input.set_selection(0, value.len());
        if !matches!(target, Target::Move(_)) {
            tx.focus_when_shown("management-input", false);
        }
        self.management = Some(Dialog {
            target,
            heading,
            input,
            error: None,
        });
    }

    pub fn change_project(&mut self, rename: bool, tx: &mut Tx) {
        let Some(p) = self.org.project() else { return };
        let name = p.name.clone();
        if rename {
            self.management_dialog(
                Target::Rename(p.id.clone(), name.clone()),
                "Rename project".into(),
                &name,
                tx,
            );
        } else {
            let value = p.assignment.clone();
            self.management_dialog(
                Target::Default(Location::Project(p.id.clone()), value.clone()),
                format!("Default assignee · {name}"),
                value.as_deref().unwrap_or_default(),
                tx,
            );
        }
    }

    pub fn assign_area(&mut self, tx: &mut Tx) {
        let Some(dialog) = self.org.dialog.take() else {
            return;
        };
        let Some(area) = self.org.areas.iter().find(|a| a.id == dialog.id) else {
            return;
        };
        let value = area.assignment.clone();
        self.management_dialog(
            Target::Default(Location::Area(dialog.id), value.clone()),
            format!("Default assignee · {}", area.name),
            value.as_deref().unwrap_or_default(),
            tx,
        );
    }

    pub fn rename_participant(&mut self, person: gtd_core::Participant, tx: &mut Tx) {
        let name = person.name.clone();
        let heading = format!("Rename @{}", person.handle);
        self.management_dialog(Target::Participant(person), heading, &name, tx);
    }

    pub fn assign_selection(&mut self, tx: &mut Tx) {
        let tasks = self.selected_tasks();
        let value = if tasks.len() == 1 {
            tasks[0]
                .assignee_id
                .as_ref()
                .map(|handle| format!("@{handle}"))
                .or_else(|| tasks[0].assigned_to.clone())
        } else {
            None
        };
        let heading = if tasks.len() == 1 {
            "Assigned to".into()
        } else {
            format!("Assign {} tasks", tasks.len())
        };
        let Some(edit) = self.task_view().selection_offers(&tasks).edit else {
            return;
        };
        let target = Target::Tasks(edit);
        self.management_dialog(target, heading, value.as_deref().unwrap_or_default(), tx);
    }

    pub fn move_selection(&mut self, tx: &mut Tx) {
        let tasks = self.selected_tasks();
        let Some(items) = self.task_view().selection_offers(&tasks).edit else {
            return;
        };
        let heading = format!("Move {} tasks to", tasks.len());
        self.management_dialog(Target::Move(items), heading, "", tx);
    }

    pub fn move_to(&mut self, destination: Location) {
        let Some(Dialog {
            target: Target::Move(items),
            ..
        }) = self.management.take()
        else {
            return;
        };
        if items.matches(&self.selection.ids) {
            self.send_batch(bulk::Batch::Edit(items.move_to(destination, id)));
        } else {
            self.status = Some("Selection changed. Review the selected tasks.");
        }
    }

    pub fn reopen(&mut self) {
        if let Some(p) = self.org.completed_project() {
            self.manage(p.reopen_offer());
        }
    }

    pub fn save_management(&mut self, inherit: bool) {
        if self.pending {
            return;
        }
        let Some(d) = &mut self.management else {
            return;
        };
        let value = d.input.text.trim().to_string();
        let assignment = (!inherit).then(|| gtd_core::assignment_value(&self.people, &value));
        if d.target.people_only()
            && let Some(value) = &assignment
        {
            let handle = gtd_core::participant_handle(value);
            if self.people.iter().any(|p| p.agent && p.handle == handle) {
                d.error = Some("Assign an agent to one task at a time.");
                return;
            }
        }
        let command = match &d.target {
            Target::Participant(person) => {
                if value.is_empty() {
                    d.error = Some("Enter a name.");
                    return;
                }
                let mut person = person.clone();
                person.name = value;
                self.pending = self.worker.send(Request::SaveParticipant(person)).is_ok();
                if !self.pending {
                    d.error = Some("Library unavailable. Restart to retry.");
                }
                return;
            }
            Target::Rename(project, expected) => {
                if value.is_empty() {
                    d.error = Some("Enter a project name.");
                    return;
                }
                Management::RenameProject {
                    project: project.clone(),
                    expected: expected.clone(),
                    name: value,
                }
            }
            Target::Default(target, expected) => Management::SetDefaultAssignment {
                target: target.clone(),
                expected: expected.clone(),
                assignment,
            },
            Target::Tasks(tasks) => {
                if !tasks.matches(&self.selection.ids) {
                    self.management = None;
                    self.status = Some("Selection changed. Review the selected tasks.");
                    return;
                }
                let updates = tasks.assign(assignment, id);
                self.management = None;
                if let [update] = updates.as_slice() {
                    self.submit_update(update.clone());
                } else {
                    self.send_batch(bulk::Batch::Edit(updates));
                }
                return;
            }
            Target::Move(_) => return,
        };
        self.manage(command);
    }

    fn manage(&mut self, command: Management) {
        if self.pending {
            return;
        }
        self.pending = self.worker.send(Request::Manage(id(), command)).is_ok();
        if !self.pending {
            self.status = Some("Library unavailable. Restart to retry.");
        }
    }

    pub fn managed(&mut self, result: Result<(), Error>, reopened: Option<String>) {
        self.pending = false;
        if let Err(error) = result {
            let message = if error == Error::NameTaken {
                "That project name is already in use."
            } else {
                "Couldn’t save. Check the latest changes and try again."
            };
            if let Some(d) = &mut self.management {
                d.error = Some(message);
            } else {
                self.status = Some(message);
            }
            return;
        }
        self.management = None;
        if let Some(id) = reopened {
            self.choose_place(Location::Project(id));
        }
    }
}
