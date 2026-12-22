mod notes;
mod policies;
mod platform;
mod screen;
mod worker;
use gtd_core::{
    NoteRecord, NoteSubject, TaskWrite,
    edit_draft::{EditorDraft, NoteDraft, TitleDraft},
};

use gtd_core::{
    CaptureDefaults, CaptureDraft, CaptureFields, CreateArea, CreateProject, Error, LibraryWrite,
    List, Location, Task, task_view::TaskSnapshot,
};
use rune::{App, AppHandle, AppSpec, TextEdit, Tx};
use std::{
    collections::HashMap,
    ffi::{CStr, c_char, c_void},
    sync::{
        Arc, Mutex,
        mpsc::{self, Sender},
    },
};
use worker::Request;

#[derive(Clone, Copy)]
enum ReviewStart {
    Preparing,
    WaitingForSync,
}

#[derive(Default, Clone, Copy)]
enum Navigation {
    #[default]
    Push,
    Pop,
    Tab,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Tab {
    #[default]
    Next,
    All,
    Notes,
    Search,
    Review,
}

#[derive(Clone, Copy, PartialEq)]
enum CaptureEntry {
    Quick,
    Task,
    Note,
    ChooseDestination,
}

#[derive(Clone)]
enum Assignment {
    Capture,
    Task(String, i64),
    Default(Location, Option<String>),
}

#[derive(Clone)]
enum Reminder {
    Capture,
    Task { draft: gtd_core::edit_draft::ReminderDraft, proposed: Option<Option<String>> },
}

#[derive(Clone)]
struct ResolutionOffer {
    key: gtd_core::replication::Key,
    replacement: Option<gtd_core::replication::Replacement>,
    server: Option<String>,
    local: String,
}

#[derive(Clone)]
enum Sheet {
    Policies,
    Preview(Option<gtd_core::RetentionPreview>),
    Delete(String, gtd_core::Deletion),
    Resolve(ResolutionOffer),
    Actions,
    Convert(gtd_core::Conversion),
    Library,
    Activity,
    Unseen,
    ViewOptions,
    NoteOptions,
    TaskOptions,
    ProjectOptions,
    ProjectArea,
    RenameProject(String, String),
    RenameArea(String, String),
    BulkOrder,
    BulkMove,
    BulkAssign,
    BulkCopy,
    Bulk,
    Move(gtd_core::task_view::MoveOffer),
    TaskArea(String, gtd_core::task_view::AreaOffer),
    ConfirmMove(gtd_core::task_view::MoveOffer, Location),
    Settings,
    Appearance,
    Sync { from_settings: bool },
    Reminder(Reminder),
    Assign(Assignment),
    Capture,
    Destination,
    NewTaskDestination,
    Focus,
    Rename(TitleDraft),
    Area,
    Project,
    Reader,
    Correction(NoteDraft),
}

enum Attempt {
    Single(LibraryWrite, Option<TaskUndo>),
    Batch(Vec<TaskWrite>, Option<TaskUndo>),
    Undo,
}

enum Undo {
    WaitingForList(TaskUndo),
    Visible(TaskUndo, u64),
}

struct CompletionUndo {
    view: String,
    slots: Vec<gtd_core::task_view::Checked>,
}

struct TaskUndo {
    targets: Vec<(String, i64)>,
    writes: Vec<TaskWrite>,
}

#[derive(Default)]
struct Phone {
    policy: gtd_core::RetentionPolicy,
    aging: gtd_core::InactivityPolicy,
    policy_days: [TextEdit; 4],
    editing_rule: Option<policies::Rule>,
    resolved_title: TextEdit,
    undo_conversion: Option<gtd_core::Conversion>,
    assignee: TextEdit,
    list: Option<List>,
    closed_project_path: bool,
    library_more_open: bool,
    arranging_projects: bool,
    order: gtd_core::task_view::NoteOrder,
    filters: Vec<gtd_core::task_view::Filter>,
    task_filters: HashMap<gtd_core::task_view::View, Vec<gtd_core::task_view::Filter>>,
    later_open: std::collections::HashSet<gtd_core::task_view::View>,
    review_focus: Option<String>,
    review_starts: HashMap<Option<String>, ReviewStart>,
    review_note_open: Option<String>,
    review_order: Vec<String>,
    review_from_library: bool,
    activity_task: Option<String>,
    activity_return: Option<Sheet>,
    settings_return: Option<Sheet>,
    activity_limit: usize,
    selection: [Option<std::collections::HashSet<String>>; 5],
    completion: Option<CompletionUndo>,
    undo: Option<Undo>,
    undo_timer: u64,
    host: platform::Platform,
    sender: Option<Sender<Request>>,
    data: Option<TaskSnapshot>,
    index: gtd_core::task_view::TaskIndex,
    tab: Tab,
    next_list: Option<List>,
    upcoming_open: bool,
    reminder_gaps: std::collections::HashSet<rune_headless::DateValue>,
    navigation: Navigation,
    page_lands_at: Option<f64>,
    panel_lands_at: Option<f64>,
    area: Option<String>,
    projects: [Option<Location>; 5],
    scroll_offsets: Arc<Mutex<HashMap<String, f64>>>,
    detail: Option<String>,
    expanded_detail: Option<String>,
    notes: Vec<NoteRecord>,
    topic: Option<NoteSubject>,
    return_topic: Option<NoteSubject>,
    notes_query: TextEdit,
    notes_selection: Option<std::collections::HashSet<NoteSubject>>,
    thread_below: bool,
    threads: notes::Threads,
    entry: Option<String>,
    query: TextEdit,
    search_generation: u64,
    results: Option<gtd_core::SearchPage>,
    input: TextEdit,
    sheet: Option<Sheet>,
    draft: CaptureDraft,
    attempt: Option<Attempt>,
    busy: bool,
    error: Option<&'static str>,
    refresh_failed: bool,
    checkpoint: u64,
    saved: u64,
    typing_until: Option<f64>,
}

fn id() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("system random source");
    format!("{:032x}", u128::from_ne_bytes(bytes))
}

