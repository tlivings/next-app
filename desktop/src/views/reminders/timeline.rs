use super::*;

#[path = "../../../../ui/reminder_calendar.rs"]
mod calendar;
use calendar::{CalendarRow, PAGE_DAYS};
const DATE_WIDTH: f32 = 42.;
const COLUMN_GAP: f32 = 6.;
const TRACK_WIDTH: f32 = 7.;
const INSET: f32 = 12.;

fn stamp(date: DateValue, color: Color) -> El {
    col()
        .center()
        .w(DATE_WIDTH)
        .child(
            text(weekday(date).to_uppercase())
                .font(type_::LABEL)
                .color(color),
        )
        .child(
            text(date.day().to_string())
                .font(rune::TextStyle::new(23., 500.))
                .color(color),
        )
}

fn column(day: El, height: f32, size: f32, color: Color, t: tok::Theme) -> El {
    let line = || el().w(1.).h((height - size) / 2. - 4.).fill(t.separator);
    row().center_y().gap(COLUMN_GAP).child(day).child(
        col()
            .w(TRACK_WIDTH)
            .center()
            .gap(4.)
            .child(line())
            .child(el().size(size, size).radius(size / 2.).fill(color))
            .child(line()),
    )
}

pub(in crate::views) fn today(date: DateValue, empty: bool, t: tok::Theme, accent: Color) -> El {
    let context = if empty {
        "No upcoming reminders".to_owned()
    } else {
        format!("{} {}", DateValue::month_name(date.month()), date.day())
    };
    let mut header = row()
        .key("schedule-today")
        .h(64.)
        .px(INSET)
        .center_y()
        .gap(COLUMN_GAP)
        .fill(accent.alpha(0.08))
        .child(stamp(date, accent))
        .child(
            row().w(TRACK_WIDTH).center().child(
                el().size(16., 16.)
                    .radius(8.)
                    .fill(accent.alpha(0.16))
                    .center()
                    .child(el().size(10., 10.).radius(5.).fill(accent)),
            ),
        )
        .child(
            text("Today")
                .pl(26.)
                .font(rune::TextStyle::new(15., 600.))
                .color(accent),
        )
        .child(
            text(context)
                .font(type_::BODY)
                .color(t.text_secondary)
                .min_w(0.)
                .truncate(),
        );
    if !empty {
        header = header.child(
            el().absolute(
                INSET + DATE_WIDTH + COLUMN_GAP + (TRACK_WIDTH - 1.) / 2.,
                40.,
            )
            .size(1., 24.)
            .fill(accent.alpha(0.28)),
        );
    }
    header
}

pub(super) fn task_date(
    date: DateValue,
    first: bool,
    timed: bool,
    t: tok::Theme,
    accent: Color,
) -> El {
    let day = if first {
        stamp(date, t.text_secondary).key(format!("schedule-date-{date}"))
    } else {
        el().w(DATE_WIDTH)
    };
    column(
        day,
        72.,
        TRACK_WIDTH,
        if timed { accent } else { t.text_secondary },
        t,
    )
}

fn quiet_day(date: DateValue, t: tok::Theme) -> El {
    let day = row()
        .w(DATE_WIDTH)
        .items_baseline()
        .justify_end()
        .gap(4.)
        .child(
            text(weekday(date).to_uppercase())
                .font(rune::TextStyle::new(10., 500.))
                .color(t.text_secondary),
        )
        .child(
            text(date.day().to_string())
                .font(type_::BODY)
                .color(t.text_secondary),
        );
    column(day, 36., 5., t.text_secondary.alpha(0.45), t)
        .key(format!("quiet-{date}"))
        .px(INSET)
}

fn gap(start: DateValue, count: i32, open: bool, t: tok::Theme) -> El {
    let unit = if count == 1 { "day" } else { "days" };
    let label = if open {
        format!("Collapse {} {unit}   ⌃", count.min(PAGE_DAYS))
    } else if count > PAGE_DAYS {
        format!("{count} days without reminders · Show {PAGE_DAYS}   ⌄")
    } else {
        format!("{count} {unit} without reminders   ⌄")
    };
    let dots = (0..9).fold(col().w(TRACK_WIDTH).center().gap(4.), |line, _| {
        line.child(
            el().size(2., 2.)
                .radius(1.)
                .fill(t.text_secondary.alpha(0.6)),
        )
    });
    row()
        .pl(INSET + DATE_WIDTH + COLUMN_GAP)
        .center_y()
        .gap(20.)
        .child(dots)
        .child(
            button(
                &format!("gap-{start}"),
                &label,
                t.text_secondary,
                Color::TRANSPARENT,
            )
            .expanded(open)
            .on_press(move |s: &mut Home| {
                s.toggle_section(crate::home::Section::Gap(start));
            }),
        )
}

fn month_heading(list: El, date: DateValue, t: tok::Theme) -> El {
    let label = format!("{} {}", DateValue::month_name(date.month()), date.year());
    list.child(
        row()
            .key(format!("month-{date}"))
            .pl(INSET + DATE_WIDTH + COLUMN_GAP)
            .center_y()
            .gap(28.)
            .child(
                row()
                    .w(TRACK_WIDTH)
                    .center()
                    .child(el().h(36.).w(1.).fill(t.separator)),
            )
            .child(text(label).font(type_::LABEL).color(t.text_secondary))
            .child(el().grow(1.).h(1.).fill(t.separator)),
    )
}

fn between(mut list: El, previous: DateValue, date: DateValue, s: &Home, t: tok::Theme) -> El {
    for row in calendar::between(previous, date, &s.sections.open_gaps) {
        list = match row {
            CalendarRow::Month(day) => month_heading(list, day, t),
            CalendarRow::Day(day) => list.child(quiet_day(day, t)),
            CalendarRow::Gap { start, days, open } => list.child(gap(start, days, open, t)),
        };
    }
    list
}

pub(in crate::views) fn schedule(
    mut list: El,
    s: &Home,
    t: tok::Theme,
    accent: Color,
) -> (El, usize) {
    let tasks = s.visible();
    let count = tasks.len();
    let Some(mut previous) = DateValue::parse(&s.today) else {
        return (list, 0);
    };
    for task in tasks {
        let (date, _) = local_parts(schedule_label(task, s));
        if date != previous {
            list = between(list, previous, date, s, t);
        }
        list = list.child(reminder_row(task, s, t, accent, date != previous));
        previous = date;
    }
    (list, count)
}
