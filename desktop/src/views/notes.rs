mod conversations;
use super::*;
use gtd_core::NoteRecord;

// A tail gap alone disappears at the bottom of a scrollable history.
pub(super) fn history_scroll(panel: El) -> El {
    panel
        .on_near_top_if(f32::EPSILON, |s: &mut Home, top| {
            let changed = s.journal.above == top;
            s.journal.above = !top;
            changed
        })
        .on_scroll_tail_gap_if(0., |s: &mut Home, below| {
            let changed = s.journal.below != below;
            s.journal.below = below;
            changed
        })
}

pub(super) fn jump_to_newest(s: &Home, accent: Color) -> Option<El> {
    (s.journal.above || s.journal.below).then(|| {
        button(
            "jump-newest",
            "Jump to newest ↓",
            accent,
            Color::TRANSPARENT,
        )
        .px(4.)
        .on_press(|_: &mut Home, tx: &mut rune::Tx| tx.scroll_to_bottom_instant("details-scroll"))
    })
}

pub(super) fn converted(s: &Home, t: tok::Theme, accent: Color) -> El {
    let mut bar = row().gap(4.).center_y().px(10.).h(36.).child(
        text("Converted to note")
            .font(type_::LABEL)
            .color(t.text)
            .grow(1.),
    );
    if !s.journal.browsing {
        bar = bar.child(
            button("open-converted", "Open note", accent, Color::TRANSPARENT)
                .px(4.)
                .on_press(Home::open_converted),
        );
    }
    bar.child(
        button("undo-conversion", "Undo", accent, Color::TRANSPARENT)
            .px(4.)
            .on_press(Home::undo_conversion),
    )
    .child(
        button(
            "dismiss-conversion",
            "×",
            t.text_secondary,
            Color::TRANSPARENT,
        )
        .px(5.)
        .on_press(|s: &mut Home| s.journal.undo = None),
    )
}

pub(super) fn browse(s: &Home, t: tok::Theme, accent: Color, inspecting: bool) -> El {
    let mut page = col().key("notes-pane").grow(1.).min_w(0.).gap(8.);
    page = page.child(controls::toolbar(s, t, accent, true));
    if s.journal.undo.is_some() {
        page = page.child(converted(s, t, accent))
    }
    if let Some(id) = s.journal.project.as_ref()
        && let Some((name, _)) = s.project_label(id)
    {
        let back = id.clone();
        let project = id.clone();
        let mut line = row()
            .center_y()
            .px(12.)
            .gap(6.)
            .child(
                button("back-project", "‹ Tasks", accent, Color::TRANSPARENT)
                    .px(4.)
                    .on_press(move |s: &mut Home| s.choose_place(Location::Project(back.clone()))),
            )
            .child(
                text(name)
                    .min_w(0.)
                    .grow(1.)
                    .truncate()
                    .font(type_::LABEL)
                    .color(t.text),
            );
        if s.org.projects.iter().any(|p| p.id == *id) && !s.editing() {
            line = line.child(
                button("add-project-note", "Add update", accent, Color::TRANSPARENT)
                    .px(4.)
                    .help("Add a note directly to this project")
                    .on_press(move |s: &mut Home, tx: &mut rune::Tx| {
                        s.open_project_thread(project.clone(), tx);
                    }),
            );
        }
        page = page.child(line);
    }
    if let Some(message) = s.status {
        page = page.child(text(message).font(type_::BODY).color(t.text_secondary));
    }
    let (groups, unseen) = s.conversations();
    if !inspecting {
        page = page.child(conversations::tabs(s, t, accent, unseen));
    }
    let mut list = col()
        .key("records")
        .on_press(Home::close)
        .px(12.)
        .gap(8.)
        .grow(1.)
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec::default());
    if groups.is_empty() {
        let message = if s.journal.unseen_only {
            "No unseen conversations"
        } else if s.journal.project.is_some() && !s.settings().active() {
            "Write in the project conversation or use + for a separate note."
        } else if !s.settings().active() {
            "Add a note here or from a task."
        } else {
            "No matching notes"
        };
        list = list.child(
            col()
                .center()
                .gap(12.)
                .pt(60.)
                .child(rune::icon(&icons::NOTES, 32.).color(t.text_secondary))
                .child(
                    text(message)
                        .wrap_anywhere()
                        .font(type_::BODY)
                        .color(t.text_secondary),
                ),
        );
        list = search::expand(list, s, accent);
    } else if inspecting {
        list = list.child(note_rows(s.entry_groups(), t, accent));
    } else {
        let count = groups.len();
        let label = if count == 1 {
            "conversation"
        } else {
            "conversations"
        };
        let order = s.settings().order;
        let sort = controls::note_order_label(order.by);
        let arrow = if order.descending { "↓" } else { "↑" };
        list = list.child(conversations::rows(groups, s, t, accent));
        return page.child(list).child(
            row()
                .center()
                .h(38.)
                .border_sides([1., 0., 0., 0.], t.separator)
                .child(
                    text(format!("{count} {label} · {sort} {arrow}"))
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                ),
        );
    }
    page.child(list)
}

