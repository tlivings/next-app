use super::*;
use crate::controls::{Facet, Menu, View};
use gtd_core::SortMode;
use gtd_core::task_view::NoteSort;
use rune::{Icon, Tx, icon};

pub(super) static SEARCH: Icon = Icon {
    name: "search",
    view: 24.,
    body: r#"<circle cx="10" cy="10" r="7.5" fill="none" stroke="currentColor" stroke-width="2"/><path d="M16 16L22 22" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#,
};
pub(super) static MORE: Icon = Icon {
    name: "project-settings",
    view: 24.,
    body: r#"<circle cx="12" cy="12" r="10" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M7 12h.1M12 12h.1M17 12h.1" stroke="currentColor" stroke-width="2.8" stroke-linecap="round"/>"#,
};
static FILTER: Icon = Icon {
    name: "filters",
    view: 24.,
    body: r#"<path d="M3 5H12M16 5H21M3 12H6M10 12H21M3 19H14M18 19H21M12 3H16V7H12ZM6 10H10V14H6ZM14 17H18V21H14Z" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"/>"#,
};
static NOTE_SORT: Icon = Icon {
    name: "note-sort",
    view: 24.,
    body: r#"<path d="M7 20V4L3 8M7 4L11 8M17 4V20L13 16M17 20L21 16" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(super) fn actions(t: tok::Theme, accent: Color) -> El {
    tool("task-actions", "Task actions", &MORE, false, t, accent)
}

pub(super) fn tool(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    on: bool,
    t: tok::Theme,
    accent: Color,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(match key {
            "activity" => "Review task changes. A blue dot means there are unseen updates.  ⇧⌘A",
            "open" => "New task in this view  ⌘N",
            "new-note" => "New independent note  ⌘N",
            "task-actions" => "Show actions for this task",
            "search" if label == "Search everywhere" => "Search the entire library  ⇧⌘F",
            _ => label,
        })
        .press(accent.alpha(0.19))
        .hover_motion(SELECTION, FEEDBACK)
        .press_motion(SELECTION, FEEDBACK)
        .focusable(true)
        .size(30., 32.)
        .center()
        .radius(7.)
        .fill(if on {
            accent.alpha(0.11)
        } else {
            Color::TRANSPARENT
        })
        .hover(accent.alpha(0.12))
        .child(icon(glyph, 18.).color(if on { accent } else { t.text_secondary }))
}

