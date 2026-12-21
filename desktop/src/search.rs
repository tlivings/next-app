use super::*;
use gtd_core::{SearchGroup, SearchHit, SearchKind, SearchPage};
use rune::KeyEvent;

const PAGE: usize = 40;
pub const GROUPS: [Option<SearchGroup>; 6] = [
    None,
    Some(SearchGroup::Tasks),
    Some(SearchGroup::Projects),
    Some(SearchGroup::Notes),
    Some(SearchGroup::Completed),
    Some(SearchGroup::Activity),
];

pub struct Query {
    task: Option<String>,
    pub generation: u64,
    text: String,
    area: Option<String>,
    group: Option<SearchGroup>,
    limit: usize,
}

impl Query {
    pub fn read(&self, db: &dyn gtd_core::Queries) -> Result<SearchPage, Error> {
        let area = self.area.as_deref();
        match self.task.as_deref() {
            Some(task) => db.activity(Owner, "", area, Some(task), self.limit),
            None => db.search(Owner, &self.text, area, self.group, self.limit),
        }
    }
}

#[derive(Clone, Copy)]
pub enum ReviewAction {
    One,
    All,
    Next,
}

#[derive(Default)]
enum Overlay {
    #[default]
    Closed,
    Query,
    Unseen,
    Activity,
    Task(String),
}

#[derive(Default)]
pub struct Search {
    overlay: Overlay,
    pub catching_up: bool,
    pub opened_event: Option<gtd_core::Activity>,
    pub mark_failed: bool,
    pub reviewing: Option<ReviewAction>,
    pub input: TextEdit,
    pub area: Option<String>,
    pub choosing: bool,
    pub group: Option<SearchGroup>,
    pub page: SearchPage,
    pub index: usize,
    pub condensed: Vec<SearchGroup>,
    pub loading: bool,
    pub failed: bool,
    pub preview: bool,
    navigating: bool,
    generation: u64,
    limit: usize,
    previous_focus: Option<String>,
}

impl Search {
    pub fn open(&self) -> bool {
        !matches!(self.overlay, Overlay::Closed)
    }

    pub fn feed(&self) -> bool {
        matches!(
            self.overlay,
            Overlay::Unseen | Overlay::Activity | Overlay::Task(_)
        )
    }

    pub fn task(&self) -> Option<&str> {
        match &self.overlay {
            Overlay::Task(id) => Some(id),
            _ => None,
        }
    }

    pub fn unseen_only(&self) -> bool {
        matches!(self.overlay, Overlay::Unseen)
    }

    pub fn show_unseen(&mut self, unseen: bool) {
        self.overlay = if unseen {
            Overlay::Unseen
        } else {
            Overlay::Activity
        };
    }

    fn present(&mut self, overlay: Overlay, tx: &Tx) {
        if !self.open() {
            self.previous_focus = tx.focused().map(str::to_owned);
        }
        self.overlay = overlay;
    }

    pub fn current(&self) -> Option<&SearchHit> {
        self.page.hits.get(self.index)
    }

    fn receive(&mut self, mut page: SearchPage) {
        let first = page.hits.first().map(|h| h.group);
        page.hits
            .sort_by_key(|hit| (Some(hit.group) != first, hit.group));
        let groups = page.hits.chunk_by(|a, b| a.group == b.group).count();
        self.condensed.clear();
        if groups >= 3 && self.limit == PAGE {
            let mut previous = None;
            let mut count = 0;
            page.hits.retain(|h| {
                if previous != Some(h.group) {
                    previous = Some(h.group);
                    count = 0;
                }
                count += 1;
                if count == 3 {
                    self.condensed.push(h.group);
                }
                count <= 2
            });
        }
        self.index = self
            .current()
            .and_then(|old| {
                page.hits
                    .iter()
                    .position(|h| h.kind == old.kind && h.id == old.id)
            })
            .unwrap_or_default();
        self.page = page;
    }
}

impl Home {
    pub fn unseen_tasks(&self, area: Option<&str>) -> Vec<&gtd_core::Activity> {
        let mut events = self
            .data
            .unseen
            .values()
            .filter_map(|v| v.last())
            .filter(|e| area.is_none() || e.area_id.as_deref() == area)
            .collect::<Vec<_>>();
        events.sort_by_key(|e| std::cmp::Reverse(e.sequence));
        events
    }

