use super::*;
use gtd_core::task_view::Completion;
mod actions;
mod automation;
mod controls;
mod library;
mod organization;
mod reorder;
pub(super) use reorder::RowDrag;
mod review;
mod search;
mod settings;
mod sheets;
mod threads;
mod timeline;
#[path = "../../../../ui/workspace_theme.rs"]
mod workspace_theme;
use rune::{Color, Cx, El, Icon, ScrollSpec, TextStyle, col, el, icon, row, text, text_input, tok};
use std::rc::Rc;
use rune::{Curve, Easing, Edge, Transition};

fn slide(edge: Edge) -> Transition {
    Transition::move_edge(edge).fade_last(0.02)
}

const SLIDE_SECONDS: f32 = 0.30;
const DETAIL_INSET: f32 = 14.;

fn page_motion() -> Curve {
    Curve::tween(SLIDE_SECONDS, Easing::EASE_OUT)
}

// Publish final accessibility frames even when the slide ends without more input.
fn page_mounted(s: &mut Phone, tx: &mut Tx) {
    let deadline = tx.clock() + f64::from(SLIDE_SECONDS) + 0.05;
    s.page_lands_at = Some(deadline);
    tx.wake_at_key(rune::WakeKey::new(1), deadline);
}

macro_rules! symbol {
    ($name:ident, $path:literal) => {
        static $name: Icon = Icon {
            name: stringify!($name), view:24.,
            body:concat!(r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.9" d=""#, $path,r#""/>"#),
        };
    }
}
symbol!(UP, "M12 21V3M4 11l8-8 8 8");
symbol!(SHUFFLE, "M3 6h2c5 0 8 12 13 12h3m-4-4 4 4-4 4M3 18h2c2 0 4-2 6-5m2-4c2-2 3-3 5-3h3m-4-4 4 4-4 4");
symbol!(NOTES, "M3 4h18v14H9l-6 4zM7 9h10M7 13h6");
symbol!(ALL, "M8 6h13M8 12h13M8 18h13M3 6h.3M3 12h.3M3 18h.3");
symbol!(BOOKS, "M3 5h4v15H3zM7 3h5v17H7zM14 5l4-1 4 15-4 1z");
symbol!(CLOCK, "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM12 6v6l4 2");
symbol!(COMPASS, "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM16 8l-2 6-6 2 2-6z");
symbol!(TRAY, "M3 14l3-9h12l3 9v5H3zM3 14h5l2 3h4l2-3h5");
symbol!(CALENDAR, "M3 6h18v15H3zM7 3v6m10-6v6M3 11h18");
symbol!(PULSE, "M2 12h5l3-7 4 14 3-7h5");
symbol!(FIND, "M17 10a7 7 0 1 1-14 0a7 7 0 1 1 14 0M15 15l6 6");
symbol!(PLUS, "M12 4v16M4 12h16");
symbol!(GRID, "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z");
symbol!(RIGHT, "M9 6l6 6-6 6");
symbol!(LEFT, "M15 6l-6 6 6 6");
symbol!(DOWN, "M6 9l6 6 6-6");
symbol!(CHECK, "M4 12l5 5L20 6");
symbol!(MOON, "M21 13A9 9 0 1 1 11 3a7 7 0 0 0 10 10z");
symbol!(ADJUST, "M4 6h16M4 12h16M4 18h16M8 4v4m8 2v4m-6 2v4");
symbol!(VIEW_SETTINGS, "M3 5H12M16 5H21M3 12H6M10 12H21M3 19H14M18 19H21M12 3H16V7H12ZM6 10H10V14H6ZM14 17H18V21H14Z");
symbol!(GEAR, "M10 2h4l.5 2.5 2 .9 2.2-1.2 2.1 2.1-1.2 2.2.9 2L23 11v2l-2.5.5-.9 2 1.2 2.2-2.1 2.1-2.2-1.2-2 .9L14 22h-4l-.5-2.5-2-.9-2.2 1.2-2.1-2.1 1.2-2.2-.9-2L1 13v-2l2.5-.5.9-2-1.2-2.2 2.1-2.1 2.2 1.2 2-.9zM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z");
symbol!(TASK, "M20 12a8 8 0 1 1-16 0a8 8 0 1 1 16 0");
symbol!(FOLDER, "M3 6a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z");
symbol!(PERSON, "M12 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8M4 21v-2a5 5 0 0 1 5-5h6a5 5 0 0 1 5 5v2");
symbol!(BELL, "M18 9a6 6 0 0 0-12 0c0 4-1 6-3 8h18c-2-2-3-4-3-8m-11 11h4");
symbol!(PENCIL, "M4 16 16 4a2 2 0 0 1 3 0l1 1a2 2 0 0 1 0 3L8 20l-5 1zM14 6l4 4");
symbol!(CLOSE, "M6 6l12 12M18 6 6 18");
symbol!(MORE, "M5 12h.3m6.7 0h.3m6.7 0h.3");
symbol!(SELECT, "M3 6l2 2 4-5M12 6h9M3 16l2 2 4-5M12 16h9");
symbol!(UNDO, "M9 4L3 10l6 6M4 10h10a7 7 0 0 1 7 7v2");
symbol!(REORDER, "M3 6h11M3 12h11M3 18h11M19 4v16M16 7l3-3 3 3M16 17l3 3 3-3");
symbol!(NEW_PROJECT, "M3 7V5a1 1 0 0 1 1-1h5l3 3h8a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V7zM12 10v7m-3.5-3.5h7");
symbol!(COPY, "M8 8h12v13H8zM16 5V3H4v13h2");
symbol!(
    SYNC,
    "M3 11a9 9 0 0 1 16-5l2 3m0-6v6h-6M21 13a9 9 0 0 1-16 5l-2-3m0 6v-6h6"
);

#[derive(Clone, Copy)]
struct Style {
    t: tok::Theme,
    blue: Color,
    scale: f32,
    inset: [f32; 4],
    keyboard: f32,
    width: f32,
    height: f32,
}

fn button(
    key: impl Into<String>,
    label: &str,
    action: impl Fn(&mut Phone, &mut Tx) + 'static,
) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(label)
        .focusable(true)
        .min_h(44.)
        .items_center()
        .gap(6.)
        .on_press(action)
}

