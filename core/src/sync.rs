use super::*;
use crate::{Deletion, List, TaskWrite};
use std::collections::BTreeMap;
fn one() -> i64 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub body: String,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub at_ms: i64,
    #[serde(default = "one")]
    pub revision: i64,
    pub actor: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub revision: u64,
    pub next: bool,
    pub actor: String,
    pub notes: Vec<Note>,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub rank: i64,
    #[serde(default)]
    pub seen: u64,
    #[serde(default)]
    pub activity: u64,
    #[serde(default)]
    pub details: Details,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    pub project_id: Option<String>,
    pub dropped: Option<crate::Dropped>,
    pub assignment: Option<String>,
    pub reminder_ms: Option<i64>,
    pub reminder_day: Option<String>,
    pub reminder_version: i64,
    pub maybe_later: bool,
    pub auto_shelved: bool,
    pub created_ms: i64,
    pub last_activity_ms: i64,
    pub completed_ms: Option<i64>,
    pub next_rank: i64,
    pub project_rank: Option<i64>,
    pub later_rank: Option<i64>,
    pub events: Vec<Event>,
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub seen_events: std::collections::BTreeSet<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub sequence: i64,
    pub kind: String,
    pub actor: String,
    pub at_ms: i64,
    pub review: bool,
    pub title: Option<String>,
    pub revision: i64,
    pub note_id: Option<String>,
    pub next: Option<bool>,
    #[serde(default)]
    pub intent: String,
    #[serde(default)]
    pub correction: Option<(String, String)>,
    #[serde(default)]
    pub review_body: Option<String>,
    #[serde(default)]
    pub drop_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Group {
    pub position: u64,
    pub origin: Option<Key>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<[u8; 32]>,
    pub upserts: Vec<Task>,
    pub removed: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Page {
    pub base: u64,
    pub next: u64,
    pub through: u64,
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Progress {
    Local,
    Attempted,
    Checking,
    AwaitingEvidence,
    Resolved(Decision),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Edit {
    pub(super) intent: Intent,
    #[serde(default)]
    pub(super) at_ms: i64,
    pub(super) progress: Progress,
    #[serde(default)]
    pub(super) reviewed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) original_review_token: Option<String>,
}

impl Edit {
    pub(super) fn preview(&self, cursor: u64) -> bool {
        match &self.progress {
            Progress::Resolved(Decision::Accepted(at)) => *at > cursor,
            Progress::AwaitingEvidence
            | Progress::Resolved(Decision::Conflict | Decision::Denied | Decision::Uncertain) => {
                false
            }
            _ => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    Snapshot,
    Ready,
    Resolving { needs_snapshot: bool },
    Restore,
    Revoked,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Replica {
    #[serde(default)]
    pub(super) owner: Option<OwnerSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) stage: Option<pages::Stage>,
    #[serde(default)]
    pub(super) catalog: Vec<ProjectInfo>,
    #[serde(default)]
    pub(super) projects: Vec<String>,
    route: Route,
    mode: Mode,
    cursor: Option<u64>,
    through: Option<u64>,
    pub(super) tasks: BTreeMap<String, Task>,
    pub(super) edits: Vec<Edit>,
}

enum Action<'a> {
    Library,
    Reorder(&'a crate::ReorderView),
    Capture(
        &'a crate::CaptureTask,
        Option<&'a crate::Reminder>,
        Option<&'a str>,
    ),
    Append(&'a crate::AppendNote),
    Correct(&'a crate::CorrectNote),
    Update(&'a crate::Update),
    Delete(&'a Deletion),
    Rename {
        task_id: &'a str,
        expected: &'a str,
        title: &'a str,
    },
}

fn action(command: &Command) -> Action<'_> {
    match command {
        Command::LibraryV1(_) => Action::Library,
        Command::CaptureV1(c) => Action::Capture(c, None, None),
        Command::AppendV1(n) => Action::Append(n),
        Command::RenameV1 {
            task_id,
            expected,
            title,
            ..
        } => Action::Rename {
            task_id,
            expected,
            title,
        },
        Command::TaskV1(write) | Command::ProjectV1 { write, .. } => match write {
            TaskWrite::Capture {
                input,
                reminder,
                assignment,
                ..
            } => Action::Capture(input, reminder.as_ref(), assignment.as_deref()),
            TaskWrite::Append(n) | TaskWrite::FileNote(n, _) => Action::Append(n),
            TaskWrite::Correct(n) => Action::Correct(n),
            TaskWrite::Reorder(r) => Action::Reorder(r),
            TaskWrite::Update(u) => Action::Update(u),
            TaskWrite::Delete(d) => Action::Delete(d),
        },
    }
}

impl Replica {
    pub fn new(route: Route) -> Self {
        Self {
            owner: None,
            stage: None,
            catalog: vec![],
            projects: vec![],
            route,
            mode: Mode::Snapshot,
            cursor: None,
            through: None,
            tasks: BTreeMap::new(),
            edits: vec![],
        }
    }

    pub(super) fn allows(&self, id: &str) -> bool {
        if self.projects.is_empty() {
            self.route.scope == id
        } else {
            self.projects.iter().any(|p| p == id)
        }
    }
    fn valid_task(&self, t: &Task) -> bool {
        t.details
            .project_id
            .as_deref()
            .map_or(self.projects.is_empty(), |id| self.allows(id))
    }
    pub(super) fn command(
        &self,
        actor: &str,
        project: Option<&str>,
        write: TaskWrite,
        view: &BTreeMap<String, Task>,
    ) -> Result<Command> {
        if project.is_some_and(|id| !self.allows(id)) {
            return Err(Error::Denied);
        }
        if let TaskWrite::Capture { location, .. } = &write
            && !location.ids().1.is_some_and(|id| self.allows(id))
        {
            return Err(Error::Denied);
        }
        if self.projects.is_empty() {
            return Ok(Command::TaskV1(write));
        }
        let prior = self.edits.iter().find_map(|e| match &e.intent.command {
            Command::ProjectV1 {
                project,
                write: old,
            } if e.intent.actor == actor && old.operation_id() == write.operation_id() => {
                Some(project.as_ref())
            }
            _ => None,
        });
        let source = prior
            .or_else(|| source_project(&write, view))
            .or(project)
            .ok_or(Error::Missing)?;
        if project.is_some_and(|p| p != source) {
            return Err(Error::Missing);
        }
        Ok(Command::ProjectV1 {
            project: source.into(),
            write,
        })
    }

    pub fn mode(&self) -> &Mode {
        &self.mode
    }
    pub(super) fn deletion_pending(&self) -> bool {
        self.mode != Mode::Revoked
            && self.edits.iter().any(|e| {
                (matches!(action(&e.intent.command), Action::Delete(_))
                    || matches!(&e.intent.command,Command::LibraryV1(w) if w.deletion()))
                    && match e.progress {
                        Progress::Resolved(Decision::Accepted(at)) => {
                            self.cursor.unwrap_or_default() < at
                        }
                        Progress::Resolved(Decision::Conflict | Decision::Denied) => false,
                        _ => true,
                    }
            })
    }

    pub fn cursor(&self) -> Option<u64> {
        self.cursor
    }

    fn check(&self, route: &Route) -> Result<()> {
        if self.mode == Mode::Revoked {
            return Err(Error::Denied);
        }
        if route != &self.route || matches!(self.mode, Mode::Restore | Mode::Resolving { .. }) {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn requests(&self) -> Vec<Read> {
        if let Some(stage) = &self.stage {
            return vec![Read::OwnerPart(stage.cursor.clone())];
        }
        match self.mode {
            Mode::Revoked | Mode::Restore => return vec![],
            Mode::Resolving { .. } => return vec![Read::Successor],
            Mode::Snapshot => return vec![Read::Snapshot],
            Mode::Ready => {}
        }
        let mut reads: Vec<_> = self
            .edits
            .iter()
            .filter(|e| matches!(e.progress, Progress::Checking | Progress::AwaitingEvidence))
            .map(|e| Read::Verify {
                key: e.intent.key(),
                fingerprint: e.intent.fingerprint(),
            })
            .collect();
        reads.push(Read::Changes {
            base: self.cursor.unwrap(),
            through: self.through,
        });
        reads
    }

    pub fn progress(&self, key: &Key) -> Option<&Progress> {
        if self.mode == Mode::Revoked {
            return None;
        }
        self.edits
            .iter()
            .find(|e| e.intent.key() == *key)
            .map(|e| &e.progress)
    }

    pub fn draft(&self, key: &Key) -> Option<&Intent> {
        if self.mode == Mode::Revoked {
            return None;
        }
        self.edits
            .iter()
            .find(|e| {
                e.intent.key() == *key
                    && !e.reviewed
                    && !matches!(
                        e.progress,
                        Progress::Resolved(Decision::Denied | Decision::Accepted(_))
                    )
            })
            .map(|e| &e.intent)
    }

    fn edit(&mut self, key: &Key) -> Result<&mut Edit> {
        self.edits
            .iter_mut()
            .find(|e| e.intent.key() == *key)
            .ok_or(Error::Missing)
    }

    pub(super) fn dependency(&self, intent: &Intent, view: &BTreeMap<String, Task>) -> Option<Key> {
        if let Some(existing) = self.edits.iter().find(|e| e.intent.key() == intent.key()) {
            return existing.intent.after.clone();
        }
        let (Command::TaskV1(write) | Command::ProjectV1 { write, .. }) = &intent.command else {
            return None;
        };
        self.edits
            .iter()
            .rev()
            .find(|e| {
                if matches!(
                    e.progress,
                    Progress::Resolved(
                        Decision::Denied | Decision::Conflict | Decision::Accepted(_)
                    )
                ) {
                    return false;
                }
                match action(&e.intent.command) {
                    Action::Capture(c, ..) => depends_on_task(write, &c.task_id),
                    Action::Append(n) => depends_on_note(write, &n.note_id),
                    Action::Correct(n) => depends_on_note(write, &n.note_id),
                    Action::Reorder(r) => {
                        matches!(write,TaskWrite::Reorder(next) if r.view==next.view)
                    }
                    Action::Library | Action::Delete(_) => false,
                    Action::Update(u) if matches!(u.edit, crate::Edit::MoveTask { .. }) => {
                        depends_on_task(write, &u.task_id)
                            || view.get(&u.task_id).is_some_and(|task| {
                                task.notes.iter().any(|n| depends_on_note(write, &n.id))
                            })
                    }
                    Action::Update(u) => {
                        !matches!(write, TaskWrite::Append(_)) && depends_on_task(write, &u.task_id)
                    }
                    Action::Rename { task_id, .. } => {
                        !matches!(write, TaskWrite::Append(_)) && depends_on_task(write, task_id)
                    }
                }
            })
            .map(|e| e.intent.key())
    }

    pub fn stage(&mut self, intent: Intent) -> Result<()> {
        self.stage_at(intent, 0, &mut self.visible())
    }
    pub(super) fn stage_at(
        &mut self,
        intent: Intent,
        at_ms: i64,
        view: &mut BTreeMap<String, Task>,
    ) -> Result<()> {
        if self.mode == Mode::Revoked {
            return Err(Error::Denied);
        }
        intent.validate()?;
        if let Ok(old) = self.edit(&intent.key()) {
            return if old.intent == intent {
                Ok(())
            } else {
                Err(Error::OperationConflict)
            };
        }
        if let Some(parent) = &intent.after
            && self.progress(parent).is_none()
        {
            return Err(Error::BrokenReference);
        }
        if let Action::Append(n) = action(&intent.command)
            && let Some(id) = &n.task_id
            && !self.tasks.contains_key(id)
            && (matches!(intent.command, Command::AppendV1(_)) || !view.contains_key(id))
        {
            let parent = self
                .edits
                .iter()
                .find(|e| {
                    matches!(action(&e.intent.command),Action::Capture(c,..) if c.task_id==*id)
                        && Some(e.intent.key()) == intent.after
                })
                .ok_or(Error::BrokenReference)?;
            if parent.progress == Progress::AwaitingEvidence {
                preview(self, view, &parent.intent, parent.at_ms)?;
            }
        }
        preview(self, view, &intent, at_ms)?;
        self.edits.push(Edit {
            intent,
            at_ms,
            progress: Progress::Local,
            reviewed: false,
            original_review_token: None,
        });
        Ok(())
    }

    pub fn attempted(&mut self, route: &Route, key: &Key) -> Result<()> {
        self.check(route)?;
        if self.mode != Mode::Ready {
            return Err(Error::Stale);
        }
        let e = self.edit(key)?;
        if !matches!(
            e.progress,
            Progress::Local | Progress::Resolved(Decision::Retry)
        ) {
            return Err(Error::Stale);
        }
        e.progress = Progress::Attempted;
        Ok(())
    }

    pub fn unknown(&mut self, key: &Key) -> Result<()> {
        if self.mode == Mode::Revoked {
            return Err(Error::Denied);
        }
        let e = self.edit(key)?;
        if e.progress == Progress::Attempted {
            e.progress = Progress::Checking;
        }
        Ok(())
    }

    pub fn receipt(&mut self, route: &Route, key: &Key, decision: Decision) -> Result<()> {
        self.check(route)?;
        let e = self.edit(key)?;
        if e.progress == Progress::Resolved(decision.clone()) {
            return Ok(());
        }
        if !matches!(
            e.progress,
            Progress::Checking
                | Progress::Attempted
                | Progress::AwaitingEvidence
                | Progress::Resolved(Decision::Uncertain)
        ) {
            return Err(Error::Stale);
        }
        if decision == Decision::Retry
            && !matches!(e.progress, Progress::Checking | Progress::AwaitingEvidence)
        {
            return Err(Error::Stale);
        }
        e.progress = Progress::Resolved(decision);
        Ok(())
    }

    pub fn expire(&mut self, route: &Route) -> Result<()> {
        self.check(route)?;
        self.mode = Mode::Snapshot;
        self.through = None;
        Ok(())
    }

    pub fn snapshot(&mut self, route: &Route, position: u64, tasks: Vec<Task>) -> Result<()> {
        self.check(route)?;
        if self.mode != Mode::Snapshot || self.cursor.is_some_and(|old| position < old) {
            return Err(Error::Stale);
        }
        if !tasks.iter().all(|t| self.valid_task(t)) {
            return Err(Error::Denied);
        }
        let count = tasks.len();
        let records: BTreeMap<_, _> = tasks.into_iter().map(|t| (t.id.clone(), t)).collect();
        if records.len() != count {
            return Err(Error::Invalid);
        }
        for e in &mut self.edits {
            if matches!(e.progress, Progress::Attempted | Progress::Checking) {
                e.progress = Progress::AwaitingEvidence;
            }
        }
        self.tasks = records;
        self.cursor = Some(position);
        self.mode = Mode::Ready;
        Ok(())
    }

    pub fn apply_page(&mut self, route: &Route, mut page: Page) -> Result<()> {
        self.check(route)?;
        if self.mode != Mode::Ready
            || self.cursor != Some(page.base)
            || self.through.is_some_and(|bound| page.through != bound)
        {
            return Err(Error::Stale);
        }
        if page.next < page.base
            || page.next > page.through
            || (page.next == page.base && page.next != page.through)
        {
            return Err(Error::Invalid);
        }
        let mut prior = page.base;
        for group in &mut page.groups {
            if let Some(key) = &group.origin
                && let Some(edit) = self.edits.iter().find(|e| e.intent.key() == *key)
                && group.fingerprint != Some(edit.intent.fingerprint())
            {
                group.origin = None;
            }
            if !group.upserts.iter().all(|t| self.valid_task(t)) {
                return Err(Error::Denied);
            }
            if group.position <= prior || group.position > page.next {
                return Err(Error::Invalid);
            }
            if let Some(key) = &group.origin
                && let Some(Progress::Resolved(decision)) = self.progress(key)
                && match decision {
                    Decision::Accepted(at) => *at != group.position,
                    Decision::Conflict | Decision::Denied => true,
                    Decision::Uncertain | Decision::Retry => false,
                }
            {
                return Err(Error::OperationConflict);
            }
            prior = group.position;
        }
        for group in page.groups {
            for id in group.removed {
                self.tasks.remove(&id);
            }
            for task in group.upserts {
                self.tasks.insert(task.id.clone(), task);
            }
            if let Some(key) = group.origin
                && let Ok(e) = self.edit(&key)
            {
                e.progress = Progress::Resolved(Decision::Accepted(group.position));
            }
        }
        self.cursor = Some(page.next);
        self.through = (page.next < page.through).then_some(page.through);
        Ok(())
    }

    pub fn stale_epoch(&mut self, route: &Route) -> Result<()> {
        self.check(route)?;
        self.stage = None;
        self.mode = Mode::Resolving {
            needs_snapshot: self.mode == Mode::Snapshot,
        };
        self.restart();
        Ok(())
    }

    pub fn verified_successor(&mut self, route: Route) -> Result<()> {
        let Mode::Resolving { needs_snapshot } = self.mode else {
            return Err(Error::Denied);
        };
        if !route.succeeds(&self.route) {
            return Err(Error::Denied);
        }
        self.route = route;
        self.mode = if needs_snapshot {
            Mode::Snapshot
        } else {
            Mode::Ready
        };
        self.through = None;
        Ok(())
    }

    pub fn history_replaced(&mut self, route: &Route) -> Result<()> {
        self.check(route)?;
        self.restart();
        self.stage = None;
        self.mode = Mode::Restore;
        Ok(())
    }

    pub fn revoke(&mut self) {
        self.stage = None;
        self.mode = Mode::Revoked;
        self.tasks.clear();
        self.catalog.clear();
        if self.owner.is_some() {
            self.owner = Some(OwnerSnapshot::default());
        }
        self.edits.retain(|e| {
            !matches!(
                e.progress,
                Progress::Resolved(Decision::Accepted(_) | Decision::Denied)
            )
        });
        self.cursor = None;
        self.through = None;
    }

    pub fn visible(&self) -> BTreeMap<String, Task> {
        self.projection().0
    }

    pub fn search(&self, query: &str) -> Vec<Task> {
        let needle = query.trim().to_lowercase();
        let mut matches: Vec<_> = self
            .visible()
            .into_values()
            .filter(|t| {
                t.title.to_lowercase().contains(&needle)
                    || t.notes
                        .iter()
                        .any(|n| n.body.to_lowercase().contains(&needle))
            })
            .collect();
        matches.sort_by_key(|t| std::cmp::Reverse(t.rank));
        matches
    }

    pub fn projection(&self) -> (BTreeMap<String, Task>, Vec<Key>) {
        if self.mode == Mode::Revoked {
            return Default::default();
        }
        let mut tasks = self.tasks.clone();
        let mut held = vec![];
        for e in &self.edits {
            if !e.preview(self.cursor.unwrap_or_default()) {
                continue;
            }
            let blocked = e.intent.after.as_ref().is_some_and(|parent| {
                held.contains(parent)
                    || matches!(
                        self.progress(parent),
                        Some(
                            Progress::AwaitingEvidence
                                | Progress::Resolved(
                                    Decision::Conflict | Decision::Denied | Decision::Uncertain
                                )
                        )
                    )
            });
            if blocked || preview(self, &mut tasks, &e.intent, e.at_ms).is_err() {
                held.push(e.intent.key());
            }
        }
        (tasks, held)
    }
}

fn depends_on_task(write: &TaskWrite, id: &str) -> bool {
    if let TaskWrite::Reorder(r) = write {
        return r.visible.iter().any(|v| v == id);
    }
    if let TaskWrite::Update(u) = write
        && let crate::Edit::ReorderTask { anchor, .. } = &u.edit
        && anchor == id
    {
        return true;
    }
    write.task_id() == Some(id)
}

fn depends_on_note(write: &TaskWrite, id: &str) -> bool {
    match write {
        TaskWrite::Correct(n) => n.note_id == id,
        TaskWrite::Delete(Deletion::Note { note_id, .. }) => note_id == id,
        TaskWrite::Delete(Deletion::Task(d)) => d.notes.iter().any(|(note, _)| note == id),
        _ => false,
    }
}

fn check_delete(tasks: &BTreeMap<String, Task>, input: &Deletion) -> Result<()> {
    match input {
        Deletion::Task(d) => {
            let task = tasks.get(&d.task_id).ok_or(Error::Missing)?;
            let mut notes: Vec<_> = task
                .notes
                .iter()
                .map(|n| (n.id.clone(), n.revision))
                .collect();
            notes.sort();
            d.check(task.revision as i64, &notes)?;
        }
        Deletion::Note {
            note_id, revision, ..
        } => {
            let note = tasks
                .values()
                .flat_map(|t| &t.notes)
                .find(|n| n.id == *note_id)
                .ok_or(Error::Missing)?;
            if note.revision != *revision {
                return Err(Error::Stale);
            }
        }
    }
    Ok(())
}

fn preview_order(
    tasks: &mut BTreeMap<String, Task>,
    scope: &str,
    r: &crate::ReorderView,
) -> Result<()> {
    use crate::SortView;
    let mut slots = Vec::new();
    let mut section = None;
    let moving: std::collections::HashSet<_> = r.source.ids().iter().collect();
    for id in &r.visible {
        let task = tasks.get(id).ok_or(Error::Stale)?;
        let d = &task.details;
        if task.completed
            || d.dropped.is_some()
            || d.project_id.as_deref().is_some_and(|p| p != scope)
        {
            return Err(Error::Stale);
        }
        let created = d
            .events
            .iter()
            .find(|e| e.kind == "CaptureTask")
            .map_or(task.rank, |e| e.sequence);
        let rank = match &r.view {
            SortView::All if !d.maybe_later => task.rank,
            SortView::Next if task.next && !d.maybe_later => d.next_rank,
            SortView::Later if d.maybe_later => d.later_rank.unwrap_or(created),
            SortView::Project(project) if project == scope => {
                if moving.contains(id) || id == &r.anchor {
                    let key = (task.next, d.maybe_later);
                    if section.is_some_and(|s| s != key) {
                        return Err(Error::Stale);
                    }
                    section = Some(key);
                }
                d.project_rank.unwrap_or(created)
            }
            _ => return Err(Error::Stale),
        };
        slots.push((id.clone(), rank));
    }
    slots.sort_by_key(|s| std::cmp::Reverse(s.1));
    for (id, rank) in r.plan(slots)? {
        let t = tasks.get_mut(&id).unwrap();
        match r.view {
            SortView::All => t.rank = rank,
            SortView::Next => t.details.next_rank = rank,
            SortView::Project(_) => t.details.project_rank = Some(rank),
            SortView::Later => t.details.later_rank = Some(rank),
            SortView::Projects => return Err(Error::Denied),
        }
    }
    Ok(())
}

fn reorder(
    tasks: &mut BTreeMap<String, Task>,
    scope: &str,
    source: &str,
    list: List,
    anchor: &str,
    side: crate::Placement,
) -> Result<bool> {
    list.rank()?;
    let next = list == List::Next;
    let mut slots: Vec<_> = tasks
        .values()
        .filter(|t| {
            t.details.project_id.as_deref().is_none_or(|p| p == scope)
                && !t.completed
                && t.details.dropped.is_none()
                && !t.details.maybe_later
                && (!next || t.next)
        })
        .map(|t| {
            (
                t.id.clone(),
                if next { t.details.next_rank } else { t.rank },
            )
        })
        .collect();
    slots.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let moves = crate::order::plan(&slots, source, anchor, side)?;
    for (id, rank) in &moves {
        let task = tasks.get_mut(id).unwrap();
        if next {
            task.details.next_rank = *rank;
        } else {
            task.rank = *rank;
        }
    }
    Ok(!moves.is_empty())
}

fn source_project<'a>(write: &'a TaskWrite, tasks: &'a BTreeMap<String, Task>) -> Option<&'a str> {
    let task = match write {
        TaskWrite::Capture { location, .. } => return location.ids().1,
        TaskWrite::Correct(crate::CorrectNote { note_id, .. })
        | TaskWrite::Delete(Deletion::Note { note_id, .. }) => tasks
            .values()
            .find(|t| t.notes.iter().any(|n| n.id == *note_id))?,
        _ => tasks.get(write.task_id()?)?,
    };
    task.details.project_id.as_deref()
}

fn preview(
    replica: &Replica,
    tasks: &mut BTreeMap<String, Task>,
    intent: &Intent,
    at_ms: i64,
) -> Result<()> {
    if replica.owner.is_some() {
        return if matches!(intent.command, Command::LibraryV1(_)) {
            Ok(())
        } else {
            Err(Error::Denied)
        };
    }
    let scope = match &intent.command {
        Command::LibraryV1(_) => return Err(Error::Denied),
        Command::ProjectV1 { project, write } => {
            if !replica.allows(project) || source_project(write, tasks) != Some(project) {
                return Err(Error::Missing);
            }
            project.as_ref()
        }
        _ if replica.projects.is_empty() => &replica.route.scope,
        _ => return Err(Error::Denied),
    };
    match action(&intent.command) {
        Action::Library => return Err(Error::Denied),
        Action::Reorder(r) => preview_order(tasks, scope, r)?,
        Action::Delete(input) => check_delete(tasks, input)?,
        Action::Update(u) => {
            if let crate::Edit::ReorderTask { list, anchor, side } = &u.edit
                && !reorder(tasks, scope, &u.task_id, *list, anchor, *side)?
            {
                return Ok(());
            }
            let task = tasks.get_mut(&u.task_id).ok_or(Error::Missing)?;
            let d = &mut task.details;
            let current = crate::Task {
                project_id: Some(scope.into()),
                dropped: d.dropped.clone(),
                id: task.id.clone(),
                title: task.title.clone(),
                revision: task.revision as i64,
                next: task.next,
                assignment: d.assignment.clone(),
                completed_ms: d.completed_ms,
                reminder_ms: d.reminder_ms,
                reminder_day: d.reminder_day.clone(),
                reminder_version: d.reminder_version,
                maybe_later: d.maybe_later,
                auto_shelved: d.auto_shelved,
                ..Default::default()
            };
            let effect = u.edit.decide(current, at_ms)?;
            let mut updated = effect.task;
            if let crate::Edit::MoveTask { destination, .. } = &u.edit
                && destination.ids().1 != Some(scope)
            {
                if let Some(id) = destination.ids().1.filter(|p| replica.allows(p)) {
                    d.project_id = Some(id.into());
                } else {
                    tasks.remove(&u.task_id);
                    return Ok(());
                }
            }
            if let Some(prior) = effect.dropped_from {
                use crate::Reminder;
                updated.dropped = Some(crate::Dropped {
                    id: authority::encode_key(&intent.key()),
                    at_ms,
                    actor: intent.actor.clone(),
                    expires_local: None,
                    expires_ms: None,
                    prior,
                    reminder: d
                        .reminder_day
                        .clone()
                        .map(Reminder::Day)
                        .or_else(|| d.reminder_ms.map(Reminder::At)),
                });
            }
            d.dropped = updated.dropped;
            match u.edit {
                crate::Edit::AcknowledgeEvent { sequence } => {
                    if intent.actor != crate::Access::Owner.authorize()? {
                        return Err(Error::Denied);
                    }
                    if !d
                        .events
                        .iter()
                        .any(|e| e.sequence == sequence && e.review && e.kind != "Redacted")
                    {
                        return Err(Error::Invalid);
                    }
                    d.seen_events.insert(sequence);
                }
                crate::Edit::AcknowledgeActivity { through } => {
                    if !d.events.iter().any(|e| e.sequence == through && e.review) {
                        return Err(Error::Invalid);
                    }
                    task.seen = task.seen.max(through as u64);
                    d.seen_events.retain(|&s| s > through);
                }
                _ => {}
            }
            if effect.changed {
                task.revision = updated.revision as u64;
                d.last_activity_ms = at_ms;
            }
            task.title = updated.title;
            task.next = updated.next;
            task.completed = updated.completed_ms.is_some();
            d.completed_ms = updated.completed_ms;
            d.assignment = updated.assignment;
            d.reminder_ms = updated.reminder_ms;
            d.reminder_day = updated.reminder_day;
            d.reminder_version = updated.reminder_version;
            d.maybe_later = updated.maybe_later;
            d.auto_shelved = updated.auto_shelved;
            if let Some((prefix, body)) = effect.note {
                task.notes.push(Note {
                    id: format!("{prefix}:{}", authority::encode_key(&intent.key())),
                    body: body.into(),
                    actor: intent.actor.clone(),
                    revision: 1,
                    sources: vec![],
                    at_ms,
                });
            }
        }
        Action::Correct(n) => {
            let task = tasks
                .values_mut()
                .find(|t| t.notes.iter().any(|old| old.id == n.note_id))
                .ok_or(Error::Missing)?;
            let old = task
                .notes
                .iter_mut()
                .find(|old| old.id == n.note_id)
                .ok_or(Error::Missing)?;
            let effect = n.decide(&old.body, old.revision)?;
            old.body = effect.body.into();
            old.revision = effect.revision;
            if effect.changed {
                task.details.last_activity_ms = at_ms;
            }
        }
        Action::Capture(c, reminder, assignment) => {
            if tasks.contains_key(&c.task_id) {
                return Err(Error::TaskExists);
            }
            let rank = tasks
                .values()
                .map(|t| t.rank.max(t.details.next_rank))
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            let mut details = Details {
                project_id: Some(scope.into()),
                created_ms: at_ms,
                last_activity_ms: at_ms,
                next_rank: rank,
                ..Default::default()
            };
            details.assignment = assignment.map(|v| v.trim().to_owned());
            if let Some(r) = reminder {
                let (ms, day) = r.fields();
                details.reminder_ms = ms;
                details.reminder_day = day.map(str::to_owned);
                details.reminder_version = 1;
            }
            tasks.insert(
                c.task_id.clone(),
                Task {
                    id: c.task_id.clone(),
                    title: c.title.clone(),
                    revision: 1,
                    next: c.next,
                    actor: intent.actor.clone(),
                    notes: vec![],
                    completed: false,
                    rank,
                    seen: 0,
                    activity: 0,
                    details,
                },
            );
        }
        Action::Rename {
            task_id,
            expected,
            title,
        } => {
            let task = tasks.get_mut(task_id).ok_or(Error::Missing)?;
            if task.completed {
                return Err(Error::Completed);
            }
            if task.title != expected {
                return Err(Error::TitleConflict(task.title.clone()));
            }
            task.title = title.to_owned();
        }
        Action::Append(n) => {
            let task = tasks
                .get_mut(n.task_id.as_ref().ok_or(Error::Invalid)?)
                .ok_or(Error::Missing)?;
            let body = n.decide(true, task.notes.iter().any(|note| note.id == n.note_id))?;
            task.details.last_activity_ms = at_ms;
            task.notes.push(Note {
                id: n.note_id.clone(),
                actor: intent.actor.clone(),
                sources: n.sources.clone(),
                revision: 1,
                at_ms,
                body: body.into(),
            });
        }
    }
    Ok(())
}

impl Machine for Replica {
    fn route(&self) -> &Route {
        &self.route
    }
    fn restart(&mut self) {
        for e in &mut self.edits {
            if e.progress == Progress::Attempted {
                e.progress = Progress::Checking;
            }
        }
    }
}