pub(super) fn toolbar(s: &Home, t: tok::Theme, accent: Color, compact: bool) -> El {
    let view = s.view();
    let notes = view == View::Notes;
    let settings = s.settings();
    let (title, symbol) = match view {
        _ if s.review.active => ("Review", &icons::COMPASS),
        View::Notes => ("Notes", &icons::NOTES),
        View::History => ("Completed", &icons::COMPLETE),
        View::Dropped => ("Dropped", &icons::DROPPED),
        View::MaybeLater => ("Maybe Later", &icons::LATER),
        View::Next => ("Next", &icons::NEXT),
        View::Reminders => ("Reminders", &icons::BELL),
        View::All => ("All tasks", &icons::ALL),
        _ => (s.org.heading().unwrap_or("Project"), &icons::FOLDER),
    };
    let mut heading = row()
        .grow(1.)
        .min_w(0.)
        .center_y()
        .gap(7.)
        .child(icon(symbol, 16.).color(accent).shrink_by(0.))
        .child(
            text(title)
                .key("view-title")
                .min_w(0.)
                .shrink()
                .truncate()
                .font(rune::TextStyle::new(18., 600.))
                .color(t.text),
        );
    let area = s
        .org
        .project()
        .map(|p| &p.area_id)
        .or_else(|| s.org.completed_project().map(|p| &p.area_id));
    let inspecting =
        matches!(view, View::Project(_)) && (s.org.inspector_open || !s.selection.ids.is_empty());
    if let Some(name) = area.and_then(|id| visible_area_name(s, id))
        && !inspecting
    {
        heading = heading.child(heading_area(name, "area-label-heading", t));
    }
    if matches!(view, View::Project(_)) && !s.review.active {
        heading = heading
            .key("project-heading")
            .role("button")
            .label("Project details and notes")
            .focusable(true)
            .hover(t.hover)
            .radius(6.)
            .h(32.)
            .child(icon(&icons::RIGHT, 13.).color(accent))
            .on_press(|s: &mut Home, tx: &mut Tx| s.inspect_project(false, tx));
    }
    let mut header = row().h(56.).window_drag_only().center_y().gap(5.);
    if s.controls.sidebar_hidden {
        header = header.child(el().w(74.)).child(sidebar_toggle(s, t));
    }
    header = header.child(heading);

    let mut bar = col()
        .key("view-controls")
        .px(14.)
        .fill(t.card)
        .border_sides([0., 0., 1., 0.], t.separator);
    if compact && matches!(view, View::Project(_)) && !s.review.active {
        bar = bar.child(header.h(40.));
        header = row().center_y().h(40.).gap(2.).child(el().grow(1.));
    }
    let action = match view {
        _ if s.selection.bulk() || view == View::Notes && s.journal.picked.is_some() => None,
        View::Notes
            if s.journal
                .project
                .as_ref()
                .is_some_and(|id| !s.org.projects.iter().any(|p| p.id == *id)) =>
        {
            None
        }
        View::Notes => Some(
            tool("new-note", "New note", &icons::PLUS, false, t, accent).on_press(Home::compose),
        ),
        View::Completed(_) => Some(
            row()
                .child(
                    button("reopen-project", "Reopen", accent, accent.alpha(0.08))
                        .px(6.)
                        .on_press(Home::reopen),
                )
                .child(
                    button("back-history", "Completed", accent, Color::TRANSPARENT)
                        .px(6.)
                        .on_press(|s: &mut Home, tx: &mut rune::Tx| {
                            tx.instant();
                            s.show_list(List::History)
                        }),
                ),
        ),
        View::All | View::Next | View::Reminders | View::Project(_) => Some(
            tool("open", "New task", &icons::PLUS, false, t, accent)
                .on_press(|s: &mut Home| s.new_task()),
        ),
        _ => None,
    };

    let finish = |header: El| {
        let header = header
            .child(el().w(1.).h(18.).fill(t.separator))
            .child(activity::tool(s, t, accent));
        if let Some(action) = action {
            header.child(action)
        } else {
            header
        }
    };
    if s.review.active {
        if compact {
            let label = if s.review.showing_next {
                "Review".into()
            } else {
                format!("Next  {}", s.rows(List::Next).count())
            };
            header = header.child(
                button("review-switch", &label, accent, Color::TRANSPARENT)
                    .px(6.)
                    .on_press(|s: &mut Home| s.review.update(crate::review::Message::ToggleNext)),
            );
        }
        header = header.child(
            tool("search", "Search everywhere", &SEARCH, false, t, accent)
                .on_press(Home::open_search),
        );
        if !s.org.areas.is_empty() {
            header = header.child(
                tool(
                    "filters",
                    "Filter by area",
                    &FILTER,
                    s.org.focus.is_some(),
                    t,
                    accent,
                )
                .on_press(area::choose),
            );
        }
        return bar.child(finish(header));
    }
    if notes {
        header = header.child(
            tool(
                "sort",
                "Sort conversations",
                &NOTE_SORT,
                s.controls.menu == Some(Menu::Sort),
                t,
                accent,
            )
            .on_press(|s: &mut Home, tx: &mut Tx| {
                tx.blur();
                s.controls.menu = Some(Menu::Sort);
            }),
        );
    } else if let Some(scope) = s.sort_view() {
        let label = match s.data.ordering.mode(&scope) {
            SortMode::Created => "Date created",
            SortMode::Updated => "Updated",
            SortMode::Custom => "Custom",
        };
        let caption = if compact || settings.expanded || inspecting {
            "Sort"
        } else {
            label
        };
        let sort = if compact && matches!(view, View::Project(_)) {
            tool(
                "sort",
                "Sort tasks",
                &NOTE_SORT,
                s.controls.menu == Some(Menu::Sort),
                t,
                accent,
            )
        } else {
            button(
                "sort",
                &format!("{caption} ⌄"),
                t.text_secondary,
                Color::TRANSPARENT,
            )
            .px(6.)
        };
        header = header.child(
            sort.label(format!("Sort by {label}"))
                .help(format!("Change task order. Currently sorted by {label}."))
                .on_press(|s: &mut Home, tx: &mut Tx| {
                    if !s.pending && !s.editing() {
                        tx.blur();
                        s.controls.menu = Some(Menu::Sort);
                    }
                }),
        );
    }
    if let View::Completed(id) = &view {
        let id = id.clone();
        header = header.child(
            tool(
                "project-notes",
                "Project notes",
                &icons::NOTES,
                false,
                t,
                accent,
            )
            .on_press(move |s: &mut Home, tx: &mut Tx| s.browse_project(Some(id.clone()), tx)),
        );
    }
    if matches!(view, View::Project(_)) {
        header = header
            .child(
                button("project-settings", "Settings", accent, Color::TRANSPARENT)
                    .label("Project settings")
                    .help("Project settings")
                    .px(4.)
                    .on_press(|s: &mut Home, tx: &mut Tx| s.inspect_project(true, tx)),
            )
            .child(
                tool(
                    "project-inspector",
                    "Toggle inspector",
                    &icons::INSPECTOR,
                    s.org.inspector_open || !s.selection.ids.is_empty(),
                    t,
                    accent,
                )
                .on_press(Home::toggle_inspector),
            );
    }
    let inline = !compact && !inspecting;
    let expanded = settings.expanded || !settings.query.text.is_empty();
    if !notes && (!expanded || compact) {
        header = header.child(
            tool("search", "Search", &SEARCH, expanded, t, accent).on_press(
                |s: &mut Home, tx: &mut Tx| {
                    if s.settings().expanded || !s.settings().query.text.is_empty() {
                        let settings = s.settings_mut();
                        settings.expanded = false;
                        settings.query.clear();
                        tx.blur();
                        s.filters_changed(tx);
                    } else {
                        s.search(tx)
                    }
                },
            ),
        );
    }
    if !view.facets(s.org.focus.is_some()).is_empty() {
        header = header.child(
            tool(
                "filters",
                "Filters",
                &FILTER,
                s.controls.menu == Some(Menu::Filters) || !settings.filters.is_empty(),
                t,
                accent,
            )
            .on_press(|s: &mut Home, tx: &mut Tx| {
                tx.blur();
                s.controls.menu = Some(Menu::Filters);
            }),
        );
    }
    let mut extra = None;
    if expanded || notes {
        let hint = if notes {
            "Search notes".to_owned()
        } else {
            format!("Search {title}")
        };
        let input = text_input(&settings.query, type_::BODY)
            .key("view-search")
            .label(&hint)
            .placeholder(&hint, t.text_secondary)
            .color(t.text)
            .single_line()
            .grow(1.)
            .min_w(0.)
            .on_edit(|s: &mut Home| &mut s.settings_mut().query)
            .on_input_change(Home::filters_changed);
        let mut line = row()
            .h(34.)
            .px(10.)
            .center_y()
            .gap(8.)
            .fill(t.text.alpha(0.05))
            .radius(7.)
            .border(1., t.text.alpha(0.1))
            .child(if notes {
                row()
                    .key("search")
                    .role("button")
                    .label("Search notes")
                    .center()
                    .size(18., 24.)
                    .child(icon(&SEARCH, 15.).color(t.text_secondary))
                    .on_press(Home::search)
            } else {
                icon(&SEARCH, 15.).color(t.text_secondary)
            })
            .child(input);
        if inline || !settings.query.text.is_empty() {
            line = line.child(
                button("clear-search", "×", t.text_secondary, Color::TRANSPARENT)
                    .px(5.)
                    .label("Clear search")
                    .help("Clear search")
                    .on_press(|s: &mut Home, tx: &mut Tx| {
                        let settings = s.settings_mut();
                        settings.expanded = !settings.query.text.is_empty();
                        settings.query.clear();
                        if settings.expanded {
                            tx.focus("view-search", false);
                        } else {
                            tx.blur();
                        }
                        s.filters_changed(tx);
                    }),
            );
        }
        line = line.child(
            button("search-library", "⇧⌘F", accent, Color::TRANSPARENT)
                .px(3.)
                .label("Search everywhere")
                .help("Search the entire library  ⇧⌘F")
                .on_press(Home::open_search),
        );
        if inline {
            header = header.child(line.w(230.));
        } else {
            extra = Some(line);
        }
    }
    bar = bar.child(finish(header));
    if let Some(line) = extra {
        bar = bar.child(line).pb(8.);
    }
    if !settings.filters.is_empty() {
        let mut chips = row()
            .grow(1.)
            .min_w(0.)
            .gap(6.)
            .scroll_x()
            .scroll_x_wheel(true);
        for (index, f) in settings.filters.iter().enumerate() {
            let facet = f.facet();
            let value = f.clone();
            let mut key = format!("remove-{}", crate::controls::facet_name(facet));
            if settings.filters[..index]
                .iter()
                .any(|prior| prior.facet() == facet)
            {
                key.push_str(&format!("-{index}"))
            }
            let label = crate::controls::filter_label(f, s);
            chips = chips.child(
                row()
                    .key(key)
                    .role("button")
                    .label(format!("Remove {label} filter"))
                    .focusable(true)
                    .center_y()
                    .gap(7.)
                    .radius(7.)
                    .h(27.)
                    .px(8.)
                    .fill(accent.alpha(0.1))
                    .hover(accent.alpha(0.18))
                    .child(
                        text(label)
                            .font(type_::LABEL)
                            .color(accent)
                            .max_w(146.)
                            .truncate(),
                    )
                    .child(text("×").font(type_::LABEL).color(accent))
                    .on_press(move |s: &mut Home, tx: &mut Tx| {
                        s.settings_mut().filters.retain(|f| f != &value);
                        s.filters_changed(tx);
                    }),
            );
        }
        chips = chips.child(el().grow(1.));
        bar = bar.child(
            row().gap(6.).center_y().child(chips).child(
                button("clear-filters", "Clear", accent, Color::TRANSPARENT)
                    .px(4.)
                    .h(27.)
                    .on_press(Home::clear_controls),
            ),
        );
    }
    if s.editing() { bar.inert() } else { bar }
}

