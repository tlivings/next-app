use super::*;
use gtd_core::copy::{self, Format};
use std::collections::HashMap;

pub const ACTIONS: [(&str, &str, Format); 3] = [
    ("copy", "Copy", Format::Plain),
    ("copy-markdown", "Copy as Markdown", Format::Markdown),
    ("copy-with-notes", "Copy with Notes", Format::WithNotes),
];

impl Home {
    fn copy_tasks(&self, format: Format) -> Option<String> {
        let tasks = self.selected_tasks();
        if tasks.len() != self.selection.ids.len() {
            return None;
        }
        let mut notes = HashMap::<_, Vec<_>>::new();
        if format == Format::WithNotes {
            for note in self.focused_notes() {
                if let Some(id) = &note.task_id
                    && self.selection.ids.contains(id)
                {
                    notes.entry(id).or_default().push(note);
                }
            }
        }
        let mut output = Vec::new();
        for task in tasks {
            let entries = notes.remove(&task.id).unwrap_or_default();
            if format == Format::WithNotes && entries.len() != task.note_count {
                return None;
            }
            let project = task
                .project_id
                .as_deref()
                .and_then(|id| self.project_label(id))
                .map(|p| p.0);
            let area = task
                .area_id
                .as_ref()
                .and_then(|id| self.org.areas.iter().find(|a| &a.id == id))
                .map(|a| a.name.as_str());
            output.push(copy::task(task, project, area, &entries, format));
        }
        Some(output.join(if format == Format::WithNotes {
            "\n\n"
        } else {
            "\n"
        }))
    }

    fn copy_notes(&self, format: Format, entire: bool) -> Option<String> {
        if let Some(note) = self.note_detail() {
            let title = note
                .subject_title
                .as_deref()
                .filter(|_| format == Format::Markdown);
            return Some(copy::conversation(&[note], title, format));
        }
        let ids = &self.selection.ids;
        if ids.is_empty() {
            return self.copy_conversations(format, entire);
        }
        let mut copied = 0;
        let mut output = Vec::new();
        for mut group in self.entry_groups() {
            group.retain(|note| ids.contains(&note.id));
            if let Some(first) = group.first() {
                copied += group.len();
                let heading = first
                    .subject_title
                    .as_deref()
                    .filter(|_| format == Format::Markdown);
                output.push(copy::conversation(&group, heading, format));
            }
        }
        (copied == ids.len()).then(|| output.join("\n\n"))
    }

    fn copy_conversations(&self, format: Format, entire: bool) -> Option<String> {
        let single;
        let picked = if let Some(picked) = &self.journal.picked {
            picked
        } else {
            single = std::collections::HashSet::from([self.current_subject()?]);
            &single
        };
        if picked.is_empty() {
            return None;
        }
        let mut entries = HashMap::new();
        for note in self.focused_notes().filter(|n| picked.contains(&n.subject)) {
            entries
                .entry(&note.subject)
                .or_insert_with(Vec::new)
                .push(note);
        }
        let mut subjects: Vec<_> = self
            .note_groups()
            .iter()
            .map(|g| g[0].subject.clone())
            .filter(|key| picked.contains(key))
            .collect();
        if subjects.is_empty()
            && self.journal.picked.is_none()
            && let Some(key) = &self.journal.outside_results
            && picked.contains(key)
        {
            subjects.push(key.clone());
        }
        if subjects.len() != picked.len() {
            return None;
        }
        let needle = self.settings().needle();
        let mut output = Vec::new();
        for subject in subjects {
            let mut chosen = entries.remove(&subject)?;
            let first = *chosen.last()?;
            if (entire || !self.settings().active())
                && first
                    .task_id
                    .as_deref()
                    .and_then(|id| self.task_by_id(id))
                    .is_some_and(|t| t.note_count != chosen.len())
            {
                return None;
            }
            chosen.retain(|n| {
                !n.title_only
                    && (entire || (n.matches_entry(&needle) && self.matches_note(n, &needle)))
            });
            let title = self.subject_name(first);
            let location = first
                .project_id
                .clone()
                .map(Location::Project)
                .or_else(|| first.area_id.clone().map(Location::Area))
                .unwrap_or_default();
            output.push(copy::subject(
                first,
                &chosen,
                title,
                &self.org.path(&location),
                format,
            ));
        }
        Some(output.join("\n\n"))
    }

    pub fn copy_selection(&mut self, format: Format, entire: bool, tx: &mut Tx) {
        if self.controls.menu.is_some() || self.task_action.is_some() {
            tx.blur();
        }
        self.controls.menu = None;
        self.dismiss_task_action();
        let text = if self.journal.browsing || self.journal.selected.is_some() {
            self.copy_notes(format, entire)
        } else {
            self.copy_tasks(format)
        };
        self.write_clipboard(text, tx);
    }

    pub fn copy_project(&mut self, markdown: bool, tx: &mut Tx) {
        self.controls.menu = None;
        let Some(p) = self.org.project() else { return };
        let output = if markdown {
            let tasks = self
                .data
                .tasks
                .iter()
                .chain(&self.data.later_tasks)
                .chain(&self.data.history)
                .chain(&self.data.dropped)
                .filter(|task| task.project_id.as_ref() == Some(&p.id));
            let subject = gtd_core::NoteSubject::Project(p.id.clone());
            let notes: Vec<_> = self
                .focused_notes()
                .filter(|n| n.subject == subject)
                .collect();
            copy::project_markdown(&p.name, tasks, &notes)
        } else {
            p.name.clone()
        };
        self.write_clipboard(Some(output), tx);
    }

    fn write_clipboard(&mut self, text: Option<String>, tx: &mut Tx) {
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            tx.copy_then(text, |s: &mut Home, result, _| {
                if result.is_err() {
                    s.status = Some("Clipboard unavailable. Try copying again.");
                }
            });
        } else {
            self.status = Some("Selection changed. Check the items and copy again.");
        }
    }
}
