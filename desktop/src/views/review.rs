use super::*;
use crate::review::PAGE;
use gtd_core::{ReviewDecision, ReviewItem, Task};
use rune::Tx;

pub(super) fn navigation(s: &Home, t: tok::Theme, accent: Color, row_height: f32) -> El {
    row()
        .key("review")
        .role("button")
        .label("Review")
        .help("Revisit up to five tasks. Choose what to keep, do next or drop.")
        .press(accent.alpha(0.15))
        .focusable(true)
        .h(row_height)
        .px(10.)
        .center_y()
        .gap(10.)
        .radius(7.)
        .fill(if s.review.active {
            t.text.alpha(0.09)
        } else {
            Color::TRANSPARENT
        })
        .hover(accent.alpha(0.09))
        .on_press(Home::open_review)
        .child(icons::glyph(&icons::COMPASS, accent))
        .child(
            text("Review")
                .font(rune::TextStyle::new(
                    14.,
                    if s.review.active { 600. } else { 400. },
                ))
                .color(t.text),
        )
}

const RAIL_WIDTH: f32 = 800.;
const EMPTY_NEXT: rune::Icon = rune::Icon {
    name: "empty-next",
    view: 134.,
    body: r##"<g stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5">
    <rect x="25" y="30" width="63" height="74" rx="6" transform="rotate(-13 56 65)" fill="#d4e6fd" stroke="#99bcea"/>
    <g transform="rotate(8 70 63)"><rect x="39" y="22" rx="6" width="64" height="78" fill="#ffffff" stroke="#85afe4"/>
    <path d="M53 41h33M53 52h22M53 63h31M53 74h16" stroke="#bfd4ec" stroke-width="3"/></g>
    <circle cx="95" cy="78" r="20" fill="#1477e8"/><path d="M95 88V68m-8 8 8-8 8 8" fill="none" stroke="#ffffff" stroke-width="3"/>
    <path d="m111 37 7-6m-2 15 9-1m-21-16 2-8" stroke="#5198ee" stroke-width="2"/></g>"##,
};

pub(super) fn page(s: &Home, cx: &Cx<Home>, t: tok::Theme, accent: Color) -> El {
    let (width, height) = cx.window_size();
    let pane = width - sidebar_width(s, width);
    let wide = pane >= RAIL_WIDTH;
    let rail_width = if wide { (pane / 3.).min(420.) } else { 0. };
    let mut content = row().grow(1.).min_h(0.);
    if wide || !s.review.showing_next {
        content = content.child(candidates(s, t, accent, pane - rail_width, height));
    }
    if wide || s.review.showing_next {
        let rail = next_list(s, t, accent, height);
        content = content.child(if wide {
            rail.w(rail_width)
        } else {
            rail.grow(1.)
        });
    }
    let mut root = row().w_full().h_full().fill(t.card);
    if !s.controls.sidebar_hidden {
        root = root.child(sidebar(s, cx, t, accent));
    }
    root.child(
        col()
            .grow(1.)
            .min_w(0.)
            .child(controls::toolbar(s, t, accent, !wide))
            .child(if s.pending { content.inert() } else { content }),
    )
}