    pub fn mark_all_seen(&mut self) {
        if self.pending {
            return;
        }
        let items = self
            .unseen_tasks(self.find.area.as_deref())
            .into_iter()
            .filter(|event| self.find.task().is_none_or(|id| id == event.task_id))
            .map(|event| Update {
                operation_id: id(),
                task_id: event.task_id.clone(),
                edit: event.mark_through(),
            })
            .collect();
        self.pending = self.worker.send(Request::MarkSeen(items)).is_ok();
        self.find.mark_failed = !self.pending;
    }

    pub fn open_feed(&mut self, tx: &mut Tx) {
        self.show_activity(None, tx);
    }

    pub fn show_activity(&mut self, task: Option<String>, tx: &mut Tx) {
        if self.pending || self.editing() || self.lift.is_some() {
            return;
        }
        self.controls.menu = None;
        self.find
            .present(task.map_or(Overlay::Unseen, Overlay::Task), tx);
        self.find.area = self.org.focus.clone();
        self.find.group = Some(SearchGroup::Activity);
        self.search_changed(tx);
    }

    pub fn search_activity(&mut self, tx: &mut Tx) {
        self.find.input.clear();
        self.find.overlay = Overlay::Query;
        self.search_changed(tx);
    }

    pub fn advance_activity(&mut self, tx: &mut Tx) {
        if let Some(event) = self.unseen_tasks(self.org.focus.as_deref()).first() {
            let id = event.task_id.clone();
            self.open_activity(&id, true, None, tx);
        }
    }

    fn open_activity(
        &mut self,
        id: &str,
        catch_up: bool,
        event: Option<gtd_core::Activity>,
        tx: &mut Tx,
    ) {
        if let Some(subject) = self
            .journal
            .records
            .iter()
            .find(|n| n.task_id.is_none() && n.review_task_id.as_deref() == Some(id))
            .map(|n| n.subject.clone())
        {
            self.browse(tx);
            self.open_conversation(&subject, tx);
        } else {
            self.open_parent(id, tx);
        }
        self.find.catching_up = catch_up;
        let target = if catch_up {
            self.data.unseen.get(id).and_then(|group| group.first())
        } else {
            event.as_ref().filter(|e| e.unseen)
        };
        if let Some(update) = target {
            tx.scroll_into_view(format!("thread-{}", update.sequence));
        }
        self.find.opened_event = event.filter(|e| !e.unseen);
    }

    pub fn open_search(&mut self, tx: &mut Tx) {
        if self.pending || self.editing() || self.lift.is_some() {
            return;
        }
        self.controls.menu = None;
        let local = self.settings();
        if !self.review.active && local.expanded && !local.query.text.is_empty() {
            self.find.input = TextEdit::new(local.query.text.clone());
        } else {
            self.find.input.anchor = 0;
            self.find.input.focus = self.find.input.text.len();
        }
        self.find.present(Overlay::Query, tx);
        self.find.area = self.org.focus.clone();
        self.find.group = None;
        self.search_changed(tx);
    }

    pub fn dismiss_search(&mut self, tx: &mut Tx) {
        self.dispatch_search(Message::Dismiss, Some(tx));
    }

    pub fn search_area(&mut self, area: Option<String>, tx: &mut Tx) {
        self.find.area = area;
        self.search_changed(tx);
    }

    pub fn search_group(&mut self, group: Option<SearchGroup>, tx: &mut Tx) {
        self.find.group = group;
        self.search_changed(tx);
    }

    pub fn back_from_search(&mut self, tx: &mut Tx) {
        if self.find.choosing {
            self.find.choosing = false;
        } else if self.find.preview {
            self.find.preview = false;
            tx.scroll_into_view(format!("hit-{}", self.find.index));
        } else {
            self.dismiss_search(tx);
        }
    }

    pub fn search_changed(&mut self, tx: &mut Tx) {
        self.dispatch_search(Message::Changed, Some(tx));
    }

    pub fn more_search(&mut self, tx: &mut Tx) {
        self.dispatch_search(Message::More, Some(tx));
    }

