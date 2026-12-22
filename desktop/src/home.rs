use super::*;
use gtd_core::Edit;
use rune::KeyEvent;

use gtd_core::task_view::TaskView;
use std::collections::HashMap;

#[derive(Default)]
pub struct RowIndex {
    pub tasks: gtd_core::task_view::TaskIndex,
    pub notes: HashMap<String, usize>,
    pub projects: HashMap<String, usize>,
    pub areas: HashMap<String, usize>,
}

impl RowIndex {
    pub fn new(
        snapshot: &gtd_core::task_view::TaskSnapshot,
        notes: &[gtd_core::NoteRecord],
    ) -> Self {
        let data = &snapshot.data;
        Self {
            tasks: gtd_core::task_view::TaskIndex::new(data),
            notes: notes
                .iter()
                .enumerate()
                .map(|(i, n)| (n.id.clone(), i))
                .collect(),
            projects: snapshot
                .projects
                .iter()
                .map(|p| &p.id)
                .chain(snapshot.completed.iter().map(|p| &p.id))
                .enumerate()
                .map(|(i, id)| (id.clone(), i))
                .collect(),
            areas: snapshot
                .areas
                .iter()
                .enumerate()
                .map(|(i, a)| (a.id.clone(), i))
                .collect(),
        }
    }
}

#[derive(Default)]
pub struct Sections {
    pub upcoming_open: bool,
    pub later_open: bool,
    pub open_gaps: std::collections::HashSet<rune_headless::DateValue>,
}

pub enum Section {
    Upcoming,
    Later,
    Gap(rune_headless::DateValue),
}

pub struct Draft {
    pub edit: gtd_core::edit_draft::TitleDraft,
    pub text: TextEdit,
}

impl Home {
    pub fn finish(&mut self, result: Result<(), Error>) {
        let editor = self.draft.is_some() || self.reminder.is_some();
        self.pending = false;
        if result.is_err() {
            self.undo = None;
        }
        self.lift = None;
        self.kept
            .retain(|k| self.data.history.iter().any(|t| t.id == k.id));
        match result {
            Ok(_) => {
                self.reminder = None;
                self.draft = None;
                // A single checked row remains inspectable. In a multi-selection,
                // keep working on the remaining open tasks after checking one.
                if self.selection.bulk() && !self.journal.browsing && self.list != List::History {
                    self.selection
                        .ids
                        .retain(|id| !self.kept.iter().any(|k| &k.id == id));
                }
                if self.selection.single().is_some() && self.detail().is_none() {
                    self.close();
                }
            }
            Err(Error::TitleConflict(title)) => {
                if let Some(d) = &mut self.draft {
                    d.edit.changed_elsewhere(title);
                }
            }
            Err(Error::Invalid) if self.reminder.is_some() => {
                self.status = Some("Choose a valid local time for that day.")
            }
            Err(Error::Stale) if self.reminder.is_some() => {
                self.review_reminder();
            }
            Err(Error::Stale) => {
                self.status = Some("The task changed. Review it before trying again.")
            }
            Err(Error::ProjectClosed) => {
                self.status = Some("That project was completed. Choose another destination.")
            }
            Err(Error::Completed | Error::Missing) if self.reminder.is_some() => {
                self.cancel_reminder();
                self.status = Some("This task is no longer open.");
            }
            Err(Error::Completed) => self.status = Some("Already completed. See Completed."),
            Err(_) => self.status = Some("Couldn’t update this task. Please retry."),
        }
        if editor {
            self.checkpoint_editors();
        }
    }

    pub fn begin_rename(&mut self, tx: &mut Tx) {
        if let Some(draft) = self.rename_draft() {
            self.draft = Some(draft);
            tx.instant();
            tx.focus_when_shown("edit", false);
        }
    }

    fn rename_draft(&self) -> Option<Draft> {
        if self.pending || self.editing() {
            return None;
        }
        let task = self
            .data
            .tasks
            .iter()
            .chain(&self.data.later_tasks)
            .find(|t| Some(&t.id) == self.selection.single())?;
        let mut text = TextEdit::new(&task.title);
        text.set_selection(0, text.text.len());
        Some(Draft {
            edit: gtd_core::edit_draft::TitleDraft::new(task),
            text,
        })
    }

    pub fn cancel_rename(&mut self) {
        if !self.pending {
            self.draft = None;
            self.checkpoint_editors();
            self.status = None;
        }
    }

    pub fn save_draft(&mut self) {
        let Some(d) = &mut self.draft else { return };
        let Ok(input) = d.edit.prepare(&d.text.text, id) else {
            self.status = Some("Enter some text first.");
            return;
        };
        self.checkpoint_editors();
        self.submit_update(input);
    }