fn space() -> El {
    el().grow(1.)
}

fn area(data: &TaskSnapshot, id: Option<&str>) -> String {
    data.areas
        .iter()
        .find(|a| Some(a.id.as_str()) == id)
        .map(|a| a.name.clone())
        .unwrap_or_else(|| {
            if id.is_some() {
                "Unavailable area"
            } else {
                "Everything"
            }
            .into()
        })
}

fn location(data: &TaskSnapshot, place: &Location) -> String {
    match place {
        Location::Unfiled => "Unfiled".into(),
        Location::Area(id) => area(data, Some(id)),
        Location::Project(id) | Location::ProjectWithArea { project: id, .. } => data
            .projects
            .iter()
            .find(|p| &p.id == id)
            .map(|p| &p.name)
            .or_else(|| data.completed.iter().find(|p| &p.id == id).map(|p| &p.name))
            .cloned()
            .unwrap_or_else(|| "Unavailable project".into()),
    }
}

fn day_label<'a>(data: &TaskSnapshot, day: &'a str) -> &'a str {
    if day == data.today {
        "Today"
    } else if day == data.yesterday {
        "Yesterday"
    } else {
        day
    }
}

fn filing_context(data: &TaskSnapshot, task: &Task) -> String {
    let project = task.project_id.as_ref().map(|_| location(data, &task.location()));
    let area_name = task.area_id.as_deref().map(|id| area(data, Some(id)));
    project.into_iter().chain(area_name).collect::<Vec<_>>().join(" · ")
}

impl Style {
    fn page_heading(&self, title: impl Into<String>, glyph: &'static Icon) -> El {
        row().items_center().gap(8.).min_w(0.)
            .child(icon(glyph, (17. * self.scale).min(24.)).color(self.blue).shrink_by(0.))
            .child(self.label(title, 22., 650., self.t.text)
                .key("page").role("heading").focusable(true).min_w(0.).shrink().truncate())
    }

    fn label(&self, value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
        text(value.into())
            .font(TextStyle::new(size * self.scale, weight))
            .color(color)
    }
    fn action(&self, label: &'static str, action: impl Fn(&mut Phone, &mut Tx) + 'static) -> El {
        button(label, label, action)
            .px(6.)
            .center()
            .child(self.label(label, 16., 600., self.blue))
    }
    fn header(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let child_list = s.project().is_some() || s.tab == Tab::Notes || (s.in_review() && s.review_from_library)
            || (s.tab == Tab::All && s.list.is_some())
            || (s.tab == Tab::Next && s.next_list.is_some());
        row().items_center().gap(2.)
            .children(child_list.then(|| self.back()))
            .child(space())
            .child(self.tools(s))
            .child(self.activity_button(s, data))
            .child(self.view_settings_button())
    }

    fn activity_button(&self, s: &Phone, data: &TaskSnapshot) -> El {
        self.header_button("activity", "Activity", &PULSE, |s, tx| s.open_activity(Sheet::Unseen, tx))
            .children(data.data.unseen.values().flatten().any(|event| s.area.is_none() || event.area_id == s.area).then(|| {
                el().absolute(31., 6.).size(8., 8.).radius(4.).fill(self.blue)
            }))
    }

    fn tool_icon(&self, name: &'static str, glyph: &'static Icon, action: impl Fn(&mut Phone, &mut Tx) + 'static) -> El {
        button(name, name, action)
            .size(44., 44.)
            .center()
            .child(icon(glyph, 21.).color(self.blue))
    }

    fn view_settings_button(&self) -> El {
        self.header_button("view-settings", "View settings", &VIEW_SETTINGS, |s, tx| {
            tx.blur();
            s.settings_return = s.sheet.take().filter(|sheet| matches!(sheet, Sheet::Reader));
            s.sheet = Some(Sheet::ViewOptions);
        })
    }

    fn header_button(
        &self,
        key: &str,
        title: &str,
        image: &'static Icon,
        action: impl Fn(&mut Phone, &mut Tx) + 'static,
    ) -> El {
        button(key, title, action)
            .size(44., 44.)
            .shrink_by(0.)
            .center()
            .radius(12.)
            .fill(self.t.text.alpha(0.035))
            .child(icon(image, 20.).color(self.t.text))
    }

