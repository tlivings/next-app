use crate::*;
use std::collections::HashMap;

mod actions;
mod conversations;
mod filters;
pub use actions::{
    AreaOffer, BatchOffer, EditableSelection, MoveOffer, SelectionOffers, disposition_undo,
};
pub use conversations::{NoteOrder, NoteSort, NoteStatus};
pub use filters::{Facet, Filter, View};

pub fn task_note_count_label(count: usize) -> String {
    match count {
        0 => "No notes yet".into(),
        1 => "1 note".into(),
        _ => format!("{count} notes"),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub id: String,
    pub index: usize,
    pub(crate) revision: i64,
    pub(crate) prior: PriorDisposition,
    pub(crate) inherit_assignment: bool,
    pub(crate) reminder: Option<Reminder>,
    pub reminder_local: Option<String>,
    reminder_ms: Option<i64>,
}

#[derive(Default)]
pub struct TaskRows {
    pub tasks: Vec<Task>,
    pub next_tasks: Vec<Task>,
    pub later_tasks: Vec<Task>,
    pub history: Vec<Task>,
    pub dropped: Vec<Task>,
    pub ordering: Ordering,
    pub unseen: HashMap<String, Vec<Activity>>,
}

pub struct TaskSnapshot {
    pub data: TaskRows,
    pub projects: Vec<Project>,
    pub completed: Vec<CompletedProject>,
    pub areas: Vec<Area>,
    pub today: String,
    pub yesterday: String,
    pub clock_ms: i64,
}

/// Build alongside the rows on the reader thread and publish them together.
#[derive(Default)]
pub struct TaskIndex {
    pub open: TaskPositions,
    closed: TaskPositions,
}

#[derive(Default)]
pub struct TaskPositions(HashMap<String, (List, usize)>);

impl TaskPositions {
    fn new(lists: [(List, &[Task]); 2]) -> Self {
        Self(
            lists
                .into_iter()
                .flat_map(|(list, rows)| {
                    rows.iter()
                        .enumerate()
                        .map(move |(i, task)| (task.id.clone(), (list, i)))
                })
                .collect(),
        )
    }

    pub fn open(tasks: &[Task], later: &[Task]) -> Self {
        // Next has independent ordering but shares the records in All.
        Self::new([(List::All, tasks), (List::MaybeLater, later)])
    }
}

impl TaskIndex {
    pub fn new(rows: &TaskRows) -> Self {
        Self {
            open: TaskPositions::open(&rows.tasks, &rows.later_tasks),
            closed: TaskPositions::new([
                (List::History, &rows.history),
                (List::Dropped, &rows.dropped),
            ]),
        }
    }

    pub fn get<'a>(&self, rows: &'a TaskRows, id: &str) -> Option<&'a Task> {
        let &(list, i) = self.open.0.get(id).or_else(|| self.closed.0.get(id))?;
        let tasks = match list {
            List::All => &rows.tasks,
            List::MaybeLater => &rows.later_tasks,
            List::History => &rows.history,
            List::Dropped => &rows.dropped,
            List::Next | List::Reminders => unreachable!(),
        };
        tasks.get(i).filter(|task| task.id == id)
    }
}

impl TaskRows {
    pub fn preview_area_delete(
        &self,
        area: &str,
        open: &[Project],
        closed: &[CompletedProject],
    ) -> AreaEdit {
        let projects = open
            .iter()
            .map(|p| (&p.id, &p.area_id))
            .chain(closed.iter().map(|p| (&p.id, &p.area_id)))
            .filter(|(_, parent)| parent.as_deref() == Some(area))
            .map(|(id, _)| id.clone())
            .collect();
        let tasks = self
            .tasks
            .iter()
            .chain(&self.later_tasks)
            .chain(&self.history)
            .chain(&self.dropped)
            .filter(|t| t.area_id.as_deref() == Some(area))
            .map(|t| t.id.clone())
            .collect();
        AreaEdit::Delete { projects, tasks }
    }
}

impl TaskSnapshot {
    pub fn read_unseen(db: &dyn Queries, access: Access) -> Result<HashMap<String, Vec<Activity>>> {
        let mut unseen = HashMap::<String, Vec<Activity>>::new();
        for event in db.unseen(access)? {
            unseen.entry(event.task_id.clone()).or_default().push(event);
        }
        Ok(unseen)
    }

    pub fn read(db: &dyn Queries, access: Access, clock_ms: i64) -> Result<Self> {
        let ordering = db.ordering(access)?;
        let unseen = Self::read_unseen(db, access)?;
        let mut projects = db.projects(access)?;
        ordering.sort_projects(&mut projects);
        let (today, yesterday) = db.local_days(clock_ms)?;
        Ok(Self {
            projects,
            completed: db.completed_projects(access)?,
            areas: db.areas(access)?,
            today,
            yesterday,
            clock_ms,
            data: TaskRows {
                tasks: db.rows(access, List::All)?,
                next_tasks: db.rows(access, List::Next)?,
                later_tasks: db.rows(access, List::MaybeLater)?,
                history: db.rows(access, List::History)?,
                dropped: db.rows(access, List::Dropped)?,
                ordering,
                unseen,
            },
        })
    }

