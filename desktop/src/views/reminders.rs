use super::*;
use gtd_core::{Delivery, Task};
use rune_headless::{DateValue, TimeValue};
use rune_notify::Permission;

fn delivery_status(s: &Home, delivery: Delivery, t: tok::Theme, accent: Color) -> El {
    let message = match delivery {
        Delivery::Confirmed => "Delivered to Notification Center",
        Delivery::Uncertain => "Delivery unconfirmed. Set a new time to notify again.",
        Delivery::Pending => match s.permission {
            Permission::NotDetermined => {
                return col()
                    .gap(4.)
                    .child(
                        text("Notifications show task titles while Next is running.")
                            .wrap_anywhere()
                            .font(type_::LABEL)
                            .color(t.text_secondary),
                    )
                    .child(
                        button(
                            "enable-notifications",
                            "Enable notifications",
                            accent,
                            Color::TRANSPARENT,
                        )
                        .on_press(|s: &mut Home| crate::notifications::enable(s.worker.clone())),
                    );
            }
            Permission::Denied => "Notifications are off. Allow Next in System Settings.",
            p if p.is_allowed() => "Notification pending · Keep Next running",
            _ => "Open Next.app for system notifications.",
        },
    };
    text(message)
        .wrap_anywhere()
        .font(type_::LABEL)
        .color(t.text_secondary)
}

fn local_parts(value: &str) -> (DateValue, Option<TimeValue>) {
    let mut parts = value.split_whitespace();
    (
        DateValue::parse(parts.next().unwrap()).unwrap(),
        parts.next().and_then(TimeValue::parse),
    )
}

fn when(value: &str) -> String {
    let (date, time) = local_parts(value);
    let mut label = format!(
        "{} {}, {}",
        DateValue::month_short_name(date.month()),
        date.day(),
        date.year()
    );
    if let Some(time) = time {
        label.push_str(&format!("  ·  {}", time.format_12(false)));
    }
    label
}

fn weekday(date: DateValue) -> &'static str {
    &date.weekday().full_name()[..3]
}

fn relative(date: DateValue, today: DateValue) -> String {
    if date == today {
        return "Today".into();
    }
    if Some(date) == today.add_days(1) {
        return "Tomorrow".into();
    }
    if Some(date) == today.add_days(-1) {
        return "Yesterday".into();
    }
    let mut label = format!(
        "{}, {} {}",
        weekday(date),
        DateValue::month_short_name(date.month()),
        date.day()
    );
    if date.year() != today.year() {
        label.push_str(&format!(", {}", date.year()));
    }
    label
}

pub(super) fn inline(local: &str, s: &Home, accent: Color) -> El {
    let (date, time) = local_parts(local);
    let mut label = relative(date, DateValue::parse(&s.today).unwrap());
    if let Some(time) = time {
        label.push_str(" at ");
        label.push_str(time.format_12(false).trim_start_matches('0'));
    }
    let mut line = row().center_y().gap(4.).min_w(0.);
    if s.list == List::All {
        line = line.child(rune::icon(&icons::BELL, 14.).color(accent));
    }
    line.child(
        text(label)
            .font(type_::LABEL)
            .color(accent)
            .min_w(0.)
            .truncate(),
    )
}

fn saved_date(local: &str, t: tok::Theme, accent: Color) -> El {
    let date = when(local);
    row()
        .center_y()
        .gap(8.)
        .child(icons::glyph(&icons::BELL, accent))
        .child(
            row()
                .key("edit-reminder")
                .role("button")
                .label(format!("Change reminder, {date}"))
                .help("Reschedule this reminder")
                .focusable(true)
                .min_w(0.)
                .grow(1.)
                .center_y()
                .min_h(30.)
                .radius(5.)
                .hover(t.hover)
                .child(
                    text(date)
                        .font(type_::BODY)
                        .color(accent)
                        .wrap_anywhere()
                        .w_full(),
                )
                .on_press(Home::begin_reminder),
        )
        .child(
            row()
                .key("reminder")
                .role("switch")
                .label("Reminder")
                .help("A date brings this task into Next. Add a time for a notification.")
                .checked(true)
                .focusable(true)
                .h(30.)
                .center_y()
                .child(picker::switch(true, t, accent))
                .on_press(|s: &mut Home| {
                    s.begin_reminder();
                    s.clear_reminder();
                }),
        )
}

pub fn inspector(s: &Home, task: &Task, t: tok::Theme, accent: Color) -> El {
    let Some(draft) = &s.reminder else {
        let Some(local) = &task.reminder_local else {
            return picker::bell(false, t, accent).on_press(Home::begin_reminder);
        };
        let mut group = col().child(saved_date(local, t, accent));
        if let Some(delivery) = task.delivery {
            group = group.child(delivery_status(s, delivery, t, accent));
        }
        return group;
    };
    let mut panel = col().gap(8.);
    let action = if let Some(current) = &draft.edit.conflict {
        let value = current.as_deref().unwrap_or("Off");
        panel = panel.child(
            text(format!("Saved reminder · {value}"))
                .key("saved-reminder")
                .font(type_::BODY)
                .color(t.text),
        );
        "Replace"
    } else {
        "Save"
    };
    panel
        .child(picker::bell(true, t, accent).on_press(|s: &mut Home| {
            if s.detail().is_some_and(|task| task.reminder_ms.is_some()) {
                s.clear_reminder()
            } else {
                s.cancel_reminder()
            }
        }))
        .child(picker::picker::<Home>(&draft.picker, t, accent))
        .child(
            row()
                .justify_end()
                .gap(6.)
                .child(
                    button(
                        "cancel-reminder",
                        "Cancel",
                        t.text_secondary,
                        Color::TRANSPARENT,
                    )
                    .on_press(Home::cancel_reminder),
                )
                .child(
                    button("save-reminder", action, Color::WHITE, accent)
                        .on_press(Home::save_reminder),
                ),
        )
}

