mod activity;
mod area;
mod bulk;
mod controls;
mod history;
mod icons;
mod manage;
mod mentions;
mod notes;
mod onboarding;
mod organization;
mod pairing;
#[cfg(test)]
pub(crate) use pairing::invitation_pixels;
mod picker;
pub(super) mod preferences;
mod reminders;
mod review;
mod search;
mod task_actions;
use super::reorder;
use super::{CapturePanel, DestinationField, Home, Location};
use gtd_core::{Edit, List, Task};
use rune::{
    Color, Curve, Cx, Easing, El, ScrollSpec, Transition, col, el, row, text, text_input,
    tok::{self, type_},
};

fn button(key: &str, label: &str, fg: Color, bg: Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .h(32.)
        .px(12.)
        .radius(7.)
        .fill(bg)
        .hover_motion(SELECTION, FEEDBACK)
        .press_motion(SELECTION, FEEDBACK)
        .hover(fg.alpha(0.12))
        .press(fg.alpha(0.18))
        .child(text(label).font(type_::LABEL).color(fg))
}

pub fn capture(s: &CapturePanel, cx: &mut Cx<CapturePanel>) -> El {
    let dark = crate::appearance::dark(s.appearance, cx.system_dark());
    let t = tok::theme(dark);
    let accent = tok::accent(0, dark);
    if let Some(field) = s.destination.picker {
        return destinations(s, field, t, accent);
    }
    let note = s.draft.is_note();
    let field = if s.busy {
        text(s.title.text.clone())
            .font(type_::TITLE)
            .color(t.text_secondary)
            .truncate()
    } else if note {
        text_input(&s.title, type_::BODY.lh(21.))
            .return_inserts_newline(true)
            .key("title")
            .label("Note text")
            .color(t.text)
            .placeholder("What do you want to remember?", t.text_secondary)
            .on_edit(|s: &mut CapturePanel| &mut s.title)
            .on_input_change(|s: &mut CapturePanel, _| s.changed())
    } else {
        text_input(&s.title, type_::TITLE.lh(32.))
            .single_line()
            .key("title")
            .label("Task title")
            .color(t.text)
            .placeholder("What needs doing?", t.text_secondary)
            .on_edit(|s: &mut CapturePanel| &mut s.title)
            .on_input_change(|s: &mut CapturePanel, _| s.changed())
            .on_submit(|s: &mut CapturePanel, _| s.save(false))
    };
    let mut actions = row()
        .center_y()
        .gap(10.)
        .child(
            button(
                "cancel",
                "Cancel   Esc",
                t.text_secondary,
                Color::TRANSPARENT,
            )
            .on_press(CapturePanel::dismiss),
        )
        .child(el().grow(1.));
    if !note && !s.defaults_to_next() {
        actions = actions.child(
            button(
                "save-next",
                "↑   Save to Next   ⌘↵",
                accent,
                accent.alpha(0.1),
            )
            .on_press(|s: &mut CapturePanel| s.save(true)),
        );
    }
    actions = actions.child(
        button(
            "save",
            if s.busy {
                "Saving…"
            } else if note {
                "Save note   ⌘↵"
            } else {
                "Save   ↵"
            },
            Color::WHITE,
            accent,
        )
        .on_press(|s: &mut CapturePanel| s.save(false)),
    );
    let mut tools = row().center_y().gap(6.).child(
        picker::bell(s.reminder.is_some(), t, accent).on_press(CapturePanel::toggle_reminder),
    );
    if !s.assignee.text.trim().is_empty() {
        if let Some(person) = s.people.iter().find(|p| p.matches(&s.assignee.text)) {
            let handle = format!("@{}", person.handle);
            tools = tools.child(
                button("suggest-assignment", &handle, accent, accent.alpha(0.08)).on_press(
                    move |s: &mut CapturePanel| {
                        s.assignee = rune::TextEdit::new(handle.clone());
                        s.changed();
                    },
                ),
            );
        }
    } else {
        tools = mentions::suggestions(
            tools,
            &s.people,
            &s.title,
            |s: &mut CapturePanel| &mut s.title,
            "title",
            accent,
            CapturePanel::changed,
        );
    }
    let mut reminder = col().gap(4.).px(20.).child(
        tools.child(el().grow(1.)).child(
            row()
                .center_y()
                .gap(7.)
                .px(10.)
                .h(32.)
                .radius(8.)
                .border(1., t.separator)
                .child(icons::glyph(&icons::ASSIGN, t.text_secondary))
                .child(
                    text_input(&s.assignee, type_::BODY.lh(30.))
                        .key("capture-assignment")
                        .label("Assigned to")
                        .placeholder("Assign to…", t.text_secondary)
                        .single_line()
                        .w(142.)
                        .color(t.text)
                        .on_edit(|s: &mut CapturePanel| &mut s.assignee)
                        .on_input_change(|s: &mut CapturePanel, _| s.changed())
                        .on_submit(|s: &mut CapturePanel, _| s.save(false)),
                ),
        ),
    );
    if let Some(p) = &s.reminder {
        reminder = reminder.child(picker::picker::<CapturePanel>(p, t, accent));
        if p.timed && s.permission == rune_notify::Permission::NotDetermined {
            reminder = reminder.child(
                button(
                    "enable-notifications",
                    "Enable notifications with task titles",
                    accent,
                    Color::TRANSPARENT,
                )
                .on_press(|s: &mut CapturePanel| crate::notifications::enable(s.worker.clone())),
            );
        }
    }
    if s.busy {
        reminder = reminder.inert();
    }
    let mut capture = col()
        .key("capture")
        .w_full()
        .h_full()
        .fill(t.card)
        .radius(14.)
        .pb(20.)
        .gap(12.)
        .child(
            row()
                .w_full()
                .h(44.)
                .px(20.)
                .pt(12.)
                .key("drag")
                .center_y()
                .child(
                    text(s.heading())
                        .window_drag_only()
                        .key("capture-destination")
                        .truncate()
                        .min_w(0.)
                        .grow(1.)
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                )
                .child(if s.target.is_none() && !s.busy {
                    button(
                        "capture-kind",
                        if note { "Note ⇄" } else { "Task ⇄" },
                        accent,
                        accent.alpha(0.1),
                    )
                    .help("Switch between task and note")
                    .on_press(CapturePanel::switch_kind)
                } else {
                    el()
                })
                .child(if s.target.is_none() && !s.busy {
                    let d = &s.destination;
                    let inherited = d.inherited().is_some();
                    let area = destination_button(
                        "quick-area",
                        d.area_label(),
                        if inherited { t.text_secondary } else { accent },
                    );
                    row()
                        .gap(6.)
                        .child(if inherited {
                            area.inert()
                        } else {
                            area.on_press(|s: &mut CapturePanel| {
                                s.choose_destination(DestinationField::Area)
                            })
                        })
                        .child(
                            destination_button("quick-project", d.project_label(), accent)
                                .on_press(|s: &mut CapturePanel| {
                                    s.choose_destination(DestinationField::Project)
                                }),
                        )
                } else {
                    el()
                }),
        )
        .child(if note {
            col()
                .px(20.)
                .gap(4.)
                .child(
                    text_input(&s.note_title, type_::BODY)
                        .single_line()
                        .h(24.)
                        .key("quick-note-title")
                        .placeholder("Title (optional)", t.text_secondary)
                        .color(t.text)
                        .on_edit(|s: &mut CapturePanel| &mut s.note_title)
                        .on_input_change(|s: &mut CapturePanel, _| s.changed()),
                )
                .child(field.h(52.))
        } else {
            row().px(20.).child(field.grow(1.).h(36.))
        });
    if !note {
        capture = capture.child(reminder);
    }
    if let Some(message) = s.error {
        capture = capture.child(text(message).px(20.).font(type_::BODY).color(t.text));
    }
    capture.child(el().grow(1.)).child(actions.px(20.))
}

