use super::*;
use gtd_core::{InactivityPolicy, RetentionPolicy};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Rule {
    Next,
    Later,
    Dropped,
    Completed,
}

impl Rule {
    pub const ALL: [Self; 4] = [Self::Next, Self::Later, Self::Dropped, Self::Completed];

    pub fn name(self) -> &'static str {
        match self {
            Self::Next => "Remove from Next",
            Self::Later => "Move to Maybe later",
            Self::Dropped => "Auto-delete dropped tasks",
            Self::Completed => "Auto-delete completed tasks",
        }
    }

    fn interval<'a>(
        self,
        aging: &'a mut InactivityPolicy,
        policy: &'a mut RetentionPolicy,
    ) -> &'a mut Option<u32> {
        match self {
            Self::Next => &mut aging.next_days,
            Self::Later => &mut aging.later_days,
            Self::Dropped => &mut policy.dropped,
            Self::Completed => &mut policy.completed,
        }
    }

    pub fn days(self, mut aging: InactivityPolicy, mut policy: RetentionPolicy) -> Option<u32> {
        *self.interval(&mut aging, &mut policy)
    }

    fn suggested(self) -> Option<u32> {
        match self {
            Self::Next => InactivityPolicy::default().next_days,
            Self::Later => InactivityPolicy::default().later_days,
            Self::Dropped => Some(RetentionPolicy::SUGGESTED_DROPPED_DAYS),
            Self::Completed => Some(RetentionPolicy::SUGGESTED_COMPLETED_DAYS),
        }
    }

    pub fn toggle(self, s: &mut Phone) {
        let value = self.interval(&mut s.aging, &mut s.policy);
        *value = if value.is_some() {
            None
        } else {
            self.days(s.host.read.aging, s.host.read.policy)
                .or_else(|| self.suggested())
        };
        s.policy_days[self as usize] =
            TextEdit::new(&value.map_or_else(String::new, |n| n.to_string()));
    }

    pub fn parsed(self, s: &Phone) -> Option<u32> {
        s.policy_days[self as usize]
            .text
            .trim()
            .parse()
            .ok()
            .filter(|n| *n > 0)
    }

    pub fn edit(self, s: &mut Phone) {
        if let Some(days) = self.parsed(s) {
            *self.interval(&mut s.aging, &mut s.policy) = Some(days);
        }
    }

    pub fn step(self, s: &mut Phone, increase: bool) {
        if let Some(days) = self.days(s.aging, s.policy) {
            let n = if increase {
                days.saturating_add(1)
            } else {
                days.saturating_sub(1).max(1)
            };
            *self.interval(&mut s.aging, &mut s.policy) = Some(n);
            s.policy_days[self as usize] = TextEdit::new(&n.to_string());
        }
    }
}

impl Phone {
    pub(super) fn load_policies(&mut self) {
        self.aging = self.host.read.aging;
        self.policy = self.host.read.policy;
        self.editing_rule = None;
        self.error = None;
        self.policy_days = Rule::ALL.map(|rule| {
            TextEdit::new(
                &rule
                    .days(self.aging, self.policy)
                    .map_or_else(String::new, |n| n.to_string()),
            )
        });
    }
}
