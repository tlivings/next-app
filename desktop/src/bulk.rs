use super::*;
use gtd_core::{Deletion, Edit};
use std::collections::HashSet;

#[derive(Default)]
pub struct Selection {
    pub ids: HashSet<String>,
    pub focus: Option<String>,
    anchor: Option<String>,
    after_batch: Option<String>,
    range_base: Option<HashSet<String>>,
}

enum Pick<'a> {
    Single(&'a str),
    Toggle(&'a str),
    Range(&'a [String], usize, bool),
}

impl Selection {
    fn update(&mut self, pick: Pick<'_>) {
        match pick {
            Pick::Single(key) => self.replace(key.into()),
            Pick::Toggle(key) => self.toggle(key),
            Pick::Range(rows, end, append) => self.extend(rows, end, append),
        }
    }
    pub fn single(&self) -> Option<&String> {
        if self.ids.len() == 1 {
            self.ids.iter().next()
        } else {
            None
        }
    }

    pub fn bulk(&self) -> bool {
        self.ids.len() > 1
    }

    pub fn replace(&mut self, key: String) {
        self.ids.clear();
        self.ids.insert(key.clone());
        self.anchor = Some(key.clone());
        self.focus = Some(key);
        self.range_base = None;
    }

    fn toggle(&mut self, key: &str) {
        if !self.ids.remove(key) {
            self.ids.insert(key.into());
        }
        self.anchor = self.single().cloned().or_else(|| Some(key.into()));
        self.focus = self.anchor.clone();
        self.range_base = None;
    }

    fn extend(&mut self, rows: &[String], end: usize, append: bool) {
        let Some(start) = rows.iter().position(|id| Some(id) == self.anchor.as_ref()) else {
            self.replace(rows[end].clone());
            return;
        };
        if !append {
            self.range_base = None;
        } else if self.range_base.is_none() {
            self.range_base = Some(self.ids.clone());
        }
        self.ids.clear();
        if let Some(base) = &self.range_base {
            self.ids.clone_from(base);
        }
        self.ids
            .extend(rows[start.min(end)..=start.max(end)].iter().cloned());
        self.focus = Some(rows[end].clone());
    }
}

pub enum Batch {
    Edit(Vec<Update>),
    Delete(Vec<Deletion>),
}

impl Batch {
    pub fn apply(
        self,
        db: &mut impl gtd_core::Interactive,
        now: i64,
    ) -> Result<Vec<gtd_core::Outcome>, Error> {
        let writes = match self {
            Self::Edit(items) => items.into_iter().map(TaskWrite::Update).collect(),
            Self::Delete(items) => items.into_iter().map(TaskWrite::Delete).collect(),
        };
        db.execute_batch(Owner, writes, now)
    }
}

impl Home {
    fn selectable_tasks(&self) -> Vec<&Task> {
        self.task_view().selectable_tasks()
    }

    pub fn selected_tasks(&self) -> Vec<&Task> {
        self.selectable_tasks()
            .into_iter()
            .filter(|t| self.selection.ids.contains(&t.id))
            .collect()
    }

    fn selectable_ids(&self) -> Vec<String> {
        if self.journal.browsing {
            return self
                .entry_groups()
                .into_iter()
                .flatten()
                .map(|e| e.id.clone())
                .collect();
        }
        self.selectable_tasks()
            .iter()
            .map(|t| t.id.clone())
            .collect()
    }

    pub fn prune_selection(&mut self) {
        if self.journal.browsing && self.journal.picked.is_some() {
            let visible: HashSet<_> = self
                .note_groups()
                .iter()
                .map(|g| g[0].subject.clone())
                .collect();
            if let Some(set) = &mut self.journal.picked {
                set.retain(|key| visible.contains(key));
            }
        }
        if self.editing() || (self.selection.ids.is_empty() && self.selection.focus.is_none()) {
            return;
        }
        let rows = self.selectable_ids();
        let visible: HashSet<_> = rows.iter().collect();
        let selection = &mut self.selection;
        selection.ids.retain(|id| visible.contains(id));
        if let Some(base) = &mut selection.range_base {
            base.retain(|id| visible.contains(id));
        }
        if selection
            .focus
            .as_ref()
            .is_some_and(|id| !visible.contains(id))
        {
            selection.focus = rows.iter().find(|id| selection.ids.contains(*id)).cloned();
        }
        if selection
            .anchor
            .as_ref()
            .is_some_and(|id| !visible.contains(id))
        {
            selection.anchor = selection.focus.clone();
            selection.range_base = None;
        }
    }

    pub fn pick(&mut self, key: &str, mods: rune::Mods, tx: &mut Tx) {
        self.journal.picked = None;
        self.find.opened_event = None;
        self.find.catching_up = false;
        if self.editing() || self.pending {
            return;
        }
        if mods.shift {
            let rows = self.selectable_ids();
            let Some(end) = rows.iter().position(|id| id == key) else {
                return;
            };
            self.selection.update(Pick::Range(&rows, end, mods.cmd));
        } else if mods.cmd {
            self.selection.update(Pick::Toggle(key));
        } else {
            self.selection.update(Pick::Single(key));
        }
        self.focus_row(false, tx);
    }

    fn focus_row(&mut self, keyboard: bool, tx: &mut Tx) {
        self.org.choosing_project_area = false;
        let Some(key) = &self.selection.focus else {
            return;
        };
        self.journal.selected = None;
        tx.instant();
        let row = self.row_key(key);
        tx.focus(row.clone(), keyboard);
        tx.scroll_into_view(row);
        if self.journal.browsing && self.selection.single().is_some() {
            tx.scroll_to_y("note-detail-scroll", 0.);
        }
    }

    pub fn remember_neighbor(&mut self) {
        let rows = self.selectable_ids();
        let Some(index) = rows
            .iter()
            .position(|key| Some(key) == self.selection.single())
        else {
            return;
        };
        self.selection.after_batch = rows
            .get(index + 1)
            .or_else(|| index.checked_sub(1).and_then(|i| rows.get(i)))
            .cloned();
    }

    pub fn focus_neighbor(&mut self, tx: &mut Tx) {
        if let Some(id) = self.selection.after_batch.take()
            && self.selection.ids.is_empty()
            && self.selectable_ids().contains(&id)
        {
            self.selection.replace(id.clone());
            let row = self.row_key(&id);
            tx.focus_when_shown(row.clone(), true);
            tx.scroll_into_view(row);
        }
    }

    pub fn step_selection(&mut self, up: bool, mods: rune::Mods, tx: &mut Tx) {
        let rows = self.selectable_ids();
        if rows.is_empty() {
            return;
        }
        let index = match rows
            .iter()
            .position(|id| Some(id) == self.selection.focus.as_ref())
        {
            None => 0,
            Some(i) if up => i.saturating_sub(1),
            Some(i) => (i + 1).min(rows.len() - 1),
        };
        if mods.shift {
            self.selection.update(Pick::Range(&rows, index, mods.cmd));
        } else {
            self.selection.update(Pick::Single(&rows[index]));
        }
        self.focus_row(true, tx);
    }

    pub fn select_all(&mut self, tx: &mut Tx) {
        self.controls.menu = None;
        let rows = self.selectable_ids();
        let Some(first) = rows.first() else { return };
        self.selection.anchor = Some(first.clone());
        self.selection.focus.get_or_insert_with(|| first.clone());
        self.selection.range_base = None;
        self.journal.selected = None;
        self.selection.ids = rows.into_iter().collect();
        tx.instant();
    }

    pub fn edit_selected(&mut self, offer: &gtd_core::task_view::BatchOffer) {
        let selection = &self.selection;
        let Ok(items) = offer.commands(&selection.ids, id) else {
            self.status = Some("Selection changed. Review the selected tasks.");
            return;
        };
        if matches!(
            items.first().map(|item| &item.edit),
            Some(Edit::CompleteTask { .. })
        ) {
            let selected = selection.ids.clone();
            self.retain_completions(|key| selected.contains(key));
        }
        if !items.is_empty() {
            let undo = undo::TaskUndo::prepare(self, &items);
            self.send_batch(Batch::Edit(items));
            if self.pending {
                self.undo = undo;
            }
        }
    }

    pub fn preview_selected(&mut self, tx: &mut Tx) {
        self.controls.menu = None;
        let selection = &self.selection;
        let commands: Vec<_> = if self.journal.browsing {
            self.journal
                .records
                .iter()
                .filter(|e| selection.ids.contains(&e.id))
                .map(|e| e.delete_offer(id()))
                .collect()
        } else {
            self.selectable_tasks()
                .into_iter()
                .filter(|t| selection.ids.contains(&t.id))
                .filter_map(|t| self.task_view().projection(t).offers.preview_delete)
                .map(|offer| offer.confirm(id(), &self.journal.records))
                .collect()
        };
        if commands.is_empty() || commands.len() != selection.ids.len() {
            return;
        }
        self.task_action = Some(task_actions::TaskAction::BulkDelete(commands));
        tx.focus_when_shown("cancel-delete", false);
    }

    pub fn send_batch(&mut self, batch: Batch) {
        if self.pending {
            return;
        }
        self.controls.menu = None;
        let rows = self.selectable_ids();
        let index = rows
            .iter()
            .position(|id| Some(id) == self.selection.focus.as_ref())
            .unwrap_or(0);
        self.undo = None;
        self.selection.after_batch = rows
            .iter()
            .enumerate()
            .filter(|(_, id)| !self.selection.ids.contains(*id))
            .min_by_key(|(i, _)| (index.abs_diff(*i), *i < index))
            .map(|(_, id)| id.clone());
        self.pending = self.worker.send(Request::Bulk(batch)).is_ok();
        if !self.pending {
            self.batch_failed();
        }
    }

    fn batch_failed(&mut self) {
        self.undo = None;
        self.selection.after_batch = None;
        self.status = Some("Nothing changed. Review your selection and try again.");
    }

    pub fn finish_batch(&mut self, result: Result<(), Error>, tx: &mut Tx) {
        self.pending = false;
        self.task_action = None;
        self.kept
            .retain(|k| self.data.history.iter().any(|t| t.id == k.id));
        if result.is_err() {
            self.batch_failed();
            return;
        }
        let focus = self
            .selection
            .focus
            .take()
            .or_else(|| self.selection.after_batch.take());
        self.close();
        if let Some(key) = focus
            && self.selectable_ids().contains(&key)
        {
            self.selection.focus = Some(key);
            self.focus_row(true, tx);
        }
    }
}