fn destination_button(key: &str, label: &str, color: Color) -> El {
    row()
        .key(key)
        .role("button")
        .focusable(true)
        .label(label)
        .max_w(180.)
        .h(32.)
        .px(10.)
        .center_y()
        .radius(7.)
        .fill(color.alpha(0.08))
        .hover(color.alpha(0.14))
        .child(text(label).truncate().font(type_::LABEL).color(color))
}

fn destinations(s: &CapturePanel, field: DestinationField, t: tok::Theme, accent: Color) -> El {
    let d = &s.destination;
    let (kind, title, selected) = match field {
        DestinationField::Area => ("area", "Area", &d.area),
        DestinationField::Project => ("project", "Project", &d.project),
    };
    let mut list = col().min_h(0.).grow(1.).scroll(ScrollSpec::default());
    let clear = (None, format!("No {kind}"));
    let choices = d
        .choices(field)
        .into_iter()
        .map(|(id, name)| (Some(id), name));
    for (id, label) in std::iter::once(clear).chain(choices) {
        let key = match &id {
            Some(id) => format!("quick-{kind}-{id}"),
            None => format!("quick-no-{kind}"),
        };
        list = list.child(
            row()
                .key(key)
                .role("button")
                .label(&label)
                .focusable(true)
                .h(38.)
                .px(10.)
                .center_y()
                .radius(7.)
                .fill(if *selected == id {
                    accent.alpha(0.12)
                } else {
                    Color::TRANSPARENT
                })
                .hover(accent.alpha(0.08))
                .child(
                    text(label)
                        .truncate()
                        .grow(1.)
                        .min_w(0.)
                        .font(type_::BODY)
                        .color(t.text),
                )
                .on_press(move |s: &mut CapturePanel, tx: &mut rune::Tx| {
                    s.set_destination(field, id.clone(), tx)
                }),
        );
    }
    if d.loading {
        list = text("Loading…").font(type_::BODY).color(t.text_secondary);
    }
    col()
        .w_full()
        .h_full()
        .padding(14.)
        .gap(6.)
        .radius(14.)
        .fill(t.card)
        .child(
            row()
                .center_y()
                .child(
                    text(title)
                        .px(10.)
                        .grow(1.)
                        .font(type_::LABEL)
                        .color(t.text),
                )
                .child(
                    button("quick-back", "Back   Esc", accent, Color::TRANSPARENT).on_press(
                        |s: &mut CapturePanel, tx: &mut rune::Tx| {
                            s.destination.picker = None;
                            tx.focus("title", false);
                        },
                    ),
                ),
        )
        .child(list)
}

#[path = "../../ui/workspace_theme.rs"]
mod workspace_theme;

pub fn home(s: &Home, cx: &mut Cx<Home>) -> El {
    let dark = crate::appearance::dark(s.appearance, cx.system_dark());
    let (t, blue) = workspace_theme::palette(dark);
    let accent = if cx.window_focused() {
        blue
    } else {
        blue.mix(t.text_secondary, 0.75)
    };
    let root = workspace(s, cx, t, accent);
    if let Some(d) = &s.management {
        return manage::popup(root, s, d, cx.window_size(), t, accent);
    }
    if s.find.open() {
        return search::panel(root, s, cx.window_size(), t, accent);
    }
    if let Some(action) = &s.task_action {
        return task_actions::popup(root, action, s, cx.window_size(), t);
    }
    if s.org.choosing_area
        || (s
            .lift
            .as_ref()
            .is_some_and(|lift| lift.show_areas && lift.selection.is_empty())
            && !s.org.areas.is_empty())
    {
        return area::choices(root, s, t, accent, cx.window_size());
    }
    if let Some(dialog) = &s.org.dialog {
        area::popup(root, dialog, s.pending, cx.window_size(), t)
    } else if let Some(menu) = s.controls.menu {
        controls::popup(root, s, menu, t, accent, cx.window_size())
    } else {
        root
    }
}

fn project_headers(s: &Home) -> bool {
    s.grouped()
        && !s
            .settings()
            .filters
            .iter()
            .any(|f| f.facet() == crate::controls::Facet::Project)
}

fn positioned_task(
    s: &Home,
    task: &gtd_core::Task,
    index: usize,
    t: tok::Theme,
    accent: Color,
) -> El {
    let item = task_row(s, task, t, accent);
    match &s.lift {
        Some(lift) if !lift.project => lift.position(item, &task.id, index, accent),
        _ => item,
    }
}

fn task_section(
    mut list: El,
    s: &Home,
    section: &str,
    tasks: &[&gtd_core::Task],
    start: usize,
    t: tok::Theme,
    accent: Color,
) -> El {
    const EAGER_ROWS: usize = 64;
    if tasks.len() <= EAGER_ROWS {
        for (i, task) in tasks.iter().enumerate() {
            list = list.child(positioned_task(s, task, start + i, t, accent));
        }
        return list;
    }
    let keys: std::rc::Rc<[_]> = tasks.iter().map(|task| task.id.clone()).collect();
    let rows = keys.clone();
    list.child(
        col()
            .key(format!("section-{:?}-{section}", s.view()))
            .gap(reorder::GAP)
            .growth(Default::default())
            .virtual_rows(
                tasks.len(),
                reorder::HEIGHT,
                move |_: &Home, i| format!("task-{}", keys[i]).into(),
                move |s: &Home, i| {
                    let task = s.task_by_id(&rows[i]).expect("task in current section");
                    positioned_task(s, task, start + i, t, accent)
                },
            ),
    )
}