impl Phone {
    fn animate_panel(&mut self, tx: &mut Tx) {
        tx.animated();
        tx.motion_curve(rune::Curve::tween(0.25, rune::Easing::EASE_OUT));
        // Republish resting accessibility frames after the sheet or list has moved.
        let deadline = tx.clock() + 0.30;
        self.panel_lands_at = Some(deadline);
        tx.wake_at_key(rune::WakeKey::new(3), deadline);
    }

    fn project(&self) -> Option<&Location> {
        if self.in_review() {
            None
        } else {
            self.projects[self.tab as usize].as_ref()
        }
    }

    fn library_home(&self) -> bool {
        self.tab == Tab::All && self.project().is_none() && self.list.is_none()
    }

    fn in_review(&self) -> bool {
        self.tab == Tab::Review
    }

    fn open_review(&mut self, tx: &mut Tx) {
        tx.animated();
        tx.motion_curve(rune::Anim::INSTANT);
        self.navigation = Navigation::Push;
        tx.blur();
        self.sheet = None;
        self.tab = Tab::Review;
        self.review_from_library = true;
        self.restore_scroll(tx);
    }

    fn open_list(&mut self, list: List, tx: &mut Tx) {
        tx.animated();
        tx.motion_curve(rune::Anim::INSTANT);
        tx.blur();
        self.navigation = Navigation::Push;
        if self.tab == Tab::Next {
            self.next_list = Some(list);
            self.sheet = None;
            self.set_selection(false);
            self.completion = None;
            self.restore_scroll(tx);
            return;
        }
        self.tab = Tab::All;
        self.review_from_library = false;
        self.projects[Tab::All as usize] = None;
        self.closed_project_path = false;
        self.arranging_projects = false;
        self.list = Some(list);
        self.sheet = None;
        self.set_selection(false);
        self.completion = None;
        self.restore_scroll(tx);
    }

    fn current_list(&self) -> List {
        match self.tab {
            Tab::Next => self.next_list.unwrap_or(List::Next),
            Tab::All if self.closed_project_path && !self.in_review() => List::History,
            Tab::All if self.project().is_none() && !self.in_review() => self.list.unwrap_or(List::All),
            _ => List::All,
        }
    }

    fn selected_ids(&self) -> Option<&std::collections::HashSet<String>> {
        self.selection[self.tab as usize].as_ref()
    }

    fn set_selection(&mut self, enabled: bool) {
        self.selection[self.tab as usize] = enabled.then(Default::default);
    }

