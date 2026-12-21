use super::*;
use gtd_core::{ReviewCommand, ReviewDecision, ReviewItem, ReviewWindow};
use rune::KeyEvent;

pub const PAGE: usize = 5;

#[derive(Default)]
pub struct Review {
    pub active: bool,
    pub windows: Vec<ReviewWindow>,
    pub expanded: bool,
    pub showing_next: bool,
    order: Vec<String>,
    focus: Option<String>,
    returning: Option<String>,
}

pub enum Message {
    Focus(String),
    Browse(Vec<String>),
    ToggleDetails,
    ToggleNext,
    Resume,
}

impl Review {
    pub fn update(&mut self, message: Message) {
        match message {
            Message::Focus(id) => {
                self.focus = Some(id);
                self.showing_next = false;
            }
            Message::Browse(order) => {
                self.order = order;
                self.focus = None;
            }
            Message::ToggleDetails => {
                self.expanded = !self.expanded;
                return;
            }
            Message::ToggleNext => {
                self.showing_next = !self.showing_next;
                return;
            }
            Message::Resume => self.showing_next = false,
        }
        self.expanded = false;
    }
}

impl Home {
    pub fn review_window(&self) -> Option<&ReviewWindow> {
        self.review
            .windows
            .iter()
            .find(|w| w.area == self.org.focus)
    }

    pub fn review_items(&self) -> Vec<&ReviewItem> {
        let Some(window) = self.review_window() else {
            return vec![];
        };
        let mut items: Vec<_> = window.items.iter().collect();
        if !self.review.order.is_empty() {
            items.sort_by_key(|item| {
                self.review
                    .order
                    .iter()
                    .position(|id| id == &item.task_id)
                    .unwrap_or(usize::MAX)
            });
        }
        items
    }

    pub fn review_focus(&self) -> Option<&ReviewItem> {
        let items = self.review_items();
        items
            .iter()
            .take(PAGE)
            .copied()
            .find(|item| Some(&item.task_id) == self.review.focus.as_ref())
            .or_else(|| items.first().copied())
    }

    pub fn review_candidate(&self, id: &str) -> Option<&Task> {
        self.rows(List::All)
            .chain(self.rows(List::MaybeLater))
            .find(|t| t.id == id)
    }

    #[cfg(test)]
    pub fn review_task(&self) -> Option<&Task> {
        self.review_candidate(&self.review_focus()?.task_id)
    }

    pub fn focus_review(&mut self, id: String) {
        self.review.update(Message::Focus(id));
    }

    pub fn browse_review(&mut self, shuffle: bool, tx: &mut Tx) {
        tx.instant();
        let mut order: Vec<_> = self
            .review_items()
            .iter()
            .map(|item| item.task_id.clone())
            .collect();
        if shuffle {
            for i in (1..order.len()).rev() {
                let draw = getrandom::u64().expect("system random source") as usize;
                order.swap(i, draw % (i + 1));
            }
        } else if order.len() > PAGE {
            order.rotate_left(PAGE);
        }
        self.review.update(Message::Browse(order));
        tx.scroll_to_y("review-body", 0.);
    }

    pub fn open_review(&mut self, tx: &mut Tx) {
        if self.pending || !self.begin_navigation() {
            return;
        }
        tx.instant();
        tx.blur();
        self.close();
        self.kept.clear();
        self.org.scope = None;
        self.journal.browsing = false;
        self.list = List::All;
        self.review.active = true;
        self.resume_review();
    }

    pub fn resume_review(&mut self) {
        self.review.update(Message::Resume);
        let empty_next = self.rows(List::Next).next().is_none();
        if ReviewWindow::needs_preparation(self.review_window(), empty_next) {
            self.prepare_review()
        }
    }

    pub fn prepare_review(&mut self) {
        self.review.order.clear();
        self.review.focus = None;
        self.request_review(ReviewCommand::PrepareRediscover);
    }

    pub fn decide_item(&mut self, item: ReviewItem, decision: ReviewDecision) {
        self.journal.undo = None;
        if let Some(command) = self
            .review_window()
            .and_then(|w| w.decision_offer(&item, decision))
        {
            self.request_review(command);
        }
    }

    pub fn undo_review(&mut self) {
        if let Some(window) = self.review_window()
            && let Some(command) = window.undo_offer()
        {
            self.review.returning = window.undo.as_ref().map(|u| u.task_id.clone());
            self.request_review(command);
        }
    }

    pub fn return_pick(&mut self, pick: gtd_core::ReviewUndo) {
        if let Some(command) = self.review_window().and_then(|w| w.return_offer(&pick)) {
            self.review.returning = Some(pick.task_id);
            self.request_review(command);
        }
    }

    fn request_review(&mut self, command: ReviewCommand) {
        if self.pending {
            return;
        }
        self.pending = self
            .worker
            .send(Request::Review(self.org.focus.clone(), id(), command))
            .is_ok();
        if !self.pending {
            self.status = Some("Library unavailable. Restart to retry.");
        }
    }

    pub fn finish_review(&mut self, result: Result<Admission, Error>, undo: bool, tx: &mut Tx) {
        self.pending = false;
        tx.instant();
        let returning = self.review.returning.take();
        if self.review.active {
            self.review.expanded = false;
            if result.is_err() {
                self.review.showing_next = false;
                tx.scroll_to_y("review-body", 0.);
            } else if self.review_focus().is_some() {
                tx.scroll_into_view("review-card");
            }
            if result.is_ok()
                && let Some(id) = returning
            {
                self.review.order.retain(|key| key != &id);
                self.review.order.insert(0, id.clone());
                self.focus_review(id);
                tx.scroll_to_y("review-body", 0.);
            }
        }
        if let Err(err) = result {
            self.status = Some(match err {
                Error::Stale if undo => "Can’t undo because the previous task changed.",
                Error::Stale => "This task changed. Review it again before deciding.",
                _ => "Couldn’t save the review. Check the library and try again.",
            });
        }
    }

    pub fn review_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        match event.key {
            Key::Escape => {
                tx.instant();
                self.show_list(List::All)
            }
            Key::Command('z') if !self.pending && self.journal.undo.is_some() => {
                self.undo_conversion()
            }
            Key::Command('z') if !self.pending => self.undo_review(),
            Key::Command('n') => self.new_task(),
            Key::Command('f') => self.open_search(tx),
            Key::Command('r') => {
                let _ = self.worker.send(Request::Refresh);
            }
            _ if event.mods != rune::Mods::NONE => return false,
            Key::Left | Key::Right | Key::Up if !self.review.showing_next => {
                let decision = match event.key {
                    Key::Left => ReviewDecision::Drop,
                    Key::Right => ReviewDecision::Keep,
                    _ => ReviewDecision::SendToNext,
                };
                if let Some(item) = self.review_focus().cloned() {
                    self.decide_item(item, decision);
                }
            }
            _ => return false,
        }
        tx.instant();
        true
    }
}
