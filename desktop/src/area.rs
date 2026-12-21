use super::*;
use gtd_core::{AreaEdit, ChangeArea};

pub struct AreaDialog {
    pub id: String,
    pub name: String,
    pub action: Action,
    pub error: Option<&'static str>,
    operation_id: String,
}

pub enum Action {
    Menu,
    Rename(TextEdit),
    Delete(AreaEdit),
}

impl Home {
    pub fn area_menu(&mut self, key: &str, tx: &mut Tx) {
        if self.editing() || self.pending || self.lift.is_some() {
            return;
        }
        let Some(area) = self.org.areas.iter().find(|a| a.id == key) else {
            return;
        };
        self.org.choosing_area = false;
        self.org.dialog = Some(AreaDialog {
            id: area.id.clone(),
            name: area.name.clone(),
            action: Action::Menu,
            error: None,
            operation_id: id(),
        });
        tx.focus_when_shown("rename-area", false);
    }

    pub fn rename_area(&mut self, tx: &mut Tx) {
        let Some(dialog) = &mut self.org.dialog else {
            return;
        };
        let mut name = TextEdit::new(&dialog.name);
        name.set_selection(0, name.text.len());
        dialog.action = Action::Rename(name);
        tx.focus_when_shown("area-name", false);
        tx.scroll_into_view("area-name");
    }

    pub fn preview_delete_area(&mut self, tx: &mut Tx) {
        let Some(dialog) = &mut self.org.dialog else {
            return;
        };
        dialog.action = Action::Delete(self.data.preview_area_delete(
            &dialog.id,
            &self.org.projects,
            &self.org.completed,
        ));
        tx.focus_when_shown("cancel-area", false);
    }

    pub fn dismiss_area(&mut self) {
        if !self.pending {
            self.org.dialog = None;
        }
    }

    pub fn save_area(&mut self) {
        if self.pending {
            return;
        }
        let Some(dialog) = &mut self.org.dialog else {
            return;
        };
        let edit = match &dialog.action {
            Action::Menu => return,
            Action::Rename(field) if field.text.trim() == dialog.name => {
                self.dismiss_area();
                return;
            }
            Action::Rename(field) if field.text.trim().is_empty() => {
                dialog.error = Some("Enter a name.");
                return;
            }
            Action::Rename(field) => AreaEdit::Rename(field.text.trim().into()),
            Action::Delete(edit) => edit.clone(),
        };
        let command = ChangeArea {
            operation_id: dialog.operation_id.clone(),
            area_id: dialog.id.clone(),
            expected_name: dialog.name.clone(),
            edit,
        };
        self.pending = self.worker.send(Request::Area(command)).is_ok();
        dialog.error = (!self.pending).then_some("Library unavailable.");
    }

    pub fn area_saved(&mut self, result: Result<Admission, Error>) {
        self.pending = false;
        match result {
            Ok(_) => self.org.dialog = None,
            Err(Error::Stale) => {
                self.org.dialog = None;
                self.status = Some("The area changed. Review it and try again.");
            }
            Err(error) => {
                if let Some(dialog) = &mut self.org.dialog {
                    dialog.error = Some(match error {
                        Error::NameTaken => "That area name is already in use.",
                        _ => "Couldn’t save this change. Try again.",
                    });
                }
            }
        }
    }
}
