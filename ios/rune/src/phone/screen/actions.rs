use super::*;
use gtd_core::{
    Conversion,
    copy::{self, Format},
};

impl Style {
    pub(super) fn actions(&self) -> El {
        self.header_button("More", "More", &MORE, |s, tx| {
            tx.animated();
            tx.blur();
            s.sheet = Some(Sheet::Actions)
        })
    }
    pub(super) fn subject_actions(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let mut list = col().gap(6.);
        let Some(subject) = s.subject() else {
            return list;
        };
        let notes: Vec<_> = s.notes.iter().filter(|n| n.subject == subject).collect();
        let task = s.selected();
        for (name, format) in [
            ("Copy", Format::Plain),
            ("Copy as Markdown", Format::Markdown),
            ("Copy with Notes", Format::WithNotes),
        ] {
            if task.is_none() && format == Format::WithNotes {
                continue;
            }
            let output = if let Some(task) = task {
                let project = data
                    .projects
                    .iter()
                    .find(|p| Some(&p.id) == task.project_id.as_ref())
                    .map(|p| p.name.as_str());
                let area = data
                    .areas
                    .iter()
                    .find(|a| Some(&a.id) == task.area_id.as_ref())
                    .map(|a| a.name.as_str());
                copy::task(task, project, area, &notes, format)
            } else if let (Format::Markdown, NoteSubject::Project(key)) = (format, &subject)
                && let Some((_, name)) = data
                    .projects
                    .iter()
                    .map(|p| (&p.id, &p.name))
                    .chain(data.completed.iter().map(|p| (&p.id, &p.name)))
                    .find(|(id, _)| *id == key)
            {
                let tasks = data
                    .data
                    .tasks
                    .iter()
                    .chain(&data.data.later_tasks)
                    .chain(&data.data.history)
                    .chain(&data.data.dropped)
                    .filter(|task| task.project_id.as_ref() == Some(key));
                copy::project_markdown(name, tasks, &notes)
            } else {
                copy::conversation(
                    &notes,
                    notes
                        .first()
                        .and_then(|n| n.subject_title.as_deref().or(n.task_title.as_deref())),
                    format,
                )
            };
            list = list.child(self.action(name, move |s, tx| {
                s.host.call(&format!("copy:{output}"));
                s.back(tx)
            }));
        }
        if let Some(task) = task {
            list = list.child(self.more_actions(s, data, task));
            if !s.host.replica
                && let Some(preview) = data
                    .view(s.current_list())
                    .projection(task)
                    .offers
                    .preview_delete
            {
                let deletion = preview.confirm(id(), &s.notes);
                let text = format!("{} and {} linked notes", task.title, task.note_count);
                list = list.child(self.action("Delete task", move |s, _| {
                    s.sheet = Some(Sheet::Delete(text.clone(), deletion.clone()));
                }));
            }
        }
        let conversion = match &subject {
            NoteSubject::Task(key) => s
                .task(key)
                .filter(|t| t.disposition().editable())
                .map(|t| ("Convert to Note", Conversion::note(id(), t, &s.notes))),
            NoteSubject::Independent(key) => Some((
                "Convert to Task",
                Conversion::task(id(), key.clone(), &s.notes),
            )),
            _ => None,
        };
        if let Some((label, command)) = conversion {
            list = list.child(self.action(label, move |s, _| {
                if s.threads.pending(&subject) {
                    s.error = Some("Finish the current message before converting.");
                    return;
                }
                s.sheet = Some(Sheet::Convert(command.clone()))
            }));
        }
        list
    }
}