    fn tabs(&self, s: &Phone) -> El {
        let mut tabs = row().grow(1.).fill(self.t.card).radius(30.).px(4.).py(4.)
            .border(1., self.t.card_border).shadow(3., 10., self.t.shadow_soft);
        for (tab, label, image) in [
            (Tab::Next, "Next", &UP),
            (Tab::Review, "Review", &COMPASS),
            (Tab::All, "All tasks", &BOOKS),
            (Tab::Search, "Search", &FIND),
        ] {
            if tab == Tab::Review && s.host.project_only { continue; }
            let selected = s.tab == tab || (tab == Tab::All && s.tab == Tab::Notes);
            let color = if selected {
                self.blue
            } else {
                self.t.text
            };
            tabs = tabs.child(
                button(
                    format!("tab-{label}"),
                    if tab == Tab::All { "Library" } else { label },
                    move |s, tx| {
                        let from_empty_next = tab == Tab::Review && s.detail.is_none()
                            && s.project().is_none() && s.current_list() == List::Next
                            && s.data.as_ref().is_some_and(|data| {
                                let view = s.task_view(data);
                                view.visible().next().is_none() && view.reminders().surfaced.is_empty()
                            });
                        s.switch_tab(tab, false, tx);
                        if from_empty_next { s.start_review(); }
                    },
                )
                .grow(1.)
                .min_w(0.)
                .min_h(50.)
                .a11y_selected(selected)
                .center()
                .radius(25.)
                .fill(self.blue.alpha(if selected { 0.12 } else { 0. }))
                .child(
                    col()
                        .center()
                        .gap(2.)
                        .child(icon(image, 21.).color(color))
                        .child(
                            text(if tab == Tab::All { "Library" } else { label })
                                .font(TextStyle::new((11. * self.scale).min(15.), 600.))
                                .color(color),
                        ),
                ),
            );
        }
        let mut dock = row().items_center().gap(12.).child(tabs);
        if s.in_review() {
            return dock.child(row().key("create").role("button").label("New task")
                .disabled(true).size(54., 54.).center().radius(27.)
                .fill(self.t.text_secondary.alpha(0.12))
                .child(icon(&PLUS, 28.).color(self.t.text_secondary)));
        }
        if let Some(entry) = s.view_capture() {
            let label = match entry {
                CaptureEntry::Note => "New note",
                CaptureEntry::ChooseDestination => "Choose where to add a task",
                _ => "New task",
            };
            dock = dock.child(button("create", label, move |s, tx| s.capture(entry, tx))
            .size(54., 54.)
            .center()
            .radius(27.)
            .fill(self.blue)
            .shadow(2., 6., self.blue.alpha(0.18))
            .child(icon(&PLUS, 28.).color(self.t.card)));
        }
        dock
    }

    fn pull_header(&self, s: &Phone) -> El {
        let height = s.host.pull_height;
        let mut header = row().key("pull-header").h(height).shrink_by(0.)
            .center().gap(8.).clip_rounded(0.);
        if height >= 18. {
            let glyph = icon(&SYNC, 18.).color(self.blue);
            header = header.child(if s.host.refreshing {
                glyph.looping(rune::LoopSpec::rotation(1.0))
            } else {
                glyph.rotate((height / 56.).min(1.) * std::f32::consts::TAU)
            });
        }
        if let Some(message) = s.host.pull_message {
            header = header.child(self.label(message, 14., 600., self.blue).wrap());
        }
        header
    }