    fn list_key(&self) -> String {
        if self.in_review() {
            return format!("review-{:?}", self.area);
        }
        if self.library_home() {
            return format!("library-{:?}", self.area);
        }
        format!(
            "list-{:?}-{:?}-{:?}-{:?}",
            self.tab,
            self.area,
            self.project(),
            self.current_list()
        )
    }

    fn restore_scroll(&self, tx: &mut Tx) {
        let key = self.list_key();
        let offset = self
            .scroll_offsets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&key)
            .copied()
            .unwrap_or(0.);
        tx.scroll_to_y_f64(key, offset);
    }

    fn focus_area(&mut self, area: Option<String>, tx: &mut Tx) {
        self.sheet = None;
        if self.area == area {
            return;
        }
        tx.instant();
        self.area = area;
        self.selection = Default::default();
        self.notes_selection = None;
        self.completion = None;
        self.arranging_projects = false;
        self.review_focus = None;
        self.review_order.clear();
        if let Some(data) = &self.data {
            let focus = self.area.as_deref();
            for (index, path) in self.projects.iter_mut().enumerate() {
                if let (Some(focus), Some(Location::Project(id))) = (focus, path.as_ref()) {
                    let matches = data.projects.iter().any(|p| &p.id == id && p.area_id.as_deref() == Some(focus))
                        || data.completed.iter().any(|p| &p.id == id && p.area_id.as_deref() == Some(focus));
                    if !matches {
                        *path = None;
                        if index == Tab::All as usize {
                            self.closed_project_path = false;
                        }
                    }
                }
            }
            for (view, filters) in &mut self.task_filters {
                view.reconcile(filters, focus, &data.projects, &data.completed);
            }
            gtd_core::task_view::View::Notes.reconcile(
                &mut self.filters,
                focus,
                &data.projects,
                &data.completed,
            );
        }
        self.search(50);
        self.restore_scroll(tx);
    }

    fn switch_tab(&mut self, tab: Tab, open_root: bool, tx: &mut Tx) {
        tx.motion_curve(rune::Anim::INSTANT);
        if tab == Tab::Review { self.review_from_library = false; }
        if self.tab == tab || open_root || (self.tab == Tab::Notes && tab == Tab::All) {
            tx.animated();
            self.navigation = if self.tab == tab { Navigation::Pop } else { Navigation::Tab };
            self.tab = tab;
            self.sheet = None;
            self.error = None;
            self.attempt = None;
            self.projects[tab as usize] = None;
            match tab {
                Tab::Next => self.next_list = None,
                Tab::All => {
                    self.list = None;
                    self.review_from_library = false;
                    self.closed_project_path = false;
                    self.arranging_projects = false;
                }
                _ => {}
            }
            self.set_selection(false);
            self.notes_selection = None;
            self.completion = None;
            tx.scroll_to_y(self.list_key(), 0.);
        } else {
            tx.animated();
            self.navigation = Navigation::Tab;
            self.tab = tab;
            self.completion = None;
            self.error = None;
            self.attempt = None;
            self.restore_scroll(tx);
        }
        if tab == Tab::Search && self.project().is_none() && self.query.text.is_empty() {
            tx.focus("query", false);
        } else {
            tx.blur();
        }
    }

    fn start_review(&mut self) {
        if self.host.project_only || self.review_starts.contains_key(&self.area)
            || !self.host.read.available_review_scopes.contains(&self.area)
            || self.host.read.reviews.iter().any(|w| w.area == self.area && !w.items.is_empty())
        {
            return;
        }
        self.error = None;
        self.review_starts.insert(self.area.clone(), ReviewStart::Preparing);
        if !self.sender.as_ref().is_some_and(|tx| tx.send(Request::StartReview(self.area.clone())).is_ok()) {
            self.review_starts.remove(&self.area);
            self.error = Some("Storage unavailable. Reopen Next.");
        }
    }

    fn open_project(&mut self, tab: Tab, place: Location, tx: &mut Tx) {
        tx.animated();
        tx.motion_curve(rune::Anim::INSTANT);
        self.navigation = Navigation::Push;
        self.tab = tab;
        if tab == Tab::All {
            self.review_from_library = false;
            self.closed_project_path = false;
            self.arranging_projects = false;
        }
        self.projects[tab as usize] = Some(place);
        self.completion = None;
        self.set_selection(false);
        self.restore_scroll(tx);
    }

    fn open_completed_project(&mut self, key: String, tx: &mut Tx) {
        tx.animated();
        tx.motion_curve(rune::Anim::INSTANT);
        self.navigation = Navigation::Push;
        tx.blur();
        self.closed_project_path = true;
        self.projects[Tab::All as usize] = Some(Location::Project(key));
        self.restore_scroll(tx);
    }

    fn search(&mut self, limit: usize) {
        self.results = None;
        self.refresh_search(limit);
    }

    fn refresh_search(&mut self, limit: usize) {
        self.search_generation += 1;
        if !self.query.text.trim().is_empty() {
            self.send(Request::Search(
                self.search_generation,
                self.query.text.clone(),
                self.area.clone(),
                limit,
            ));
        }
    }

    fn send(&mut self, request: Request) {
        if !self
            .sender
            .as_ref()
            .is_some_and(|tx| tx.send(request).is_ok())
        {
            self.busy = false;
            self.error = Some("Storage unavailable. Reopen Next.");
        }
    }

    fn selected(&self) -> Option<&Task> {
        let key = self.detail.as_ref()?;
        self.task(key)
    }
    fn task(&self, key: &str) -> Option<&Task> {
        self.index.get(&self.data.as_ref()?.data, key)
    }

    fn back(&mut self, tx: &mut Tx) {
        if self.busy
            || (!self.host.replica
                && self.host.sync == Some(gtd_core::replication::SyncHealth::Syncing))
        {
            return;
        }
        self.error = None;
        self.attempt = None;
        tx.animated();
        // Page content has its own transition. Land the destination toolbar's hit targets immediately.
        if self.sheet.is_none() {
            tx.motion_curve(rune::Anim::INSTANT);
        }
        tx.blur();
        match &self.sheet {
            Some(Sheet::Preview(_)) => self.sheet = Some(Sheet::Policies),
            Some(Sheet::Policies | Sheet::Appearance | Sheet::Sync { from_settings: true }) => {
                self.sheet = Some(Sheet::Settings)
            }
            Some(Sheet::Resolve(_)) => self.sheet = Some(self.host.sync_sheet()),
            Some(Sheet::Sync { from_settings: false }) => self.sheet = Some(Sheet::ViewOptions),
            Some(Sheet::Focus | Sheet::TaskOptions | Sheet::NoteOptions | Sheet::ProjectOptions | Sheet::Settings) => {
                self.sheet = Some(Sheet::ViewOptions)
            }
            Some(Sheet::ViewOptions) => self.sheet = self.settings_return.take(),
            Some(Sheet::Library | Sheet::Bulk) => {
                self.sheet = None
            }
            Some(Sheet::Activity) if self.activity_task.is_some() => {
                self.activity_task = None;
                self.sheet = Some(Sheet::Actions);
            }
            Some(Sheet::ProjectArea) => self.sheet = Some(Sheet::ProjectOptions),
            Some(Sheet::RenameProject(..)) => self.sheet = Some(Sheet::ProjectOptions),
            Some(Sheet::RenameArea(..)) => self.sheet = Some(Sheet::Focus),
            Some(Sheet::BulkOrder | Sheet::BulkMove | Sheet::BulkAssign | Sheet::BulkCopy) => {
                self.sheet = Some(Sheet::Bulk)
            }
            Some(Sheet::Activity | Sheet::Unseen) => {
                self.sheet = self.activity_return.take();
            }
            Some(Sheet::ConfirmMove(offer, _)) => self.sheet = Some(Sheet::Move(offer.clone())),
            Some(Sheet::Assign(Assignment::Default(..))) => {
                self.sheet = self.project().is_some().then_some(Sheet::ProjectOptions);
            }
            Some(Sheet::Reminder(Reminder::Capture) | Sheet::Assign(Assignment::Capture)) => {
                self.sheet = Some(Sheet::Capture)
            }
            Some(Sheet::Reader) => {
                self.sheet = None;
                if self.detail.is_some() && let Some(key) = &self.entry {
                    tx.scroll_center_in_instant("thread", format!("entry-{key}"));
                }
            }
            Some(Sheet::Correction(_)) => self.sheet = Some(Sheet::Reader),
            Some(Sheet::Delete(_, gtd_core::Deletion::Note { .. })) => self.sheet = Some(Sheet::Reader),
            Some(Sheet::Destination) => self.sheet = Some(Sheet::Capture),
            Some(Sheet::Capture) => {
                self.busy = true;
                self.send(Request::Discard);
            }
            Some(_) => self.sheet = None,
            None if self.topic.is_some() => {
                self.topic = None;
            }
            None if self.detail.is_some() => {
                self.detail = None;
                self.expanded_detail = None;
                self.entry = None;
                self.topic = self.return_topic.take();
                self.start_undo_timer();
            }
            None if self.tab == Tab::Notes || (self.in_review() && self.review_from_library) => {
                self.navigation = Navigation::Pop;
                self.tab = Tab::All;
                self.list = None;
                self.projects[Tab::All as usize] = None;
                self.review_from_library = false;
                self.restore_scroll(tx);
            }
            None => {
                self.navigation = Navigation::Pop;
                self.completion = None;
                if self.tab == Tab::Next {
                    self.next_list = None;
                }
                if self.tab == Tab::All {
                    self.closed_project_path = false;
                }
                if self.projects[self.tab as usize].take().is_none() && self.tab == Tab::All {
                    self.list = None;
                }
                self.set_selection(false);
                self.restore_scroll(tx);
            }
        }
    }

    fn edit(&mut self, sheet: Sheet, title: &str, tx: &mut Tx) {
        tx.instant();
        self.sheet = Some(sheet);
        self.attempt = None;
        self.error = None;
        self.input = TextEdit::default();
        self.input.insert(title);
        tx.focus("editor", false);
    }

    fn view_capture(&self) -> Option<CaptureEntry> {
        if self.in_review() {
            return None;
        }
        if self.library_home() || (self.tab == Tab::Search && self.project().is_none()) {
            return Some(CaptureEntry::ChooseDestination);
        }
        if self.tab == Tab::Notes {
            return Some(CaptureEntry::Note);
        }
        matches!(self.current_list(), List::All | List::Next | List::Reminders)
            .then_some(CaptureEntry::Task)
    }

    fn quick_entry(&mut self, tx: &mut Tx) {
        if self.busy
            || matches!(self.sheet, Some(Sheet::Capture | Sheet::Destination | Sheet::NewTaskDestination))
            || matches!(self.sheet, Some(Sheet::Reminder(Reminder::Capture) | Sheet::Assign(Assignment::Capture)))
        {
            return;
        }
        self.detail = None;
        self.topic = None;
        self.return_topic = None;
        self.capture(CaptureEntry::Quick, tx);
    }

    fn capture(&mut self, entry: CaptureEntry, tx: &mut Tx) {
        let list = self.current_list();
        let defaults = if matches!(entry, CaptureEntry::Task | CaptureEntry::Note) {
            let filters = if entry == CaptureEntry::Note {
                Some(&self.filters)
            } else {
                self.task_filters.get(&gtd_core::task_view::View::for_list(list, self.project()))
            };
            CaptureDefaults::for_view(
                list,
                self.project(),
                filters.and_then(|filters| {
                    filters.iter().find_map(|filter| match filter {
                        gtd_core::task_view::Filter::Project(project) => Some(project.as_str()),
                        _ => None,
                    })
                }),
                self.area.as_deref(),
                filters.is_some_and(|filters| {
                    filters.contains(&gtd_core::task_view::Filter::Next(true))
                }),
            )
            .unwrap_or_default()
        } else {
            CaptureDefaults::default()
        };
        let location = if self.host.project_only {
            let Some(p) = self.data.as_ref().and_then(|d| d.projects.first()) else {
                return;
            };
            Location::Project(p.id.clone())
        } else {
            defaults.location
        };
        self.draft = CaptureDraft::default();
        self.draft.edit(CaptureFields {
            contextual: entry != CaptureEntry::Quick,
            location,
            next: defaults.next,
            ..Default::default()
        });
        self.draft.set_note(entry == CaptureEntry::Note);
        if entry == CaptureEntry::ChooseDestination {
            tx.blur();
            self.sheet = Some(Sheet::NewTaskDestination);
            return;
        }
        self.edit(Sheet::Capture, "", tx);
        tx.animated();
        if defaults.reminder {
            tx.blur();
            self.host.call("capture-date");
        }
    }

    fn choose_capture_destination(&mut self, location: Location, tx: &mut Tx) {
        self.change(|fields| fields.location = location);
        if matches!(self.sheet, Some(Sheet::NewTaskDestination)) {
            self.edit(Sheet::Capture, "", tx);
        } else {
            self.back(tx);
        }
    }

    fn review_stale_edit(&mut self) {
        self.attempt = None;
        self.sheet = match self.sheet.take() {
            Some(Sheet::Rename(mut draft)) => {
                if let Some(task) = self.selected() {
                    draft.changed_elsewhere(task.title.clone());
                }
                Some(Sheet::Rename(draft))
            }
            Some(Sheet::Move(_) | Sheet::ConfirmMove(..)) => self.data.as_ref().and_then(|data| {
                data.view(List::All).move_offer(self.selected()?).map(Sheet::Move)
            }),
            Some(Sheet::Correction(mut draft)) => {
                if let Some(entry) = self.entry_record() {
                    draft.changed_elsewhere(entry.body.clone(), entry.revision);
                }
                Some(Sheet::Correction(draft))
            }
            Some(Sheet::Reminder(Reminder::Task { mut draft, proposed })) => {
                if let Some(task) = self.selected() {
                    draft.changed_elsewhere(task);
                }
                Some(Sheet::Reminder(Reminder::Task { draft, proposed }))
            }
            Some(Sheet::TaskArea(..)) => self.data.as_ref().and_then(|data| {
                let task = self.selected()?;
                Some(Sheet::TaskArea(task.id.clone(), data.view(List::All).area_offer(task)?))
            }),
            other => other,
        };
    }

    fn change(&mut self, change: impl FnOnce(&mut CaptureFields)) {
        let mut fields = self.draft.fields().clone();
        change(&mut fields);
        self.draft.edit(fields);
        self.error = None;
        self.checkpoint += 1;
        self.send(Request::Checkpoint(self.checkpoint, self.draft.clone()));
    }

    fn typed(&mut self, tx: &mut Tx) {
        self.error = None;
        self.attempt = None;
        if matches!(self.sheet, Some(Sheet::Capture)) {
            // Persist every edit; only the visual confirmation waits for a typing pause.
            let deadline = tx.clock() + 0.65;
            self.typing_until = Some(deadline);
            tx.wake_at_key(rune::WakeKey::new(2), deadline);
            let title = self.input.text.clone();
            self.change(|fields| fields.title = title);
        }
    }

    fn retry(&self) -> Option<&LibraryWrite> {
        match &self.attempt {
            Some(Attempt::Single(write, _)) => Some(write),
            _ => None,
        }
    }

    fn retry_batch(&self) -> Option<&Vec<TaskWrite>> {
        match &self.attempt {
            Some(Attempt::Batch(commands, _)) => Some(commands),
            _ => None,
        }
    }

    fn write(&mut self, write: LibraryWrite) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let undo = match &write {
            LibraryWrite::Task { write, .. } => self.prepare_undo(std::slice::from_ref(write)),
            _ => None,
        };
        self.attempt = Some(Attempt::Single(write.clone(), undo));
        self.send(Request::Write(write));
    }

    fn write_task_edit(&mut self, task_id: String, edit: gtd_core::Edit) {
        if let Some(retry @ LibraryWrite::Task {
            write: TaskWrite::Update(previous),
            ..
        }) = self.retry()
            && previous.task_id == task_id
            && previous.edit == edit
        {
            return self.write(retry.clone());
        }
        self.write(
            TaskWrite::Update(gtd_core::Update {
                operation_id: id(),
                task_id,
                edit,
            })
            .into(),
        );
    }

    fn prepare_undo(&self, writes: &[TaskWrite]) -> Option<TaskUndo> {
        let mut undo = TaskUndo {
            targets: Vec::new(),
            writes: Vec::new(),
        };
        for write in writes {
            let TaskWrite::Update(input) = write else {
                return None;
            };
            let task = self.task(&input.task_id)?;
            let (_, edits) = gtd_core::task_view::disposition_undo(task, input)?;
            undo.targets.push((task.id.clone(), task.revision + 1));
            undo.writes.extend(edits.into_iter().map(|edit| {
                TaskWrite::Update(gtd_core::Update {
                    operation_id: id(),
                    task_id: task.id.clone(),
                    edit,
                })
            }));
        }
        (!undo.writes.is_empty()).then_some(undo)
    }

    fn action_undo(&self) -> Option<&TaskUndo> {
        let Some(Undo::Visible(undo, _)) = &self.undo else { return None };
        Some(undo).filter(|undo| {
            undo.targets.iter().all(|(key, revision)| {
                self.task(key)
                    .is_some_and(|task| task.revision == *revision)
            })
        })
    }

    fn start_undo_timer(&mut self) {
        if self.detail.is_some() || !matches!(self.undo, Some(Undo::WaitingForList(_))) {
            return;
        }
        if let Some(Undo::WaitingForList(action)) = self.undo.take() {
            self.undo_timer += 1;
            self.undo = Some(Undo::Visible(action, self.undo_timer));
            self.host.call(&format!("expire-undo:{}", self.undo_timer));
        }
    }

    fn undo_action(&mut self, _: &mut Tx) {
        if self.busy {
            return;
        }
        if let Some(writes) = self.action_undo().map(|undo| undo.writes.clone()) {
            self.attempt = Some(Attempt::Undo);
            self.busy = true;
            self.error = None;
            self.send(Request::Batch(writes));
        }
    }

    fn save(&mut self, _: &mut Tx) {
        if self.busy {
            return;
        }
        if let Some(write) = self.retry().cloned() {
            return self.write(write);
        }
        let name = self.input.text.clone();
        if name.trim().is_empty() {
            self.error = Some("Enter a title first.");
            return;
        }
        match &mut self.sheet {
            Some(Sheet::Capture) => {
                if self.draft.fields().title != name {
                    self.change(|fields| fields.title = name);
                }
                if let Err(e) = self.draft.prepare(false, &self.host.read.people, id) {
                    self.error = Some(message(e));
                    return;
                }
                self.busy = true;
                self.error = None;
                self.send(Request::Capture(self.draft.clone()));
            }
            Some(Sheet::Correction(note)) => {
                if let Ok((_, command)) = note.prepare(&name, id)
                {
                    self.write(command.into());
                }
            }
            Some(Sheet::Rename(draft)) => {
                if let Ok(update) = draft.prepare(&name, id)
                {
                    self.write(TaskWrite::Update(update).into());
                }
            }
            Some(Sheet::Area) => self.write(LibraryWrite::CreateArea(CreateArea {
                operation_id: id(),
                id: id(),
                name,
            })),
            Some(Sheet::Project) => self.write(LibraryWrite::CreateProject(CreateProject {
                operation_id: id(),
                id: id(),
                name,
                area_id: self.area.clone(),
            })),
            Some(Sheet::RenameProject(key, expected)) => {
                let command = gtd_core::Management::RenameProject {
                    project: key.clone(), expected: expected.clone(), name,
                };
                self.write(LibraryWrite::Manage(id(), command));
            }
            Some(Sheet::RenameArea(key, expected)) => {
                let command = gtd_core::ChangeArea {
                    operation_id: id(), area_id: key.clone(), expected_name: expected.clone(),
                    edit: gtd_core::AreaEdit::Rename(name),
                };
                self.write(LibraryWrite::ChangeArea(command));
            }
            _ => {}
        }
    }

    fn finished(&mut self, tx: &mut Tx) {
        let attempt = self.attempt.take();
        let (write, undo) = match attempt {
            Some(Attempt::Single(write, undo)) => (Some(write), undo),
            Some(Attempt::Batch(_, undo)) => (None, undo),
            Some(Attempt::Undo) => {
                self.undo = None;
                (None, None)
            }
            None => (None, None),
        };
        if let Some(action) = undo {
            self.undo = Some(Undo::WaitingForList(action));
        }
        let resolving = matches!(self.sheet, Some(Sheet::Resolve(_)));
        if matches!(self.sheet, Some(Sheet::Delete(_, gtd_core::Deletion::Task(_)))) {
            self.topic = None;
            self.detail = None;
        }
        let return_sheet = match self.sheet.take() {
            Some(Sheet::Preview(_)) => Some(Sheet::Settings),
            Some(Sheet::Correction(_)) => Some(Sheet::Reader),
            page @ Some(Sheet::Activity | Sheet::Unseen) => page,
            _ => None,
        };
        self.set_selection(false);
        match write.as_ref() {
            Some(LibraryWrite::Convert(command)) => {
                self.undo_conversion = command.undo(id());
                self.topic = None;
                self.detail = None;
                self.projects[self.tab as usize] = None;
                self.list = Some(List::All);
                self.closed_project_path = false;
                self.review_from_library = false;
                self.filters.clear();
                self.tab = if self.undo_conversion.is_some() {
                    Tab::Notes
                } else {
                    Tab::All
                };
            }
            Some(LibraryWrite::CreateArea(area)) => {
                self.area = Some(area.id.clone());
                self.projects[self.tab as usize] = None;
            }
            Some(LibraryWrite::CreateProject(project)) => {
                let place = Location::Project(project.id.clone());
                self.open_project(Tab::All, place, tx);
            }
            _ => {}
        }
        self.busy = false;
        self.error = None;
        self.sheet = return_sheet;
        if resolving {
            self.sheet = Some(self.host.sync_sheet());
            self.sync_now();
        }
        self.draft = CaptureDraft::default();
        self.input = TextEdit::default();
        tx.focus("page", false);
    }
}

