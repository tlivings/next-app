use super::*;

pub(super) fn tabs(s: &Home, t: tok::Theme, accent: Color, count: usize) -> El {
    let mut tabs = row().padding(2.).radius(7.).fill(t.text.alpha(0.06));
    for (unseen, key, label) in [
        (false, "notes-all", "All".to_owned()),
        (true, "notes-unseen", format!("Unseen  {count}")),
    ] {
        let selected = s.journal.unseen_only == unseen;
        let fill = if selected {
            if t.card == Color::WHITE {
                t.card
            } else {
                t.card.mix(t.text, 0.065)
            }
        } else {
            Color::TRANSPARENT
        };
        let color = if !selected && unseen && count > 0 {
            accent
        } else {
            t.text
        };
        tabs = tabs.child(
            button(key, &label, color, fill)
                .h(26.)
                .grow(1.)
                .flex_basis(0.)
                .a11y_selected(selected)
                .on_press(move |s: &mut Home, tx: &mut rune::Tx| {
                    if s.pending || s.editing() {
                        return;
                    }
                    s.close();
                    s.journal.unseen_only = unseen;
                    s.filters_changed(tx);
                    s.position_conversation(tx);
                }),
        );
    }
    if let Some(picked) = &s.journal.picked {
        let limited = s.settings().active();
        let label = if limited && !picked.is_empty() {
            let count = s
                .entry_groups()
                .iter()
                .filter(|g| picked.contains(&g[0].subject))
                .map(Vec::len)
                .sum::<usize>();
            match count {
                0 if picked.len() == 1 => "Copy title".into(),
                0 => "Copy titles".into(),
                _ => format!("Copy matches ({count})"),
            }
        } else {
            "Copy".to_owned()
        };
        let bar = row()
            .px(12.)
            .center_y()
            .gap(4.)
            .flex_wrap()
            .child(
                text(format!("{} selected", picked.len()))
                    .grow(1.)
                    .font(type_::LABEL)
                    .color(t.text),
            )
            .child(
                button("copy-picked", &label, accent, Color::TRANSPARENT)
                    .px(4.)
                    .on_press(|s: &mut Home, tx: &mut rune::Tx| {
                        s.copy_selection(gtd_core::copy::Format::Plain, false, tx)
                    }),
            )
            .child(
                button("markdown-picked", "Markdown", accent, Color::TRANSPARENT)
                    .px(4.)
                    .on_press(|s: &mut Home, tx: &mut rune::Tx| {
                        s.copy_selection(gtd_core::copy::Format::Markdown, false, tx)
                    }),
            )
            .child(
                button("end-picking", "Done", accent, Color::TRANSPARENT)
                    .px(4.)
                    .on_press(|s: &mut Home| s.journal.picked = None),
            );
        return if limited {
            col().gap(4.).child(bar).child(
                button(
                    "copy-picked-all",
                    "Copy entire conversations",
                    accent,
                    Color::TRANSPARENT,
                )
                .on_press(|s: &mut Home, tx: &mut rune::Tx| {
                    s.copy_selection(gtd_core::copy::Format::Plain, true, tx)
                }),
            )
        } else {
            bar
        };
    }
    row().px(13.).gap(6.).child(tabs.grow(1.)).child(
        button("pick-conversations", "Select", accent, Color::TRANSPARENT)
            .help("Select conversations to copy")
            .on_press(|s: &mut Home, tx: &mut rune::Tx| {
                tx.blur();
                tx.instant();
                s.close();
                s.journal.pick_anchor = None;
                s.journal.picked = Some(Default::default());
            }),
    )
}