pub fn actions(task: &Task, accent: Color) -> El {
    let id = task.id.clone();
    let parent = id.clone();
    row()
        .center_y()
        .gap(6.)
        .child(
            button("complete-reminder-task", "Complete", Color::WHITE, accent)
                .px(9.)
                .on_press(move |s: &mut Home| s.complete_task(&id)),
        )
        .child(
            button(
                "show-reminder-task",
                "Show in All tasks",
                accent,
                Color::TRANSPARENT,
            )
            .px(4.)
            .on_press(move |s: &mut Home, tx: &mut rune::Tx| s.open_parent(&parent, tx)),
        )
}

pub(super) mod timeline;

fn schedule_label<'a>(task: &'a Task, s: &'a Home) -> &'a str {
    task.reminder_local
        .as_deref()
        .or_else(|| {
            s.kept
                .iter()
                .find(|k| k.id == task.id)?
                .reminder_local
                .as_deref()
        })
        .expect("scheduled or retained reminder")
}

fn reminder_row(task: &Task, s: &Home, t: tok::Theme, accent: Color, first: bool) -> El {
    let local = schedule_label(task, s);
    let schedule = s.list == List::Reminders;
    let id = task.id.clone();
    let item = row()
        .key(format!("reminder-{id}"))
        .help(if task.reminder_ms.is_some_and(|at| at <= s.clock_ms) {
            "This reminder is due and appears in Next."
        } else {
            "Open this task and its reminder"
        })
        .role("button")
        .label(format!("{} {local}", task.title))
        .focusable(true)
        .center_y()
        .h(if schedule { 72. } else { reorder::HEIGHT })
        .px(12.)
        .gap(8.)
        .radius(7.)
        .on_press(move |s: &mut Home, tx: &mut rune::Tx| {
            s.select(id.clone(), tx);
        });
    let key = task.id.clone();
    let done = if task.completed_ms.is_some() {
        completed_control(s, task, t, accent, format!("checked-reminder-{key}"))
    } else {
        completion_control(t, accent)
            .key(format!("complete-reminder-{key}"))
            .role("checkbox")
            .checked(false)
            .focusable(true)
            .label(format!("Complete {}", task.title))
            .on_press(move |s: &mut Home| {
                if !s.editing() {
                    s.complete_task(&key);
                }
            })
    };
    let mut item = bulk::selectable(item, &task.id, s, t, accent);
    let label = if schedule {
        let (date, time) = local_parts(local);
        if local.starts_with(&s.today) && !s.selection.ids.contains(&task.id) {
            item = item.fill(accent.alpha(0.08));
        }
        item = item.child(timeline::task_date(date, first, time.is_some(), t, accent));
        time.map(|time| {
            row()
                .center_y()
                .gap(4.)
                .child(rune::icon(&icons::CLOCK, 14.).color(accent))
                .child(
                    text(time.format_12(false).trim_start_matches('0').to_owned())
                        .font(type_::LABEL)
                        .color(accent),
                )
        })
    } else {
        Some(inline(local, s, accent))
    };
    item.child(done).child(task_title(s, task, t, label))
}

fn next_heading(
    key: &str,
    label: &str,
    icon: &'static rune::Icon,
    t: tok::Theme,
    accent: Color,
) -> El {
    row()
        .key(key)
        .h(36.)
        .px(12.)
        .gap(7.)
        .center_y()
        .fill(t.text.alpha(0.04))
        .child(rune::icon(icon, 15.).color(accent))
        .child(text(label).font(type_::LABEL).color(t.text_secondary))
}

pub fn next(mut list: El, s: &Home, tasks: &[&Task], t: tok::Theme, accent: Color) -> (El, usize) {
    let groups = s.reminders();
    let extra = groups.surfaced.iter().filter(|task| !task.next).count();
    if !groups.surfaced.is_empty() {
        list = list.child(next_heading(
            "surfaced",
            "Reminders",
            &icons::BELL,
            t,
            accent,
        ));
        for task in groups.surfaced {
            list = list.child(reminder_row(task, s, t, accent, false));
        }
        if !tasks.is_empty() {
            list = list.child(next_heading("chosen", "Next", &icons::NEXT, t, accent));
        }
    }
    let (mut list, count) = active_tasks(list, s, tasks, t, accent);
    if !groups.upcoming.is_empty() {
        let arrow = if s.sections.upcoming_open {
            "⌄"
        } else {
            "›"
        };
        let label = format!("{arrow}   Upcoming reminders");
        list = list.child(
            button("upcoming", &label, t.text_secondary, Color::TRANSPARENT).on_press(
                |s: &mut Home| {
                    s.toggle_section(crate::home::Section::Upcoming);
                },
            ),
        );
        if s.sections.upcoming_open {
            for task in groups.upcoming {
                list = list.child(reminder_row(task, s, t, accent, false));
            }
        }
    }
    (list, count + extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_dates_cross_the_year_without_hiding_distant_years() {
        let today = DateValue::parse("2026-12-31").unwrap();
        for (offset, expected) in [
            (-1, "Yesterday"),
            (0, "Today"),
            (1, "Tomorrow"),
            (2, "Sat, Jan 2, 2027"),
            (-10, "Mon, Dec 21"),
        ] {
            assert_eq!(relative(today.add_days(offset).unwrap(), today), expected);
        }
    }
}