fn note_rows(groups: Vec<Vec<&NoteRecord>>, t: tok::Theme, accent: Color) -> El {
    const ESTIMATED_HEIGHT: f32 = 96.;
    let mut rows = Vec::new();
    for group in groups {
        rows.push((group[0].id.clone(), true));
        rows.extend(group.into_iter().map(|note| (note.id.clone(), false)));
    }
    let keys = std::rc::Rc::new(rows);
    let entries = keys.clone();
    col()
        .key("note-rows")
        .gap(4.)
        .growth(Default::default())
        .virtual_rows(
            keys.len(),
            ESTIMATED_HEIGHT,
            move |_: &Home, i| {
                let (id, heading) = &keys[i];
                let prefix = if *heading { "heading" } else { "card" };
                format!("{prefix}-{id}").into()
            },
            move |s: &Home, i| {
                let (id, heading) = &entries[i];
                let note = &s.journal.records[s.index.notes[id]];
                if *heading {
                    note_heading(s, note, i == 0, t, accent)
                } else {
                    note_card(s, note, t, accent)
                }
            },
        )
}

fn note_heading(s: &Home, note: &NoteRecord, first: bool, t: tok::Theme, accent: Color) -> El {
    let mut heading = row().center_y().gap(8.).px(12.).pt(8.).pb(2.);
    let title_style = rune::TextStyle::new(15., 600.);
    if let (Some(title), Some(id)) = (&note.task_title, &note.task_id) {
        let key = id.clone();
        heading = heading.child(
            row()
                .key(format!("parent-{}", note.id))
                .role("button")
                .label(format!("Open task {title}"))
                .help("Open linked task")
                .focusable(true)
                .center_y()
                .gap(7.)
                .min_w(0.)
                .shrink()
                .radius(5.)
                .hover(t.hover)
                .child(rune::icon(&icons::OPEN_TASK, 16.).color(accent))
                .child(
                    text(title)
                        .wrap_anywhere()
                        .min_w(0.)
                        .shrink()
                        .font(title_style)
                        .color(t.text),
                )
                .on_press(move |s: &mut Home, tx: &mut rune::Tx| s.open_parent(&key, tx)),
        );
        if let Some(name) = visible_area_name(s, &note.area_id) {
            heading = heading.child(el().grow(1.)).child(heading_area(
                name,
                &format!("area-label-note-{}", note.id),
                t,
            ));
        }
    } else {
        heading = heading
            .child(rune::icon(&icons::NOTES, 16.).color(accent))
            .child(text(s.subject_name(note)).font(title_style).color(t.text));
    }
    if first {
        return heading;
    }
    col()
        .gap(4.)
        .pt(6.)
        .child(col().px(12.).child(el().h(1.).fill(t.separator)))
        .child(heading)
}

fn note_card(s: &Home, note: &NoteRecord, t: tok::Theme, accent: Color) -> El {
    let note_key = note.id.clone();
    let card = row()
        .center_y()
        .key(format!("card-{}", note.id))
        .on_press(move |s: &mut Home, tx: &mut rune::Tx| s.open_note(&note_key, tx))
        .pl(35.)
        .pr(12.)
        .py(10.)
        .radius(8.);
    let preview = bulk::shortcuts(record(s, note, t, None), &note.id);
    bulk::selectable(card, &note.id, s, t, accent).child(preview.grow(1.).min_w(0.))
}

pub(super) fn project_inspector(
    s: &Home,
    project: &gtd_core::Project,
    t: tok::Theme,
    accent: Color,
    width: f32,
    reduced_motion: bool,
) -> El {
    if s.journal.selected.is_some() && (s.note_detail().is_some() || s.journal.composer.is_some()) {
        return inspector(s, t, accent, width, reduced_motion);
    }
    let subject = gtd_core::NoteSubject::Project(project.id.clone());
    let entries = s
        .journal
        .records
        .iter()
        .filter(|n| n.subject == subject && !n.title_only);
    let count = entries.clone().count();
    let header = row()
        .center_y()
        .h(56.)
        .px(INSPECTOR_INSET)
        .gap(5.)
        .border_sides([0., 0., 1., 0.], t.separator)
        .child(
            jump_to_newest(s, accent)
                .unwrap_or_else(|| text("Project").font(type_::LABEL).color(t.text_secondary)),
        )
        .child(el().grow(1.))
        .child(
            controls::tool(
                "project-actions",
                "Project actions",
                &controls::MORE,
                false,
                t,
                accent,
            )
            .on_press(|s: &mut Home| s.controls.menu = Some(crate::controls::Menu::Project)),
        )
        .child(
            button("close-project-inspector", "×", accent, Color::TRANSPARENT)
                .label("Close project inspector")
                .px(8.)
                .on_press(Home::toggle_inspector),
        );
    let area = s
        .org
        .areas
        .iter()
        .find(|a| Some(&a.id) == project.area_id.as_ref())
        .map_or("No area", |a| a.name.as_str());
    let body = col()
        .key("details-scroll")
        .grow(1.)
        .min_h(0.)
        .shrink()
        .px(INSPECTOR_INSET)
        .py(18.)
        .gap(14.)
        .scroll(ScrollSpec::default())
        .child(
            row()
                .key("rename-project")
                .role("button")
                .label("Rename project")
                .focusable(true)
                .center_y()
                .gap(8.)
                .hover(t.hover)
                .child(
                    text(&project.name)
                        .min_w(0.)
                        .grow(1.)
                        .wrap_anywhere()
                        .font(TASK_TITLE)
                        .color(t.text),
                )
                .child(icons::glyph(&icons::RENAME, t.text_secondary))
                .on_press(|s: &mut Home, tx: &mut rune::Tx| s.change_project(true, tx)),
        )
        .child(
            text(format!(
                "{area} · {} open task{}",
                project.count,
                if project.count == 1 { "" } else { "s" }
            ))
            .font(type_::LABEL)
            .color(t.text_secondary)
            .wrap_anywhere(),
        )
        .child(project_fields(s, project, area, t, accent));
    let body = history(
        body,
        s,
        thread_heading(s, None, count, t, accent),
        entries,
        None,
        t,
        accent,
    );
    inspector_panel(col().key("project-details"), reduced_motion)
        .w(width)
        .h_full()
        .fill(t.bg)
        .child(header)
        .child(history_scroll(body))
        .child(
            thread_composer(s, &subject, None, t, accent)
                .border_sides([1., 0., 0., 0.], t.separator),
        )
}