    fn list(&self, s: &Phone, data: &TaskSnapshot) -> El {
        let [_, right, _, left] = self.inset;
        let mut page = col()
            .w_full()
            .h_full()
            .pl(left + 18.)
            .pr(right + 18.)
            .fill(if s.library_home() || s.in_review() { self.t.bg } else { self.t.card })
            .gap(10.);
        let search_root = s.tab == Tab::Search && s.project().is_none();
        let title = if s.in_review() { "Review".into() } else { s.project().map(|p| location(data, p)).unwrap_or_else(|| {
            match s.tab {
                Tab::Next => library::title(s.current_list()),
                Tab::All if s.library_home() => "Library",
                Tab::All => library::title(s.current_list()),
                Tab::Search => "Search",
                Tab::Notes => "Notes",
                Tab::Review => "Review",
            }
            .into()
        }) };
        let key = s.list_key();
        let scroll_key = key.clone();
        let offsets = s.scroll_offsets.clone();
        let mut list = col()
            .key(key)
            .on_scroll_offset(move |p| {
                offsets
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(scroll_key.clone(), f64::from(p.offset[1]));
            })
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default());
        if s.in_review() {
            return page.child(self.review(s, data, list));
        }
        if self.keyboard == 0. || self.height > 500. {
            let glyph = match s.tab {
                _ if s.project().is_some() => &FOLDER,
                _ if s.library_home() => &BOOKS,
                Tab::Search => &FIND,
                Tab::Notes => &NOTES,
                Tab::Review => &COMPASS,
                Tab::All | Tab::Next => match s.current_list() {
                    List::Next => &UP,
                    List::All => &ALL,
                    List::Reminders => &BELL,
                    List::History => &CHECK,
                    List::MaybeLater => &CLOCK,
                    List::Dropped => &TRAY,
                },
            };
            page = page.child(if matches!(s.project(), Some(Location::Project(_))) {
                button("page", &title, |s, tx| s.inspect_project(false, tx))
                    .child(icon(glyph, 19.).color(self.blue))
                    .child(self.label(title.clone(), 22., 650., self.t.text).min_w(0.).shrink().truncate())
                    .child(icon(&RIGHT, 16.).color(self.blue))
            } else {
                self.page_heading(title, glyph)
            });
        }
        if s.library_home() {
            return page.child(list.child(self.library_home(s, data)));
        }
        if search_root {
            return page
                .child(self.search_field(s))
                .child(list.child(self.search_results(s, data)));
        }
        if s.tab == Tab::Notes {
            return page
                .child(
                    text_input(&s.notes_query, TextStyle::new(16. * self.scale, 400.))
                        .key("notes-query")
                        .label("Filter notes by text")
                        .single_line()
                        .min_h(44.)
                        .placeholder("Filter notes by text", self.t.text_secondary)
                        .color(self.t.text)
                        .px(12.)
                        .radius(14.)
                        .fill(self.t.card)
                        .on_edit(|s: &mut Phone| &mut s.notes_query)
                        .on_input_change(|s: &mut Phone, tx| {
                            if let Some(selection) = &mut s.notes_selection {
                                selection.clear();
                            }
                            tx.scroll_to_y(s.list_key(), 0.);
                        })
                        .on_submit(|_: &mut Phone, tx| tx.blur()),
                )
                .child(list.child(self.conversations(s, data)));
        }
        let view = s.task_view(data);
        if view.list == List::Reminders {
            return self.reminder_timeline(s, data, &view, page, list);
        }
        let mut due = 0;
        let mut upcoming = Vec::new();
        let rows = match view.list {
            List::History => view.timeline(),
            List::Next => {
                let reminders = view.reminders();
                due = reminders.surfaced.len();
                upcoming = reminders.upcoming;
                let surfaced: std::collections::HashSet<_> =
                    reminders.surfaced.iter().map(|task| task.id.as_str()).collect();
                reminders.surfaced.into_iter()
                    .chain(view.visible().filter(|task| !surfaced.contains(task.id.as_str())))
                    .map(Completion::Task)
                    .collect()
            }
            _ => view.visible().map(Completion::Task).collect(),
        };
        if rows.is_empty() && view.list == List::Next && s.project().is_none() {
            list = list.child(self.empty_next(s));
        } else if rows.is_empty() {
            let (title, hint) = match (s.tab, view.list) {
                (Tab::Search, _) => ("No matches", "Try a different title or change your focus."),
                _ if s.view_capture().is_some() => ("No tasks here", "Use + to add a task."),
                _ => ("No tasks here", ""),
            };
            list = list.child(
                col()
                    .center()
                    .gap(10.)
                    .px(18.)
                    .py(32.)
                    .child(
                        el().size(64., 64.)
                            .radius(32.)
                            .center()
                            .fill(self.blue.alpha(0.1))
                            .child(
                                icon(if s.tab == Tab::Search { &FIND } else { &CHECK }, 30.)
                                    .color(self.blue),
                            ),
                    )
                    .child(self.label(title, 20., 650., self.t.text))
                    .children((!hint.is_empty()).then(|| self.label(hint, 15., 400., self.t.text_secondary).wrap())),
            );
        }
        if matches!(s.project(), Some(Location::Project(_))) {
            if view.list != List::History && view
                .matching_tasks()
                .iter()
                .any(|task| view.section_later(task))
                && view.filters.is_empty()
            {
                list = list.child(self.action(
                    if view.later_open {
                        "Hide maybe later"
                    } else {
                        "Show maybe later"
                    },
                    |s, _| {
                        let kind =
                            gtd_core::task_view::View::for_list(s.current_list(), s.project());
                        if !s.later_open.remove(&kind) {
                            s.later_open.insert(kind);
                        }
                        s.set_selection(false);
                    },
                ));
            }
        }
        let mut previous = None;
        let mut section_rows = Vec::new();
        let mut section_index = 0;
        for (i, entry) in rows.into_iter().enumerate() {
            let task = match entry {
                Completion::Task(task) => task,
                Completion::Project(project) => {
                    list = list
                        .children(self.task_section(s, data, &view, section_index, &section_rows))
                        .child(self.completed_project(s, project));
                    section_rows.clear();
                    section_index += 1;
                    previous = None;
                    continue;
                }
            };
            let section = if view.list == List::Next && i == 0 && due > 0 {
                Some("Reminders".into())
            } else if view.list == List::Next && due > 0 && i == due {
                Some("Up next".into())
            } else if view.list != List::History
                && ((i == 0 && (view.grouped() || s.project().is_some()))
                    || previous.is_some_and(|prior| !view.same_section(prior, task)))
            {
                Some(if view.grouped() {
                    task.project_id.as_ref().map_or_else(
                        || "No project".into(),
                        |id| location(data, &Location::Project(id.clone())),
                    )
                } else if view.section_later(task) {
                    "Maybe later".into()
                } else if view.section_next(task) {
                    "Up next".into()
                } else {
                    "Active".into()
                })
            } else {
                None
            };
            if let Some(section) = section {
                list = list.children(self.task_section(s, data, &view, section_index, &section_rows));
                section_rows.clear();
                section_index += 1;
                let heading = row().items_center().min_h(44.).pt(if i == 0 { 0. } else { 10. })
                    .child(self.label(section, 16., 620., self.t.text).role("heading").min_w(0.).shrink().truncate());
                list = list.child(heading);
            }
            previous = Some(task);
            section_rows.push(task);
        }
        list = list.children(self.task_section(s, data, &view, section_index, &section_rows));
        if !upcoming.is_empty() {
            list = list.child(
                button("upcoming", "Upcoming reminders", |s, tx| {
                    tx.instant();
                    s.upcoming_open = !s.upcoming_open;
                    if !s.upcoming_open && s.selected_ids().is_some() && let Some(data) = &s.data {
                        let visible: std::collections::HashSet<_> = s.task_view(data)
                            .selectable_tasks().into_iter().map(|task| task.id.clone()).collect();
                        if let Some(ids) = &mut s.selection[s.tab as usize] {
                            ids.retain(|id| visible.contains(id));
                        }
                    }
                })
                .expanded(s.upcoming_open)
                .min_h(52.)
                .mt(12.)
                .gap(10.)
                .child(icon(&CALENDAR, 18.).color(self.t.text_secondary))
                .child(self.label("Upcoming reminders", 15., 500., self.t.text_secondary).min_w(0.).grow(1.).truncate())
                .child(icon(if s.upcoming_open { &DOWN } else { &RIGHT }, 16.).color(self.t.text_secondary)),
            );
            if s.upcoming_open {
                list = list.children(self.task_section(s, data, &view, section_index + 1, &upcoming));
            }
        }
        page.child(list)
    }

    fn task_section(
        &self,
        s: &Phone,
        data: &TaskSnapshot,
        view: &gtd_core::task_view::TaskView<'_>,
        index: usize,
        tasks: &[&Task],
    ) -> Option<El> {
        const EAGER_ROWS: usize = 64;
        if tasks.is_empty() {
            return None;
        }
        let section = col().key(format!("{}-section-{index}", s.list_key()));
        if tasks.len() <= EAGER_ROWS {
            return Some(section.children(tasks.iter().enumerate().map(|(i, task)| {
                self.task_item(s, data, view, task, i > 0)
            })));
        }
        let ids: Rc<[(String, String)]> = tasks
            .iter()
            .map(|task| (task.id.clone(), format!("listed-task-{}", task.id)))
            .collect();
        let rows = ids.clone();
        let style = *self;
        Some(section.growth(Default::default()).virtual_rows_key_with(
            tasks.len(),
            65.,
            move |_: &Phone, i, emit| emit(&ids[i].1),
            move |s: &Phone, i| {
                let Some((data, task)) = s.data.as_ref().zip(s.task(&rows[i].0)) else {
                    return el();
                };
                style.task_item(s, data, &s.task_view(data), task, i > 0)
            },
        ))
    }

    fn task_item(
        &self,
        s: &Phone,
        data: &TaskSnapshot,
        view: &gtd_core::task_view::TaskView<'_>,
        task: &Task,
        divider: bool,
    ) -> El {
        if view.list == List::Reminders {
            return self.scheduled_task(s, data, view, task, !divider);
        }
        col().key(format!("item-{}", task.id))
            .children(divider.then(|| el().h(1.).ml(44.).fill(self.t.separator)))
            .child(self.task_row(s, data, view, task))
    }

    fn completion_mark(&self, checked: bool) -> El {
        // On desktop the 18-point ring sits beside a 15-point task title.
        let diameter = (17. * self.scale * (18. / 15.)).min(38.);
        let circle = el().size(diameter, diameter).radius(diameter / 2.).center();
        if checked {
            circle.fill(self.blue)
                .child(icon(&CHECK, diameter * 0.8).color(self.t.card))
        } else {
            circle.border(diameter / 12., self.t.text_secondary.alpha(0.68))
        }
    }

    fn completion_control(
        &self,
        view: &gtd_core::task_view::TaskView<'_>,
        task: &Task,
        offers: &gtd_core::offers::TaskOffers<'_>,
    ) -> Option<El> {
        let key = &task.id;
        if let Some(edit) = view.kept.iter().find(|slot| slot.id == *key)
            .and_then(|slot| offers.reopen.and_then(|offer| offer.edit(slot)))
        {
            let id = key.clone();
            return Some(button(format!("uncheck-{key}"), &format!("Undo completion: {}", task.title), move |s, _| {
                s.write_task_edit(id.clone(), edit.clone());
            }).size(44., 44.).shrink_by(0.).center().child(self.completion_mark(true)));
        }
        offers.finish.as_ref().map(|_| {
            let id = key.clone();
            button(format!("done-{key}"), &format!("Complete {}", task.title), move |s, _| s.complete_task(&id))
                .size(44., 44.).shrink_by(0.).center()
                .child(self.completion_mark(false))
        })
    }

    fn task_row(&self, s: &Phone, data: &TaskSnapshot, view: &gtd_core::task_view::TaskView<'_>, task: &Task) -> El {
        let dated = view.list == List::Next && (!task.next || task.reminder_ms.is_some_and(|at| at <= data.clock_ms));
        let draggable = !dated && view.can_reorder(task) && view.view().sort_view().is_some();
        let line = self.task_line(s, data, view, task, draggable);
        if draggable { self.drop_slot(s, line, &task.id, false) } else { line }
    }

    fn task_line(&self, s: &Phone, data: &TaskSnapshot, view: &gtd_core::task_view::TaskView<'_>, task: &Task, draggable: bool) -> El {
        let key = &task.id;
        let offers = view.projection(task).offers;
        let mut leading = el().size(44., 44.).center();
        if let Some(selection) = s.selected_ids() {
            let checked = selection.contains(key);
            let id = key.clone();
            leading = button(format!("select-{key}"), &format!("Select {}", task.title), move |s, tx| {
                tx.instant();
                s.toggle_selection(&id);
            })
            .size(44., 44.).center().a11y_selected(checked)
            .child(icon(if checked { &CHECK } else { &TASK }, 26.).color(self.blue));
        } else if let Some(control) = self.completion_control(view, task, &offers) {
            leading = control;
        } else if let Some(offer) = offers.restore {
            let id = key.clone();
            let edit = offer.edit();
            leading = button(format!("restore-{key}"), &format!("Restore {}", task.title), move |s, _| {
                s.write_task_edit(id.clone(), edit.clone());
            }).size(44., 44.).center().child(icon(&TRAY, 22.).color(self.t.text_secondary));
        } else if task.completed_ms.is_some() {
            leading = leading.child(self.completion_mark(true));
        }
        let show_reminder = task.completed_ms.is_none() && task.dropped.is_none();
        let reminder = (show_reminder).then_some(task.reminder_local.as_deref()).flatten();
        let reminder = reminder.and_then(|local| {
            let (day, time) = local.split_once(' ').unwrap_or((local, ""));
            if view.list == List::Reminders {
                return rune_headless::TimeValue::parse(time).map(|t| t.format_12(false));
            }
            let day = day_label(data, day);
            Some(if time.is_empty() { day.to_owned() } else { format!("{day} · {time}") })
        });
        let title_color = if task.completed_ms.is_some() { self.t.text_secondary } else { self.t.text };
        let location = location(data, &task.location());
        let metadata = if view.list == List::Next {
            let filing = filing_context(data, task);
            let context = reminder.as_deref().into_iter().chain((!filing.is_empty()).then_some(filing.as_str()))
                .collect::<Vec<_>>().join(" · ");
            (!context.is_empty()).then(|| self.label(context, 13., 450., self.t.text_secondary).truncate())
        } else {
            Some(row().items_center().gap(5.).flex_wrap()
            .children(reminder.as_ref().map(|when| row().items_center().gap(4.)
                .child(icon(&BELL, 13.).color(self.blue))
                .child(self.label(when, 13., 650., self.blue).wrap())))
            .children(task.completed_local.as_ref().map(|when| self.label(when, 13., 450., self.t.text_secondary).wrap()))
            .child(self.label(&location, 13., 450., self.t.text_secondary).min_w(0.).shrink().truncate())
            .children((task.note_count > 0).then(|| row().items_center().gap(4.)
                .child(icon(&NOTES, 13.).color(self.t.text_secondary))
                .child(self.label(task.note_count.to_string(), 13., 500., self.t.text_secondary))))
            .children(data.data.unseen.get(key).filter(|events| !events.is_empty()).map(|events| {
                row().items_center().gap(4.)
                    .child(el().size(6., 6.).radius(3.).fill(self.blue))
                    .child(self.label(format!("{} new", events.len()), 13., 650., self.blue))
            })))
        };
        let mut hint = location;
        if let Some(when) = reminder {
            hint.push_str(&format!(", reminder {when}"));
        }
        if task.note_count > 0 {
            hint.push_str(&format!(", {} {}", task.note_count, if task.note_count == 1 { "note" } else { "notes" }));
        }
        if let Some(events) = data.data.unseen.get(key).filter(|events| !events.is_empty()) {
            hint.push_str(&format!(", {} new updates", events.len()));
        }
        let id = key.clone();
        let title = button(format!("task-{key}"), &task.title, move |s, tx| {
            tx.instant();
            tx.blur();
            if s.selected_ids().is_some() {
                s.toggle_selection(&id);
                return;
            }
            tx.animated();
            s.detail = Some(id.clone());
            s.error = None;
            s.attempt = None;
        }).grow(1.).min_w(0.).min_h(64.).py(11.).help(hint)
            .child(col().grow(1.).min_w(0.).gap(3.)
                .child(self.label(&task.title, 15.5, 520., title_color).truncate())
                .children(metadata));
        let mut line = row().key(format!("row-{key}")).items_center().child(leading);
        line = line.child(if draggable {
            self.drag_source(title, key, false)
        } else {
            title
        });
        if s.selected_ids().is_none() && view.list != List::Next && let Some(offer) = offers.toggle_next {
            let label = format!("{} {}", if task.next { "Remove from Next:" } else { "Make Next:" }, task.title);
            let edit = offer.edit();
            let id = key.clone();
            line = line.child(button(format!("next-{key}"), &label, move |s, _| {
                s.write_task_edit(id.clone(), edit.clone());
            }).size(44., 44.).center().a11y_selected(task.next)
                .child(el().size(30., 30.).radius(15.).center()
                    .fill(if task.next { self.blue.alpha(0.12) } else { Color::TRANSPARENT })
                    .child(icon(&UP, 17.).color(if task.next { self.blue } else { self.t.text_secondary }))));
        }
        line
    }

    fn back(&self) -> El {
        button("back", "Back", Phone::back)
            .size(44., 44.)
            .center()
            .fill(self.t.card)
            .radius(22.)
            .child(icon(&LEFT, 22.).color(self.t.text))
    }

    fn detail(&self, s: &Phone, data: &TaskSnapshot, task: &Task) -> El {
        let [top, right, bottom, left] = self.inset;
        let view = data.view(List::All);
        let offers = view.projection(task).offers;
        let mut header = row()
            .items_center()
            .gap(8.)
            .child(self.back())
            .child(space());
        if offers.rename.is_some() {
            header = header.child(self.header_button("Edit", "Edit", &PENCIL, Phone::edit_task_title));
        }
        header = header.child(self.actions()).child(self.activity_button(s, data)).child(self.view_settings_button());
        let project = task
            .project_id
            .as_ref()
            .and_then(|id| data.projects.iter().find(|p| p.id == *id));
        let project_name = project
            .map(|p| p.name.as_str())
            .or_else(|| {
                data.completed
                    .iter()
                    .find(|p| Some(&p.id) == task.project_id.as_ref())
                    .map(|p| p.name.as_str())
            })
            .unwrap_or("None");
        let movement = (!s.host.project_only)
            .then(|| view.move_offer(task))
            .flatten();
        let project_button = movement.map(|offer| {
            button("detail-project", "Project", move |s, tx| {
                tx.blur();
                s.sheet = Some(Sheet::Move(offer.clone()));
            })
        });
        let area_button = (!s.host.project_only)
            .then(|| view.area_offer(task))
            .flatten()
            .map(|offer| {
                let target = task.id.clone();
                button("detail-area", "Area", move |s, tx| {
                    tx.blur();
                    s.sheet = Some(Sheet::TaskArea(target.clone(), offer));
                })
            });
        let area_name = task
            .area_id
            .as_deref()
            .map_or_else(|| "None".into(), |id| area(data, Some(id)));
        let area_name = if project.is_some_and(|p| p.area_id.is_some()) {
            format!("{area_name} · via project")
        } else {
            area_name
        };
        let assignee = match (task.assigned_to.as_deref(), task.assignment_source.as_deref()) {
            (Some(name), Some(source @ ("Area" | "Project"))) => format!("{name} · {source}"),
            (Some(name), _) => name.into(),
            _ => "Unassigned".into(),
        };
        let assign = offers.assign.map(|offer| {
            let target = (offer.task_id.to_owned(), offer.args.revision);
            button("assign", "Assigned to", move |s, tx| {
                tx.blur();
                s.assignee = TextEdit::default();
                s.sheet = Some(Sheet::Assign(Assignment::Task(target.0.clone(), target.1)));
            })
        });
        let info = col()
            .child(self.detail_divider())
            .child(self.detail_field(&FOLDER, "Project", project_name, project_button))
            .child(self.detail_divider())
            .child(self.detail_field(&GRID, "Area", &area_name, area_button))
            .child(self.detail_divider())
            .child(self.detail_field(&PERSON, "Assigned to", &assignee, assign));
        let title = self
            .label(task.title.clone(), 23., 650., self.t.text)
            .wrap_anywhere()
            .min_w(0.)
            .shrink();
        let title = if offers.rename.is_some() {
            button("rename", &task.title, Phone::edit_task_title)
                .grow(1.)
                .min_w(0.)
                .child(title)
        } else {
            title.key("task-title").role("heading").focusable(true)
        };
        let mut title_row = row().items_center().gap(5.).py(4.);
        if offers.finish.is_some() {
            let task_id = task.id.clone();
            title_row = title_row.child(
                button("complete-task", "Complete task", move |s, _| s.complete_task(&task_id))
                    .size(44., 44.)
                    .center()
                    .child(self.completion_mark(false)),
            );
        }
        let filing = filing_context(data, task);
        let expanded = s.expanded_detail.as_ref() == Some(&task.id);
        let task_id = task.id.clone();
        let disclosure = button("detail-fields", "Details", move |s, tx| {
            tx.instant();
            s.expanded_detail = (!expanded).then(|| task_id.clone());
        }).expanded(expanded).min_h(48.).child(self.label("Details", 16., 600., self.t.text))
            .child(space()).child(icon(if expanded { &DOWN } else { &RIGHT }, 16.).color(self.t.text_secondary));
        let mut fields = col().fill(self.t.card).radius(14.).px(DETAIL_INSET).child(disclosure);
        if expanded { fields = fields.child(info); }
        let mut body = col()
            .key("thread")
            .gap(18.)
            .min_h(0.)
            .grow(1.)
            .scroll(ScrollSpec::default())
            .child(col().child(title_row.child(title)).children((task.next || !filing.is_empty()).then(|| {
                row().pl(if offers.finish.is_some() { 49. } else { 0. }).items_center().gap(5.).flex_wrap()
                    .children(task.next.then(|| self.label("↑ Next", 15., 600., self.blue)))
                    .children((task.next && !filing.is_empty()).then(|| self.label("·", 15., 500., self.t.text_secondary)))
                    .children((!filing.is_empty()).then(|| self.label(filing, 15., 450., self.t.text_secondary).min_w(0.).wrap_anywhere()))
            })));
        let mut attention = col();
        if let Some(offer) = offers.toggle_next {
            let task_id = task.id.clone();
            let edit = offer.edit();
            let label = if task.next {
                "Remove from Next"
            } else {
                "Make Next"
            };
            attention = attention.child(
                button("toggle-next", label, move |s, _| s.write_task_edit(task_id.clone(), edit.clone()))
                    .min_h(50.)
                    .gap(10.)
                    .a11y_selected(task.next)
                    .child(icon(&UP, 20.).color(self.blue))
                    .child(self.label("Next", 16., 500., self.t.text))
                    .child(space())
                    .child(self.toggle_thumb(task.next)),
            );
        }
        if offers.schedule.is_some() || task.reminder_local.is_some() {
            if offers.toggle_next.is_some() {
                attention = attention.child(self.detail_divider());
            }
            let schedule = offers.schedule.map(|_| {
                button("schedule", "Reminder", |s, tx| {
                    tx.blur();
                    s.sheet = s.selected().map(|task| Sheet::Reminder(Reminder::Task {
                        draft: gtd_core::edit_draft::ReminderDraft::new(task), proposed: None,
                    }));
                })
            });
            attention = attention.child(self.detail_field(
                &BELL,
                "Reminder",
                task.reminder_local.as_deref().unwrap_or("None"),
                schedule,
            ));
        }
        if offers.toggle_next.is_some() || offers.schedule.is_some() || task.reminder_local.is_some()
        {
            if expanded { fields = fields.child(self.detail_divider()).child(attention); }
        }
        body = body.child(fields);
        if let Some(status) = if task.completed_ms.is_some() {
            Some("Completed")
        } else if task.dropped.is_some() {
            Some("Dropped")
        } else if task.maybe_later {
            Some("Maybe later")
        } else {
            None
        } {
            body = body.child(self.label(status, 15., 600., self.t.text_secondary).wrap());
        }
        if let Some(offer) = offers.restore.or(offers.toggle_later.filter(|_| task.maybe_later)) {
            let key = offer.task_id.to_owned();
            let edit = offer.edit();
            body = body.child(self.action("Restore to All tasks", move |s, _| {
                s.write_task_edit(key.clone(), edit.clone())
            }));
        }
        let automation = &s.host.read.automation;
        if task.auto_shelved {
            body = body.child(
                self.label(
                    "Moved to Maybe later by the inactivity policy.",
                    15.,
                    500.,
                    self.t.text_secondary,
                )
                .wrap(),
            );
        } else if automation.removed_from_next.contains(&task.id) {
            body = body.child(
                self.label(
                    "Removed from Next by the inactivity policy.",
                    15.,
                    500.,
                    self.t.text_secondary,
                )
                .wrap(),
            );
        }
        if let Some(deadline) = automation.completion_expiry.get(&task.id) {
            body = body.child(
                self.label(
                    format!("Scheduled for cleanup · {deadline}"),
                    15.,
                    500.,
                    self.t.text_secondary,
                )
                .wrap(),
            );
        }
        let (entries, actions) = self.entries(s, self.note_count_heading(task.note_count));
        col()
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .key("detail")
            .on_mount(page_mounted)
            .modal_tx(false, Phone::back)
            .a11y_modal()
            .pt(top + 6.)
            .pl(left + 20.)
            .pr(right + 20.)
            .pb(bottom.max(self.keyboard) + 6.)
            .gap(10.)
            .fill(self.t.bg)
            .child(header)
            .child(self.thread_scroll(body.child(entries))
                .transition(slide(Edge::Trailing))
                .transition_motion(page_motion(), page_motion()))
            .children(actions)
            .child(if offers.append_note.is_some() {
                self.composer(s)
            } else {
                el()
            })
    }

    fn detail_field(&self, image: &'static Icon, name: &str, value: &str, control: Option<El>) -> El {
        let editable = control.is_some();
        let control = control.map(|control| control.label(format!("{name}, {value}")));
        let fields = col()
            .grow(1.)
            .min_w(0.)
            .gap(2.)
            .child(self.label(name, 13., 550., self.t.text_secondary).wrap())
            .child(self.label(value, 16., 500., self.t.text).wrap_anywhere());
        let mut field = control
            .unwrap_or_else(row)
            .min_h(50.)
            .py(10.)
            .gap(10.)
            .items_center()
            .child(icon(image, 20.).color(self.blue).shrink_by(0.))
            .child(fields);
        if editable {
            field = field.child(icon(&RIGHT, 14.).color(self.t.text_secondary).shrink_by(0.));
        }
        field
    }

    fn detail_divider(&self) -> El {
        el().h(1.).ml(30.).fill(self.t.separator)
    }

    fn toggle_thumb(&self, on: bool) -> El {
        el().size(45., 26.)
            .radius(13.)
            .fill(if on { self.blue } else { self.t.control_off })
            .child(
                el().absolute(if on { 22. } else { 3. }, 3.)
                    .size(20., 20.)
                    .radius(10.)
                    .fill(Color::WHITE),
            )
    }
}