    pub fn request_search(&mut self) {
        self.dispatch_search(Message::Refresh, None);
    }

    pub fn searched(&mut self, generation: u64, result: Result<SearchPage, Error>, tx: &mut Tx) {
        self.dispatch_search(Message::Received(generation, result), Some(tx));
    }

    fn dispatch_search(&mut self, message: Message, tx: Option<&mut Tx>) {
        let f = &mut self.find;
        if matches!(message, Message::Changed | Message::More | Message::Refresh)
            && f.area
                .as_ref()
                .is_some_and(|id| !self.org.areas.iter().any(|a| a.id == *id))
        {
            f.area = None;
        }
        let (read, presentation) = f.update(message);
        if let Some(tx) = tx {
            match presentation {
                Presentation::Restore(key) => {
                    if let Some(key) = key {
                        tx.focus(key, false);
                    } else {
                        tx.blur();
                    }
                    tx.instant();
                }
                Presentation::Render(scroll) => {
                    if let Some(index) = scroll {
                        tx.scroll_into_view(format!("hit-{index}"));
                    }
                    tx.instant();
                }
                Presentation::Reset => {
                    if f.feed() {
                        tx.blur();
                    } else {
                        tx.focus_when_shown("library-query", false);
                    }
                    tx.scroll_to_y("search-results", 0.);
                }
                Presentation::Refocus => {
                    tx.focus("library-query", false);
                }
                Presentation::None => {}
            }
        }
        match read {
            Read::None => {}
            Read::Query(query) => {
                if self.worker.send(Request::Search(query)).is_err() {
                    f.update(Message::Received(f.generation, Err(Error::Missing)));
                }
            }
            Read::Unseen => {
                let current = f
                    .current()
                    .and_then(|h| h.event.as_ref())
                    .map(|e| e.task_id.clone());
                let events = self.unseen_tasks(self.find.area.as_deref());
                let index = events
                    .iter()
                    .position(|e| Some(&e.task_id) == current.as_ref());
                let hits = events.into_iter().map(|e| e.clone().hit()).collect();
                self.find.page = SearchPage { hits, more: false };
                if index.is_none() {
                    self.find.preview = false;
                }
                self.find.index = index.unwrap_or_default();
            }
        }
    }
}

enum Message {
    Changed,
    More,
    Refresh,
    Received(u64, Result<SearchPage, Error>),
    Dismiss,
}

enum Read {
    None,
    Query(Query),
    Unseen,
}
enum Presentation {
    None,
    Reset,
    Refocus,
    Restore(Option<String>),
    Render(Option<usize>),
}

impl Search {
    fn update(&mut self, message: Message) -> (Read, Presentation) {
        if !self.open() {
            return (Read::None, Presentation::None);
        }
        let presentation = match message {
            Message::Dismiss => {
                self.loading = false;
                self.overlay = Overlay::Closed;
                self.choosing = false;
                self.preview = false;
                self.page = SearchPage::default();

                return (
                    Read::None,
                    Presentation::Restore(self.previous_focus.take()),
                );
            }
            Message::Received(generation, result) => {
                if generation != self.generation || !self.loading {
                    return (Read::None, Presentation::None);
                }
                self.loading = false;
                match result {
                    Ok(page) => self.receive(page),
                    Err(_) => {
                        self.failed = true;
                        self.page = SearchPage::default();
                    }
                }

                return (
                    Read::None,
                    Presentation::Render((self.navigating && !self.failed).then_some(self.index)),
                );
            }
            Message::Changed => {
                self.choosing = false;
                self.navigating = false;
                self.mark_failed = false;
                self.preview = false;
                self.limit = PAGE;
                self.index = 0;
                self.page = SearchPage::default();
                self.condensed.clear();

                Presentation::Reset
            }
            Message::More => {
                self.limit += PAGE;
                if self.feed() {
                    Presentation::None
                } else {
                    Presentation::Refocus
                }
            }
            Message::Refresh => Presentation::None,
        };
        self.generation += 1;
        self.failed = false;
        self.loading = false;
        if self.unseen_only() {
            return (Read::Unseen, presentation);
        }
        if self.group != Some(SearchGroup::Activity) && self.input.text.trim().is_empty() {
            return (Read::None, presentation);
        }
        let query = Query {
            generation: self.generation,
            task: self.task().map(str::to_owned),
            text: if self.feed() {
                String::new()
            } else {
                self.input.text.clone()
            },
            area: self.area.clone(),
            group: self.group,
            limit: self.limit,
        };

        self.loading = true;
        (Read::Query(query), presentation)
    }
}