fn project_fields(s: &Home, p: &gtd_core::Project, area: &str, t: tok::Theme, accent: Color) -> El {
    let expanded = s.org.inspector_expanded;
    let mut fields = col().fill(t.card).radius(10.).px(10.).child(
        row()
            .key("project-fields")
            .role("button")
            .label("Details")
            .focusable(true)
            .h(40.)
            .center_y()
            .hover(t.hover)
            .child(text("Details").font(type_::BODY).color(t.text).grow(1.))
            .child(icons::glyph(
                if expanded {
                    &icons::DOWN
                } else {
                    &icons::RIGHT
                },
                t.text_secondary,
            ))
            .on_press(|s: &mut Home| {
                s.org.inspector_expanded = !s.org.inspector_expanded;
                s.org.choosing_project_area = false;
            }),
    );
    if !expanded {
        return fields;
    }
    let field = |key: &str, name: &str, value: &str, glyph| {
        row()
            .key(key)
            .role("button")
            .label(format!("{name}, {value}"))
            .focusable(true)
            .h(40.)
            .gap(5.)
            .center_y()
            .hover(t.hover)
            .border_sides([1., 0., 0., 0.], t.separator)
            .child(rune::icon(glyph, 14.).color(t.text_secondary))
            .child(text(name).font(type_::LABEL).color(t.text))
            .child(el().grow(1.))
            .child(
                text(value)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .font(type_::LABEL)
                    .color(accent)
                    .help(value),
            )
    };
    fields = fields.child(
        field("project-area", "Area", area, &icons::GRID)
            .on_press(|s: &mut Home| s.org.choosing_project_area = !s.org.choosing_project_area),
    );
    if s.org.choosing_project_area {
        for choice in std::iter::once(None).chain(s.org.areas.iter().map(Some)) {
            let destination = choice.map(|a| a.id.clone());
            let project = p.id.clone();
            fields = fields.child(
                button(
                    &format!("project-area-{}", choice.map_or("none", |a| &a.id)),
                    choice.map_or("No area", |a| &a.name),
                    accent,
                    Color::TRANSPARENT,
                )
                .on_press(move |s: &mut Home| {
                    if !s.pending {
                        s.org.choosing_project_area = false;
                        s.drop_project(project.clone(), destination.clone());
                    }
                }),
            );
        }
    }
    fields
        .child(
            field(
                "assign-project",
                "Default assignee",
                p.assignment.as_deref().unwrap_or("Unassigned"),
                &icons::ASSIGN,
            )
            .on_press(|s: &mut Home, tx: &mut rune::Tx| s.change_project(false, tx)),
        )
        .child(
            button(
                "complete-project",
                "Complete project",
                if p.count == 0 {
                    accent
                } else {
                    t.text_secondary
                },
                Color::TRANSPARENT,
            )
            .on_press(Home::complete_project),
        )
}

pub(super) fn task_composer(s: &Home, task: &gtd_core::Task, t: tok::Theme, accent: Color) -> El {
    thread_composer(
        s,
        &gtd_core::NoteSubject::Task(task.id.clone()),
        Some(&task.id),
        t,
        accent,
    )
}

fn thread_composer(
    s: &Home,
    subject: &gtd_core::NoteSubject,
    review: Option<&String>,
    t: tok::Theme,
    accent: Color,
) -> El {
    let draft = s.journal.thread_draft(subject);
    let empty = rune::TextEdit::new("");
    let body = draft.map_or(&empty, |d| &d.body);
    let ready = !body.text.trim().is_empty();
    let input = text_input(body, type_::BODY)
        .key("task-note")
        .label("Add a note")
        .placeholder(
            if matches!(subject, gtd_core::NoteSubject::Project(_)) {
                "Add a project note…"
            } else {
                "Add a note…"
            },
            t.text_secondary,
        )
        .color(t.text)
        .wrap_anywhere()
        .w_full()
        .on_edit(Home::task_note_input)
        .on_input_change(|s: &mut Home, _| s.checkpoint_editors())
        .on_submit(Home::send_task_note);
    let mut send = row()
        .key("send-note")
        .role("button")
        .label("Add note")
        .help("Add note  ↵")
        .size(30., 30.)
        .radius(15.)
        .center()
        .fill(if ready { accent } else { t.text.alpha(0.12) })
        .child(rune::icon(&icons::NEXT, 18.).color(if ready {
            Color::WHITE
        } else {
            t.text_secondary
        }));
    if ready {
        send = send.focusable(true).on_press(Home::send_task_note);
    }
    let field = row()
        .key("note-field")
        .center_y()
        .gap(8.)
        .pl(12.)
        .pr(8.)
        .py(8.)
        .radius(12.)
        .fill(t.card)
        .border(1., if ready { accent } else { t.text.alpha(0.22) })
        .child(col().grow(1.).min_w(0.).child(rune::auto_grow(input, 1, 5)))
        .child(send);
    let hint = if s.journal.sending() {
        "Saving…"
    } else {
        "↵  Add note      ⇧↵  New line"
    };
    let mut composer = col()
        .key("task-composer")
        .px(INSPECTOR_INSET)
        .pt(6.)
        .pb(12.)
        .gap(8.);
    if let Some(bar) = review.and_then(|id| activity::review_bar(s, id, accent)) {
        composer = composer.child(bar);
    }
    composer
        .child(mentions::suggestions(
            row().gap(4.),
            &s.people,
            body,
            Home::task_note_input,
            "task-note",
            accent,
            Home::checkpoint_editors,
        ))
        .child(field)
        .child(
            row().center().child(
                text(draft.and_then(|d| d.error).unwrap_or(hint))
                    .key("note-hint")
                    .wrap_anywhere()
                    .font(rune::TextStyle::new(12., 400.))
                    .color(t.text_secondary),
            ),
        )
}