pub(super) fn rows(groups: Vec<Vec<&NoteRecord>>, s: &Home, t: tok::Theme, accent: Color) -> El {
    let picking = s.journal.picked.is_some();
    let needle = s.settings().needle();
    let keys = std::rc::Rc::new(
        groups
            .iter()
            .map(|group| {
                let preview = group
                    .iter()
                    .copied()
                    .find(|n| n.matches_entry(&needle))
                    .unwrap_or(group[0]);
                let key = preview.id.clone();
                let updated = group
                    .iter()
                    .max_by_key(|n| n.updated_sequence)
                    .unwrap()
                    .updated_local
                    .clone();
                (key, updated)
            })
            .collect::<Vec<_>>(),
    );
    let entries = keys.clone();
    col()
        .key("conversations")
        .gap(3.)
        .growth(Default::default())
        .virtual_rows(
            keys.len(),
            80.,
            move |_: &Home, i| {
                format!("{}-{}", if picking { "pick" } else { "card" }, keys[i].0).into()
            },
            move |s: &Home, i| {
                let note = &s.journal.records[s.index.notes[&entries[i].0]];
                if let Some(picked) = &s.journal.picked {
                    let key = note.subject.clone();
                    let selected = picked.contains(&key);
                    let label = s.subject_name(note);
                    let target = key.clone();
                    let card = row()
                        .key(format!("pick-{}", note.id))
                        .role("button")
                        .label(label)
                        .focusable(true)
                        .a11y_selected(selected)
                        .center_y()
                        .gap(8.)
                        .padding(10.)
                        .radius(8.)
                        .fill(if selected { accent.alpha(0.12) } else { t.card })
                        .child(text(if selected { "✓" } else { "○" }).color(accent))
                        .child(
                            col()
                                .min_w(0.)
                                .grow(1.)
                                .gap(5.)
                                .child(text(label).truncate().font(type_::BODY).color(t.text))
                                .child(
                                    text(if note.title_only {
                                        "No entries yet"
                                    } else {
                                        &note.body
                                    })
                                    .truncate()
                                    .font(type_::LABEL)
                                    .color(t.text_secondary),
                                ),
                        )
                        .on_press(move |s: &mut Home| s.pick_subject(&key, rune::Mods::NONE));
                    return subject_shortcuts(card, &target);
                }
                summary(s, note, &entries[i].1, t, accent)
            },
        )
}

fn task_context_line(s: &Home, note: &NoteRecord, task: &gtd_core::Task, t: tok::Theme) -> El {
    let project = task.project_id.as_ref().and_then(|id| {
        s.org
            .name(&Location::Project(id.clone()))
            .map(str::to_owned)
    });
    let parent = task.id.clone();
    let mut context = row().center_y().gap(5.).h(20.).child(
        row()
            .key(format!("parent-{}", note.id))
            .role("button")
            .focusable(true)
            .label("Open task")
            .help("Open task")
            .center()
            .size(18., 20.)
            .hover(t.hover)
            .radius(4.)
            .child(rune::icon(&icons::OPEN_TASK, 14.).color(t.text_secondary))
            .on_press(move |s: &mut Home, tx: &mut rune::Tx| s.open_parent(&parent, tx)),
    );
    let area = visible_area_name(s, &note.area_id);
    if let Some(name) = project {
        context = context.child(
            text(name)
                .font(type_::LABEL)
                .color(t.text_secondary)
                .truncate()
                .min_w(0.)
                .shrink(),
        );
        if area.is_some() {
            context = context.child(text("·").color(t.text_secondary));
        }
    } else if area.is_none() {
        context = context.child(text("Unfiled").font(type_::LABEL).color(t.text_secondary));
    }
    if let Some(name) = area {
        context = context.child(heading_area(
            name,
            &format!("area-label-note-{}", note.id),
            t,
        ));
    }
    context
}

fn snippet<'a>(body: &'a str, needle: &str) -> &'a str {
    if needle.is_empty() {
        return body;
    }
    // Locate the match on character boundaries, including expanding Unicode case mappings.
    let lower = body.to_lowercase();
    let Some(offset) = lower.find(needle) else {
        return body;
    };
    let mut bytes = 0;
    let mut start = 0;
    for (i, ch) in body.char_indices() {
        if bytes >= offset {
            start = i;
            break;
        }
        bytes += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
    }
    let start = body[..start]
        .char_indices()
        .rev()
        .take(26)
        .take_while(|(_, c)| *c != '\n')
        .last()
        .map_or(start, |(i, _)| i);
    &body[start..]
}

#[test]
fn preview_reveals_deep_search_matches() {
    let body = "First\nSecond\nThird\nFourth line with ÉCLAIR";
    assert_eq!(snippet(body, "éclair"), "Fourth line with ÉCLAIR");
    assert_eq!(snippet(body, ""), body);
}

