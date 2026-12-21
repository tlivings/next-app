use super::*;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteStatus {
    Open,
    Completed,
    Later,
    Dropped,
}

impl NoteStatus {
    pub fn of(task: &Task) -> Self {
        if task.dropped.is_some() {
            Self::Dropped
        } else if task.completed_ms.is_some() {
            Self::Completed
        } else if task.maybe_later {
            Self::Later
        } else {
            Self::Open
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteSort {
    Updated,
    Created,
    Title,
    Project,
}

#[derive(Debug, Clone, Copy)]
pub struct NoteOrder {
    pub by: NoteSort,
    pub descending: bool,
}

impl Default for NoteOrder {
    fn default() -> Self {
        Self {
            by: NoteSort::Updated,
            descending: true,
        }
    }
}

impl NoteRecord {
    pub fn author_key(&self) -> &str {
        self.author_handle.as_deref().unwrap_or(&self.actor)
    }
}

impl TaskView<'_> {
    pub fn note_options<'n>(
        &self,
        facet: Facet,
        notes: impl Iterator<Item = &'n NoteRecord>,
    ) -> Vec<Filter> {
        match facet {
            Facet::Author => notes
                .filter(|n| !n.title_only)
                .map(NoteRecord::author_key)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|a| Filter::Author(a.into()))
                .collect(),
            Facet::Mention => notes
                .flat_map(|n| &n.mentioned)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|m| Filter::Mention(m.clone()))
                .collect(),
            Facet::Project => self.project_options(true),
            _ => self.options(facet),
        }
    }

    pub fn matches_note(
        &self,
        note: &NoteRecord,
        task: Option<&Task>,
        project_name: &str,
        needle: &str,
    ) -> bool {
        let project = if note.task_id.is_some() {
            task.and_then(|t| t.project_id.as_deref())
        } else {
            note.project_id.as_deref()
        };
        if note.title_only
            && self.filters.iter().any(|f| {
                matches!(
                    f,
                    Filter::Author(_)
                        | Filter::Mention(_)
                        | Filter::NoteRange { .. }
                        | Filter::NoteDay(_)
                )
            })
        {
            return false;
        }
        let matches = |filter: &Filter| match filter {
            Filter::Linked(true) => matches!(note.subject, NoteSubject::Task(_)),
            Filter::Linked(false) => matches!(note.subject, NoteSubject::Independent(_)),
            Filter::ProjectNotes => matches!(note.subject, NoteSubject::Project(_)),
            Filter::Project(id) => project == Some(id.as_str()),
            Filter::NoProject => project.is_none(),
            Filter::Status(status) => task.is_some_and(|t| NoteStatus::of(t) == *status),
            Filter::Author(author) => note.author_key() == author,
            Filter::Mention(handle) => note.mentioned.contains(handle),
            Filter::NoteRange { start, end, .. } => note
                .local_time
                .get(..10)
                .is_some_and(|day| day >= start.as_str() && day <= end.as_str()),
            Filter::NoteDay(today) => {
                note.local_time
                    .starts_with(if *today { self.today } else { self.yesterday })
            }
            _ => true,
        };
        self.filters.iter().all(|filter| {
            matches(filter)
                || self
                    .filters
                    .iter()
                    .any(|other| other.facet() == filter.facet() && matches(other))
        }) && (note.matches(needle)
            || project_name.to_lowercase().contains(needle)
            || note.matches_entry(needle))
    }
}

impl NoteOrder {
    // Input is newest first. Sort subjects before filtering their entries so a
    // match in an older message cannot move the whole conversation.
    pub fn groups<'n, 'p>(
        self,
        notes: impl Iterator<Item = &'n NoteRecord>,
        project: impl Fn(&NoteRecord) -> &'p str,
    ) -> Vec<Vec<&'n NoteRecord>> {
        let mut positions = HashMap::new();
        let mut groups: Vec<Vec<&NoteRecord>> = Vec::new();
        for note in notes {
            let index = *positions.entry(&note.subject).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[index].push(note);
        }
        match self.by {
            NoteSort::Updated => groups.sort_by_cached_key(|g| {
                std::cmp::Reverse(g.iter().map(|n| n.updated_sequence).max())
            }),
            NoteSort::Created => {
                groups.sort_by_key(|g| std::cmp::Reverse(g.last().unwrap().sequence))
            }
            NoteSort::Title => groups.sort_by_cached_key(|g| {
                let n = g.last().unwrap();
                n.subject_title
                    .as_deref()
                    .or_else(|| n.body.lines().next())
                    .unwrap_or_default()
                    .to_lowercase()
            }),
            NoteSort::Project => groups.sort_by_cached_key(|g| project(g[0]).to_lowercase()),
        }
        if self.descending != matches!(self.by, NoteSort::Created | NoteSort::Updated) {
            groups.reverse();
        }
        groups
    }
}
