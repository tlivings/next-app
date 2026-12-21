//! Clipboard text from the caller's already scoped, ordered selection.
use crate::{NoteRecord, Task, task_view::NoteStatus};

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Plain,
    Markdown,
    WithNotes,
}

fn author(note: &NoteRecord) -> String {
    if let Some(handle) = &note.author_handle {
        return format!("@{handle}");
    }
    match note.actor.as_str() {
        "local-owner" => "You".into(),
        "local-agent" => "Local agent".into(),
        other => other.into(),
    }
}

fn entry(note: &NoteRecord, format: Format) -> String {
    if format == Format::Plain {
        return note.body.clone();
    }
    let mut text = format!(
        "### {} — {}\n\n{}",
        author(note),
        note.local_time,
        note.body
    );
    for source in &note.sources {
        text.push_str("\n\n");
        text.push_str(source);
    }
    text
}

/// Incoming entries are newest first, as in the Notes projection.
pub fn conversation(notes: &[&NoteRecord], title: Option<&str>, format: Format) -> String {
    let heading = title.map(|title| match format {
        Format::Plain => title.to_owned(),
        _ => format!("# {title}"),
    });
    heading
        .into_iter()
        .chain(
            notes
                .iter()
                .rev()
                .filter(|n| !n.title_only || title.is_none())
                .map(|n| entry(n, format)),
        )
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The subject can match by title alone, with no matching message.
pub fn subject(
    first: &NoteRecord,
    entries: &[&NoteRecord],
    title: &str,
    location: &str,
    format: Format,
) -> String {
    if format == Format::Plain {
        let body_has_title =
            first.subject_title.is_none() && entries.last().is_some_and(|n| n.id == first.id);
        return conversation(entries, (!body_has_title).then_some(title), format);
    }
    let kind = match first.subject {
        crate::NoteSubject::Project(_) => "Project",
        crate::NoteSubject::Independent(_) => "Independent",
        crate::NoteSubject::Task(_) => "Task",
    };
    let heading = format!("{title}\n\n{kind} · {location}");
    conversation(entries, Some(&heading), format)
}

pub fn task(
    task: &Task,
    project: Option<&str>,
    area: Option<&str>,
    notes: &[&NoteRecord],
    format: Format,
) -> String {
    match format {
        Format::Plain => return task.title.clone(),
        Format::Markdown => {
            let check = if task.completed_ms.is_some() {
                "x"
            } else {
                " "
            };
            return format!("- [{check}] {}", task.title);
        }
        Format::WithNotes => {}
    }
    let status = match NoteStatus::of(task) {
        NoteStatus::Dropped => "Dropped",
        NoteStatus::Completed => "Completed",
        NoteStatus::Later => "Maybe later",
        NoteStatus::Open if task.next => "Next",
        NoteStatus::Open => "Open",
    };
    let mut text = format!("# {}\n", task.title);
    for (field, value) in [
        ("Project", project),
        ("Area", area),
        ("Status", Some(status)),
        ("Reminder", task.reminder_local.as_deref()),
        ("Assigned to", task.assigned_to.as_deref()),
    ] {
        if let Some(value) = value {
            text.push_str(&format!("\n- {field}: {value}"));
        }
    }
    if !notes.is_empty() {
        text.push_str("\n\n## Notes\n\n");
        text.push_str(&conversation(notes, None, format));
    }
    text
}

pub fn project_markdown<'a>(
    name: &str,
    tasks: impl Iterator<Item = &'a Task>,
    notes: &[&NoteRecord],
) -> String {
    let mut output = format!("# {name}");
    for record in tasks {
        output.push('\n');
        output.push_str(&task(record, None, None, &[], Format::Markdown));
    }
    if !notes.is_empty() {
        output.push_str("\n\n## Project notes\n\n");
        output.push_str(&conversation(notes, None, Format::Markdown));
    }
    output
}