fn summary(s: &Home, note: &NoteRecord, updated: &str, t: tok::Theme, accent: Color) -> El {
    let subject = note.subject.clone();
    let task = note.task_id.as_deref().and_then(|id| s.task_by_id(id));
    let selected = s.journal.topic.as_ref() == Some(&subject)
        || task.is_some_and(|t| s.journal.conversation.as_ref() == Some(&t.id));
    let count = note
        .review_task_id
        .as_ref()
        .and_then(|id| s.data.unseen.get(id))
        .map_or(0, Vec::len);
    let name = s.subject_name(note);
    let (day, time) = updated.split_once(' ').unwrap();
    let stamp = if day == s.today {
        time.trim().to_owned()
    } else if day == s.yesterday {
        "Yesterday".into()
    } else {
        search::short_date(day, &s.today)
    };
    let title = row()
        .gap(7.)
        .center_y()
        .child(
            rune::icon(
                match task {
                    Some(task) if task.completed_ms.is_some() => &icons::COMPLETE,
                    Some(_) => &icons::TASK_SUBJECT,
                    None if matches!(subject, gtd_core::NoteSubject::Project(_)) => &icons::FOLDER,
                    None => &icons::NOTES,
                },
                14.,
            )
            .color(accent),
        )
        .child(
            text(name)
                .grow(1.)
                .min_w(0.)
                .truncate()
                .font(rune::TextStyle::new(14., 600.))
                .color(t.text),
        )
        .child(text(stamp).font(type_::LABEL).color(if count > 0 {
            accent
        } else {
            t.text_secondary
        }));
    let context = if let Some(task) = task {
        task_context_line(s, note, task, t)
    } else {
        let location = note
            .project_id
            .clone()
            .map(Location::Project)
            .or_else(|| note.area_id.clone().map(Location::Area))
            .unwrap_or_default();
        let kind = if matches!(subject, gtd_core::NoteSubject::Project(_)) {
            "Project"
        } else {
            "Note"
        };
        text(format!("{kind} · {}", s.org.path(&location)))
            .font(type_::LABEL)
            .color(t.text_secondary)
            .truncate()
    };
    let author = author_label(note);
    let body = snippet(&note.body, &s.settings().needle());
    let mut preview = row().center_y().gap(8.).child(
        text(format!("{author}: {body}"))
            .key(format!("preview-{}", note.id))
            .font(rune::TextStyle::new(13., 400.).lh(20.))
            .wrap_anywhere()
            .max_lines(3)
            .min_w(0.)
            .grow(1.)
            .color(if count > 0 { t.text } else { t.text_secondary }),
    );
    if count > 0 {
        preview = preview.child(
            row()
                .key(format!("unread-{}", note.review_task_id.as_ref().unwrap()))
                .h(18.)
                .min_w(18.)
                .px(5.)
                .center()
                .radius(9.)
                .fill(accent)
                .child(text(count.to_string()).font(type_::LABEL).color(t.card)),
        );
    }
    let card = col()
        .key(format!("card-{}", note.id))
        .padding(11.)
        .gap(3.)
        .radius(8.)
        .role("button")
        .focusable(true)
        .a11y_selected(selected)
        .label(format!("{name}, {count} new"))
        .fill(if selected {
            t.card.mix(accent, 0.105)
        } else {
            t.card
        })
        .hover(if selected {
            t.card.mix(accent, 0.14)
        } else {
            t.hover
        })
        .on_press(move |s: &mut Home, tx: &mut rune::Tx| s.open_conversation(&subject, tx))
        .child(title)
        .child(context);
    let card = if note.title_only {
        card
    } else {
        card.child(preview)
    };
    subject_shortcuts(card, &note.subject)
}

fn subject_shortcuts(card: El, subject: &gtd_core::NoteSubject) -> El {
    use rune::Mods;
    [Mods::CMD, Mods::SHIFT, Mods::CMD | Mods::SHIFT]
        .into_iter()
        .fold(card, |card, mods| {
            let subject = subject.clone();
            card.on_press_with(mods, move |s: &mut Home| s.pick_subject(&subject, mods))
        })
}
