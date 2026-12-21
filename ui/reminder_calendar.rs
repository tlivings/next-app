use rune_headless::DateValue;
use std::collections::HashSet;

pub const PAGE_DAYS: i32 = 31;
const INLINE_DAYS: i32 = 3;

pub enum CalendarRow {
    Month(DateValue),
    Day(DateValue),
    Gap { start: DateValue, days: i32, open: bool },
}

fn ordinal(date: DateValue) -> i32 {
    let years = date.year() - 1;
    let months: i32 = (1..date.month())
        .map(|month| i32::from(DateValue::days_in_month(date.year(), month)))
        .sum();
    years * 365 + years / 4 - years / 100 + years / 400 + months + i32::from(date.day())
}

pub fn between(start: DateValue, end: DateValue, expanded: &HashSet<DateValue>) -> Vec<CalendarRow> {
    let mut rows = Vec::new();
    let mut previous = start;
    let mut remaining = ordinal(end) - ordinal(start) - 1;
    while remaining > 0 {
        if remaining > INLINE_DAYS || previous != start {
            let open = expanded.contains(&previous);
            rows.push(CalendarRow::Gap { start: previous, days: remaining, open });
            if !open { break; }
        }
        let page = remaining.min(PAGE_DAYS);
        for _ in 0..page {
            let day = previous.add_days(1).expect("day before existing reminder date");
            if day.first_of_month() != previous.first_of_month() {
                rows.push(CalendarRow::Month(day));
            }
            rows.push(CalendarRow::Day(day));
            previous = day;
        }
        remaining -= page;
    }
    if end.first_of_month() != previous.first_of_month() {
        rows.push(CalendarRow::Month(end));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_gap_opens_one_month_at_a_time() {
        let start = DateValue::parse("2026-12-30").unwrap();
        let end = start.add_days(36).unwrap();
        let mut expanded = HashSet::new();
        let closed = between(start, end, &expanded);
        assert!(matches!(closed[0], CalendarRow::Gap { days: 35, open: false, .. }));
        expanded.insert(start);
        let open = between(start, end, &expanded);
        assert_eq!(open.iter().filter(|row| matches!(row, CalendarRow::Day(_))).count(), 31);
        assert!(open.iter().any(|row| matches!(row, CalendarRow::Gap { days: 4, open: false, .. })));
        assert!(open.iter().any(|row| matches!(row, CalendarRow::Month(day) if day.month() == 1)));
    }

    #[test]
    fn calendar_distances_include_leap_days_and_year_boundaries() {
        let start = DateValue::parse("2023-12-31").unwrap();
        for days in [1, 60, 61, 366, 36525] {
            assert_eq!(ordinal(start.add_days(days).unwrap()) - ordinal(start), days);
        }
    }
}
