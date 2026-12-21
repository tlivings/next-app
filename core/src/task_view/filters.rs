use super::*;

#[derive(Debug, PartialEq, Eq, Hash)]
pub enum View {
    All,
    Next,
    Reminders,
    History,
    MaybeLater,
    Dropped,
    Notes,
    Project(String),
    Completed(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Facet {
    Assignment,
    Activity,
    Project,
    Next,
    Notes,
    Completed,
    Kind,
    Author,
    Mention,
    NoteDate,
    Status,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Filter {
    Assigned(Option<String>),
    Unseen,
    NoProject,
    Project(String),
    Next(bool),
    Notes(bool),
    Today,
    Yesterday,
    Linked(bool),
    ProjectNotes,
    Author(String),
    Mention(String),
    NoteDay(bool),
    NoteRange {
        start: String,
        end: String,
        label: String,
    },
    Status(NoteStatus),
}

impl Filter {
    pub fn facet(&self) -> Facet {
        match self {
            Self::Assigned(_) => Facet::Assignment,
            Self::Unseen => Facet::Activity,
            Self::NoProject | Self::Project(_) => Facet::Project,
            Self::Next(_) => Facet::Next,
            Self::Notes(_) => Facet::Notes,
            Self::Today | Self::Yesterday => Facet::Completed,
            Self::Linked(_) | Self::ProjectNotes => Facet::Kind,
            Self::Author(_) => Facet::Author,
            Self::Mention(_) => Facet::Mention,
            Self::NoteDay(_) | Self::NoteRange { .. } => Facet::NoteDate,
            Self::Status(_) => Facet::Status,
        }
    }
}

impl View {
    pub fn for_list(list: List, scope: Option<&Location>) -> Self {
        if let Some(Location::Project(id)) = scope {
            return if list == List::History {
                View::Completed(id.clone())
            } else {
                View::Project(id.clone())
            };
        }
        match list {
            List::All => View::All,
            List::Next => View::Next,
            List::Reminders => View::Reminders,
            List::History => View::History,
            List::MaybeLater => View::MaybeLater,
            List::Dropped => View::Dropped,
        }
    }

    pub fn reconcile(
        &self,
        filters: &mut Vec<Filter>,
        focus: Option<&str>,
        projects: &[Project],
        completed: &[CompletedProject],
    ) -> bool {
        let includes = |area: &Option<String>| focus.is_none() || focus == area.as_deref();
        filters.retain(|filter| match filter {
            Filter::Project(id) => {
                projects.iter().any(|p| p.id == *id && includes(&p.area_id))
                    || (matches!(self, Self::History | Self::Dropped | Self::Notes)
                        && completed
                            .iter()
                            .any(|p| p.id == *id && includes(&p.area_id)))
            }
            _ => true,
        });
        !matches!(self, Self::Project(id) if completed.iter().any(|p| p.id == *id))
    }

    pub fn sort_view(&self) -> Option<SortView> {
        match self {
            View::All => Some(SortView::All),
            View::Next => Some(SortView::Next),
            View::MaybeLater => Some(SortView::Later),
            View::Project(id) => Some(SortView::Project(id.clone())),
            _ => None,
        }
    }

    pub fn facets(&self, _focused: bool) -> &'static [Facet] {
        use Facet::*;
        match self {
            Self::All | Self::Reminders => &[Project, Next, Notes, Activity, Assignment],
            Self::Dropped => &[Project, Notes, Assignment],
            Self::Next | Self::MaybeLater => &[Project, Notes, Activity, Assignment],
            Self::History => &[Project, Completed, Activity, Assignment],
            Self::Notes => &[Kind, Project, Status, NoteDate, Author, Mention],
            Self::Project(_) => &[Next, Notes, Activity, Assignment],
            Self::Completed(_) => &[Completed, Notes, Activity, Assignment],
        }
    }
}

impl TaskView<'_> {
    pub(super) fn matches_task(&self, t: &Task, needle: &str) -> bool {
        self.matches_row(
            needle,
            &t.title,
            t.project_id.as_deref(),
            t.completed_local.as_deref(),
            Some(t),
        )
    }

    pub(super) fn matches_row(
        &self,
        needle: &str,
        title: &str,
        project: Option<&str>,
        stamp: Option<&str>,
        task: Option<&Task>,
    ) -> bool {
        (needle.is_empty() || title.to_lowercase().contains(needle))
            && self.filters.iter().all(|f| match f {
                Filter::Assigned(value) => task.is_some_and(|t| t.assigned_to == *value),
                Filter::Unseen => task.is_some_and(|t| self.data.unseen.contains_key(&t.id)),
                Filter::NoProject => project.is_none(),
                Filter::Project(id) => project == Some(id.as_str()),
                Filter::Today => stamp.is_some_and(|date| date.starts_with(self.today)),
                Filter::Yesterday => stamp.is_some_and(|date| date.starts_with(self.yesterday)),
                Filter::Next(next) => task.is_some_and(|t| self.section_next(t) == *next),
                Filter::Notes(has) => task.is_some_and(|t| (t.note_count > 0) == *has),
                Filter::Linked(_)
                | Filter::ProjectNotes
                | Filter::Author(_)
                | Filter::Mention(_)
                | Filter::NoteDay(_)
                | Filter::NoteRange { .. }
                | Filter::Status(_) => true,
            })
    }
    fn assignees(&self) -> Vec<&str> {
        let mut tasks = self
            .data
            .tasks
            .iter()
            .chain(&self.data.later_tasks)
            .chain(&self.data.history)
            .chain(&self.data.dropped)
            .filter(|t| self.includes(&t.area_id) && t.assigned_to.is_some())
            .collect::<Vec<_>>();
        tasks.sort_by_key(|t| std::cmp::Reverse(t.activity_sequence));
        let mut names = Vec::new();
        for name in tasks.into_iter().filter_map(|t| t.assigned_to.as_deref()) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }
    pub(super) fn project_options(&self, include_closed: bool) -> Vec<Filter> {
        let mut options = vec![Filter::NoProject];
        options.extend(
            self.projects
                .iter()
                .filter(|p| self.includes(&p.area_id))
                .map(|p| Filter::Project(p.id.clone())),
        );
        if include_closed {
            options.extend(
                self.completed
                    .iter()
                    .filter(|p| self.includes(&p.area_id))
                    .map(|p| Filter::Project(p.id.clone())),
            );
        }
        options
    }
    pub fn options(&self, facet: Facet) -> Vec<Filter> {
        match facet {
            Facet::Project => {
                self.project_options(matches!(self.list, List::History | List::Dropped))
            }
            Facet::Next => vec![Filter::Next(true), Filter::Next(false)],
            Facet::Notes => vec![Filter::Notes(true), Filter::Notes(false)],
            Facet::Completed => vec![Filter::Today, Filter::Yesterday],
            Facet::Assignment => std::iter::once(Filter::Assigned(None))
                .chain(
                    self.assignees()
                        .into_iter()
                        .map(|name| Filter::Assigned(Some(name.into()))),
                )
                .collect(),
            Facet::Activity => vec![Filter::Unseen],
            Facet::Kind => vec![
                Filter::Linked(true),
                Filter::ProjectNotes,
                Filter::Linked(false),
            ],
            Facet::Status => [
                NoteStatus::Open,
                NoteStatus::Completed,
                NoteStatus::Later,
                NoteStatus::Dropped,
            ]
            .into_iter()
            .map(Filter::Status)
            .collect(),
            Facet::NoteDate => vec![Filter::NoteDay(true), Filter::NoteDay(false)],
            Facet::Author | Facet::Mention => vec![],
        }
    }
}