fn candidates(s: &Home, t: tok::Theme, accent: Color, width: f32, height: f32) -> El {
    let items = s.review_items();
    let mut heading = row().center_y().gap(6.).child(
        text("What stands out?")
            .font(rune::TextStyle::new(
                if width < 420. {
                    17.
                } else if width < 640. {
                    22.
                } else {
                    27.
                },
                600.,
            ))
            .color(t.text)
            .grow(1.),
    );
    if s.journal.undo.is_none() && s.review_window().is_some_and(|w| w.undo.is_some()) && !s.pending
    {
        heading = heading.child(
            button(
                "review-undo",
                if width < 640. { "Undo" } else { "Undo   ⌘Z" },
                t.text,
                Color::TRANSPARENT,
            )
            .px(6.)
            .on_press(Home::undo_review),
        );
    }
    if items.len() > 1 {
        heading = heading.child(
            button(
                "review-shuffle",
                "Shuffle",
                t.text_secondary,
                Color::TRANSPARENT,
            )
            .px(6.)
            .gap(7.)
            .child(icons::glyph(&icons::SHUFFLE, t.text_secondary))
            .on_press(|s: &mut Home, tx: &mut Tx| s.browse_review(true, tx)),
        );
    }
    let caption = if s.review_window().is_some_and(|w| w.include_active) {
        "Active tasks and Maybe Later"
    } else {
        "Maybe Later and tasks nearing inactivity"
    };
    let inset = if width < 700. || height < 600. {
        14.
    } else {
        (width * 0.04).min(64.)
    };
    let mut body = col()
        .key("review-body")
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .px(inset)
        .pt(if height < 600. { 12. } else { 30. })
        .pb(18.)
        .child(heading)
        .child(
            text(caption)
                .font(type_::LABEL)
                .color(t.text_secondary)
                .pt(6.)
                .pb(19.),
        );
    if let Some(message) = s.status {
        body = body.child(text(message).wrap_anywhere().color(t.text).pb(10.));
    }
    if s.journal.undo.is_some() {
        body = body.child(super::notes::converted(s, t, accent));
    }
    let focus = s.review_focus();
    for item in items.iter().take(PAGE) {
        if let Some(task) = s.review_candidate(&item.task_id) {
            body = body.child(candidate(s, task, item, focus == Some(*item), t, accent));
        }
    }
    if items.is_empty() {
        body = body.child(empty(s, t, accent));
    }
    let mut footer = row().center_y().pt(12.).gap(6.);
    if let Some(message) = feedback(s) {
        footer = footer.child(
            text(message)
                .min_w(0.)
                .grow(1.)
                .truncate()
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    } else if !items.is_empty() {
        footer = footer.child(
            text("Select a title to read the latest note.")
                .font(type_::LABEL)
                .color(t.text_secondary)
                .min_w(0.)
                .grow(1.)
                .truncate(),
        );
    }
    if items.len() > PAGE {
        footer = footer.child(
            button("review-others", "Show others", accent, Color::TRANSPARENT)
                .on_press(|s: &mut Home, tx: &mut Tx| s.browse_review(false, tx)),
        );
    }
    body.child(footer)
}

fn feedback(s: &Home) -> Option<String> {
    let undo = s.review_window()?.undo.as_ref()?;
    let action = match undo.decision {
        ReviewDecision::Drop => "Dropped",
        ReviewDecision::Keep => "Kept",
        ReviewDecision::SendToNext => "Added to Next",
    };
    let task = s
        .rows(List::All)
        .chain(s.rows(List::MaybeLater))
        .chain(s.rows(List::Dropped))
        .find(|task| task.id == undo.task_id)?;
    Some(format!("{action}  ·  {}", task.title))
}

fn empty(s: &Home, t: tok::Theme, accent: Color) -> El {
    let mut panel = col().gap(16.).pt(24.);
    let message = if s.pending {
        "Preparing review…"
    } else if s.review_window().is_some_and(|w| w.available) {
        panel = panel.child(
            row().child(
                button("review-more", "Browse again", accent, accent.alpha(0.1))
                    .on_press(Home::prepare_review),
            ),
        );
        "You’ve reached the end of this set."
    } else {
        "Nothing else to review here."
    };
    panel.child(text(message).color(t.text_secondary).wrap_anywhere())
}

fn candidate(
    s: &Home,
    task: &Task,
    item: &ReviewItem,
    selected: bool,
    t: tok::Theme,
    accent: Color,
) -> El {
    let id = task.id.clone();
    let age = (s.clock_ms - task.last_activity_ms).max(0) / 86_400_000;
    let when = match age {
        _ if task.maybe_later => "Maybe Later".to_owned(),
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        n => format!("{n} days ago"),
    };
    let title = text(task.title.clone())
        .font(rune::TextStyle::new(if selected { 18. } else { 16. }, 600.))
        .color(t.text);
    let mut details = col()
        .min_w(0.)
        .grow(1.)
        .gap(6.)
        .child(if selected {
            title.wrap_anywhere().key("review-title")
        } else {
            title.truncate()
        })
        .child(
            row()
                .center_y()
                .gap(6.)
                .child(rune::icon(&icons::FOLDER, 15.).color(t.text_secondary))
                .child(
                    text(format!(
                        "{}  ·  {when}",
                        s.org.name(&task.location()).unwrap_or("Unfiled")
                    ))
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .min_w(0.)
                    .truncate(),
                ),
        );
    if selected {
        details = details
            .child(notes(s, task, t, accent))
            .child(actions(item, t));
        return row()
            .key("review-card")
            .padding(17.)
            .radius(12.)
            .fill(accent.alpha(0.08))
            .border(1., accent.alpha(0.33))
            .child(details);
    }
    let pick = item.clone();
    row()
        .key(format!("candidate-{id}"))
        .gap(10.)
        .center_y()
        .px(15.)
        .py(14.)
        .border_sides([0., 0., 1., 0.], t.separator)
        .child(
            details
                .key(format!("review-task-{id}"))
                .role("button")
                .label(task.title.clone())
                .focusable(true)
                .on_press(move |s: &mut Home, tx: &mut Tx| {
                    tx.instant();
                    s.focus_review(id.clone());
                    tx.scroll_into_view("review-card");
                }),
        )
        .child(
            controls::tool(
                &format!("review-next-{}", task.id),
                &format!("Send {} to Next", task.title),
                &icons::NEXT,
                true,
                t,
                accent,
            )
            .radius(16.)
            .on_press(move |s: &mut Home| s.decide_item(pick.clone(), ReviewDecision::SendToNext)),
        )
}

fn notes(s: &Home, task: &Task, t: tok::Theme, accent: Color) -> El {
    let mut panel = col().gap(8.).py(6.);
    let records = s
        .journal
        .records
        .iter()
        .filter(|note| note.task_id.as_ref() == Some(&task.id));
    const PREVIEW_LENGTH: usize = 100;
    let mut more = task.note_count > 1;
    for note in records.take(if s.review.expanded { usize::MAX } else { 1 }) {
        let author = note
            .author_handle
            .as_ref()
            .map(|h| format!("@{h}"))
            .unwrap_or_else(|| author_name(&note.actor).into());
        more |= note.body.len() > PREVIEW_LENGTH || note.body.lines().count() > 1;
        let body = text(format!("{author}  ·  {}", note.body))
            .wrap_anywhere()
            .font(rune::TextStyle::new(14., 400.).lh(20.))
            .color(t.text);
        panel = panel.child(if more && !s.review.expanded {
            body.max_lines(3)
        } else {
            body
        });
    }
    if more {
        panel = panel.child(
            row().child(
                button(
                    "review-notes",
                    if s.review.expanded {
                        "Show less"
                    } else {
                        "Read notes"
                    },
                    accent,
                    Color::TRANSPARENT,
                )
                .px(0.)
                .h(22.)
                .on_press(|s: &mut Home| s.review.update(crate::review::Message::ToggleDetails)),
            ),
        );
    }
    panel
}

fn actions(item: &ReviewItem, t: tok::Theme) -> El {
    let key = item.task_id.clone();
    let drop = if t.card == Color::WHITE {
        Color::srgb(0xb62931)
    } else {
        Color::srgb(0xff8982)
    };
    let action = |key: &str, label: &str, color: Color, bg: Color, decision| {
        let item = item.clone();
        button(key, label, color, bg)
            .h(35.)
            .on_press(move |s: &mut Home| s.decide_item(item.clone(), decision))
    };
    row()
        .flex_wrap()
        .center_y()
        .gap(6.)
        .child(action(
            "review-drop",
            "←  Drop",
            drop,
            Color::TRANSPARENT,
            ReviewDecision::Drop,
        ))
        .child(action(
            "review-keep",
            "Keep  →",
            t.text,
            Color::TRANSPARENT,
            ReviewDecision::Keep,
        ))
        .child(
            button(
                "review-convert",
                "Convert to Note",
                t.text,
                Color::TRANSPARENT,
            )
            .px(5.)
            .on_press(move |s: &mut Home| {
                if let Some(task) = s.review_candidate(&key) {
                    s.convert(gtd_core::Conversion::note(
                        crate::id(),
                        task,
                        &s.journal.records,
                    ));
                }
            }),
        )
        .child(el().grow(1.))
        .child(action(
            "review-next",
            "↑  Send to Next",
            Color::WHITE,
            Color::srgb(0x0969df),
            ReviewDecision::SendToNext,
        ))
}

fn next_list(s: &Home, t: tok::Theme, accent: Color, height: f32) -> El {
    let count = s.rows(List::Next).count();
    let rail = col()
        .key("review-next-list")
        .fill(t.bg)
        .border_sides([0., 0., 0., 1.], t.separator)
        .px(24.)
        .pt(if height < 600. { 16. } else { 34. })
        .pb(20.)
        .child(
            row()
                .center_y()
                .gap(8.)
                .pb(18.)
                .border_sides([0., 0., 1., 0.], t.separator)
                .child(rune::icon(&icons::NEXT, 23.).color(accent))
                .child(
                    text("Next")
                        .font(rune::TextStyle::new(21., 600.))
                        .color(t.text)
                        .grow(1.),
                )
                .child(
                    text(if count == 0 {
                        String::new()
                    } else {
                        count.to_string()
                    })
                    .font(type_::LABEL)
                    .color(t.text_secondary),
                ),
        );
    if count == 0 {
        return rail.child(
            col()
                .grow(1.)
                .center()
                .gap(8.)
                .child(rune::icon(&EMPTY_NEXT, 128.))
                .child(text("Next is empty").font(type_::TITLE).color(t.text))
                .child(
                    text("Use ↑ to bring a task here.")
                        .font(type_::BODY)
                        .color(t.text_secondary),
                ),
        );
    }
    let mut list = col().min_h(0.).shrink().scroll(ScrollSpec::default());
    for task in s.rows(List::Next) {
        let mut entry = row()
            .key(format!("picked-{}", task.id))
            .py(15.)
            .gap(8.)
            .border_sides([0., 0., 1., 0.], t.separator)
            .child(icons::glyph(&icons::NEXT, accent))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(4.)
                    .child(
                        text(task.title.clone())
                            .font(type_::TITLE)
                            .wrap_anywhere()
                            .color(t.text),
                    )
                    .child(
                        text(s.org.name(&task.location()).unwrap_or("Unfiled"))
                            .font(type_::LABEL)
                            .color(t.text_secondary)
                            .truncate(),
                    ),
            );
        if let Some(pick) = s
            .review_window()
            .and_then(|w| w.picks.iter().find(|pick| pick.task_id == task.id))
            .cloned()
        {
            entry = entry.child(
                controls::tool(
                    &format!("review-return-{}", task.id),
                    "Return to Review",
                    &icons::CROSS,
                    false,
                    t,
                    accent,
                )
                .on_press(move |s: &mut Home| s.return_pick(pick.clone())),
            );
        }
        list = list.child(entry);
    }
    rail.child(list).child(el().h(18.)).child(
        button(
            "review-open-next",
            "Open Next",
            Color::WHITE,
            Color::srgb(0x0969df),
        )
        .h(39.)
        .on_press(|s: &mut Home, tx: &mut rune::Tx| {
            tx.instant();
            s.show_list(List::Next)
        }),
    )
}