fn active_tasks(
    mut list: El,
    s: &Home,
    tasks: &[&Task],
    t: tok::Theme,
    accent: Color,
) -> (El, usize) {
    let view = s.task_view();
    let count = tasks.len();
    let project = s.org.project();
    let later = if project.is_some() {
        tasks
            .iter()
            .rev()
            .take_while(|t| view.section_later(t))
            .count()
    } else {
        0
    };
    let mut index = 0;
    let headers = project_headers(s);
    for section in tasks[..count - later].chunk_by(|a, b| view.same_section(a, b)) {
        let task = section[0];
        let key = if headers {
            let name = task
                .project_id
                .as_ref()
                .and_then(|id| s.org.projects.get(*s.index.projects.get(id)?))
                .map_or("Other tasks", |p| p.name.as_str());
            list = list.child(
                row()
                    .key(format!(
                        "group-{}",
                        task.project_id.as_deref().unwrap_or("")
                    ))
                    .pl(TASK_TEXT_INSET)
                    .h(if index == 0 { 26. } else { 42. })
                    .pt(if index == 0 { 0. } else { 16. })
                    .child(
                        text(name)
                            .truncate()
                            .min_w(0.)
                            .grow(1.)
                            .font(rune::TextStyle::new(12., 600.))
                            .color(t.text_secondary),
                    ),
            );
            task.project_id.as_deref().unwrap_or("")
        } else if project.is_some() {
            let label = if view.section_next(task) {
                "Next"
            } else {
                "Everything else"
            };
            list = list.child(section_header(label, label, index == 0, t));
            label
        } else {
            "all"
        };
        list = task_section(list, s, key, section, index, t, accent);
        index += section.len();
    }
    if later > 0 {
        let expanded = view.later_expanded();
        let arrow = if expanded { "⌄" } else { "›" };
        list = list.child(
            button(
                "later-group",
                &format!("{arrow}   Maybe Later ({later})"),
                t.text_secondary,
                Color::TRANSPARENT,
            )
            .on_press(|s: &mut Home| {
                s.toggle_section(crate::home::Section::Later);
            }),
        );
        if expanded {
            list = task_section(list, s, "later", &tasks[index..], index, t, accent);
        }
    }
    (list, count)
}

fn workspace(s: &Home, cx: &Cx<Home>, t: tok::Theme, accent: Color) -> El {
    let (width, _) = cx.window_size();
    if s.org.draft.is_some() {
        return row()
            .w_full()
            .h_full()
            .fill(t.bg)
            .child(sidebar(s, cx, t, accent))
            .child(organization::editor(s, t, accent));
    }
    if s.review.active {
        return review::page(s, cx, t, accent);
    }
    let multiple = s.selection.bulk();
    if s.journal.browsing {
        let mut root = row().w_full().h_full().fill(t.card);
        let inspecting = multiple || s.journal.composer.is_some() || s.note_detail().is_some();
        let conversation = s
            .journal
            .conversation
            .as_deref()
            .filter(|_| !inspecting && (width >= 820. || s.journal.conversation_open))
            .and_then(|id| s.task_by_id(id))
            .filter(|task| s.org.includes(&task.area_id) && task.note_count > 0);
        let topic = s
            .journal
            .topic
            .as_ref()
            .filter(|_| !inspecting && (width >= 820. || s.journal.conversation_open));
        let compact = (inspecting || topic.is_some() || conversation.is_some()) && width < 820.;
        let sidebar_visible = !s.controls.sidebar_hidden && !compact;
        if sidebar_visible {
            root = root.child(sidebar(s, cx, t, accent));
        }
        let available = width
            - if sidebar_visible {
                sidebar_width(s, width)
            } else {
                0.
            };
        let pane = (available - (available * 0.39).clamp(268., 355.)).max(250.);
        root = root.child(notes::browse(s, t, accent, inspecting).pt(
            if compact && !s.controls.sidebar_hidden {
                24.
            } else {
                0.
            },
        ));
        if multiple {
            root = root.child(bulk::inspector(s, t, accent, inspector_width(width)));
        } else if inspecting {
            root = root.child(notes::inspector(
                s,
                t,
                accent,
                inspector_width(width),
                cx.is_reduced_motion(),
            ));
        } else if let Some(subject) = topic {
            root = root.child(notes::conversation(s, subject, t, accent, pane, compact));
        } else if let Some(task) = conversation {
            root = root.child(notes::conversation(
                s,
                &gtd_core::NoteSubject::Task(task.id.clone()),
                t,
                accent,
                pane,
                compact,
            ));
        }
        return root;
    }
    let view = s.task_view();
    let (tasks, detail) = if matches!(s.list, List::History | List::Reminders) {
        (Vec::new(), s.detail())
    } else {
        let tasks = view.matching_tasks();
        let detail = s.detail_with(|key| view.action_target_in(key, tasks.iter().copied()));
        (tasks, detail)
    };
    let project_inspector = s
        .org
        .project()
        .filter(|_| s.org.inspector_open && s.selection.ids.is_empty());
    let inspecting =
        multiple || detail.is_some() || s.draft.is_some() || project_inspector.is_some();

    let compact = inspecting && width < 820.;
    let list = col()
        .key("list")
        .on_press(Home::close)
        .data(reorder::Zone::List)
        .gap(reorder::GAP);
    let project = s.org.project();
    let (mut list, count) = if s.list == List::History {
        (history::timeline(list, s, t, accent), 0)
    } else if s.list == List::Reminders {
        reminders::timeline::schedule(list, s, t, accent)
    } else if s.list == List::Next && project.is_none() {
        reminders::next(list, s, &tasks, t, accent)
    } else {
        active_tasks(list, s, &tasks, t, accent)
    };
    let empty_schedule = s.list == List::Reminders && count == 0 && !s.settings().active();
    if s.list != List::History
        && !empty_schedule
        && count == 0
        && s.status.is_none()
        && (s.list != List::Next || s.reminders().upcoming.is_empty())
    {
        let message = if s.settings().active() {
            "No matching tasks"
        } else if project.is_some() {
            "No open tasks. Add a task or complete the project."
        } else if s.list == List::Next {
            "No tasks in Next"
        } else if s.list == List::MaybeLater {
            "Nothing in Maybe Later"
        } else if s.list == List::Dropped {
            "No dropped tasks"
        } else {
            "No tasks yet"
        };
        list = list.child(
            text(message)
                .wrap_anywhere()
                .font(type_::BODY)
                .color(t.text_secondary),
        );
        list = search::expand(list, s, accent);
    }
    let heading = controls::toolbar(
        s,
        t,
        accent,
        if inspecting {
            width < 1080.
        } else {
            width < 720.
        },
    );
    let mut root = row().w_full().h_full().fill(t.card);
    if !compact && !s.controls.sidebar_hidden {
        root = root.child(sidebar(s, cx, t, accent));
    }
    let mut content = col()
        .pt(if compact { 24. } else { 0. })
        .key("tasks-pane")
        .grow(1.)
        .min_w(0.)
        .gap(8.)
        .child(heading);
    if s.list == List::Reminders
        && let Some(today) = rune_headless::DateValue::parse(&s.today)
    {
        content = content
            .gap(0.)
            .child(col().px(10.).child(reminders::timeline::today(
                today,
                empty_schedule,
                t,
                accent,
            )));
    }
    content = content.child(
        list.px(10.)
            .scroll(ScrollSpec::default())
            .grow(1.)
            .min_h(0.)
            .shrink(),
    );
    if let Some(message) = s.status {
        content = content.child(
            text(message)
                .wrap_anywhere()
                .font(type_::BODY)
                .color(t.text_secondary),
        );
    }
    if let Some(footer) = project_footer(s, t, accent) {
        content = content.child(footer);
    }
    if s.journal.undo.is_some() {
        content = content.child(notes::converted(s, t, accent));
    } else if let Some(undo) = s.available_undo() {
        let bar = task_feedback(&undo.message, t, accent);
        content = content.child(appear(bar, Transition::opacity(), FEEDBACK));
    } else if project.is_none() && s.list != List::History && s.status.is_none() {
        let label = if s.list == List::Reminders {
            format!(
                "{count} upcoming reminder{}",
                if count == 1 { "" } else { "s" }
            )
        } else if count == 1 {
            "1 task".to_string()
        } else {
            format!("{count} tasks")
        };
        content = content.child(el().h(1.).fill(t.separator)).child(
            row()
                .center()
                .h(30.)
                .child(text(label).font(type_::LABEL).color(t.text_secondary)),
        );
    }
    root = root.child(content);
    if multiple {
        root = root
            .child(el().w(1.).fill(t.text.alpha(0.12)))
            .child(bulk::inspector(s, t, accent, inspector_width(width)));
    } else if let Some(task) = detail {
        root = root
            .child(el().w(1.).fill(t.text.alpha(0.12)))
            .child(inspector(
                s,
                task,
                t,
                accent,
                inspector_width(width),
                cx.is_reduced_motion(),
            ));
    } else if let Some(draft) = &s.draft {
        let panel = inspector_panel(col().key("details"), cx.is_reduced_motion())
            .w(inspector_width(width))
            .h_full()
            .fill(t.bg)
            .padding(INSPECTOR_INSET)
            .child(text("Task unavailable. Copy your title before cancelling.").color(t.text));
        root = root.child(editor(panel, s, draft, t, accent));
    } else if let Some(project) = project_inspector {
        root = root
            .child(el().w(1.).fill(t.separator))
            .child(notes::project_inspector(
                s,
                project,
                t,
                accent,
                inspector_width(width),
                cx.is_reduced_motion(),
            ));
    }
    root
}

