//! Destination-local alerts. Reading a batch never changes review or task state.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const COMPLETION: u8 = 1;
pub const MENTION: u8 = 2;
pub const REMINDER: u8 = 4;
pub const CATEGORIES: [(u8, &str); 3] = [
    (COMPLETION, "Agent completions"),
    (MENTION, "Mentions"),
    (REMINDER, "Timed reminders"),
];

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preferences {
    pub mask: u8,
    pub handle: String,
}

impl Preferences {
    pub fn valid(&self) -> bool {
        self.mask <= 7
            && self.handle.len() <= 128
            && (!self.handle.is_empty() || self.mask & MENTION == 0)
            && self
                .handle
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
    }
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cursor {
    library: String,
    through: i64,
    due: BTreeSet<(String, i64)>,
    pub preferences: Preferences,
}

pub fn message(mask: u8) -> &'static str {
    match mask {
        COMPLETION => "An agent completed a task",
        MENTION => "You were mentioned",
        REMINDER => "A task reminder is due",
        _ => "You have new activity",
    }
}

impl Library {
    /// Persist the returned cursor before posting. Enabling a category starts
    /// at the current snapshot, including already overdue occurrences.
    pub fn alert_batch(
        &self,
        access: Access,
        prior: &Cursor,
        preferences: Preferences,
        now: i64,
    ) -> Result<(Cursor, u8)> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        if !preferences.valid() {
            return Err(Error::Invalid);
        }
        let tx = self.0.unchecked_transaction()?;
        let library: String = tx.query_row("SELECT library FROM host", [], |r| r.get(0))?;
        let through: i64 =
            tx.query_row("SELECT coalesce(max(sequence),0) FROM changes", [], |r| {
                r.get(0)
            })?;
        let mut eligible = prior.preferences.mask & preferences.mask;
        if prior.library != library || through < prior.through {
            eligible = 0;
        }
        if prior.preferences.handle != preferences.handle {
            eligible &= !MENTION;
        }
        let mut batch = 0;
        if eligible & (MENTION | COMPLETION) != 0 && through > prior.through {
            let mut stmt = tx.prepare("SELECT c.kind, CASE WHEN c.kind IN ('CaptureTask','RenameTask') THEN c.title ELSE r.body END
                FROM review_activity r JOIN changes c USING(sequence)
                WHERE r.sequence>? AND c.kind!='Redacted'")?;
            let mut rows = stmt.query([prior.through])?;
            let handle = preferences.handle.to_lowercase();
            while let Some(row) = rows.next()? {
                if row.get::<_, String>(0)? == "CompleteTask" && eligible & COMPLETION != 0 {
                    batch |= COMPLETION;
                } else if eligible & MENTION != 0
                    && let Some(body) = row.get::<_, Option<String>>(1)?
                    && participants::mention_offsets(&body).contains_key(&handle)
                {
                    batch |= MENTION;
                }
            }
        }
        let mut due = BTreeSet::new();
        if preferences.mask & REMINDER != 0 {
            let mut stmt = tx.prepare(
                "SELECT id,reminder_version,reminder_ms FROM tasks
                WHERE completed_ms IS NULL AND reminder_ms IS NOT NULL AND reminder_day IS NULL",
            )?;
            for row in stmt.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get::<_, i64>(2)?)))? {
                let (item, when) = row?;
                // A clock adjustment must not rearm an already posted occurrence.
                if prior.due.contains(&item) && prior.library == library {
                    due.insert(item);
                } else if when <= now {
                    if eligible & REMINDER != 0 {
                        batch |= REMINDER;
                    }
                    due.insert(item);
                }
            }
        }
        Ok((
            Cursor {
                library,
                through,
                due,
                preferences,
            },
            batch,
        ))
    }
}