pub(super) fn popup(
    root: El,
    s: &Home,
    kind: Menu,
    t: tok::Theme,
    accent: Color,
    (width, height): (f32, f32),
) -> El {
    const WINDOW_BUTTONS_HEIGHT: f32 = 26.;
    let anchor = match kind {
        Menu::CopyConversation => "copy-conversation",
        Menu::Sort => "sort",
        Menu::Context(..) => "selection-context",
        Menu::Project => "project-actions",
        Menu::Filters => "filters",
    };
    let menu = col()
        .key(match kind {
            Menu::CopyConversation => "copy-conversation-menu",
            Menu::Sort => "sort-menu",
            Menu::Context(..) => "bulk-menu",
            Menu::Filters => "filter-menu",
            Menu::Project => "project-actions-menu",
        })
        .w(226.)
        .padding(7.)
        .gap(1.)
        .fill(t.card)
        .radius(11.)
        .border(1., t.text.alpha(0.12))
        .shadow(5., 18., Color::BLACK.alpha(0.17));
    let menu = match kind {
        Menu::Context(x, y) => {
            menu.absolute(x.min(width - 232.).max(0.), y.min(height - 390.).max(0.))
        }
        _ => menu.anchored_fit(anchor, rune::Side::Bottom, rune::Align::End, 5.),
    };
    let menu = match kind {
        Menu::CopyConversation => {
            let mut menu = menu;
            let limited = s.settings().active();
            let current = s.current_subject();
            let matches = s
                .entry_groups()
                .into_iter()
                .flatten()
                .filter(|n| Some(&n.subject) == current.as_ref())
                .count();
            let scope = if matches == 0 {
                "Copy title only".to_owned()
            } else {
                format!("Copy matches ({matches})")
            };
            for (key, label, format) in crate::copy::ACTIONS.into_iter().take(2) {
                let name = if limited {
                    if format == gtd_core::copy::Format::Plain {
                        scope.as_str()
                    } else {
                        "Matches as Markdown"
                    }
                } else {
                    label
                };
                menu = menu.child(organization::choice(key, name, false, t, accent).on_press(
                    move |s: &mut Home, tx: &mut Tx| s.copy_selection(format, !limited, tx),
                ));
            }
            if limited {
                menu = menu.child(
                    organization::choice(
                        "copy-entire",
                        "Copy entire conversation",
                        false,
                        t,
                        accent,
                    )
                    .on_press(|s: &mut Home, tx: &mut Tx| {
                        s.copy_selection(gtd_core::copy::Format::Plain, true, tx)
                    }),
                );
            }
            menu
        }
        Menu::Context(..) => bulk::menu(
            menu.max_h(height - 32.).scroll(ScrollSpec::default()),
            s,
            t,
            accent,
        ),
        Menu::Sort if s.journal.browsing => note_sort(menu, s, t, accent),
        Menu::Sort => {
            let mut menu = menu;
            if let Some(scope) = s.sort_view() {
                for (key, label, mode) in [
                    ("sort-created", "Date created", SortMode::Created),
                    ("sort-updated", "Updated", SortMode::Updated),
                    ("sort-custom", "Custom", SortMode::Custom),
                ] {
                    menu = menu.child(
                        organization::choice(
                            key,
                            label,
                            s.data.ordering.mode(&scope) == mode,
                            t,
                            accent,
                        )
                        .on_press(move |s: &mut Home| s.choose_sort(mode)),
                    );
                }
            }
            menu
        }
        Menu::Filters => filters(
            menu.max_h(height - 90.).scroll(ScrollSpec::default()),
            s,
            t,
            accent,
        ),
        Menu::Project => {
            let item = |key: &str, label: &str, icon: &'static rune::Icon| {
                row()
                    .key(key)
                    .role("button")
                    .label(label)
                    .focusable(true)
                    .h(32.)
                    .px(8.)
                    .gap(9.)
                    .center_y()
                    .radius(6.)
                    .hover(accent.alpha(0.1))
                    .child(icons::glyph(icon, t.text_secondary))
                    .child(text(label).font(type_::BODY).color(t.text))
            };
            menu.child(
                item("copy-project", "Copy project name", &icons::NOTES)
                    .on_press(|s: &mut Home, tx: &mut Tx| s.copy_project(false, tx)),
            )
            .child(
                item("markdown-project", "Copy project Markdown", &icons::NOTES)
                    .help("Project name, task checklist and direct project updates")
                    .on_press(|s: &mut Home, tx: &mut Tx| s.copy_project(true, tx)),
            )
            .child(
                item("project-notes", "Browse all project notes", &icons::FOLDER).on_press(
                    |s: &mut Home, tx: &mut Tx| {
                        s.controls.menu = None;
                        s.browse_project(s.org.project().map(|p| p.id.clone()), tx)
                    },
                ),
            )
        }
    };
    root.child(
        el().absolute(0., WINDOW_BUTTONS_HEIGHT)
            .w_full()
            .h(height - WINDOW_BUTTONS_HEIGHT)
            .key(format!("dismiss-{anchor}"))
            .on_press(|s: &mut Home| s.controls.menu = None),
    )
    .child(menu)
}