fn message(error: Error) -> &'static str {
    match error {
        Error::ProjectClosed | Error::Missing => "Destination unavailable. Choose another.",
        Error::NameTaken => "That name is already in use.",
        Error::TitleConflict(_) | Error::NoteConflict { .. } | Error::Stale => {
            "Changed elsewhere. Review the current version."
        }
        Error::OpenTasks => "Finish or move the remaining tasks before closing this project.",
        Error::Denied => "This library does not allow that change.",
        Error::Uncertain => {
            "Save outcome unknown. Reopen the library or sync before submitting a different change."
        }
        Error::Invalid | Error::PayloadTooLarge => "Check the length and content.",
        Error::Storage(_) => "Couldn’t save. Try again.",
        _ => "Couldn’t apply this change.",
    }
}

// UIKit owns one handle for the lifetime of this scene. Only the worker opens SQLite.
#[unsafe(no_mangle)]
unsafe extern "C" fn next_open(
    path: *const c_char,
    handle: *mut *mut c_void,
    generation: u64,
    replica: bool,
    callback: platform::Callback,
) -> *mut c_void {
    let Ok(path) = unsafe { CStr::from_ptr(path) }.to_str() else {
        return std::ptr::null_mut();
    };
    let (sender, rx) = mpsc::channel();
    let mut spec = AppSpec::new("Next", (393., 852.), Phone::default, screen::view);
    spec.poll = Some(|s, now, _| {
        let mut changed = false;
        if s.typing_until.is_some_and(|deadline| now >= deadline) {
            s.typing_until = None;
            changed = true;
        }
        if s.page_lands_at.is_some_and(|deadline| now >= deadline) {
            s.page_lands_at = None;
            changed = true;
        }
        if s.panel_lands_at.is_some_and(|deadline| now >= deadline) {
            s.panel_lands_at = None;
            changed = true;
        }
        changed
    });
    let app = App::new_with(
        spec,
        move || Phone {
            host: platform::Platform {
                callback: Some(callback),
                generation,
                replica,
                sync: replica.then_some(gtd_core::replication::SyncHealth::NotSynced),
                ..Default::default()
            },
            sender: Some(sender),
            ..Phone::default()
        },
    );
    let ui = app.handle();
    let view = rune::ios::view_app(app);
    unsafe {
        *handle = Box::into_raw(Box::new(ui.clone())).cast();
    }
    let path = path.to_owned();
    std::thread::spawn(move || worker::run(path, rx, ui, replica));
    view
}

#[unsafe(no_mangle)]
unsafe extern "C" fn next_back(handle: *mut c_void) {
    unsafe { &*handle.cast::<AppHandle<Phone>>() }.update(Phone::back);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn next_release(handle: *mut c_void) {
    drop(unsafe { Box::from_raw(handle.cast::<AppHandle<Phone>>()) });
}
