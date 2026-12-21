use super::*;

pub(super) fn timeline(mut list: El, s: &Home, t: tok::Theme, accent: Color) -> El {
    use gtd_core::task_view::Completion;
    let settings = s.settings();
    if !settings.active() && s.org.completed_project().is_none() && !s.today.is_empty() {
        list = list.child(col().pb(10.).child(movement(s, t, accent)));
    }
    let rows = s.task_view().timeline();
    let mut previous = None;
    if rows.is_empty() && settings.active() {
        return search::expand(
            list.child(
                text("No matching completions")
                    .font(type_::BODY)
                    .color(t.text_secondary),
            ),
            s,
            accent,
        );
    }
    if rows.is_empty() {
        return list.child(
            text("Nothing completed yet")
                .font(type_::BODY)
                .color(t.text_secondary),
        );
    }
    for row in rows {
        let (stamp, item) = match row {
            Completion::Task(task) => (
                task.completed_local.as_deref().unwrap(),
                task_row(s, task, t, accent),
            ),
            Completion::Project(p) => (p.completed_local.as_str(), project_row(s, p, t, accent)),
        };
        let (key, label) = period(&stamp[..10], &s.today, &s.yesterday);
        if previous != Some(key) {
            list = list.child(section_header(key, label, previous.is_none(), t));
            previous = Some(key);
        }
        list = list.child(item);
    }
    list
}

const WEEK: usize = 7;
const BAR_HEIGHT: f32 = 34.;

fn daily_counts(s: &Home, dates: &[String; WEEK]) -> ([usize; WEEK], [usize; WEEK]) {
    let mut added = [0; WEEK];
    let mut done = [0; WEEK];
    for task in [List::All, List::MaybeLater, List::Dropped, List::History]
        .into_iter()
        .flat_map(|list| s.rows(list))
    {
        if let Some(i) = dates.iter().position(|date| date == &task.created_local) {
            added[i] += 1;
        }
        if let Some(stamp) = &task.completed_local
            && let Some(i) = dates.iter().position(|date| stamp.starts_with(date))
        {
            done[i] += 1;
        }
    }
    (added, done)
}

fn legend(counts: [usize; WEEK], label: &str, color: Color, t: tok::Theme) -> El {
    row()
        .center_y()
        .gap(5.)
        .child(el().size(7., 7.).radius(2.).fill(color))
        .child(
            text(format!("{} {label}", counts.iter().sum::<usize>()))
                .font(type_::LABEL)
                .color(t.text),
        )
}

fn movement(s: &Home, t: tok::Theme, accent: Color) -> El {
    let today = rune_headless::DateValue::parse(&s.today).unwrap();
    let days: [_; WEEK] =
        std::array::from_fn(|i| today.add_days((i + 1) as i32 - WEEK as i32).unwrap());
    let dates = days.map(|day| day.to_string());
    let (added, done) = daily_counts(s, &dates);
    let peak = added.into_iter().chain(done).max().unwrap().max(1);
    let bar = |count: usize, color: Color| {
        let height = BAR_HEIGHT * count as f32 / peak as f32;
        col()
            .h(BAR_HEIGHT)
            .w(8.)
            .radius(2.)
            .fill(color.alpha(0.08))
            .justify_end()
            .child(el().size(8., height).radius(2.).fill(color))
    };
    let mut chart = row().w_full();
    for (i, day) in days.iter().enumerate() {
        let label: String = if i == WEEK - 1 {
            "Today".into()
        } else {
            ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                [day.weekday().num_days_from_monday() as usize]
                .into()
        };
        chart = chart.child(
            col()
                .w(0.)
                .grow(1.)
                .gap(3.)
                .label(format!(
                    "{} · {} added · {} completed",
                    dates[i], added[i], done[i]
                ))
                .child(
                    row()
                        .center()
                        .gap(3.)
                        .child(bar(added[i], t.text_secondary))
                        .child(bar(done[i], accent)),
                )
                .child(
                    row()
                        .center()
                        .child(text(label).font(type_::LABEL).color(t.text_secondary)),
                ),
        );
    }
    col()
        .key("task-movement")
        .gap(8.)
        .py(10.)
        .radius(10.)
        .fill(accent.alpha(0.05))
        .child(
            row()
                .center()
                .gap(14.)
                .child(legend(added, "added", t.text_secondary, t))
                .child(legend(done, "completed", accent, t)),
        )
        .child(chart)
}

fn period<'a>(date: &'a str, today: &str, yesterday: &str) -> (&'a str, &'a str) {
    if date == today {
        return ("today", "Today");
    }
    if date == yesterday {
        return ("yesterday", "Yesterday");
    }
    let now = rune_headless::DateValue::parse(today).unwrap();
    let start = now
        .add_days(-i32::from(now.weekday().num_days_from_monday()))
        .unwrap();
    if date >= start.to_string().as_str() {
        return ("this-week", "Earlier this week");
    }
    if date >= start.add_days(-7).unwrap().to_string().as_str() {
        return ("last-week", "Last week");
    }
    if date[..7] == today[..7] {
        return ("this-month", "Earlier this month");
    }
    (&date[..7], &date[..7])
}

pub(super) fn completion_date(stamp: &str, s: &Home) -> String {
    if stamp.starts_with(&s.today) || stamp.starts_with(&s.yesterday) {
        stamp[11..].into()
    } else {
        search::short_date(&stamp[..10], &s.today)
    }
}

fn project_row(s: &Home, p: &gtd_core::CompletedProject, t: tok::Theme, accent: Color) -> El {
    let id = p.id.clone();
    let mut title = col().grow(1.).min_w(0.).gap(2.).child(
        text(p.name.clone())
            .truncate()
            .color(t.text)
            .font(type_::TITLE),
    );
    if let Some(area) = area_caption(s, &p.area_id, &format!("project-{id}"), t) {
        title = title.child(area);
    }
    row()
        .key(format!("history-project-{id}"))
        .role("button")
        .label(format!("Completed project {}", p.name))
        .focusable(true)
        .h(reorder::HEIGHT)
        .center_y()
        .px(14.)
        .gap(12.)
        .radius(8.)
        .fill(t.card)
        .hover(accent.alpha(0.08))
        .on_press(move |s: &mut Home, tx: &mut rune::Tx| {
            tx.instant();
            s.choose_place(Location::Project(id.clone()))
        })
        .child(checked_circle(t, accent, false))
        .child(title)
        .child(text("Project").font(type_::LABEL).color(t.text_secondary))
        .child(
            text(completion_date(&p.completed_local, s))
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
}

#[test]
fn completed_periods_use_local_mondays_across_month_and_year_boundaries() {
    let group = |date| period(date, "2026-12-16", "2026-12-15").0;
    assert_eq!(group("2026-12-16"), "today");
    assert_eq!(group("2026-12-15"), "yesterday");
    assert_eq!(group("2026-12-14"), "this-week");
    assert_eq!(group("2026-12-13"), "last-week");
    assert_eq!(group("2026-12-07"), "last-week");
    assert_eq!(group("2026-12-06"), "this-month");
    assert_eq!(group("2026-11-30"), "2026-11");
    assert_eq!(
        period("2025-12-31", "2026-01-02", "2026-01-01").0,
        "this-week"
    );
}
