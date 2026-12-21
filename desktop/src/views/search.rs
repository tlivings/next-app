use super::*;
use gtd_core::{SearchGroup, SearchHit, SearchKind};
use rune::{TextStyle, Tx};

fn label(group: Option<SearchGroup>) -> &'static str {
    match group {
        None => "All",
        Some(SearchGroup::Projects) => "Projects",
        Some(SearchGroup::Tasks) => "Tasks",
        Some(SearchGroup::Notes) => "Notes",
        Some(SearchGroup::Activity) => "Activity",
        Some(SearchGroup::Completed) => "Completed",
    }
}

pub(super) fn expand(list: El, s: &Home, accent: Color) -> El {
    if s.settings().query.text.trim().is_empty() {
        return list;
    }
    list.child(
        row().child(
            button(
                "expand-search",
                "Search everywhere   ⇧⌘F",
                accent,
                Color::TRANSPARENT,
            )
            .px(0.)
            .on_press(Home::open_search),
        ),
    )
}

fn query_field(s: &Home, h: f32, t: tok::Theme) -> El {
    let input = &s.find.input;
    let field = row()
        .h(if h < 400. { 48. } else { 62. })
        .center_y()
        .gap(14.)
        .px(22.)
        .child(rune::icon(&controls::SEARCH, 23.).color(t.text_secondary))
        .child(
            text_input(input, TextStyle::new(23., 400.).lh(30.))
                .key("library-query")
                .label("Search library")
                .placeholder("Search library", t.text_secondary)
                .single_line()
                .min_w(0.)
                .grow(1.)
                .color(t.text)
                .on_edit(|s: &mut Home| &mut s.find.input)
                .on_input_change(Home::search_changed),
        );
    if input.text.is_empty() {
        return field;
    }
    field.child(
        button("clear-library", "×", t.text, t.text.alpha(0.12))
            .size(22., 22.)
            .px(0.)
            .radius(11.)
            .label("Clear search")
            .on_press(|s: &mut Home, tx: &mut Tx| {
                s.find.input.clear();
                s.search_changed(tx);
            }),
    )
}

