use super::*;
use crate::search::ReviewAction;
use gtd_core::Activity;
use rune::Tx;

pub(super) fn tool(s: &Home, t: tok::Theme, accent: Color) -> El {
    let unseen = s
        .data
        .unseen
        .values()
        .flatten()
        .any(|e| s.org.includes(&e.area_id));
    let label = if unseen {
        "Activity, unseen changes"
    } else {
        "Activity"
    };
    let button = controls::tool(
        "activity",
        label,
        &icons::ACTIVITY,
        s.find.open() && s.find.feed(),
        t,
        accent,
    )
    .on_press(Home::open_feed);
    if !unseen {
        return button;
    }
    button.child(
        el().absolute(20., 2.)
            .size(9., 9.)
            .radius(5.)
            .fill(accent)
            .border(1., t.bg),
    )
}

pub(super) fn header(s: &Home, t: tok::Theme, accent: Color) -> El {
    let mut header = row()
        .h(50.)
        .center_y()
        .px(16.)
        .gap(8.)
        .child(icons::glyph(&icons::ACTIVITY, accent))
        .child(
            text(if s.find.task().is_some() {
                "Task activity"
            } else {
                "Activity"
            })
            .font(type_::TITLE)
            .color(t.text),
        )
        .child(el().grow(1.));
    let unseen = match s.find.task() {
        Some(id) => s.data.unseen.contains_key(id),
        None => !s.unseen_tasks(s.find.area.as_deref()).is_empty(),
    };
    if unseen {
        let label = if s.find.task().is_some() {
            "Mark seen"
        } else {
            "Mark all seen"
        };
        header = header.child(
            button("feed-mark-seen", label, accent, Color::TRANSPARENT)
                .px(4.)
                .on_press(Home::mark_all_seen),
        );
    }
    header
        .child(
            controls::tool(
                "search-activity",
                "Search activity",
                &controls::SEARCH,
                false,
                t,
                accent,
            )
            .on_press(Home::search_activity),
        )
        .child(
            button("close-feed", "Done", accent, Color::TRANSPARENT)
                .px(4.)
                .on_press(Home::dismiss_search),
        )
}

pub(super) fn tabs(mut line: El, s: &Home, t: tok::Theme, accent: Color) -> El {
    let count = s.unseen_tasks(s.find.area.as_deref()).len();
    for (unseen, key, label) in [
        (true, "feed-unseen", format!("Unseen  {count}")),
        (false, "feed-all", "All activity".into()),
    ] {
        let on = s.find.unseen_only() == unseen;
        line = line.child(
            button(
                key,
                &label,
                if on { accent } else { t.text_secondary },
                if on {
                    accent.alpha(0.12)
                } else {
                    Color::TRANSPARENT
                },
            )
            .on_press(move |s: &mut Home, tx: &mut Tx| {
                s.find.show_unseen(unseen);
                s.search_changed(tx);
            }),
        );
    }
    line
}

fn age(s: &Home, e: &Activity) -> String {
    let minutes = (s.clock_ms - e.at_ms) / 60_000;
    if !e.local_time.starts_with(&s.today) {
        return e.local_time[11..].into();
    }
    match minutes {
        ..=0 => "now".into(),
        1..60 => format!("{minutes}m"),
        _ => format!("{}h", minutes / 60),
    }
}

fn events<'a>(s: &'a Home, e: &'a Activity) -> &'a [Activity] {
    if s.find.unseen_only()
        && let Some(group) = s.data.unseen.get(&e.task_id)
    {
        return group;
    }
    std::slice::from_ref(e)
}

fn automatic_color(t: tok::Theme) -> Color {
    Color::srgb(if t.card == Color::WHITE {
        0x6650ae
    } else {
        0xbda8ff
    })
}

pub(super) fn reason(s: &Home, task: &gtd_core::Task, t: tok::Theme, accent: Color) -> Option<El> {
    let offers = s.task_view().projection(task).offers;
    let (key, message, action) = if !task.next && offers.settle.is_some() {
        ("due-reason", "In Next because the reminder is due.", None)
    } else if task.auto_shelved {
        (
            "auto-shelved",
            "Moved to Maybe Later after inactivity.",
            offers.toggle_later.map(|o| ("Restore", o.edit())),
        )
    } else if s.automation.removed_from_next.contains(&task.id) {
        (
            "auto-removed",
            "Removed from Next after inactivity.",
            offers
                .toggle_next
                .filter(|_| !task.next)
                .map(|o| ("Make Next", o.edit())),
        )
    } else {
        return None;
    };
    let color = automatic_color(t);
    let mut line = row()
        .key(key)
        .center_y()
        .gap(6.)
        .padding(8.)
        .radius(7.)
        .fill(color.alpha(0.08))
        .child(
            text(message)
                .font(type_::LABEL)
                .color(color)
                .grow(1.)
                .min_w(0.)
                .wrap_anywhere(),
        );
    if let Some((label, edit)) = action
        && !s.pending
        && !s.editing()
    {
        let id = task.id.clone();
        line = line.child(
            button("reverse-inactivity", label, accent, Color::TRANSPARENT)
                .px(5.)
                .on_press(move |s: &mut Home| s.submit(id.clone(), edit.clone())),
        );
    }
    Some(line)
}