fn task_feedback(message: &str, t: tok::Theme, accent: Color) -> El {
    row()
        .key("task-feedback")
        .h(34.)
        .px(12.)
        .center_y()
        .gap(6.)
        .fill(accent.alpha(0.06))
        .child(
            text(message)
                .font(type_::LABEL)
                .color(t.text)
                .min_w(0.)
                .grow(1.)
                .truncate(),
        )
        .child(
            button("undo-task", "Undo", accent, Color::TRANSPARENT)
                .help("Undo this task change  ⌘Z")
                .on_press(Home::undo_task),
        )
        .child(
            el().key("dismiss-feedback")
                .role("button")
                .label("Dismiss")
                .help("Dismiss")
                .focusable(true)
                .size(24., 24.)
                .radius(5.)
                .center()
                .hover(t.hover)
                .child(icons::glyph(&icons::CROSS, t.text_secondary))
                .on_press(|s: &mut Home| s.undo = None),
        )
}

const TASK_TEXT_INSET: f32 = 44.;
const FEEDBACK: Curve = Curve::tween(0.12, Easing::EASE_OUT);
const SELECTION: Curve = Curve::tween(0.09, Easing::EASE_OUT);
const INSPECTOR: Curve = Curve::tween(0.16, Easing::EASE_OUT);

fn inspector_panel(panel: El, reduced_motion: bool) -> El {
    if reduced_motion {
        panel
    } else {
        appear(panel, Transition::opacity(), INSPECTOR)
    }
}

fn appear(element: El, transition: Transition, curve: Curve) -> El {
    element
        .transition(Transition::asymmetric(transition, Transition::identity()))
        .transition_motion(curve, curve)
        .enter_in_instant()
}

fn checkmark(color: Color) -> El {
    let shape = rune::Shape::new().stroke([[2., 7.], [5., 10.], [12., 3.]], 1.8, color);
    rune::canvas(shape).size(14., 14.).inert()
}

fn empty_circle(t: tok::Theme) -> El {
    el().size(18., 18.)
        .radius(9.)
        .center()
        .border(1.5, t.text_secondary.alpha(0.68))
}

fn completed_control(s: &Home, task: &Task, t: tok::Theme, accent: Color, key: String) -> El {
    let control = checked_circle(t, accent, s.list != List::History)
        .key(key)
        .role("checkbox")
        .checked(true)
        .label(format!("Completed {}", task.title));
    let Some(edit) = s
        .kept
        .iter()
        .find(|k| k.id == task.id)
        .and_then(|slot| s.task_view().projection(task).offers.reopen?.edit(slot))
    else {
        return control;
    };
    let id = task.id.clone();
    control
        .focusable(true)
        .help("Reopen task")
        .label(format!("Reopen {}", task.title))
        .on_press(move |s: &mut Home| {
            if !s.editing() {
                s.submit(id.clone(), edit.clone());
            }
        })
}

fn checked_circle(t: tok::Theme, accent: Color, animate: bool) -> El {
    let mark = checkmark(if t.card == Color::WHITE {
        Color::WHITE
    } else {
        t.card
    });
    let mark = if animate {
        appear(
            mark,
            Transition::draw().combined(Transition::scale(0.76)),
            FEEDBACK,
        )
    } else {
        mark
    };
    el().size(18., 18.)
        .radius(9.)
        .center()
        .fill(accent)
        .child(mark)
}