pub(super) fn timeline(
    panel: El,
    s: &Home,
    task: &gtd_core::Task,
    t: tok::Theme,
    accent: Color,
) -> El {
    let entries = s
        .journal
        .records
        .iter()
        .filter(|n| n.task_id.as_ref() == Some(&task.id));
    history(
        panel,
        s,
        thread_heading(s, Some(task), task.note_count, t, accent),
        entries,
        Some(&task.id),
        t,
        accent,
    )
}

fn thread_heading(
    s: &Home,
    task: Option<&gtd_core::Task>,
    count: usize,
    t: tok::Theme,
    accent: Color,
) -> El {
    let label = gtd_core::task_view::task_note_count_label(count);
    let mut heading = row()
        .center_y()
        .gap(8.)
        .flex_wrap()
        .child(text(label).font(type_::LABEL).color(t.text_secondary))
        .child(el().grow(1.));
    if s.journal.browsing {
        heading = heading.child(
            button("copy-conversation", "Copy ⌄", accent, Color::TRANSPARENT)
                .px(4.)
                .on_press(|s: &mut Home| {
                    s.journal.picked = None;
                    s.controls.menu = Some(crate::controls::Menu::CopyConversation)
                }),
        );
    }
    if let Some(task) = task {
        heading = heading.child(activity::history(task, accent));
    }
    col()
        .key("note-thread")
        .gap(if s.journal.browsing { 3. } else { 0. })
        .child(heading)
}

fn history<'a>(
    panel: El,
    s: &'a Home,
    mut rows: El,
    entries: impl Iterator<Item = &'a NoteRecord>,
    review: Option<&String>,
    t: tok::Theme,
    accent: Color,
) -> El {
    let mut items = std::collections::BTreeMap::new();
    for note in entries {
        items.insert(note.sequence, (Some(note), None));
    }
    for event in review
        .and_then(|id| s.data.unseen.get(id))
        .into_iter()
        .flatten()
    {
        items.entry(event.sequence).or_default().1 = Some(event);
    }
    let mut previous_day = None;
    for (sequence, (note, event)) in items {
        let (stamp, content) = match (note, event) {
            (Some(note), _) => (
                &note.local_time,
                record_in_thread(s, note, t, event.map(|e| (e, accent)), s.journal.browsing),
            ),
            (None, Some(event)) => (&event.local_time, activity::update_row(event, t, accent)),
            (None, None) => unreachable!(),
        };
        if s.journal.browsing {
            let day = &stamp[..10];
            if previous_day != Some(day) {
                let line = || el().h(1.).grow(1.).fill(t.separator);
                rows = rows.child(
                    row()
                        .center_y()
                        .gap(10.)
                        .py(10.)
                        .child(line())
                        .child(
                            text(day_label(s, day))
                                .font(type_::LABEL)
                                .color(t.text_secondary),
                        )
                        .child(line()),
                );
                previous_day = Some(day);
            }
        }
        let mut item = col()
            .key(format!("thread-{sequence}"))
            .px(8.)
            .py(12.)
            .border_sides(
                [if s.journal.browsing { 0. } else { 1. }, 0., 0., 0.],
                t.separator,
            );
        if event.is_some() {
            item = item.fill(accent.alpha(0.07));
            if s.journal.browsing {
                item = item.radius(8.);
            }
        }
        let content = if s.journal.browsing
            && let Some(note) = note
        {
            bulk::shortcuts(content, &note.id)
        } else {
            content
        };
        rows = rows.child(item.child(content));
    }
    panel.child(rows)
}

fn in_conversation(s: &Home, note: &NoteRecord) -> bool {
    s.journal.browsing
        && s.current_subject().as_ref() == Some(&note.subject)
        && s.selection.ids.is_empty()
        && s.journal.composer.is_none()
}

fn record(
    s: &Home,
    note: &NoteRecord,
    t: tok::Theme,
    unseen: Option<(&gtd_core::Activity, Color)>,
) -> El {
    record_in_thread(s, note, t, unseen, in_conversation(s, note))
}