pub(super) fn cleanup(s: &Home, t: tok::Theme) -> Option<El> {
    let f = &s.find;
    if !f.feed() || f.unseen_only() || f.task().is_some() || f.area.is_some() {
        return None;
    }
    let run = s.automation.last_cleanup.as_ref()?;
    let color = automatic_color(t);
    let count = run.completed + run.dropped;
    let noun = if count == 1 { "task" } else { "tasks" };
    let scope = match (run.completed, run.dropped) {
        (0, n) => format!("{n} dropped"),
        (n, 0) => format!("{n} completed"),
        (a, b) => format!("{a} completed and {b} dropped"),
    };
    Some(
        row()
            .key("last-cleanup")
            .center_y()
            .padding(10.)
            .gap(9.)
            .radius(8.)
            .fill(color.alpha(0.08))
            .child(icons::glyph(&icons::LATER, color))
            .child(
                col()
                    .grow(1.)
                    .gap(3.)
                    .child(
                        text(format!("Last automatic cleanup · {}", run.local_time))
                            .font(type_::LABEL)
                            .color(color),
                    )
                    .child(
                        text(format!(
                            "Permanently deleted {scope} {noun} and linked notes."
                        ))
                        .wrap_anywhere()
                        .font(type_::BODY)
                        .color(t.text),
                    ),
            ),
    )
}

fn description(e: &Activity) -> String {
    if e.automatic() {
        format!("Automatically {} after inactivity", e.action)
    } else {
        format!("{} {}", e.author(), e.action)
    }
}

pub(super) fn result(s: &Home, index: usize, e: &Activity, t: tok::Theme, accent: Color) -> El {
    let group = events(s, e);
    let action = match group {
        [one, two] if one.action != two.action => {
            format!("{} {} and {}", one.author(), one.action, two.action)
        }
        [_] => description(e),
        _ => format!("{} made {} updates", e.author(), group.len()),
    };
    let symbol = match e.kind.as_str() {
        "ApplyInactivity" => &icons::LATER,
        "CompleteTask" => &icons::COMPLETE,
        "SetNext" if e.next => &icons::NEXT,
        "AppendNote" | "CorrectNote" => &icons::NOTES,
        "MoveTask" => &icons::FOLDER,
        "SetReminder" => &icons::BELL,
        _ => &icons::ACTIVITY,
    };
    let query = if s.find.feed() {
        ""
    } else {
        &s.find.input.text
    };
    let mut content = col()
        .min_w(0.)
        .grow(1.)
        .gap(3.)
        .child(
            row()
                .center_y()
                .gap(6.)
                .child(
                    text(&e.title)
                        .font(rune::TextStyle::new(15., 600.))
                        .color(t.text)
                        .truncate()
                        .min_w(0.)
                        .grow(1.),
                )
                .child(text(age(s, e)).font(type_::LABEL).color(t.text_secondary)),
        )
        .child(search::marked(
            &action,
            query,
            14.,
            if e.automatic() {
                automatic_color(t)
            } else {
                t.text
            },
        ));
    if let Some(detail) = group
        .iter()
        .rev()
        .find_map(|v| v.detail.as_deref())
        .or(e.project.as_deref())
    {
        content = content.child(search::marked(
            &detail.replace(['\n', '\r'], " "),
            query,
            13.,
            t.text_secondary,
        ));
    }
    row()
        .key(format!("hit-{index}"))
        .role("button")
        .label(format!("{} {action}", e.title))
        .padding(10.)
        .gap(9.)
        .center_y()
        .radius(8.)
        .fill(if index == s.find.index {
            accent.alpha(0.14)
        } else if e.automatic() {
            automatic_color(t).alpha(0.075)
        } else {
            Color::TRANSPARENT
        })
        .hover(accent.alpha(0.08))
        .child(el().size(7., 7.).radius(4.).fill(if e.unseen {
            accent
        } else {
            Color::TRANSPARENT
        }))
        .child(icons::glyph(
            symbol,
            if e.automatic() {
                automatic_color(t)
            } else if e.unseen {
                accent
            } else {
                t.text_secondary
            },
        ))
        .child(content)
        .on_press(move |s: &mut Home, tx: &mut Tx| s.open_hit(index, tx))
}