fn completion_control(t: tok::Theme, accent: Color) -> El {
    empty_circle(t)
        .help("Complete task  ⌘Return")
        .press_motion(SELECTION, FEEDBACK)
        .hover_group_pointer()
        .hover_border(accent)
        .hover(accent.alpha(0.12))
        .press(accent.alpha(0.24))
        .hover_motion(SELECTION, FEEDBACK)
        .child(
            el().key("check-preview")
                .size(14., 14.)
                .child(checkmark(accent))
                .group_opacity(0., 0.8)
                .group_motion(SELECTION, FEEDBACK),
        )
}

fn project_footer(s: &Home, t: tok::Theme, accent: Color) -> Option<El> {
    let project = s.org.completed_project()?;
    let control = row()
        .center_y()
        .gap(8.)
        .h(34.)
        .px(8.)
        .key("project-completed")
        .child(checked_circle(t, accent, false))
        .child(
            text(format!("Completed {}", &project.completed_local[..10]))
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    Some(
        col()
            .gap(8.)
            .child(el().h(1.).fill(t.text.alpha(0.09)))
            .child(row().child(el().grow(1.)).child(control)),
    )
}

fn sidebar_toggle(s: &Home, t: tok::Theme) -> El {
    let hidden = s.controls.sidebar_hidden;
    row()
        .key("toggle-sidebar")
        .help(if hidden {
            "Show sidebar"
        } else {
            "Hide sidebar"
        })
        .label(if hidden {
            "Show sidebar"
        } else {
            "Hide sidebar"
        })
        .focusable(true)
        .role("button")
        .size(30., 24.)
        .center()
        .radius(5.)
        .hover(t.hover)
        .child(icons::glyph(&icons::SIDEBAR, t.text_secondary))
        .on_press(move |s: &mut Home, tx: &mut rune::Tx| {
            tx.instant();
            s.controls.sidebar_hidden = !hidden;
        })
}

fn sidebar_width(s: &Home, width: f32) -> f32 {
    if s.controls.sidebar_hidden {
        0.
    } else if width < 960. {
        178.
    } else {
        230.
    }
}

fn sidebar(s: &Home, cx: &Cx<Home>, t: tok::Theme, accent: Color) -> El {
    let (width, height) = cx.window_size();
    let compact = height < 400.;
    let row_height: f32 = if compact {
        21.
    } else if height < 640. {
        30.
    } else {
        36.
    };
    let mut sidebar = col()
        .grow(1.)
        .min_h(0.)
        .shrink()
        .gap(if compact { 0. } else { 2. });
    if !compact {
        sidebar = sidebar.child(
            row()
                .h(24.)
                .px(12.)
                .center_y()
                .child(text("Library").font(type_::LABEL).color(t.text_secondary)),
        );
    }
    let link = |scope: Option<List>,
                label: &'static str,
                key: &'static str,
                glyph: &'static rune::Icon| {
        let (count, updated, selected) = if let Some(scope) = scope {
            let (count, updated) = s.task_view().count_and_unseen(scope);
            (
                count,
                updated,
                s.org.scope.is_none() && !s.journal.browsing && s.list == scope,
            )
        } else {
            let (count, updated) = s.focused_notes().fold((0, false), |(count, updated), n| {
                (
                    count + usize::from(!n.title_only),
                    updated
                        || n.review_task_id
                            .as_ref()
                            .is_some_and(|id| s.data.unseen.contains_key(id)),
                )
            });
            (count, updated, s.journal.browsing)
        };
        let selected = selected && !s.review.active;
        let mut help = match scope {
            Some(List::All) => "All active tasks, including Next and reminders.",
            Some(List::Next) => "Tasks you chose to do next, plus reminders that are due.",
            Some(List::Reminders) => "Tasks with reminders, grouped by date.",
            Some(List::MaybeLater) => "Shelved tasks. Restore one when you’re ready to work on it.",
            Some(List::History) => "Finished tasks and projects, newest first.",
            Some(List::Dropped) => "Tasks you set aside for removal. Restore them before cleanup.",
            None => "Independent notes, project updates and task conversations.",
        }
        .to_owned();
        if updated {
            help.push_str(" The blue dot means there are unseen updates.");
        }
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .h(row_height)
            .help(help)
            .press(accent.alpha(0.15))
            .hover_motion(SELECTION, FEEDBACK)
            .px(10.)
            .center_y()
            .radius(7.)
            .gap(10.)
            .fill(if selected {
                t.text.alpha(0.09)
            } else {
                Color::TRANSPARENT
            })
            .hover(accent.alpha(0.09))
            .on_press(move |s: &mut Home, tx: &mut rune::Tx| {
                tx.instant();
                match scope {
                    Some(list) => s.show_list(list),
                    None => s.browse(tx),
                }
            })
            .child(icons::glyph(glyph, accent))
            .child(
                text(label)
                    .font(rune::TextStyle::new(
                        14.,
                        if selected { 600. } else { 400. },
                    ))
                    .color(t.text)
                    .grow(1.),
            )
            .child(
                text(if updated {
                    format!("•  {count}")
                } else {
                    count.to_string()
                })
                .font(type_::LABEL.features("'tnum' 1"))
                .color(if updated { accent } else { t.text_secondary }),
            )
    };
    sidebar = sidebar
        .child(link(Some(List::All), "All tasks", "all", &icons::ALL))
        .child(link(Some(List::Next), "Next", "next", &icons::NEXT))
        .child(link(
            Some(List::Reminders),
            "Reminders",
            "reminders",
            &icons::BELL,
        ))
        .child(link(None, "Notes", "notes", &icons::NOTES))
        .child(review::navigation(s, t, accent, row_height));
    if !compact {
        sidebar = sidebar.child(el().h(5.));
    }
    let mut more = organization::disclosure("more", "More", s.controls.more_open, t, accent)
        .help(if s.controls.more_open {
            "Hide additional lists"
        } else {
            "Show Maybe Later, Completed and Dropped"
        })
        .h(row_height.min(32.))
        .on_press(|s: &mut Home, tx: &mut rune::Tx| {
            tx.instant();
            s.controls.more_open = !s.controls.more_open
        });
    if !s.controls.more_open
        && [List::MaybeLater, List::History, List::Dropped]
            .into_iter()
            .any(|list| {
                s.rows(list)
                    .any(|task| s.data.unseen.contains_key(&task.id))
            })
    {
        more = more
            .help("More lists contain unseen updates.")
            .child(el().grow(1.))
            .child(text("•").color(accent));
    }
    sidebar = sidebar.child(more);
    if s.controls.more_open {
        sidebar = sidebar
            .child(link(
                Some(List::MaybeLater),
                "Maybe Later",
                "later",
                &icons::LATER,
            ))
            .child(link(
                Some(List::History),
                "Completed",
                "history",
                &icons::COMPLETE,
            ))
            .child(link(
                Some(List::Dropped),
                "Dropped",
                "dropped",
                &icons::DROPPED,
            ));
    }
    if !compact {
        sidebar = sidebar.child(el().h(12.));
    }
    col()
        .key("sidebar")
        .w(sidebar_width(s, width))
        .h_full()
        .px(12.)
        .py(if compact { 6. } else { 12. })
        .gap(if compact { 4. } else { 8. })
        .fill(if t.card == Color::WHITE {
            Color::srgb(0xebeff4)
        } else {
            Color::srgb(0x25262a)
        })
        .child(
            row()
                .h(if compact { 22. } else { 32. })
                .window_drag_only()
                .justify_end()
                .center_y()
                .child(sidebar_toggle(s, t)),
        )
        .child(area::selector(s, t, accent))
        .child(organization::navigation(sidebar, s, t, accent))
        .child(el().h(1.).fill(t.text.alpha(0.09)))
        .child(preferences::footer(s, cx, t, accent, width >= 960.))
}