    pub fn view(&self, list: List) -> TaskView<'_> {
        TaskView {
            data: &self.data,
            projects: &self.projects,
            completed: &self.completed,
            has_areas: !self.areas.is_empty(),
            focus: None,
            scope: None,
            list,
            query: "",
            filters: &[],
            today: &self.today,
            yesterday: &self.yesterday,
            clock_ms: self.clock_ms,
            kept: &[],
            later_open: false,
            upcoming_open: false,
        }
    }
}

pub enum Completion<'a> {
    Project(&'a CompletedProject),
    Task(&'a Task),
}

pub struct TaskView<'a> {
    pub data: &'a TaskRows,
    pub projects: &'a [Project],
    pub completed: &'a [CompletedProject],
    pub has_areas: bool,
    pub focus: Option<&'a str>,
    pub scope: Option<&'a Location>,
    pub list: List,
    pub query: &'a str,
    pub filters: &'a [Filter],
    pub today: &'a str,
    pub yesterday: &'a str,
    pub clock_ms: i64,
    pub kept: &'a [Checked],
    pub later_open: bool,
    pub upcoming_open: bool,
}

impl<'a> TaskView<'a> {
    pub fn view(&self) -> View {
        View::for_list(self.list, self.scope)
    }

    fn project(&self) -> Option<&'a Project> {
        let Location::Project(id) = self.scope? else {
            return None;
        };
        self.projects.iter().find(|p| p.id == *id)
    }

    fn includes(&self, area: &Option<String>) -> bool {
        self.focus.is_none() || self.focus == area.as_deref()
    }

    pub fn grouped(&self) -> bool {
        self.list == List::All
            && self.scope.is_none()
            && self.has_areas
            && !self.projects.is_empty()
    }

    pub fn later_expanded(&self) -> bool {
        self.later_open || !self.filters.is_empty() || !self.query.trim().is_empty()
    }

    pub fn count(&self, list: List) -> usize {
        self.rows(list).count() + self.extra_count(list)
    }

    pub fn count_and_unseen(&self, list: List) -> (usize, bool) {
        self.rows(list)
            .fold((self.extra_count(list), false), |(count, unseen), task| {
                (count + 1, unseen || self.data.unseen.contains_key(&task.id))
            })
    }

    fn extra_count(&self, list: List) -> usize {
        match list {
            List::Next => self.surfaced_outside_next(),
            List::History => self
                .completed
                .iter()
                .filter(|p| self.includes(&p.area_id))
                .count(),
            _ => 0,
        }
    }

    pub fn rows(&self, list: List) -> impl Iterator<Item = &'a Task> + use<'a> {
        let focus = self.focus;
        let now = self.clock_ms;
        match list {
            List::All | List::Reminders => &self.data.tasks,
            List::Next => &self.data.next_tasks,
            List::History => &self.data.history,
            List::MaybeLater => &self.data.later_tasks,
            List::Dropped => &self.data.dropped,
        }
        .iter()
        .filter(move |t| {
            (focus.is_none() || focus == t.area_id.as_deref())
                && (list != List::Reminders || t.reminder_ms.is_some_and(|at| at > now))
        })
    }

    pub fn section_later(&self, task: &Task) -> bool {
        task.maybe_later
            || (task.completed_ms.is_some()
                && self.kept.iter().any(|k| {
                    k.id == task.id
                        && matches!(
                            k.prior,
                            PriorDisposition::MaybeLater | PriorDisposition::AutoShelved
                        )
                }))
    }

    pub fn section_next(&self, task: &Task) -> bool {
        task.next
            || (task.completed_ms.is_some()
                && self
                    .kept
                    .iter()
                    .any(|k| k.id == task.id && k.prior == PriorDisposition::Next))
    }

    pub fn visible(&self) -> std::vec::IntoIter<&'a Task> {
        if self.list == List::Reminders {
            return self.reminders().upcoming.into_iter();
        }
        let mut rows = self.matching_tasks();
        if self.hides_later() {
            rows.retain(|task| !self.section_later(task));
        }
        rows.into_iter()
    }

    fn hides_later(&self) -> bool {
        self.project().is_some() && !self.later_expanded()
    }

    fn scoped_tasks(&self) -> Vec<&'a Task> {
        if let Some(Location::Project(id)) = self.scope
            && self.list == List::History
        {
            self.rows(List::History)
                .filter(|t| t.project_id.as_ref() == Some(id))
                .collect()
        } else if matches!(self.scope, Some(Location::Project(_))) {
            let Some(project) = self.project() else {
                return Vec::new();
            };
            project
                .sections(&self.data.tasks, &self.data.next_tasks)
                .chain(
                    self.data
                        .later_tasks
                        .iter()
                        .filter(|t| t.project_id.as_ref() == Some(&project.id)),
                )
                .filter(|t| self.includes(&t.area_id))
                .collect()
        } else {
            self.rows(self.list).collect()
        }
    }

    pub fn matching_tasks(&self) -> Vec<&'a Task> {
        let mut rows = self.scoped_tasks();
        let needle = self.query.trim().to_lowercase();
        let matches = |t: &Task| self.matches_task(t, &needle);
        rows.retain(|t| matches(t));
        if self.list == List::History {
            return rows;
        }
        if let Some(view) = self.view().sort_view() {
            self.data.ordering.sort(&view, &mut rows);
        }
        let grouped = self.grouped();
        let mut ranks = HashMap::new();
        if grouped {
            ranks.extend(self.projects.iter().enumerate().map(|(i, p)| (&p.id, i)));
        }
        let project_order = |t: &&Task| {
            t.project_id
                .as_ref()
                .and_then(|id| ranks.get(id).copied())
                .unwrap_or(usize::MAX)
        };
        if grouped {
            rows.sort_by_cached_key(project_order);
        }
        for kept in self.kept {
            if let Some(task) = self.rows(List::History).find(|t| {
                t.id == kept.id
                    && (self.list != List::Next || kept.prior == PriorDisposition::Next)
                    && matches(t)
                    && match self.scope {
                        Some(Location::Project(id)) => t.project_id.as_ref() == Some(id),
                        _ => true,
                    }
            }) {
                rows.insert(kept.index.min(rows.len()), task);
            }
        }
        if grouped && !self.kept.is_empty() {
            rows.sort_by_cached_key(project_order);
        }
        if self.project().is_some() && !self.kept.is_empty() {
            rows.sort_by_key(|task| (self.section_later(task), !self.section_next(task)));
        }
        rows
    }

    pub fn surfaced_outside_next(&self) -> usize {
        self.rows(List::All)
            .filter(|task| !task.next && task.reminder_ms.is_some_and(|time| time <= self.clock_ms))
            .count()
    }

    pub fn reminders(&self) -> Reminders<'a> {
        let needle = self.query.trim().to_lowercase();
        let retained = |task: &Task| {
            self.kept
                .iter()
                .find(|k| k.id == task.id)
                .and_then(|k| k.reminder_ms)
        };
        let mut groups = reminders(
            self.rows(List::All)
                .filter(|task| self.matches_task(task, &needle)),
            self.clock_ms,
        );
        if !self.kept.is_empty() && matches!(self.list, List::Next | List::Reminders) {
            for task in self
                .rows(List::History)
                .filter(|task| self.matches_task(task, &needle))
            {
                if let Some(ms) = retained(task) {
                    if ms > self.clock_ms || self.list == List::Reminders {
                        groups.upcoming.push(task);
                    } else {
                        groups.surfaced.push(task);
                    }
                }
            }
            for rows in [&mut groups.surfaced, &mut groups.upcoming] {
                rows.sort_by_key(|t| (t.reminder_ms.or_else(|| retained(t)), &t.id));
            }
        }
        groups
    }

    pub fn timeline(&self) -> Vec<Completion<'a>> {
        if self.list != List::History {
            return Vec::new();
        }
        let mut rows: Vec<_> = self
            .completed_projects()
            .into_iter()
            .map(Completion::Project)
            .chain(self.visible().map(Completion::Task))
            .collect();
        rows.sort_by_key(|row| {
            std::cmp::Reverse(match row {
                Completion::Project(p) => p.completed_ms,
                Completion::Task(t) => t.completed_ms.unwrap(),
            })
        });
        rows
    }

    fn completed_projects(&self) -> Vec<&'a CompletedProject> {
        if matches!(self.scope, Some(Location::Project(_))) {
            return Vec::new();
        }
        let needle = self.query.trim().to_lowercase();
        self.completed
            .iter()
            .filter(|p| {
                self.includes(&p.area_id)
                    && self.matches_row(
                        &needle,
                        &p.name,
                        Some(&p.id),
                        Some(&p.completed_local),
                        None,
                    )
            })
            .collect()
    }

    pub fn checked(&self, selected: impl Fn(&str) -> bool) -> Vec<Checked> {
        let mut visible: Vec<_> = self.visible().collect();
        if self.list == List::Next && self.project().is_none() {
            let groups = self.reminders();
            for task in groups.surfaced.into_iter().chain(groups.upcoming) {
                if !task.next {
                    visible.push(task);
                }
            }
        }
        visible
            .into_iter()
            .enumerate()
            .filter(|(_, task)| task.disposition().editable() && selected(&task.id))
            .map(|(index, task)| Checked {
                id: task.id.clone(),
                index,
                revision: task.revision + 1,
                prior: if task.next {
                    PriorDisposition::Next
                } else if task.auto_shelved {
                    PriorDisposition::AutoShelved
                } else if task.maybe_later {
                    PriorDisposition::MaybeLater
                } else {
                    PriorDisposition::Active
                },
                inherit_assignment: task.assignment.is_none(),
                reminder: task
                    .reminder_day
                    .clone()
                    .map(Reminder::Day)
                    .or_else(|| task.reminder_ms.map(Reminder::At)),
                reminder_local: task.reminder_local.clone(),
                reminder_ms: task.reminder_ms,
            })
            .collect()
    }
}
