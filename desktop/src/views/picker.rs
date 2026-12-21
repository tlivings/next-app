use super::*;
use crate::reminders::{Pick, Picker};
use rune_headless::{DateValue, MonthGrid, TimeField, Weekday};

pub fn switch(on: bool, t: tok::Theme, accent: Color) -> El {
    row()
        .size(30., 18.)
        .radius(9.)
        .fill(if on {
            accent
        } else {
            t.text_secondary.alpha(0.4)
        })
        .child(
            el().absolute(if on { 14. } else { 2. }, 2.)
                .size(14., 14.)
                .radius(7.)
                .fill(Color::WHITE),
        )
}

pub fn bell(on: bool, t: tok::Theme, accent: Color) -> El {
    row()
        .key("reminder")
        .role("switch")
        .label("Reminder")
        .help(if on {
            "Turn off the reminder"
        } else {
            "Add a reminder. A date brings the task into Next. Add a time for a notification."
        })
        .checked(on)
        .focusable(true)
        .center_y()
        .gap(8.)
        .h(30.)
        .radius(6.)
        .hover(t.hover)
        .child(icons::glyph(
            &icons::BELL,
            if on { accent } else { t.text_secondary },
        ))
        .child(text("Reminder").font(type_::BODY).color(t.text_secondary))
        .child(el().grow(1.))
        .child(switch(on, t, accent))
}

fn shortcut<S: Pick>(
    key: &str,
    label: &str,
    day: DateValue,
    p: &Picker,
    t: tok::Theme,
    accent: Color,
) -> El {
    let active = day == p.day;
    button(
        key,
        label,
        if active { accent } else { t.text_secondary },
        if active {
            accent.alpha(0.12)
        } else {
            t.text.alpha(0.05)
        },
    )
    .grow(1.)
    .on_press(move |s: &mut S| {
        s.picker().select(day);
        s.reminder_changed();
    })
}

fn calendar<S: Pick>(p: &Picker, t: tok::Theme, accent: Color) -> El {
    let mut header = row().center_y().child(
        text(p.month.title())
            .grow(1.)
            .font(type_::BODY)
            .color(t.text),
    );
    for (key, label, delta) in [("prev-month", "‹", -1), ("next-month", "›", 1)] {
        if let Some(month) = p.month.add_months(delta).filter(|m| m.year >= 1970) {
            header = header.child(
                button(key, label, accent, Color::TRANSPARENT)
                    .label(month.title())
                    .on_press(move |s: &mut S| s.picker().month = month),
            );
        }
    }
    let mut names = row();
    for name in ["S", "M", "T", "W", "T", "F", "S"] {
        names = names.child(
            row()
                .w(0.)
                .grow(1.)
                .h(22.)
                .center()
                .child(text(name).font(type_::LABEL).color(t.text_secondary)),
        );
    }
    let mut grid = col().child(header).child(names);
    for week in MonthGrid::build(p.month, Weekday::Sunday).weeks {
        let mut line = row().h(30.);
        for cell in week {
            let mut slot = row().w(0.).grow(1.).center();
            if let Some(day) = cell.filter(|d| d.in_month).map(|d| d.date) {
                let selected = p.day == day;
                let color = if selected {
                    Color::WHITE
                } else if day == p.today {
                    accent
                } else {
                    t.text
                };
                slot = slot.child(
                    row()
                        .size(29., 29.)
                        .center()
                        .radius(15.)
                        .key(format!("day-{day}"))
                        .role("button")
                        .label(day.full_label())
                        .focusable(true)
                        .fill(if selected { accent } else { Color::TRANSPARENT })
                        .hover(accent.alpha(0.15))
                        .child(text(day.day().to_string()).font(type_::BODY).color(color))
                        .on_press(move |s: &mut S| {
                            s.picker().select(day);
                            s.reminder_changed();
                        }),
                );
            }
            line = line.child(slot);
        }
        grid = grid.child(line);
    }
    grid
}

pub fn picker<S: Pick>(p: &Picker, t: tok::Theme, accent: Color) -> El {
    let mut time = row().center_y().gap(8.).h(34.).child(
        text("Time")
            .font(type_::BODY)
            .color(t.text_secondary)
            .grow(1.),
    );
    if p.timed {
        time = time.child(
            TimeField::new(&p.time)
                .key("reminder-time")
                .label("Reminder time")
                .hour_12(true)
                .render_segment(move |seg| {
                    row()
                        .size(31., 28.)
                        .center()
                        .radius(5.)
                        .fill(if seg.active {
                            accent.alpha(0.18)
                        } else {
                            t.text.alpha(0.06)
                        })
                        .child(text(seg.display.to_owned()).font(type_::BODY).color(t.text))
                })
                .render_separator(move |sep| {
                    row().center().size(7., 28.).child(
                        text(match sep {
                            rune_headless::TimeSeparator::Colon => ":",
                            _ => " ",
                        })
                        .color(t.text_secondary),
                    )
                })
                .on_edit(|s: &mut S| &mut s.picker().time)
                .on_change(|s: &mut S, _| s.reminder_changed())
                .build(),
        );
    }
    time = time.child(
        row()
            .key("timed")
            .role("switch")
            .checked(p.timed)
            .label("Time")
            .focusable(true)
            .center()
            .size(34., 30.)
            .child(switch(p.timed, t, accent))
            .on_press(|s: &mut S| {
                let p = s.picker();
                p.timed = !p.timed;
                s.reminder_changed();
            }),
    );
    col()
        .gap(6.)
        .child(
            row()
                .gap(6.)
                .child(shortcut::<S>("today", "Today", p.today, p, t, accent))
                .child(shortcut::<S>(
                    "tomorrow",
                    "Tomorrow",
                    p.today.add_days(1).unwrap(),
                    p,
                    t,
                    accent,
                )),
        )
        .child(calendar::<S>(p, t, accent))
        .child(el().h(1.).fill(t.separator))
        .child(time)
}