pub(super) fn view(s: &Phone, cx: &mut Cx<Phone>) -> El {
    let dark = cx.system_dark();
    let (t, blue) = workspace_theme::palette(dark);
    let style = Style {
        t, blue,
        scale: cx.system_text_scale(),
        inset: cx.safe_area(),
        keyboard: cx.keyboard_inset(),
        width: cx.window_size().0,
        height: cx.window_size().1,
    };
    let Some(data) = &s.data else {
        return col().w_full().h_full().center().fill(style.t.bg).child(
            style
                .label(s.error.unwrap_or("Opening Next…"), 17., 500., style.t.text)
                .wrap(),
        );
    };
    // Only the current navigation action knows which way the old page should leave.
    let (enter, exit, motion) = match s.navigation {
        Navigation::Push => (slide(Edge::Trailing), slide(Edge::Leading), page_motion()),
        Navigation::Pop => (slide(Edge::Leading), slide(Edge::Trailing), page_motion()),
        Navigation::Tab => (Transition::opacity(), Transition::opacity(), Curve::tween(0.17, Easing::EASE_OUT)),
    };
    // During a slide, Rune can retain an intermediate accessibility frame for
    // a moving row. Publish its controls at rest, leaving touch input intact.
    let list = style.list(s, data);
    let list = if s.page_lands_at.is_some() && !matches!(s.navigation, Navigation::Tab) {
        list.a11y_hidden()
    } else {
        list
    };
    let pages = col().w_full().grow(1.).min_h(0.).fill(style.t.card)
        .child_exit(exit).child_exit_motion(motion)
        .child(list
            .key(format!("screen-{}", s.list_key()))
            .on_mount(page_mounted)
            .transition(enter)
            .transition_motion(motion, motion));
    // The persistent dock stays under the thumb during list pushes and pops.
    let [top, right, bottom, left] = style.inset;
    let toolbar = style.header(s, data).pt(top + 6.).pl(left + 18.).pr(right + 18.).pb(10.);
    let dock = style.tabs(s).key("dock")
        .pl(left + 18.).pr(right + 18.).pt(10.).pb(bottom.max(style.keyboard) + 6.);
    let mut root = col().w_full().h_full()
        .fill(if s.library_home() || s.in_review() { style.t.bg } else { style.t.card })
        .child(toolbar)
        .children((s.sheet.is_none() && s.detail.is_none() && s.topic.is_none())
            .then(|| style.pull_header(s)))
        .child(pages).child(dock);
    if let Some(task) = s.selected() {
        root = root.child(style.detail(s, data, task));
    }
    if s.topic.is_some() {
        root = root.child(style.conversation(s, data));
    }
    if let Some(sheet) = &s.sheet {
        root = root.child(style.sheet(s, data, sheet));
    }
    if s.busy {
        root = root.inert();
        // The floating row already shows the pending move.
        if s.row_drag.is_some() {
            return root;
        }
    }
    if s.busy || s.refresh_failed || (s.sheet.is_none() && s.error.is_some()) {
        let mut bar = row()
            .absolute(16., style.inset[0] + 4.)
            .px(12.)
            .radius(14.)
            .min_h(48.)
            .items_center()
            .fill(style.t.card);
        if s.refresh_failed && !s.busy {
            bar = bar.child(style.action("Refresh library", |s, _| {
                s.send(Request::Refresh);
            }));
        } else if s.busy {
            bar = bar.child(style.label("Saving…", 16., 550., style.blue));
        } else if let Some(error) = s.error {
            bar = bar
                .child(style.label(error, 14., 550., style.t.text))
                .child(style.action("OK", |s, _| {
                    s.error = None;
                    s.attempt = None;
                }));
            if let Some(commands) = s.retry_batch().cloned() {
                bar = bar.child(style.action("Retry batch", move |s, _| s.batch(commands.clone())));
            }
        }
        root = root.child(bar);
    }
    root
}

impl Phone {
    fn edit_task_title(&mut self, tx: &mut Tx) {
        if let Some(task) = self.selected() {
            let title = task.title.clone();
            self.edit(Sheet::Rename(TitleDraft::new(task)), &title, tx);
        }
    }

    fn complete_task(&mut self, key: &str) {
        if self.busy {
            return;
        }
        let (Some(task), Some(data)) = (self.task(key), &self.data) else { return };
        let view = self.task_view(data);
        if let Some(offer) = view.projection(task).offers.finish {
            let write = offer.command(id()).into();
            let checked = view.checked(|id| id == key);
            let key = self.list_key();
            let mut slots = self.completion.take().filter(|undo| undo.view == key)
                .map(|undo| undo.slots).unwrap_or_default();
            slots.retain(|slot| !checked.iter().any(|new| new.id == slot.id));
            slots.extend(checked);
            self.completion = Some(CompletionUndo { view: key, slots });
            self.write(write);
        }
    }
}