pub(super) fn note_order_label(by: NoteSort) -> &'static str {
    match by {
        NoteSort::Updated => "Last updated",
        NoteSort::Created => "Date created",
        NoteSort::Title => "Title",
        NoteSort::Project => "Project",
    }
}

fn note_sort(mut menu: El, s: &Home, t: tok::Theme, accent: Color) -> El {
    let order = s.settings().order;
    for (key, by) in [
        ("sort-updated", NoteSort::Updated),
        ("sort-created", NoteSort::Created),
        ("sort-title", NoteSort::Title),
        ("sort-project", NoteSort::Project),
    ] {
        let label = note_order_label(by);
        menu = menu.child(
            organization::choice(key, label, order.by == by, t, accent).on_press(
                move |s: &mut Home, tx: &mut Tx| {
                    s.settings_mut().order.by = by;
                    s.settings_mut().order.descending =
                        matches!(by, NoteSort::Updated | NoteSort::Created);
                    s.controls.menu = None;
                    tx.scroll_to_y("records", 0.);
                },
            ),
        );
    }
    menu = menu.child(el().h(1.).fill(t.separator));
    for (key, label, descending) in [
        ("sort-ascending", "Ascending", false),
        ("sort-descending", "Descending", true),
    ] {
        menu = menu.child(
            organization::choice(key, label, order.descending == descending, t, accent).on_press(
                move |s: &mut Home, tx: &mut Tx| {
                    s.settings_mut().order.descending = descending;
                    s.controls.menu = None;
                    tx.scroll_to_y("records", 0.);
                },
            ),
        );
    }
    menu
}