fn section_header(key: &str, label: &str, first: bool, t: tok::Theme) -> El {
    row()
        .key(key)
        .h(if first { 24. } else { 42. })
        .pt(if first { 0. } else { 16. })
        .child(text(label).font(type_::LABEL).color(t.text_secondary))
}

fn visible_area_name<'a>(s: &'a Home, area_id: &Option<String>) -> Option<&'a str> {
    if s.org.focus.is_some() {
        return None;
    }
    let id = area_id.as_ref()?;
    s.org
        .areas
        .iter()
        .find(|a| a.id == *id)
        .map(|a| a.name.as_str())
}

fn heading_area(name: &str, key: &str, t: tok::Theme) -> El {
    text(name.to_owned())
        .key(key.to_owned())
        .font(rune::TextStyle::new(12., 400.))
        .color(t.text_secondary)
        .min_w(0.)
        .max_w(130.)
        .shrink()
        .truncate()
}

fn area_caption(s: &Home, area_id: &Option<String>, key: &str, t: tok::Theme) -> Option<El> {
    let name = visible_area_name(s, area_id)?;
    Some(
        text(name)
            .key(format!("area-label-{key}"))
            .font(rune::TextStyle::new(11., 400.))
            .color(t.text_secondary)
            .min_w(0.)
            .truncate(),
    )
}

fn expiry<'a>(s: &'a Home, task: &'a gtd_core::Task) -> Option<&'a str> {
    task.dropped
        .as_ref()
        .and_then(|d| d.expires_local.as_deref())
        .or_else(|| {
            s.automation
                .completion_expiry
                .get(&task.id)
                .map(String::as_str)
        })
}

fn task_title(s: &Home, task: &gtd_core::Task, t: tok::Theme, reminder: Option<El>) -> El {
    let secondary = t.text_secondary;
    let title = text(task.title.clone())
        .key(format!("title-{}", task.id))
        .font(rune::TextStyle::new(
            15.,
            if s.selection.ids.contains(&task.id) {
                600.
            } else {
                500.
            },
        ))
        .color(if task.completed_ms.is_some() {
            secondary
        } else {
            t.text
        })
        .min_w(0.)
        .truncate();
    let title = col().grow(1.).min_w(0.).gap(3.).child(title);
    let project = task
        .project_id
        .as_deref()
        .and_then(|id| s.project_label(id));
    let in_project = matches!(s.org.scope, Some(Location::Project(_)));
    let area = task
        .area_id
        .as_ref()
        .filter(|_| s.org.focus.is_none())
        .filter(|_| !in_project || project.is_some_and(|(_, area)| area.is_none()))
        .and_then(|id| s.org.areas.get(*s.index.areas.get(id)?))
        .map(|a| a.name.as_str());
    let project = project
        .filter(|_| !in_project && !project_headers(s))
        .map(|(name, _)| name);
    let area =
        area.filter(|_| project.is_none() || (reminder.is_none() && s.list != List::Reminders));
    let mut caption = match (project, area) {
        (Some(p), Some(a)) => format!("{p}  ·  {a}"),
        (Some(p), None) => p.into(),
        (None, Some(a)) => a.into(),
        _ => String::new(),
    };
    if let Some(name) = &task.assigned_to {
        if !caption.is_empty() {
            caption.push_str("  ·  ");
        }
        caption.push_str(&format!("Assigned to {name}"));
    }
    if let Some(expiry) = expiry(s, task) {
        caption = if caption.is_empty() {
            format!("Deletes {expiry}")
        } else {
            format!("Deletes {expiry}  ·  {caption}")
        };
    }
    let mut line = row().center_y().min_w(0.).gap(5.);
    let has_caption = !caption.is_empty();
    if has_caption {
        let kind = if area.is_some() { "area" } else { "project" };
        line = line.child(
            text(caption)
                .key(format!("{kind}-label-{}", task.id))
                .font(rune::TextStyle::new(12., 400.))
                .color(secondary)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    }
    if let Some(label) = reminder {
        if has_caption {
            line = line.child(text("·").font(type_::BODY).color(secondary));
        }
        line = line.child(label);
    } else if !has_caption {
        return title;
    }
    title.child(line)
}

fn next_help(task: &gtd_core::Task, now: i64) -> &'static str {
    if task.dropped.is_some() {
        "Restore directly to Next  ⌘↑"
    } else if task.next && task.reminder_ms.is_some_and(|at| at <= now) {
        "Remove the Next selection. The reminder stays visible until dismissed."
    } else if task.next {
        "Remove from Next and keep the task open  ⌘↑"
    } else {
        "Move to Next  ⌘↑"
    }
}