fn record_in_thread(
    s: &Home,
    note: &NoteRecord,
    t: tok::Theme,
    unseen: Option<(&gtd_core::Activity, Color)>,
    thread: bool,
) -> El {
    let key = note.id.clone();
    let body = row()
        .key(format!("note-{}", note.id))
        .role("button")
        .label("Open note")
        .focusable(true)
        .on_press(move |s: &mut Home, tx: &mut rune::Tx| s.open_note(&key, tx));
    let preview = note_text(note, t).key(format!("entry-text-{}", note.id));
    let preview = if thread {
        preview
    } else {
        preview.max_lines(3)
    };
    let mut byline = metadata(s, note, t, &note.id);
    let content = col().gap(6.).min_w(0.).grow(1.);
    if s.journal.browsing && !thread {
        return body.child(content.child(preview).child(byline));
    }
    let author = note
        .author_handle
        .as_deref()
        .unwrap_or_else(|| author_name(&note.actor));
    let initial = author.chars().take(1).collect::<String>().to_uppercase();
    let color = if note.actor == "local-owner" {
        t.text_secondary
    } else {
        Color::srgb(if t.card == Color::WHITE {
            0x7451a0
        } else {
            0xc5a4ee
        })
    };
    let mut avatar = row()
        .size(26., 26.)
        .radius(13.)
        .center()
        .fill(color.alpha(0.16))
        .child(text(initial).font(type_::LABEL).color(color));
    if let Some((event, accent)) = unseen {
        avatar = avatar.child(
            el().absolute(19., 0.)
                .size(9., 9.)
                .radius(5.)
                .fill(accent)
                .border(1., t.bg),
        );
        byline = byline
            .child(el().grow(1.))
            .child(activity::mark_one(event, accent));
    }
    body.gap(10.)
        .child(avatar)
        .child(content.child(byline).child(preview))
}

fn note_text(note: &NoteRecord, t: tok::Theme) -> El {
    text(note.body.clone())
        .font(rune::TextStyle::new(14., 400.).lh(20.))
        .color(t.text)
        .w_full()
        .wrap_anywhere()
}

fn author_label(note: &NoteRecord) -> String {
    note.author_handle
        .as_ref()
        .map(|h| format!("@{h}"))
        .unwrap_or_else(|| author_name(&note.actor).into())
}

fn day_label(s: &Home, day: &str) -> String {
    if day == s.today {
        "Today".to_owned()
    } else if day == s.yesterday {
        "Yesterday".to_owned()
    } else {
        search::short_date(day, &s.today)
    }
}

fn metadata(s: &Home, note: &NoteRecord, t: tok::Theme, key: &str) -> El {
    let author = author_label(note);
    let (day, time) = note.local_time.split_once(' ').unwrap();
    let stamp = if key == note.id && (day == s.today || in_conversation(s, note)) {
        time.trim_start().to_owned()
    } else {
        format!("{} at {}", day_label(s, day), time.trim_start())
    };
    let mut line = row()
        .key(format!("metadata-{key}"))
        .center_y()
        .flex_wrap()
        .gap(8.)
        .child(
            text(format!("{author}  ·  {stamp}"))
                .key(format!("author-{key}"))
                .wrap_anywhere()
                .font(rune::TextStyle::new(12., 400.).features("'tnum' 1"))
                .color(t.text_secondary),
        );
    if note.revision > 1 {
        line = line.child(text("Edited").font(type_::LABEL).color(t.text_secondary));
    }
    if note.completion {
        let green = Color::srgb(if t.card == Color::WHITE {
            0x18764e
        } else {
            0x51c997
        });
        line = line.child(
            row()
                .key(format!("result-{key}"))
                .center_y()
                .gap(4.)
                .child(rune::icon(&icons::COMPLETE, 14.).color(green))
                .child(
                    text("Completion result")
                        .font(rune::TextStyle::new(11.5, 550.))
                        .color(green),
                ),
        );
    }
    line
}

fn note_project(s: &Home, task: &gtd_core::Task) -> Option<String> {
    let project = Location::Project(task.project_id.clone()?);
    if s.org.focus.is_some() {
        return s.org.name(&project).map(str::to_owned);
    }
    Some(s.org.path(&project))
}

fn reader_actions(s: &Home, t: tok::Theme, accent: Color) -> El {
    let back = if s.journal.browsing {
        "Close"
    } else {
        "‹ Task"
    };
    row()
        .key("note-actions")
        .h(56.)
        .px(12.)
        .border_sides([0., 0., 1., 0.], t.separator)
        .center_y()
        .child(
            button("close-note", back, t.text_secondary, Color::TRANSPARENT)
                .on_press(Home::close_note),
        )
        .child(el().grow(1.))
        .child(
            button("copy-note", "Copy", accent, Color::TRANSPARENT)
                .px(8.)
                .label("Copy note text")
                .help("Copy the full note to the clipboard")
                .on_press(|s: &mut Home, tx: &mut rune::Tx| {
                    s.copy_selection(gtd_core::copy::Format::Plain, false, tx);
                }),
        )
        .child(button("edit-note", "Edit", accent, Color::TRANSPARENT).on_press(Home::edit_note))
        .child(
            task_actions::trash("trash-note", "Delete note", t).on_press(Home::preview_delete_note),
        )
}

fn task_fact(key: &str, icon: &'static rune::Icon, value: String, t: tok::Theme) -> El {
    row()
        .key(key)
        .center_y()
        .gap(7.)
        .child(rune::icon(icon, 16.).color(t.text_secondary))
        .child(
            text(value)
                .font(type_::BODY)
                .color(t.text_secondary)
                .grow(1.)
                .min_w(0.)
                .wrap_anywhere(),
        )
}