pub(super) fn panel(
    root: El,
    s: &Home,
    (width, height): (f32, f32),
    t: tok::Theme,
    accent: Color,
) -> El {
    let f = &s.find;
    let (w, h, x, y, field) = if f.feed() {
        let w = (width - 24.).min(454.);
        let h = (height - 68.).min(574.);
        (w, h, width - w - 12., 54., activity::header(s, t, accent))
    } else {
        let w = (width - 32.).min(672.);
        let h = (height - 44.).min(588.);
        (
            w,
            h,
            (width - w) / 2.,
            (height - h) / 2.,
            query_field(s, h, t),
        )
    };
    let mut panel = col()
        .key(if f.feed() {
            "activity-feed"
        } else {
            "library-search"
        })
        .w(w)
        .h(h)
        .absolute(x, y)
        .fill(t.card)
        .border(1., t.separator)
        .radius(17.)
        .shadow(10., 32., Color::BLACK.alpha(0.24))
        .child(field)
        .child(filters(s, w, t, accent))
        .child(el().h(1.).fill(t.separator));
    if f.feed() && f.mark_failed {
        panel = panel.child(
            text("Couldn’t mark changes seen. Try again.")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }
    panel = panel.child(if let Some(hit) = f.current().filter(|_| f.preview) {
        preview(s, hit, t, accent)
    } else {
        results(s, t, accent)
    });
    panel = panel.child(hints(f.preview, t));
    let overlay = el()
        .w_full()
        .h_full()
        .child(root.inert())
        .child(
            el().key("search-backdrop")
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .fill(Color::srgb(0x182a46).alpha(if f.feed() {
                    0.04
                } else if t.card == Color::WHITE {
                    0.28
                } else {
                    0.56
                }))
                .on_press(Home::dismiss_search),
        )
        .child(panel);
    if !f.choosing {
        return overlay;
    }
    area_menu(overlay, s, x + w, y, h, t, accent)
}

fn area_menu(
    mut overlay: El,
    s: &Home,
    right: f32,
    y: f32,
    h: f32,
    t: tok::Theme,
    accent: Color,
) -> El {
    let f = &s.find;
    let mut menu = col()
        .absolute(right - 212., y + if h < 400. { 90. } else { 104. })
        .w(200.)
        .padding(6.)
        .radius(10.)
        .shadow(4., 16., Color::BLACK.alpha(0.22))
        .fill(t.card)
        .border(1., t.separator)
        .max_h(h - 112.)
        .scroll(ScrollSpec::default());
    for (area, name) in std::iter::once((None, "Everything")).chain(
        s.org
            .areas
            .iter()
            .map(|a| (Some(a.id.clone()), a.name.as_str())),
    ) {
        let bg = if area == f.area {
            accent.alpha(0.14)
        } else {
            Color::TRANSPARENT
        };
        menu = menu.child(
            button(
                &format!("find-area-{}", area.as_deref().unwrap_or("all")),
                name,
                t.text,
                bg,
            )
            .on_press(move |s: &mut Home, tx: &mut Tx| {
                s.search_area(area.clone(), tx);
            }),
        );
    }
    overlay = overlay
        .child(
            el().absolute(0., 0.)
                .w_full()
                .h_full()
                .on_press(|s: &mut Home| s.find.choosing = false),
        )
        .child(menu);
    overlay
}

fn filters(s: &Home, w: f32, t: tok::Theme, accent: Color) -> El {
    let mut line = row().h(44.).px(14.).gap(2.).center_y();
    let f = &s.find;
    if f.feed() && f.task().is_some() {
        return line.child(
            text(
                f.current()
                    .and_then(|h| h.title.as_deref())
                    .unwrap_or("Task history"),
            )
            .font(type_::BODY)
            .color(t.text_secondary)
            .truncate(),
        );
    }
    if f.feed() {
        line = activity::tabs(line, s, t, accent);
    } else {
        for group in crate::search::GROUPS {
            let on = group == s.find.group;
            let title = label(group);
            line = line.child(
                button(
                    &format!("find-{title}"),
                    title,
                    if on { accent } else { t.text_secondary },
                    if on {
                        accent.alpha(0.13)
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .h(30.)
                .px(if w < 560. { 4. } else { 10. })
                .on_press(move |s: &mut Home, tx: &mut Tx| {
                    s.search_group(group, tx);
                }),
            );
        }
    }
    let name = s
        .org
        .areas
        .iter()
        .find(|a| Some(&a.id) == s.find.area.as_ref())
        .map_or("Everything", |a| a.name.as_str());
    line.child(el().grow(1.)).child(
        row()
            .key("find-scope")
            .role("button")
            .label(name)
            .center_y()
            .gap(6.)
            .h(30.)
            .px(5.)
            .radius(6.)
            .hover(accent.alpha(0.09))
            .min_w(0.)
            .shrink()
            .child(icons::glyph(&icons::GRID, t.text_secondary))
            .child(
                text(name)
                    .font(type_::BODY)
                    .color(t.text_secondary)
                    .min_w(0.)
                    .truncate()
                    .shrink(),
            )
            .child(text("⌄").color(t.text_secondary))
            .on_press(|s: &mut Home| s.find.choosing = true),
    )
}

fn results(s: &Home, t: tok::Theme, accent: Color) -> El {
    let f = &s.find;
    let mut list = col()
        .key("search-results")
        .grow(1.)
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec::default())
        .px(16.)
        .pb(10.);
    let cleanup = activity::cleanup(s, t);
    if let Some(card) = cleanup {
        list = list.child(card);
        if f.page.hits.is_empty() && !f.failed {
            return list;
        }
    }
    if f.page.hits.is_empty() {
        let message = if f.failed {
            "Couldn’t search the library. Press ⌘R to retry."
        } else if f.group != Some(SearchGroup::Activity) && f.input.text.trim().is_empty() {
            "Search tasks, projects, notes and completed work"
        } else if f.loading {
            "Searching…"
        } else {
            if f.unseen_only() {
                "You’re all caught up"
            } else if f.feed() {
                "No activity yet"
            } else {
                "No matches"
            }
        };
        list = list.child(text(message).pt(24.).px(8.).color(t.text_secondary));
        if f.area.is_some() && !f.loading && !f.failed {
            list = list.child(
                button(
                    "find-everywhere",
                    "Search all areas",
                    accent,
                    Color::TRANSPARENT,
                )
                .on_press(|s: &mut Home, tx: &mut Tx| {
                    s.search_area(None, tx);
                }),
            );
        }
    }
    let mut day = None;
    let mut previous = None;
    for (index, hit) in f.page.hits.iter().enumerate() {
        if let Some(event) = &hit.event {
            let date = &event.local_time[..10];
            if day != Some(date) {
                let name = if date == s.today {
                    "Today".to_string()
                } else if date == s.yesterday {
                    "Yesterday".to_string()
                } else {
                    short_date(date, &s.today)
                };
                list = list.child(
                    text(name)
                        .pt(12.)
                        .pb(6.)
                        .px(6.)
                        .font(type_::LABEL)
                        .color(t.text_secondary),
                );
                day = Some(date);
            }
            list = list.child(activity::result(s, index, event, t, accent));
            continue;
        }
        if previous != Some(hit.group) {
            let group = hit.group;
            let name = label(Some(group));
            let mut header = row().h(36.).center_y().px(5.).child(
                text(name)
                    .font(TextStyle::new(15., 600.))
                    .color(t.text_secondary),
            );
            if f.condensed.contains(&group) {
                header = header.child(el().grow(1.)).child(
                    button(
                        &format!("all-{name}"),
                        "See all",
                        accent,
                        Color::TRANSPARENT,
                    )
                    .px(4.)
                    .on_press(move |s: &mut Home, tx: &mut Tx| {
                        s.search_group(Some(group), tx);
                    }),
                );
            }
            list = list.child(header);
            previous = Some(hit.group);
        }
        list = list.child(result(s, index, hit, t, accent));
    }
    if f.page.more {
        list = list.child(
            button("find-more", "Show more results", accent, Color::TRANSPARENT)
                .on_press(Home::more_search),
        );
    }
    list
}

pub(super) fn marked(value: &str, query: &str, size: f32, color: Color) -> El {
    let lower = value.to_ascii_lowercase();
    let mut spans = Vec::new();
    for token in query.split_whitespace() {
        for (i, part) in lower.match_indices(&token.to_ascii_lowercase()) {
            spans.push(rune::Span::new(i, i + part.len()).weight(650.));
        }
    }
    text(value)
        .font(TextStyle::new(size, 450.))
        .spans(spans)
        .color(color)
        .min_w(0.)
        .truncate()
}

pub(super) fn short_date(day: &str, today: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let Some((year, rest)) = day.split_once('-') else {
        return day.into();
    };
    if !today.starts_with(year) {
        return day.into();
    }
    let Some((month, date)) = rest.split_once('-') else {
        return day.into();
    };
    let Some(name) = month
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| MONTHS.get(i))
    else {
        return day.into();
    };
    format!("{} {}", name, date.trim_start_matches('0'))
}

fn result(s: &Home, index: usize, hit: &SearchHit, t: tok::Theme, accent: Color) -> El {
    let selected = index == s.find.index;
    let title = hit.title.as_deref().unwrap_or("Standalone note");
    let path = hit
        .project
        .iter()
        .chain(&hit.area)
        .cloned()
        .collect::<Vec<_>>()
        .join("  ·  ");
    let detail = match hit.kind {
        SearchKind::Note
            if s.journal
                .records
                .iter()
                .any(|n| n.id == hit.id && n.title_only) =>
        {
            path
        }
        SearchKind::Note => hit
            .excerpt
            .as_deref()
            .unwrap_or_default()
            .replace(['\n', '\r'], " "),
        SearchKind::Task if hit.group != SearchGroup::Completed => path,
        _ => String::new(),
    };
    let symbol = match hit.kind {
        SearchKind::Activity => unreachable!(),
        SearchKind::Project => icons::glyph(&icons::FOLDER, accent),
        SearchKind::Note => icons::glyph(&icons::NOTES, accent),
        SearchKind::Task if hit.dropped => icons::glyph(&icons::DROPPED, t.text_secondary),
        SearchKind::Task if hit.group == SearchGroup::Completed => {
            icons::glyph(&icons::COMPLETE, t.text_secondary)
        }
        SearchKind::Task => el().size(17., 17.).radius(9.).border(1., t.text_secondary),
    };
    let date = hit.day.as_deref().map(|day| short_date(day, &s.today));
    let status = if hit.kind == SearchKind::Note || hit.group == SearchGroup::Completed {
        date.as_deref().unwrap_or_default()
    } else if hit.kind == SearchKind::Project {
        hit.area.as_deref().unwrap_or_default()
    } else if hit.dropped {
        "Dropped"
    } else if hit.later {
        "Maybe Later"
    } else if hit.next {
        "↑  Next"
    } else {
        ""
    };
    let query = &s.find.input.text;
    let mut content = col()
        .min_w(0.)
        .grow(1.)
        .gap(3.)
        .child(marked(title, query, 16., t.text));
    if !detail.is_empty() {
        content = content.child(marked(&detail, query, 14., t.text_secondary));
    }
    let mut item = row()
        .key(format!("hit-{index}"))
        .role("button")
        .label(format!("{title} {detail} {status}"))
        .h(if detail.is_empty() { 44. } else { 56. })
        .center_y()
        .gap(12.)
        .radius(7.)
        .pr(12.)
        .fill(if selected {
            accent.alpha(0.17)
        } else {
            Color::TRANSPARENT
        })
        .hover(accent.alpha(0.09))
        .child(el().w(3.).h_full().radius(2.).fill(if selected {
            accent
        } else {
            Color::TRANSPARENT
        }))
        .child(symbol)
        .child(content)
        .child(
            text(status)
                .color(if hit.next && hit.kind == SearchKind::Task {
                    accent
                } else {
                    t.text_secondary
                })
                .font(type_::LABEL)
                .max_w(130.)
                .truncate(),
        )
        .on_press(move |s: &mut Home, tx: &mut Tx| s.open_hit(index, tx));
    if selected {
        item = item.child(text("↵").color(t.text_secondary));
    }
    item
}

fn preview(s: &Home, hit: &SearchHit, t: tok::Theme, accent: Color) -> El {
    let mut body = col()
        .key("search-preview")
        .grow(1.)
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec::default())
        .padding(22.)
        .gap(12.)
        .child(text(label(Some(hit.group))).color(accent))
        .child(
            text(hit.title.as_deref().unwrap_or("Standalone note"))
                .font(type_::TITLE)
                .color(t.text)
                .wrap_anywhere(),
        );
    if let Some(e) = &hit.event {
        return activity::preview(body, s, e, t);
    }
    if hit.kind == SearchKind::Project {
        for task in s
            .data
            .tasks
            .iter()
            .chain(&s.data.later_tasks)
            .chain(&s.data.history)
            .filter(|t| t.project_id.as_ref() == Some(&hit.id))
        {
            body = body.child(text(task.title.clone()).color(t.text).wrap_anywhere());
        }
    } else {
        for note in s.journal.records.iter().filter(|n| {
            if n.title_only {
                return false;
            }
            if hit.kind == SearchKind::Note {
                n.id == hit.id
            } else {
                n.task_id.as_ref() == Some(&hit.id)
            }
        }) {
            body = body
                .child(
                    text(format!(
                        "{}   ·   {}",
                        author_name(&note.actor),
                        note.local_time
                    ))
                    .font(type_::LABEL)
                    .color(t.text_secondary),
                )
                .child(text(note.body.clone()).color(t.text).wrap_anywhere());
        }
    }
    body
}

fn hints(preview: bool, t: tok::Theme) -> El {
    let mut footer = row()
        .h(42.)
        .center_y()
        .px(18.)
        .gap(16.)
        .border_sides([1., 0., 0., 0.], t.separator);
    for hint in [
        "↑ ↓   Navigate",
        "↵   Open",
        if preview {
            "Space   Results"
        } else {
            "Space   Preview"
        },
    ] {
        footer = footer.child(text(hint).font(type_::LABEL).color(t.text_secondary));
    }
    footer = footer.child(el().grow(1.)).child(
        button(
            "dismiss-library",
            if preview { "esc   Back" } else { "esc   Close" },
            t.text_secondary,
            Color::TRANSPARENT,
        )
        .px(4.)
        .on_press(|s: &mut Home, tx: &mut Tx| {
            s.back_from_search(tx);
        }),
    );
    footer
}