fn entry(e: &Activity, t: tok::Theme) -> El {
    let mut row = col()
        .gap(4.)
        .child(
            text(description(e))
                .font(type_::BODY)
                .color(t.text)
                .wrap_anywhere(),
        )
        .child(
            text(&e.local_time)
                .font(type_::LABEL.features("'tnum' 1"))
                .color(t.text_secondary),
        );
    if e.automatic() {
        let color = automatic_color(t);
        row = row.child(
            text("Automatic · Library inactivity settings")
                .key(format!("automatic-{}", e.sequence))
                .font(type_::LABEL)
                .color(color),
        );
    }
    if let Some(detail) = &e.detail {
        row = row.child(
            text(detail)
                .font(type_::BODY.lh(19.))
                .color(t.text_secondary)
                .wrap_anywhere(),
        );
    }
    row
}

pub(super) fn preview(mut panel: El, s: &Home, e: &Activity, t: tok::Theme) -> El {
    let path = e
        .project
        .iter()
        .chain(&e.area)
        .cloned()
        .collect::<Vec<_>>()
        .join("  ·  ");
    if !path.is_empty() {
        panel = panel.child(text(path).color(t.text_secondary).wrap_anywhere());
    }
    for event in events(s, e) {
        panel = panel.child(entry(event, t));
    }
    panel
}

pub(super) fn history(task: &gtd_core::Task, accent: Color) -> El {
    let key = task.id.clone();
    let label = "View all activity";
    row()
        .key("task-activity")
        .role("button")
        .label(label)
        .focusable(true)
        .center_y()
        .gap(8.)
        .h(30.)
        .radius(6.)
        .hover(accent.alpha(0.12))
        .press(accent.alpha(0.18))
        .child(icons::glyph(&icons::ACTIVITY, accent))
        .child(text(label).font(type_::BODY).color(accent))
        .on_press(move |s: &mut Home, tx: &mut Tx| s.show_activity(Some(key.clone()), tx))
}

pub(super) fn selected(s: &Home, task: &gtd_core::Task, t: tok::Theme) -> Option<El> {
    let event = s
        .find
        .opened_event
        .as_ref()
        .filter(|e| e.task_id == task.id)?;
    Some(
        col()
            .key("opened-event")
            .padding(12.)
            .gap(8.)
            .fill(t.text.alpha(0.05))
            .radius(10.)
            .child(
                text("Selected activity")
                    .font(type_::LABEL)
                    .color(t.text_secondary),
            )
            .child(entry(event, t)),
    )
}

fn review_button(event: &Activity, action: ReviewAction, accent: Color) -> El {
    let id = event.task_id.clone();
    let sequence = event.sequence;
    let (key, label, edit) = match action {
        ReviewAction::One => (format!("seen-{sequence}"), "Mark seen", event.mark_seen()),
        ReviewAction::All => ("mark-seen".into(), "Mark all as seen", event.mark_through()),
        ReviewAction::Next => ("mark-next".into(), "Seen & next", event.mark_through()),
    };
    button(&key, label, accent, Color::TRANSPARENT)
        .px(2.)
        .h(24.)
        .on_press(move |s: &mut Home| {
            if s.pending {
                return;
            }
            s.submit(id.clone(), edit.clone());
            if s.pending {
                s.find.reviewing = Some(action);
            }
        })
}

pub(super) fn mark_one(event: &Activity, accent: Color) -> El {
    review_button(event, ReviewAction::One, accent).help("Mark only this update as seen")
}

pub(super) fn update_row(event: &Activity, t: tok::Theme, accent: Color) -> El {
    col()
        .gap(4.)
        .child(
            row()
                .center_y()
                .gap(8.)
                .child(el().size(7., 7.).radius(4.).fill(accent))
                .child(text("New update").grow(1.).font(type_::LABEL).color(accent))
                .child(mark_one(event, accent)),
        )
        .child(entry(event, t))
}

pub(super) fn review_bar(s: &Home, task: &str, accent: Color) -> Option<El> {
    let group = s.data.unseen.get(task)?;
    let latest = group.last()?;
    let first = format!("thread-{}", group[0].sequence);
    let mut bar = row()
        .key("task-review")
        .center_y()
        .flex_wrap()
        .gap(6.)
        .child(
            row()
                .key("jump-unseen")
                .role("button")
                .label("Jump to first unseen update")
                .focusable(true)
                .center_y()
                .gap(6.)
                .h(26.)
                .child(el().size(7., 7.).radius(4.).fill(accent))
                .child(
                    text(format!("{} new", group.len()))
                        .font(type_::LABEL)
                        .color(accent),
                )
                .on_press(move |_: &mut Home, tx: &mut Tx| tx.scroll_into_view(first.clone())),
        )
        .child(el().grow(1.))
        .child(
            review_button(latest, ReviewAction::All, accent)
                .help("Mark all displayed updates on this task as seen"),
        );
    if s.find.catching_up && s.unseen_tasks(s.org.focus.as_deref()).len() > 1 {
        bar = bar.child(
            review_button(latest, ReviewAction::Next, accent)
                .help("Mark all as seen and open the next task"),
        );
    }
    Some(bar)
}
