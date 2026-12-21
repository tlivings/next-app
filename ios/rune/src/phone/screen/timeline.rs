use super::*;
use gtd_core::task_view::TaskView;
use rune_headless::DateValue;

#[path = "../../../../../ui/reminder_calendar.rs"]
mod calendar;

fn schedule<'a>(view: &'a TaskView<'_>, task: &'a Task) -> Option<&'a str> {
    task.reminder_local.as_deref().or_else(|| {
        view.kept.iter().find(|slot| slot.id == task.id)?.reminder_local.as_deref()
    })
}

fn date(view: &TaskView<'_>, task: &Task) -> Option<DateValue> {
    DateValue::parse(schedule(view, task)?.split_whitespace().next()?)
}

impl Style {
    fn stamp(&self, date: DateValue, color: Color) -> El {
        col().w(38.).center()
            .child(self.label(date.weekday().full_name()[..3].to_uppercase(), 11., 600., color))
            .child(self.label(date.day().to_string(), 19., 500., color))
    }

    pub(super) fn scheduled_task(&self, s: &Phone, data: &TaskSnapshot, view: &TaskView<'_>, task: &Task, first: bool) -> El {
        let mut line = row().items_center().gap(4.);
        let day = date(view, task);
        let today = day == DateValue::parse(&data.today);
        if today { line = line.fill(self.blue.alpha(0.08)); }
        let stamp = day.filter(|_| first && !today)
            .map_or_else(|| el().w(38.), |d| self.stamp(d, self.t.text_secondary));
        let timed = schedule(view, task).is_some_and(|local| local.contains(' '));
        let rule = || el().size(1., 20.).fill(self.t.separator);
        line.child(stamp).child(col().center().gap(3.).child(rule())
            .child(el().size(7., 7.).radius(4.).fill(if timed { self.blue } else { self.t.text_secondary }))
            .child(rule()))
            .child(self.task_row(s, data, view, task).grow(1.).min_w(0.))
    }

    pub(super) fn reminder_timeline(&self, s: &Phone, data: &TaskSnapshot, view: &TaskView<'_>, page: El, mut list: El) -> El {
        let rows: Vec<_> = view.visible().collect();
        let today = DateValue::parse(&data.today);
        let context = today.filter(|_| !rows.is_empty()).map_or_else(|| "No upcoming reminders".into(),
            |d| format!("{} {}", DateValue::month_name(d.month()), d.day()));
        let header = row().items_center().min_h(64.).gap(8.).radius(10.).fill(self.blue.alpha(0.08))
            .children(today.map(|d| self.stamp(d, self.blue)))
            .child(el().size(9., 9.).radius(5.).fill(self.blue))
            .child(self.label("Today", 16., 600., self.blue))
            .child(self.label(context, 13., 450., self.t.text_secondary).min_w(0.).shrink().truncate());
        let mut previous = today;
        for (index, group) in rows.chunk_by(|a, b| date(view, a) == date(view, b)).enumerate() {
            let current = date(view, group[0]);
            if let Some((start, end)) = previous.zip(current) {
                for item in calendar::between(start, end, &s.reminder_gaps) {
                    list = list.child(match item {
                        calendar::CalendarRow::Month(d) => self.label(format!("{} {}", DateValue::month_name(d.month()), d.year()), 17., 650., self.t.text).pt(10.),
                        calendar::CalendarRow::Day(d) => row().min_h(36.).items_center().gap(8.)
                            .child(self.label(format!("{} {}", &d.weekday().full_name()[..3], d.day()), 12., 500., self.t.text_secondary).w(40.))
                            .child(el().size(4., 4.).radius(2.).fill(self.t.text_secondary.alpha(0.5))),
                        calendar::CalendarRow::Gap { start, days, open } => {
                            let count = days.min(calendar::PAGE_DAYS);
                            let label = if open { format!("Collapse {count} days") }
                                else if days > count { format!("{days} days without reminders · Show {count}") }
                                else { format!("{days} days without reminders") };
                            button(format!("gap-{start}"), &label, move |s, tx| {
                                tx.instant();
                                if !s.reminder_gaps.remove(&start) { s.reminder_gaps.insert(start); }
                            }).expanded(open).min_h(44.).items_center().gap(8.)
                                .child(icon(if open { &DOWN } else { &RIGHT }, 15.).color(self.t.text_secondary))
                                .child(self.label(label, 14., 500., self.t.text_secondary).min_w(0.).wrap())
                        }
                    });
                }
            }
            previous = current;
            list = list.children(self.task_section(s, data, view, index, group));
        }
        page.child(header).child(list)
    }
}