fn linked_task(s: &Home, task: &gtd_core::Task, t: tok::Theme, accent: Color) -> El {
    let id = task.id.clone();
    let (symbol, status) = if let Some(date) = &task.completed_local {
        (&icons::COMPLETE, format!("Completed · {date}"))
    } else if task.dropped.is_some() {
        (&icons::DROPPED, "Dropped".to_owned())
    } else if task.next {
        (&icons::NEXT, "Next".to_owned())
    } else if task.maybe_later {
        (&icons::LATER, "Maybe Later".to_owned())
    } else {
        (&icons::ALL, "Active".to_owned())
    };
    let mut card = col()
        .key("linked-task")
        .gap(9.)
        .padding(13.)
        .radius(10.)
        .fill(t.card)
        .border(1., t.separator)
        .child(
            row()
                .center_y()
                .gap(6.)
                .child(
                    text("Linked task")
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .grow(1.),
                )
                .child(
                    button("note-parent", "Open task", accent, Color::TRANSPARENT)
                        .px(4.)
                        .h(24.)
                        .gap(4.)
                        .child(rune::icon(&icons::OPEN_TASK, 14.).color(accent))
                        .label(format!("Open task {}", task.title))
                        .on_press(move |s: &mut Home, tx: &mut rune::Tx| s.open_parent(&id, tx)),
                ),
        )
        .child(
            text(&task.title)
                .font(rune::TextStyle::new(16., 600.))
                .color(t.text)
                .w_full()
                .wrap_anywhere(),
        )
        .child(task_fact("note-task-status", symbol, status, t));
    if let Some(project) = note_project(s, task) {
        card = card.child(task_fact("note-project", &icons::FOLDER, project, t));
    } else if let Some(area) = area_caption(s, &task.area_id, "reader", t) {
        card = card.child(area);
    }
    if let Some(name) = &task.assigned_to {
        card = card.child(task_fact(
            "note-assignment",
            &icons::ASSIGN,
            name.clone(),
            t,
        ));
    }
    if let Some(stamp) = expiry(s, task) {
        card = card.child(task_fact(
            "note-expiry",
            &icons::LATER,
            format!("This note and its task are scheduled for deletion on {stamp}."),
            t,
        ));
    }
    if let Some(stamp) = &task.reminder_local {
        card = card.child(task_fact("note-reminder", &icons::BELL, stamp.clone(), t));
    }
    card
}

fn related_notes(s: &Home, note: &NoteRecord, t: tok::Theme) -> Option<El> {
    let settings = s.settings();
    let needle = settings.needle();
    const RELATED_LIMIT: usize = 3;
    let mut others = s
        .focused_notes()
        .filter(|n| {
            n.subject == note.subject
                && !n.title_only
                && n.id != note.id
                && (!s.journal.browsing || s.matches_note(n, &needle))
        })
        .peekable();
    others.peek()?;
    let mut list = col().gap(4.).child(
        text(if note.task_id.is_some() {
            "Other notes on this task"
        } else {
            "Other entries in this conversation"
        })
        .font(type_::LABEL)
        .color(t.text_secondary),
    );
    for other in others.take(RELATED_LIMIT) {
        let id = other.id.clone();
        list = list.child(
            row()
                .key(format!("related-{id}"))
                .role("button")
                .focusable(true)
                .label(format!("Open note from {}", other.local_time))
                .center_y()
                .gap(6.)
                .py(8.)
                .radius(6.)
                .hover(t.hover)
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(5.)
                        .child(
                            text(&other.body)
                                .font(type_::BODY)
                                .color(t.text)
                                .w_full()
                                .wrap_anywhere()
                                .max_lines(2),
                        )
                        .child(metadata(s, other, t, &format!("related-{id}"))),
                )
                .child(rune::icon(&icons::RIGHT, 14.).color(t.text_secondary))
                .on_press(move |s: &mut Home, tx: &mut rune::Tx| s.open_note(&id, tx)),
        );
    }
    Some(list)
}

fn reader(s: &Home, t: tok::Theme, accent: Color) -> El {
    let note = s.note_detail().unwrap();
    let mut body = col().key("note-detail-scroll").gap(14.);
    let task = note.task_id.as_deref().and_then(|id| s.task_by_id(id));
    if let Some(task) = task {
        body = body.child(linked_task(s, task, t, accent));
    } else {
        body = body.child(
            text(s.subject_name(note))
                .wrap_anywhere()
                .font(TASK_TITLE)
                .color(t.text),
        );
    }
    body = body.child(
        col()
            .gap(8.)
            .child(metadata(s, note, t, "reader"))
            .child(note_text(note, t).key("note-full-text")),
    );
    body = mentions::links(body, &note.mentioned, accent);
    for source in &note.sources {
        body = body.child(
            row()
                .gap(6.)
                .child(text("↗").font(type_::BODY).color(t.text_secondary))
                .child(
                    text(source.clone())
                        .grow(1.)
                        .min_w(0.)
                        .font(type_::BODY)
                        .color(t.text_secondary)
                        .wrap_anywhere(),
                ),
        );
    }
    if let Some(related) = related_notes(s, note, t) {
        body = body.child(el().h(1.).fill(t.separator)).child(related);
    }
    body
}

