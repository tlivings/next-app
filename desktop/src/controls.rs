use super::*;
use std::collections::HashMap;

use gtd_core::task_view::NoteStatus;
pub use gtd_core::task_view::{Facet, Filter, View};

pub fn filter_label<'a>(filter: &'a Filter, s: &'a Home) -> &'a str {
    match filter {
        Filter::Assigned(value) => value.as_deref().unwrap_or("Unassigned"),
        Filter::Unseen => "Unseen changes",
        Filter::NoProject => "No project",
        Filter::Project(id) => s.org.project_info(id).unwrap().0,
        Filter::Next(true) => "In Next",
        Filter::Next(false) => "Outside Next",
        Filter::Notes(true) => "With notes",
        Filter::Notes(false) => "Without notes",
        Filter::Today => "Today",
        Filter::Yesterday => "Yesterday",
        Filter::Linked(true) => "Linked to tasks",
        Filter::ProjectNotes => "Project notes",
        Filter::Linked(false) => "Standalone notes",
        Filter::Author(name) => match name.as_str() {
            "local-owner" => "You",
            "local-agent" => "Local agent",
            _ => name,
        },
        Filter::Mention(name) => name,
        Filter::NoteDay(true) => "Today",
        Filter::NoteDay(false) => "Yesterday",
        Filter::NoteRange { label, .. } => label,
        Filter::Status(status) => match status {
            NoteStatus::Open => "Open",
            NoteStatus::Completed => "Completed",
            NoteStatus::Later => "Maybe later",
            NoteStatus::Dropped => "Dropped",
        },
    }
}

pub fn facet_name(facet: Facet) -> &'static str {
    match facet {
        Facet::Project => "Project",
        Facet::Next => "Next",
        Facet::Notes => "Notes",
        Facet::Completed => "Completed",
        Facet::Assignment => "Assigned to",
        Facet::Activity => "Activity",
        Facet::Kind => "Type",
        Facet::Author => "Author",
        Facet::Mention => "Mentions",
        Facet::NoteDate => "Date",
        Facet::Status => "Task status",
    }
}

pub struct Settings {
    pub from: TextEdit,
    pub through: TextEdit,
    pub invalid_range: bool,
    pub order: gtd_core::task_view::NoteOrder,
    pub query: TextEdit,
    pub expanded: bool,
    pub filters: Vec<Filter>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            order: Default::default(),
            query: TextEdit::new(""),
            from: TextEdit::new(""),
            through: TextEdit::new(""),
            invalid_range: false,
            expanded: false,
            filters: vec![],
        }
    }
}

impl Settings {
    pub fn active(&self) -> bool {
        !self.filters.is_empty() || !self.query.text.trim().is_empty()
    }
    pub fn needle(&self) -> String {
        self.query.text.trim().to_lowercase()
    }

    pub fn project(&self) -> Option<&str> {
        if self
            .filters
            .iter()
            .filter(|f| f.facet() == Facet::Project)
            .count()
            != 1
        {
            return None;
        }
        self.filters.iter().find_map(|f| {
            if let Filter::Project(id) = f {
                Some(id.as_str())
            } else {
                None
            }
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Menu {
    CopyConversation,
    Sort,
    Context(f32, f32),
    Filters,
    Project,
}

#[derive(Default)]
pub struct Controls {
    views: HashMap<(View, Option<String>), Settings>,
    empty: Settings,
    pub menu: Option<Menu>,
    pub sidebar_hidden: bool,
    pub more_open: bool,
    pub projects_collapsed: bool,
}

impl Home {
    pub fn view(&self) -> View {
        if self.journal.browsing {
            return View::Notes;
        }
        View::for_list(self.list, self.org.scope.as_ref())
    }
    fn settings_key(&self) -> (View, Option<String>) {
        (
            self.view(),
            if self.journal.browsing {
                self.journal.project.clone()
            } else {
                None
            },
        )
    }
    pub fn settings(&self) -> &Settings {
        self.controls
            .views
            .get(&self.settings_key())
            .unwrap_or(&self.controls.empty)
    }
    pub fn settings_mut(&mut self) -> &mut Settings {
        let view = self.settings_key();
        self.controls.views.entry(view).or_default()
    }
    pub fn reconcile_filters(&mut self) {
        self.controls.views.retain(|(view, _), settings| {
            for filter in &mut settings.filters {
                if let Filter::NoteRange { start, end, label } = filter
                    && *end != self.today
                    && let Some(days) = (match label.as_str() {
                        "Last 7 days" => Some(7),
                        "Last 30 days" => Some(30),
                        _ => None,
                    })
                    && let Some(first) = rune_headless::DateValue::parse(&self.today)
                        .and_then(|d| d.add_days(1 - days))
                {
                    *start = first.to_string();
                    end.clone_from(&self.today);
                }
            }
            view.reconcile(
                &mut settings.filters,
                self.org.focus.as_deref(),
                &self.org.projects,
                &self.org.completed,
            )
        });
    }

    pub fn search(&mut self, tx: &mut Tx) {
        if self.editing() {
            return;
        }
        self.controls.menu = None;
        self.settings_mut().expanded = true;
        tx.focus_when_shown("view-search", false);
    }
    pub fn filters_changed(&mut self, tx: &mut Tx) {
        self.journal.picked = None;
        self.journal.outside_results = None;
        self.journal.conversion_preview = None;
        self.prune_selection();
        self.sync_conversation();
        if self.journal.browsing {
            self.position_conversation(tx);
        }
        self.controls.menu = None;
        if !self.journal.browsing && self.detail().is_none() {
            self.close_note();
        }
        tx.scroll_to_y(
            if self.journal.browsing {
                "records"
            } else {
                "list"
            },
            0.,
        );
    }
    pub fn set_filter(&mut self, facet: Facet, filter: Option<Filter>, tx: &mut Tx) {
        if self.journal.browsing
            && facet != Facet::NoteDate
            && let Some(value) = &filter
        {
            let filters = &mut self.settings_mut().filters;
            if filters.contains(value) {
                filters.retain(|f| f != value)
            } else {
                filters.push(value.clone())
            }
            self.filters_changed(tx);
            return;
        }
        let settings = self.settings_mut();
        settings.filters.retain(|f| f.facet() != facet);
        settings.filters.extend(filter);
        self.filters_changed(tx);
    }
    pub fn clear_controls(&mut self, tx: &mut Tx) {
        let settings = self.settings_mut();
        settings.filters.clear();
        settings.query.clear();
        settings.expanded = false;
        self.filters_changed(tx);
    }
}