fn task_row(s: &Home, task: &gtd_core::Task, t: tok::Theme, accent: Color) -> El {
    let key = task.id.clone();
    let selected = s.selection.ids.contains(&key);

    let view = s.task_view();
    let completed = !view.selectable(task);
    let secondary = t.text_secondary;
    let mut item = row()
        .key(format!("task-{}", task.id))
        .px(14.)
        .h(reorder::HEIGHT)
        .center_y()
        .gap(12.)
        .radius(7.)
        .fill(t.card);
    if !completed {
        item = bulk::selectable(item, &task.id, s, t, accent).on_press(
            move |s: &mut Home, tx: &mut rune::Tx| {
                if s.org.project().is_some() && s.selection.single() == Some(&key) {
                    s.close();
                } else {
                    s.select(key.clone(), tx);
                }
            },
        );
    } else {
        item = item.inert();
    }
    if !selected {
        item = item.child(
            row()
                .key(format!("divider-{}", task.id))
                .absolute(0., reorder::HEIGHT - 1.)
                .w_full()
                .pl(TASK_TEXT_INSET)
                .pr(12.)
                .child(el().grow(1.).h(1.).fill(t.separator)),
        );
    }
    let reminder = if s.list == List::All && !completed {
        task.reminder_local
            .as_deref()
            .map(|local| reminders::inline(local, s, accent))
    } else {
        None
    };
    let title = task_title(s, task, t, reminder);
    let unseen = s.data.unseen.get(&task.id).map_or(0, Vec::len);
    let summary = if unseen > 0 || task.note_count > 0 {
        let count = if unseen > 0 {
            format!("{unseen} new")
        } else {
            task.note_count.to_string()
        };
        let tint = if unseen > 0 { accent } else { secondary };
        row()
            .center_y()
            .grow(1.)
            .min_w(0.)
            .gap(8.)
            .child(title)
            .child(
                row()
                    .key(format!("count-{}", task.id))
                    .help(if unseen > 0 {
                        "Unseen updates. Open task details to review them."
                    } else {
                        "Notes on this task"
                    })
                    .center_y()
                    .gap(4.)
                    .child(
                        rune::icon(
                            if unseen > 0 {
                                &icons::ACTIVITY
                            } else {
                                &icons::NOTES
                            },
                            15.,
                        )
                        .color(tint),
                    )
                    .child(
                        text(count)
                            .font(type_::LABEL.features("'tnum' 1"))
                            .color(tint),
                    ),
            )
    } else {
        title
    };
    if let Some(stamp) = &task.completed_local {
        let checked = completed_control(s, task, t, accent, format!("checked-{}", task.id));
        item = item.child(checked).child(summary);
        if s.list == List::History {
            item = item.child(
                text(history::completion_date(stamp, s))
                    .font(type_::LABEL)
                    .color(t.text_secondary),
            );
        }
        return item;
    }
    if view.can_reorder(task) {
        item = reorder::draggable(item, task.id.clone(), false, t.text_secondary);
    }
    let circle = if task.dropped.is_some() {
        empty_circle(t).hover(accent.alpha(0.12))
    } else {
        completion_control(t, accent)
    }
    .focusable(true);
    let title = row().grow(1.).min_w(0.).h_full().center_y().child(summary);
    let id = task.id.clone();
    let offers = s.task_view().projection(task).offers;
    let (circle, title, edit) = if let Some(saved) = offers.restore {
        (
            circle
                .key(format!("restore-{id}"))
                .role("button")
                .label(format!("Restore {}", task.title))
                .help("Restore to All tasks and resume any reminder")
                .child(rune::icon(&icons::CROSS, 14.).color(secondary)),
            title,
            saved.edit(),
        )
    } else {
        (
            circle
                .key(format!("done-{id}"))
                .role("checkbox")
                .checked(false)
                .label(format!("Complete {}", task.title)),
            title,
            offers.finish.expect("open task row").edit(),
        )
    };
    item = item
        .child(
            bulk::shortcuts(circle, &task.id).on_press(move |s: &mut Home| {
                if !s.editing() {
                    s.submit(id.clone(), edit.clone());
                }
            }),
        )
        .child(title);
    let Some(toggle) = s
        .task_view()
        .projection(task)
        .offers
        .toggle_next
        .map(|o| o.edit())
    else {
        return item;
    };
    let key = task.id.clone();
    let next = task.next;
    item = item.child(
        bulk::shortcuts(el(), &key)
            .key(format!("next-{key}"))
            .size(26., 26.)
            .radius(13.)
            .center()
            .role("switch")
            .checked(next)
            .focusable(true)
            .label(format!("Next, {}", task.title))
            .help(next_help(task, s.clock_ms))
            .children(next.then(|| {
                let tint = el()
                    .key("next-tint")
                    .absolute(0., 0.)
                    .size(26., 26.)
                    .radius(13.)
                    .fill(accent.alpha(0.14))
                    .inert();
                appear(tint, Transition::opacity(), FEEDBACK)
            }))
            .hover(accent.alpha(0.09))
            .hover_motion(SELECTION, FEEDBACK)
            .press(accent.alpha(0.28))
            .on_press(move |s: &mut Home, tx: &mut rune::Tx| {
                if s.editing() {
                    return;
                }
                if s.selection.ids.is_empty() {
                    s.selection.focus = Some(key.clone());
                    tx.focus(format!("task-{key}"), false);
                }
                s.submit(key.clone(), toggle.clone());
            })
            .child(icons::glyph(
                &icons::NEXT,
                if next {
                    accent
                } else {
                    t.text_secondary.alpha(0.78)
                },
            )),
    );
    item
}

fn author_name(actor: &str) -> &str {
    match actor {
        "local-owner" => "You",
        "local-agent" => "Local agent",
        _ => actor,
    }
}

const INSPECTOR_INSET: f32 = 20.;

fn inspector_width(width: f32) -> f32 {
    (width * 0.32).clamp(250., 360.)
}

fn inspector(
    s: &Home,
    task: &gtd_core::Task,
    t: tok::Theme,
    accent: Color,
    width: f32,
    reduced_motion: bool,
) -> El {
    if s.journal.selected.is_some() && (s.note_detail().is_some() || s.journal.composer.is_some()) {
        return notes::inspector(s, t, accent, width, reduced_motion);
    }
    let date = text(format!("Created {}", task.created_local))
        .key("created-date")
        .font(rune::TextStyle::new(11., 400.))
        .color(t.text_secondary);
    let mut panel = inspector_panel(col().key("details"), reduced_motion)
        .w(width)
        .h_full()
        .fill(t.bg)
        .child(inspector_header(s, task, t, accent))
        .child(inspector_content(s, task, t, accent));
    if !s.editing() && (!s.pending || s.journal.sending() || s.find.reviewing.is_some()) {
        panel = panel.child(notes::task_composer(s, task, t, accent));
    }
    panel
        .child(el().h(1.).fill(t.separator))
        .child(row().px(INSPECTOR_INSET).h(34.).center_y().child(date))
}