pub(super) fn inspector(
    s: &Home,
    t: tok::Theme,
    accent: Color,
    width: f32,
    reduced_motion: bool,
) -> El {
    let mut panel = inspector_panel(col().key("note-inspector"), reduced_motion)
        .w(width)
        .h_full()
        .fill(t.bg)
        .border_sides([0., 0., 0., 1.], t.separator);
    let content = if s.journal.composer.is_some() {
        compose(s, t, accent)
    } else {
        panel = panel.child(reader_actions(s, t, accent));
        reader(s, t, accent)
    };
    panel.child(
        content
            .padding(20.)
            .scroll(ScrollSpec::default())
            .grow(1.)
            .min_h(0.)
            .shrink(),
    )
}

pub(super) fn conversation(
    s: &Home,
    subject: &gtd_core::NoteSubject,
    t: tok::Theme,
    accent: Color,
    width: f32,
    compact: bool,
) -> El {
    let entries: Vec<_> = s
        .focused_notes()
        .filter(|n| &n.subject == subject)
        .collect();
    let first = entries.last().copied();
    let (title, project, area) = match (subject, first) {
        (gtd_core::NoteSubject::Project(id), _) => {
            let Some((name, _)) = s.project_label(id) else {
                return el();
            };
            (name, Some(id), None)
        }
        (_, Some(n)) => (
            n.subject_title
                .as_deref()
                .or_else(|| n.body.lines().next())
                .unwrap_or("Note"),
            n.project_id.as_ref(),
            n.area_id.as_ref(),
        ),
        _ => return el(),
    };
    let review = first.and_then(|n| n.review_task_id.as_ref());
    let task = first
        .and_then(|n| n.task_id.as_deref())
        .and_then(|id| s.task_by_id(id));
    let writable = if let Some(task) = task {
        task.dropped.is_none()
    } else {
        project.is_none_or(|id| s.org.projects.iter().any(|p| &p.id == id))
    };
    let mut header = row()
        .h(56.)
        .px(14.)
        .gap(6.)
        .center_y()
        .border_sides([0., 0., 1., 0.], t.separator);
    if compact {
        header = header.child(
            button("back-conversations", "‹ Notes", accent, Color::TRANSPARENT)
                .px(4.)
                .on_press(|s: &mut Home| s.journal.conversation_open = false),
        );
    } else {
        let location = project
            .cloned()
            .map(Location::Project)
            .or_else(|| area.cloned().map(Location::Area))
            .unwrap_or_default();
        header = header.child(
            text(
                task.map(|task| note_project(s, task).unwrap_or_else(|| "Task notes".into()))
                    .unwrap_or_else(|| s.org.path(&location)),
            )
            .min_w(0.)
            .truncate()
            .shrink()
            .font(type_::LABEL)
            .color(t.text_secondary),
        );
    }
    header = header.child(el().grow(1.));
    if let gtd_core::NoteSubject::Project(id) = subject {
        let project = id.clone();
        header = header.child(
            button(
                "open-conversation-project",
                "Open project",
                accent,
                Color::TRANSPARENT,
            )
            .px(6.)
            .on_press(move |s: &mut Home| s.choose_place(Location::Project(project.clone()))),
        );
    }
    let preview = matches!(subject,gtd_core::NoteSubject::Independent(key) if s.journal.conversion_preview.as_ref()==Some(key))
        && writable;
    if let gtd_core::NoteSubject::Independent(key) = subject
        && writable
        && !preview
    {
        let key = key.clone();
        header = header.child(
            button(
                "convert-task",
                "Convert to Task",
                accent,
                Color::TRANSPARENT,
            )
            .px(4.)
            .on_press(move |s: &mut Home, tx: &mut rune::Tx| {
                s.journal.conversion_preview = Some(key.clone());
                tx.scroll_to_y("details-scroll", 0.);
            }),
        );
    }
    if let Some(jump) = jump_to_newest(s, accent) {
        header = header.child(jump);
    }
    if let Some(task) = task {
        let id = task.id.clone();
        header = header.child(
            button(
                "open-conversation-task",
                "Open task",
                accent,
                Color::TRANSPARENT,
            )
            .px(6.)
            .gap(6.)
            .child(rune::icon(&icons::OPEN_TASK, 15.))
            .on_press(move |s: &mut Home, tx: &mut rune::Tx| s.open_parent(&id, tx)),
        );
    }
    let content = col()
        .key("details-scroll")
        .grow(1.)
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec::default())
        .px(INSPECTOR_INSET)
        .py(16.)
        .gap(10.)
        .child(text(title).font(TASK_TITLE).color(t.text).wrap_anywhere());
    let mut content = content;
    if s.journal.outside_results.as_ref() == Some(subject)
        && (s.settings().active() || s.journal.unseen_only)
    {
        content = content.child(
            text("Outside the current filters")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    if preview && let gtd_core::NoteSubject::Independent(key) = subject {
        let key = key.clone();
        let project_info = project.and_then(|id| s.org.projects.iter().find(|p| &p.id == id));
        let inherited = project_info
            .and_then(|p| p.assignment.as_deref())
            .or_else(|| {
                let id = project_info.and_then(|p| p.area_id.as_ref()).or(area)?;
                s.org
                    .areas
                    .iter()
                    .find(|a| &a.id == id)?
                    .assignment
                    .as_deref()
            })
            .filter(|v| !v.is_empty());
        let assignment = inherited.map_or_else(
            || "Unassigned".to_owned(),
            |name| format!("Inherits assignment to {name}"),
        );
        let visibility = if let Some(p) = project_info {
            format!(
                "Anyone with access to {} will be able to read this task and its entire note history.",
                p.name
            )
        } else {
            "The new task will keep all entries in their current location.".to_owned()
        };
        content = content.child(
            col()
                .key("conversion-preview")
                .padding(12.)
                .gap(8.)
                .radius(8.)
                .fill(t.card)
                .child(
                    text(assignment)
                        .font(type_::BODY)
                        .color(t.text)
                        .wrap_anywhere(),
                )
                .child(
                    text(visibility)
                        .font(type_::BODY)
                        .color(t.text_secondary)
                        .wrap_anywhere(),
                )
                .child(
                    row()
                        .gap(12.)
                        .child(
                            button(
                                "confirm-convert-task",
                                "Convert to Task",
                                accent,
                                Color::TRANSPARENT,
                            )
                            .on_press(move |s: &mut Home| {
                                s.convert(gtd_core::Conversion::task(
                                    crate::id(),
                                    key.clone(),
                                    &s.journal.records,
                                ));
                            }),
                        )
                        .child(
                            button(
                                "cancel-convert-task",
                                "Cancel",
                                t.text_secondary,
                                Color::TRANSPARENT,
                            )
                            .on_press(|s: &mut Home| s.journal.conversion_preview = None),
                        ),
                ),
        );
    }
    let content = history(
        content,
        s,
        thread_heading(
            s,
            task,
            entries.iter().filter(|n| !n.title_only).count(),
            t,
            accent,
        ),
        entries.iter().copied().filter(|n| !n.title_only),
        review,
        t,
        accent,
    );
    let mut panel = col()
        .key("conversation")
        .w(width)
        .h_full()
        .fill(t.bg)
        .border_sides([0., 0., 0., 1.], t.separator)
        .child(header)
        .child(history_scroll(content));
    if writable {
        panel = panel.child(
            thread_composer(s, subject, review, t, accent)
                .border_sides([1., 0., 0., 0.], t.separator),
        );
    }
    panel
}

pub(super) fn compose(s: &Home, t: tok::Theme, accent: Color) -> El {
    let d = s.journal.composer.as_ref().unwrap();
    let title = if d.edit.correction.is_some() {
        "Edit note"
    } else {
        "New note"
    };
    let mut heading = row()
        .center_y()
        .child(text(title).font(type_::TITLE).color(t.text).grow(1.));
    if d.edit.correction.is_some() && d.edit.conflict.is_none() && !s.pending {
        heading = heading.child(
            task_actions::trash("trash-note", "Delete note", t).on_press(Home::preview_delete_note),
        );
    }
    let mut form = col().key("composer").gap(12.).child(heading);
    if s.pending {
        return form.child(text("Saving…").color(t.text));
    }
    if let Some(target) = &d.edit.target {
        use gtd_core::NoteTarget::*;
        let label = match target {
            Independent { location, .. } => {
                form = form.child(
                    text_input(&s.journal.title, type_::BODY)
                        .key("note-title")
                        .single_line()
                        .h(30.)
                        .color(t.text)
                        .placeholder("Title (optional)", t.text_secondary)
                        .on_edit(|s: &mut Home| &mut s.journal.title)
                        .on_input_change(|s: &mut Home, _| {
                            if let Some(Independent { title, .. }) =
                                &mut s.journal.composer.as_mut().unwrap().edit.target
                            {
                                *title = Some(s.journal.title.text.clone());
                            }
                            s.checkpoint_editors();
                        }),
                );
                s.org.path(location)
            }
            Project(id) => format!(
                "Project update · {}",
                s.org.path(&Location::Project(id.clone()))
            ),
            Reply(_) => "Add to conversation".to_owned(),
        };
        form = form.child(
            text(label)
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap_anywhere(),
        );
    }
    if let Some(current) = &d.edit.conflict {
        form = form.child(
            text(format!("Saved version — {current}"))
                .wrap_anywhere()
                .color(t.text)
                .font(type_::BODY),
        );
    }
    let body = text_input(&d.body, type_::BODY)
        .key("note-body")
        .label("Note text")
        .placeholder("Write a note or update…", t.text_secondary)
        .color(t.text)
        .return_inserts_newline(true)
        .h(if s.journal.browsing { 210. } else { 96. })
        .w_full()
        .on_edit(|s: &mut Home| &mut s.journal.composer.as_mut().unwrap().body)
        .on_input_change(|s: &mut Home, _| {
            s.journal.composer.as_mut().unwrap().error = None;
            s.checkpoint_editors();
        });
    form = form.child(
        col()
            .padding(10.)
            .fill(t.card)
            .radius(8.)
            .border(1., t.text.alpha(0.17))
            .child(body)
            .child(mentions::suggestions(
                row().gap(4.),
                &s.people,
                &d.body,
                |s: &mut Home| &mut s.journal.composer.as_mut().unwrap().body,
                "note-body",
                accent,
                Home::checkpoint_editors,
            )),
    );
    if let Some(message) = d.error {
        form = form.child(
            text(message)
                .wrap_anywhere()
                .key("note-error")
                .font(type_::BODY)
                .color(t.text),
        );
    }
    form.child(
        row()
            .gap(8.)
            .child(el().grow(1.))
            .child(
                button(
                    "cancel-note",
                    "Discard",
                    t.text_secondary,
                    Color::TRANSPARENT,
                )
                .on_press(Home::cancel_note),
            )
            .child(
                button(
                    "save-note",
                    if d.edit.conflict.is_some() {
                        "Replace"
                    } else {
                        "Save   ⌘↵"
                    },
                    Color::WHITE,
                    accent,
                )
                .on_press(Home::append),
            ),
    )
}