fn filters(mut menu: El, s: &Home, t: tok::Theme, accent: Color) -> El {
    let settings = s.settings();
    for &facet in s.view().facets(s.org.focus.is_some()) {
        if s.journal.browsing && s.journal.project.is_some() && facet == Facet::Project {
            continue;
        }
        let mut options = if s.journal.browsing {
            s.task_view().note_options(facet, s.focused_notes())
        } else {
            s.task_view().options(facet)
        };
        if options.is_empty() {
            continue;
        }
        let name = crate::controls::facet_name(facet);
        menu = menu.child(
            row()
                .h(25.)
                .center_y()
                .px(9.)
                .child(text(name).font(type_::LABEL).color(t.text_secondary)),
        );
        let selected = settings.filters.iter().find(|f| f.facet() == facet);
        let any = match facet {
            Facet::Project => "Any project",
            Facet::Completed => "Any time",
            Facet::Kind => "All notes",
            _ => "Any",
        };
        menu = menu.child(
            organization::choice(&format!("any-{name}"), any, selected.is_none(), t, accent)
                .h(27.)
                .on_press(move |s: &mut Home, tx: &mut Tx| s.set_filter(facet, None, tx)),
        );
        if facet == Facet::NoteDate
            && let Some(today) = rune_headless::DateValue::parse(&s.today)
        {
            for days in [7, 30] {
                if let Some(start) = today.add_days(1 - days) {
                    options.push(crate::controls::Filter::NoteRange {
                        start: start.to_string(),
                        end: s.today.clone(),
                        label: format!("Last {days} days"),
                    });
                }
            }
        }
        for option in options {
            let label = crate::controls::filter_label(&option, s);
            let key = match &option {
                crate::controls::Filter::Project(id) => format!("filter-project-id-{id}"),
                _ => format!("filter-{name}-{label}"),
            };
            menu = menu.child(
                organization::choice(&key, label, settings.filters.contains(&option), t, accent)
                    .h(27.)
                    .on_press(move |s: &mut Home, tx: &mut Tx| {
                        s.set_filter(facet, Some(option.clone()), tx)
                    }),
            );
        }
        if facet == Facet::NoteDate {
            for (start, key, hint) in [
                (true, "notes-from", "From YYYY-MM-DD"),
                (false, "notes-through", "Through YYYY-MM-DD"),
            ] {
                menu = menu.child(
                    text_input(
                        if start {
                            &settings.from
                        } else {
                            &settings.through
                        },
                        type_::BODY,
                    )
                    .key(key)
                    .single_line()
                    .h(28.)
                    .color(t.text)
                    .placeholder(hint, t.text_secondary)
                    .on_edit(move |s: &mut Home| {
                        let fields = s.settings_mut();
                        if start {
                            &mut fields.from
                        } else {
                            &mut fields.through
                        }
                    }),
                );
            }
            if settings.invalid_range {
                menu = menu.child(
                    text("Check dates and order")
                        .font(type_::LABEL)
                        .color(t.text),
                )
            }
            menu = menu.child(
                button("apply-dates", "Apply dates", accent, accent.alpha(0.08)).on_press(
                    |s: &mut Home, tx: &mut Tx| {
                        use rune_headless::DateValue;
                        let fields = s.settings_mut();
                        let start = fields.from.text.trim().to_owned();
                        let end = fields.through.text.trim().to_owned();
                        fields.invalid_range = start > end
                            || [start.as_str(), end.as_str()].into_iter().any(|date| {
                                DateValue::parse(date).is_none_or(|d| d.to_string() != date)
                            });
                        if !fields.invalid_range {
                            s.set_filter(
                                Facet::NoteDate,
                                Some(crate::controls::Filter::NoteRange {
                                    label: format!("{start} – {end}"),
                                    start,
                                    end,
                                }),
                                tx,
                            );
                        }
                    },
                ),
            );
        }
    }
    menu
}