#[test]
fn search_ignores_superseded_and_closed_replies() {
    let mut search = Search::default();
    search.overlay = Overlay::Query;
    search.input = TextEdit::new("first");
    let Read::Query(first) = search.update(Message::Changed).0 else {
        panic!()
    };
    search.input = TextEdit::new("second");
    let Read::Query(second) = search.update(Message::Changed).0 else {
        panic!()
    };
    search.update(Message::Received(first.generation, Err(Error::Missing)));
    assert!(search.loading && !search.failed);
    search.update(Message::Dismiss);
    search.update(Message::Received(second.generation, Err(Error::Missing)));
    assert!(!search.loading && !search.failed);
}

impl Home {
    pub fn open_hit(&mut self, index: usize, tx: &mut Tx) {
        if self.pending || self.find.loading {
            return;
        }
        let Some(hit) = self.find.page.hits.get(index) else {
            return;
        };
        let id = hit.event.as_ref().map_or(&hit.id, |e| &e.task_id).clone();
        let event = hit.event.clone();
        let catch_up = self.find.unseen_only();
        let kind = hit.kind;
        let area = self.find.area.clone();
        self.dismiss_search(tx);
        self.show_list(List::All);
        if self.org.focus != area {
            self.focus_area(area);
        }
        match kind {
            SearchKind::Project => self.choose_place(Location::Project(id)),
            SearchKind::Activity => self.open_activity(&id, catch_up, event, tx),
            SearchKind::Task => self.open_parent(&id, tx),
            SearchKind::Note => {
                self.browse(tx);
                let settings = self.settings();
                if !self
                    .focused_notes()
                    .any(|n| n.id == id && self.matches_note(n, &settings.needle()))
                {
                    self.clear_controls(tx);
                }
                self.open_note(&id, tx);
            }
        }
    }

    pub fn search_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let f = &mut self.find;
        match &event.key {
            Key::Escape => self.back_from_search(tx),
            Key::Command('f') if f.feed() => self.search_activity(tx),
            Key::Command('a') if f.feed() && event.mods.shift => self.dismiss_search(tx),
            Key::Command('f') => tx.focus("library-query", false),
            Key::Command('r') => {
                let _ = self.worker.send(Request::Refresh);
            }
            Key::Tab if f.feed() && !f.choosing && f.task().is_none() => {
                f.show_unseen(!f.unseen_only());
                self.search_changed(tx);
            }
            Key::Tab if !f.feed() && !f.choosing => {
                let groups = GROUPS;
                let current = groups
                    .iter()
                    .position(|g| *g == f.group)
                    .unwrap_or_default();
                let step = if event.mods.shift {
                    groups.len() - 1
                } else {
                    1
                };
                self.search_group(groups[(current + step) % groups.len()], tx);
            }
            Key::Enter if !f.choosing => {
                let index = f.index;
                self.open_hit(index, tx);
            }
            Key::Up | Key::Down if !f.choosing => {
                let last = f.page.hits.len().saturating_sub(1);
                if event.key == Key::Down && f.index == last && f.page.more && !f.loading {
                    self.more_search(tx);
                    return true;
                }
                f.index = if event.key == Key::Up {
                    f.index.saturating_sub(1)
                } else {
                    (f.index + 1).min(last)
                };
                f.navigating = f.current().is_some();
                tx.scroll_into_view(format!("hit-{}", f.index));
                tx.scroll_to_y("search-preview", 0.);
            }
            Key::Text(s) if s == " " && (f.feed() || f.navigating) && f.current().is_some() => {
                f.preview = !f.preview;
                if !f.preview {
                    tx.scroll_into_view(format!("hit-{}", f.index));
                }
            }
            _ => return false,
        }
        true
    }
}