    pub fn task_view(&self) -> TaskView<'_> {
        let settings = self.settings();
        TaskView {
            data: &self.data,
            list: self.list,
            scope: self.org.scope.as_ref(),
            focus: self.org.focus.as_deref(),
            projects: &self.org.projects,
            completed: &self.org.completed,
            has_areas: !self.org.areas.is_empty(),
            query: &settings.query.text,
            filters: &settings.filters,
            today: &self.today,
            yesterday: &self.yesterday,
            clock_ms: self.clock_ms,
            kept: &self.kept,
            later_open: self.sections.later_open,
            upcoming_open: self.sections.upcoming_open,
        }
    }

    pub fn rows(&self, list: List) -> impl Iterator<Item = &Task> {
        self.task_view().rows(list)
    }

    pub fn action_target(&self, key: &str) -> Option<&Task> {
        self.task_view().action_target(key)
    }

    pub fn detail(&self) -> Option<&Task> {
        self.detail_with(|key| self.action_target(key))
    }

    pub fn detail_with<'a>(
        &'a self,
        target: impl FnOnce(&str) -> Option<&'a Task>,
    ) -> Option<&'a Task> {
        if self.journal.browsing {
            return None;
        }
        let key = self.selection.single()?;
        target(key).or_else(|| {
            self.draft
                .as_ref()
                .map(|d| &d.edit.task_id)
                .or_else(|| self.reminder.as_ref().map(|d| &d.edit.task_id))
                .or_else(|| self.journal.composer.as_ref()?.edit.task_id.as_ref())
                .and_then(|id| self.task_by_id(id))
        })
    }

    pub fn task_by_id(&self, id: &str) -> Option<&Task> {
        self.index.tasks.get(&self.data, id)
    }

    pub fn project_label(&self, id: &str) -> Option<(&str, &Option<String>)> {
        let &i = self.index.projects.get(id)?;
        if let Some(p) = self.org.projects.get(i) {
            return Some((&p.name, &p.area_id));
        }
        let p = self.org.completed.get(i - self.org.projects.len())?;
        Some((&p.name, &p.area_id))
    }

    pub fn close(&mut self) {
        self.org.choosing_project_area = false;
        self.journal.conversion_preview = None;
        self.find.opened_event = None;
        self.find.catching_up = false;
        if !self.editing() {
            self.journal.selected = None;
            self.selection = Default::default();
        }
    }

    pub fn visible(&self) -> std::vec::IntoIter<&Task> {
        self.task_view().visible()
    }

    fn cancel_new_project(&mut self) {
        if self.org.draft.as_ref().is_some_and(|draft| draft.project) {
            self.cancel_place();
        }
    }

    pub fn begin_navigation(&mut self) -> bool {
        self.cancel_new_project();
        if self.editing() {
            return false;
        }
        self.undo = None;
        self.review.active = false;
        true
    }

    pub fn toggle_section(&mut self, section: Section) {
        match section {
            Section::Upcoming => self.sections.upcoming_open = !self.sections.upcoming_open,
            Section::Later if self.editing() => return,
            Section::Later => self.sections.later_open = !self.sections.later_open,
            Section::Gap(day) => {
                if !self.sections.open_gaps.remove(&day) {
                    self.sections.open_gaps.insert(day);
                }
                return;
            }
        }
        self.prune_selection();
    }

    pub fn show_list(&mut self, list: List) {
        if let Some(effect) = self.navigate(list) {
            let _ = self.worker.send(effect);
        }
    }

    fn navigate(&mut self, list: List) -> Option<Request> {
        if !self.begin_navigation() {
            return None;
        }
        if self.list != list || self.org.scope.is_some() || self.journal.browsing {
            self.kept.clear();
        }
        self.journal.browsing = false;
        self.org.scope = None;
        self.list = list;
        self.close();
        matches!(list, List::History | List::Dropped).then_some(Request::Refresh)
    }

    pub fn retain_completions(&mut self, selected: impl Fn(&str) -> bool) {
        let checked = self.task_view().checked(selected);
        self.kept.extend(checked);
        self.kept.sort_by_key(|k| k.index);
    }

    pub fn complete_task(&mut self, id: &str) {
        if let Some(task) = self.action_target(id)
            && let Some(offer) = self.task_view().projection(task).offers.finish
        {
            self.submit(id.into(), offer.edit());
        }
    }

    pub fn submit(&mut self, task_id: String, edit: Edit) {
        if self.pending {
            return;
        }
        if matches!(edit, Edit::CompleteTask { .. }) {
            self.retain_completions(|key| key == task_id);
        }
        let input = Update {
            operation_id: id(),
            task_id,
            edit,
        };
        self.submit_update(input);
    }

    pub(crate) fn submit_update(&mut self, input: Update) {
        if self.pending {
            return;
        }
        self.journal.undo = None;
        self.undo = undo::TaskUndo::prepare(self, std::slice::from_ref(&input));
        if self.worker.send(Request::Update(input)).is_err() {
            self.status = Some("Library unavailable. Restart to retry.");
            return;
        }
        self.pending = true;
    }

    pub fn row_key(&self, key: &str) -> String {
        if self.journal.browsing {
            format!("card-{key}")
        } else if self.list == List::Reminders
            || (self.list == List::Next
                && self.org.project().is_none()
                && (!self.data.next_tasks.iter().any(|t| t.id == key)
                    || self.reminders().surfaced.iter().any(|t| t.id == key))
                && !self
                    .kept
                    .iter()
                    .any(|k| k.id == key && k.reminder_local.is_none()))
        {
            format!("reminder-{key}")
        } else {
            format!("task-{key}")
        }
    }

    pub fn select(&mut self, key: String, tx: &mut Tx) {
        self.pick(&key, rune::Mods::NONE, tx);
    }

    pub fn open_preferences(&mut self) {
        self.cancel_new_project();
        self.preferences.update(|s, _| s.select(s.scope));
        self.preferences.open();
    }

    pub fn key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.management.is_some() {
            match event.key {
                Key::Escape if !self.pending => self.management = None,
                Key::Enter => self.save_management(false),
                _ => return false,
            }
            return true;
        }
        if self.find.open() {
            return self.search_key(event, tx);
        }
        if self.task_action.is_some() {
            if event.key == Key::Escape {
                self.dismiss_task_action();
                return true;
            }
            return false;
        }
        if self.org.choosing_area {
            if event.key == Key::Escape {
                self.org.choosing_area = false;
                return true;
            }
            return false;
        }
        if let Some(dialog) = &self.org.dialog {
            match event.key {
                Key::Escape => self.dismiss_area(),
                Key::Enter if matches!(dialog.action, area::Action::Rename(_)) => self.save_area(),
                _ => return false,
            }
            return true;
        }
        if event.key == Key::Command(',') {
            self.open_preferences();
            return true;
        }
        if event.key == Key::Command('a') && event.mods.shift && !self.editing() {
            self.open_feed(tx);
            return true;
        }
        if event.key == Key::Command('f') && event.mods.shift && !self.editing() {
            self.open_search(tx);
            return true;
        }
        if self.org.confirmation.is_some() {
            if event.key == Key::Escape {
                self.org.confirmation = None;
                return true;
            }
            return false;
        }
        if self.org.picker.is_some() {
            if event.key == Key::Escape {
                self.org.picker = None;
                return true;
            }
            return false;
        }
        if self.org.draft.is_some() {
            match event.key {
                Key::Escape => self.cancel_place(),
                Key::Enter => self.save_place(),
                _ => return false,
            }
            return true;
        }
        if self.journal.composer.is_some() {
            match event.key {
                Key::Escape => self.cancel_note(),
                Key::Enter
                    if event.mods.cmd
                        && self
                            .journal
                            .composer
                            .as_ref()
                            .unwrap()
                            .edit
                            .conflict
                            .is_none() =>
                {
                    self.append(tx)
                }
                _ => return false,
            }
            return true;
        }
        if tx.focused() == Some("task-note") {
            if event.key == Key::Escape {
                tx.blur();
                return true;
            }
            if !matches!(event.key, Key::Command('f' | 'n' | 'r')) {
                return false;
            }
        }
        if self.controls.menu.is_some() {
            if event.key == Key::Escape {
                self.controls.menu = None;
                return true;
            }
            return false;
        }
        if self.review.active {
            return self.review_key(event, tx);
        }
        if !self.editing()
            && !self.pending
            && self.lift.is_none()
            && tx.focused() != Some("view-search")
        {
            match event.key {
                Key::Command('c')
                    if tx.text_selection().is_none()
                        && (self.journal.browsing && self.journal.picked.is_some()
                            || !self.selection.ids.is_empty()
                            || self.journal.selected.is_some()
                            || (self.journal.browsing && self.journal.conversation_open)) =>
                {
                    use gtd_core::copy::Format;
                    let format = if event.mods.shift {
                        Format::Markdown
                    } else {
                        Format::Plain
                    };
                    self.copy_selection(format, false, tx);
                    return true;
                }
                Key::Command('z') if !event.mods.shift && self.journal.undo.is_some() => {
                    self.undo_conversion();
                    return true;
                }
                Key::Command('z') if !event.mods.shift && self.available_undo().is_some() => {
                    self.undo_task();
                    return true;
                }
                Key::Escape if self.journal.browsing && self.journal.picked.is_some() => {
                    self.journal.picked = None;
                    return true;
                }
                Key::Command('a') if self.journal.browsing && self.selection.ids.is_empty() => {
                    if self.journal.picked.is_none()
                        && tx
                            .focused()
                            .is_some_and(|k| k.starts_with("note-") || k.starts_with("thread-"))
                    {
                        let subject = self.current_subject();
                        self.selection.ids = self
                            .entry_groups()
                            .into_iter()
                            .flatten()
                            .filter(|n| Some(&n.subject) == subject.as_ref())
                            .map(|n| n.id.clone())
                            .collect();
                        return true;
                    }
                    self.journal.picked = Some(
                        self.note_groups()
                            .iter()
                            .map(|g| g[0].subject.clone())
                            .collect(),
                    );
                    return true;
                }
                Key::Command('a') => {
                    self.select_all(tx);
                    return true;
                }
                Key::Up | Key::Down if self.journal.browsing && self.journal.picked.is_some() => {
                    return false;
                }
                Key::Up | Key::Down if !event.mods.alt && (!event.mods.cmd || event.mods.shift) => {
                    self.step_selection(event.key == Key::Up, event.mods, tx);
                    return true;
                }
                Key::Escape
                    if !self.selection.ids.is_empty() && self.journal.selected.is_none() =>
                {
                    self.close();
                    tx.blur();
                    tx.instant();
                    return true;
                }
                _ => {}
            }
        }
        if !self.editing() && event.key == Key::Command('n') && event.mods.shift {
            if !self.journal.browsing {
                self.browse_project(self.org.project().map(|p| p.id.clone()), tx);
            }
            self.compose(tx);
            return true;
        }
        if !self.editing() && event.key == Key::Command('f') {
            self.search(tx);
            return true;
        }
        if event.key == Key::Escape
            && !self.editing()
            && (self.settings().expanded || tx.focused() == Some("view-search"))
        {
            let settings = self.settings_mut();
            settings.query.clear();
            settings.expanded = false;
            tx.blur();
            self.filters_changed(tx);
            return true;
        }
        if event.key == Key::Escape && self.journal.selected.is_some() && !self.editing() {
            self.close_note();
            return true;
        }
        if self.journal.browsing {
            if event.key == Key::Command('n') {
                self.compose(tx);
                return true;
            }
            return false;
        }
        if tx.focused() == Some("view-search") && event.key != Key::Command('n') {
            return false;
        }
        if self.reminder.is_some() {
            if event.key == Key::Escape {
                self.cancel_reminder();
                return true;
            }
            return false;
        }
        if self.draft.is_some() {
            if event.key == Key::Escape && !self.pending {
                self.cancel_rename();
                return true;
            }
            return false;
        }
        if self.lift.is_some() {
            return false;
        }
        let selected = self
            .visible()
            .enumerate()
            .find(|(_, task)| Some(&task.id) == self.selection.focus.as_ref());
        let offers = selected.map(|(_, task)| self.task_view().projection(task).offers);
        match event.key {
            Key::Command('r') => {
                if self.worker.send(Request::Refresh).is_err() {
                    self.status = Some("Library unavailable. Restart to retry.");
                }
            }
            Key::Escape if self.org.choosing_project_area => self.org.choosing_project_area = false,
            Key::Escape if self.org.project().is_some() && self.org.inspector_open => {
                self.toggle_inspector(tx)
            }
            Key::Escape => self.close(),
            Key::Up | Key::Down
                if event.mods.alt
                    && self.selection.single().is_some()
                    && selected.is_some_and(|(_, task)| self.task_view().can_reorder(task)) =>
            {
                let Some((from, _)) = selected else {
                    return false;
                };
                let to = if event.key == Key::Up {
                    from.saturating_sub(1)
                } else {
                    from + 1
                };
                self.move_row(from, to);
            }
            Key::Command('n') => self.new_task(),
            Key::Enter | Key::Up if event.mods.cmd && !self.selection.bulk() => {
                let Some(offer) = offers.and_then(|o| match event.key {
                    Key::Enter => o
                        .finish
                        .filter(|offer| self.selection.ids.contains(offer.task_id)),
                    Key::Up => o.toggle_next,
                    _ => None,
                }) else {
                    return false;
                };
                let id = offer.task_id.to_owned();
                let edit = offer.edit();
                self.remember_neighbor();
                self.submit(id, edit);
            }
            Key::Enter
                if self.selection.single().is_some()
                    && offers.as_ref().is_some_and(|o| o.rename.is_some())
                    && tx.focused().is_some_and(|k| k.starts_with("task-")) =>
            {
                self.begin_rename(tx)
            }
            _ => return false,
        }
        true
    }
}