fn inspector_header(s: &Home, task: &gtd_core::Task, t: tok::Theme, accent: Color) -> El {
    let heading = if !s.editing()
        && let Some(jump) = notes::jump_to_newest(s, accent)
    {
        row().grow(1.).child(jump)
    } else {
        text("Task details")
            .font(type_::LABEL)
            .color(t.text_secondary)
            .grow(1.)
    };
    let mut header = row().center_y().h(56.).window_drag_only().child(heading);
    if !s.editing() {
        if !s.pending {
            if let Some(saved) = &task.dropped {
                let key = task.id.clone();
                let restore = saved.restore(false);
                header = header
                    .child(
                        button("restore-dropped", "Restore", accent, Color::TRANSPARENT)
                            .px(6.)
                            .on_press(move |s: &mut Home| s.submit(key.clone(), restore.clone())),
                    )
                    .child(
                        task_actions::trash("trash-task", "Delete task", t)
                            .on_press(Home::preview_delete),
                    );
            } else {
                header = header.child(controls::actions(t, accent).on_press(Home::inspector_menu));
            }
        }
        header = header.child(
            row()
                .key("close")
                .role("button")
                .focusable(true)
                .center()
                .size(30., 32.)
                .radius(6.)
                .hover(t.hover)
                .child(icons::glyph(&icons::INSPECTOR, accent))
                .label("Close details")
                .help("Close details  Esc")
                .on_press(Home::close),
        );
    }
    header
        .px(INSPECTOR_INSET)
        .border_sides([0., 0., 1., 0.], t.separator)
}

fn inspector_content(s: &Home, task: &gtd_core::Task, t: tok::Theme, accent: Color) -> El {
    let mut panel = col()
        .key("details-scroll")
        .grow(1.)
        .min_h(0.)
        .shrink()
        .px(INSPECTOR_INSET)
        .py(20.)
        .gap(14.)
        .scroll(ScrollSpec {
            stick_bottom: s.journal.sending() || s.journal.task_draft(&task.id).is_some(),
        });
    if let Some(d) = &s.draft {
        let context = task_context(col().gap(14.), s, task, t, accent).inert();
        return editor(panel, s, d, t, accent).child(context);
    }
    let mut title = text(task.title.clone())
        .w_full()
        .wrap_anywhere()
        .font(TASK_TITLE)
        .color(t.text);
    if s.task_view().projection(task).offers.rename.is_some() && !s.editing() {
        title = title
            .key("rename")
            .role("button")
            .label("Rename task")
            .help("Rename task  Return")
            .focusable(true)
            .hover(t.hover)
            .on_press(Home::begin_rename);
    }
    panel = mentions::links(panel.child(title), &task.mentioned, accent);
    if task.reminder_ms.is_some()
        && !s.editing()
        && (s.list == List::Reminders || (s.list == List::Next && s.org.project().is_none()))
    {
        panel = panel.child(reminders::actions(task, accent));
    }
    if let Some(reason) = activity::reason(s, task, t, accent) {
        panel = panel.child(reason);
    }
    if task.completed_ms.is_some() {
        if let Some(stamp) = expiry(s, task) {
            panel = panel.child(
                text(format!(
                    "Automatic deletion · {stamp}. Linked notes and results will also be deleted."
                ))
                .key("completion-expiry")
                .wrap_anywhere()
                .font(type_::BODY)
                .color(t.text_secondary),
            );
        }
        panel = panel.child(
            text("✓   Completed")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    if s.journal.composer.is_some() {
        return panel.child(notes::compose(s, t, accent));
    }
    if s.pending && !s.journal.sending() && s.find.reviewing.is_none() {
        return panel.child(text("Saving…").font(type_::BODY).color(t.text_secondary));
    }

    if s.reminder.is_some() {
        return panel
            .child(organization::filing(s, task, t, accent).inert())
            .child(reminders::inspector(s, task, t, accent));
    }
    if let Some((_, destination)) = &s.org.confirmation {
        return organization::confirm(panel, s, task, destination, t, accent);
    }
    if s.org.picker.is_some() {
        return organization::destinations(panel, s, task, t, accent);
    }
    task_context(notes::history_scroll(panel), s, task, t, accent)
}

fn task_context(
    mut panel: El,
    s: &Home,
    task: &gtd_core::Task,
    t: tok::Theme,
    accent: Color,
) -> El {
    if let Some(saved) = &task.dropped {
        let mut status = saved.expires_local.as_ref().map_or_else(
            || "Dropped · Never expires".into(),
            |stamp| format!("Dropped · Deletes {stamp}"),
        );
        if saved.reminder.is_some() {
            status.push_str(". Restoring resumes the reminder.");
        }
        panel = panel.child(
            text(status)
                .key(format!("retention-{}", task.id))
                .wrap_anywhere()
                .font(type_::BODY)
                .color(t.text_secondary),
        );
    }
    let mut fields = organization::filing(s, task, t, accent);
    if s.task_view().projection(task).offers.schedule.is_some() {
        fields = fields.child(reminders::inspector(s, task, t, accent));
    }
    panel = panel.child(fields);
    if let Some(selected) = activity::selected(s, task, t) {
        panel = panel.child(selected);
    }
    notes::timeline(panel, s, task, t, accent)
}

const TASK_TITLE: rune::TextStyle = rune::TextStyle::new(20., 600.).lh(26.);

fn editor(mut panel: El, s: &Home, d: &super::home::Draft, t: tok::Theme, accent: Color) -> El {
    if let Some(title) = &d.edit.conflict {
        panel = panel.child(
            text(format!(
                "Current title is “{title}”. Cancel to keep it or replace it below."
            ))
            .color(t.text)
            .font(type_::BODY),
        );
    }
    let action = if d.edit.conflict.is_some() {
        "Replace"
    } else {
        "Save"
    };
    let input = text_input(&d.text, TASK_TITLE)
        .key("edit")
        .return_inserts_newline(false)
        .wrap_anywhere()
        .w_full()
        .label("Title")
        .placeholder("Task title", t.text_secondary)
        .color(t.text)
        .on_edit(|s: &mut Home| &mut s.draft.as_mut().unwrap().text)
        .on_input_change(|s: &mut Home, _| s.checkpoint_editors())
        .on_submit(|s: &mut Home, _| {
            if s.draft.as_ref().is_some_and(|d| d.edit.conflict.is_none()) {
                s.save_draft()
            }
        });
    panel = panel.child(
        col()
            .key("rename-editor")
            .modal(true, Home::cancel_rename)
            .gap(10.)
            .child(
                col()
                    .key("title-field")
                    .padding(6.)
                    .radius(7.)
                    .border(1., accent)
                    .child(rune::auto_grow(input, 2, 5)),
            )
            .child(mentions::suggestions(
                row().gap(4.),
                &s.people,
                &d.text,
                |s: &mut Home| &mut s.draft.as_mut().unwrap().text,
                "edit",
                accent,
                Home::checkpoint_editors,
            ))
            .child(
                row()
                    .justify_end()
                    .gap(8.)
                    .child(
                        button("discard", "Cancel", t.text_secondary, Color::TRANSPARENT)
                            .on_press(Home::cancel_rename),
                    )
                    .child(
                        button("confirm", action, Color::WHITE, accent).on_press(Home::save_draft),
                    ),
            ),
    );
    panel
}
