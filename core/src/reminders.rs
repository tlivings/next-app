use super::*;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Reminder {
    At(i64),
    Day(String),
}

impl Reminder {
    pub fn from_local(db: &impl Queries, value: &str) -> Result<Self> {
        if value.contains(' ') {
            db.local_reminder_ms(value).map(Self::At)
        } else {
            Ok(Self::Day(value.into()))
        }
    }

    pub(crate) fn fields(&self) -> (Option<i64>, Option<&str>) {
        match self {
            Self::At(ms) => (Some(*ms), None),
            Self::Day(day) => (None, Some(day)),
        }
    }

    pub(crate) fn validate(&self, db: &Connection) -> Result<()> {
        const LAST_UTC_DAY_BEFORE_YEAR_10000: i64 = 253_402_214_400_000;
        let valid = match self {
            Self::At(ms) => (0..LAST_UTC_DAY_BEFORE_YEAR_10000).contains(ms),
            Self::Day(day) => db.query_row(
                "SELECT date(?1,'+0 days') IS ?1 AND ?1 BETWEEN '1970-01-01' AND '9999-12-30'",
                [day],
                |r| r.get(0),
            )?,
        };
        if valid { Ok(()) } else { Err(Error::Invalid) }
    }
}

pub struct Reminders<'a> {
    pub surfaced: Vec<&'a Task>,
    pub upcoming: Vec<&'a Task>,
}

pub fn reminders<'a>(tasks: impl Iterator<Item = &'a Task>, now_ms: i64) -> Reminders<'a> {
    let mut surfaced: Vec<_> = tasks.filter(|task| task.reminder_ms.is_some()).collect();
    surfaced.sort_by_key(|task| (task.reminder_ms, &task.id));
    let upcoming =
        surfaced.split_off(surfaced.partition_point(|task| task.reminder_ms <= Some(now_ms)));
    Reminders { surfaced, upcoming }
}

impl Library {
    pub fn local_reminder_ms(&self, value: &str) -> Result<i64> {
        let instant: Option<i64> = self.0.query_row(
            "WITH parsed AS (SELECT unixepoch(?1,'utc') AS seconds)
             SELECT CASE WHEN strftime('%Y-%m-%d %H:%M',seconds,'unixepoch','localtime')=?1
                         THEN seconds*1000 END FROM parsed",
            [value],
            |row| row.get(0),
        )?;
        instant.ok_or(Error::Invalid)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeliverReminder {
    pub task_id: String,
    pub reminder_version: i64,
}

#[derive(Debug, PartialEq)]
pub struct Notification {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Delivery {
    Pending,
    Uncertain,
    Confirmed,
}

/// Evidence from this host. Absence never proves delivery. Only a read
/// taken after a specific withdrawal request can settle that request.
pub enum NativeReminders {
    Unavailable,
    Denied,
    Observed {
        delivered: Vec<String>,
        requested_removals: Vec<String>,
    },
}

struct Observation {
    delivered: std::collections::HashSet<String>,
    withdrawn: Vec<String>,
}

impl NativeReminders {
    fn observation(self) -> Option<Observation> {
        let Self::Observed {
            delivered,
            mut requested_removals,
        } = self
        else {
            return None;
        };
        if delivered.is_empty() && requested_removals.is_empty() {
            return None;
        }
        let delivered: std::collections::HashSet<_> = delivered.into_iter().collect();
        requested_removals.retain(|id| !delivered.contains(id));
        Some(Observation {
            delivered,
            withdrawn: requested_removals,
        })
    }
}

impl DeliverReminder {
    fn should_post(&self, task: &Task, now_ms: i64) -> Result<bool> {
        if task.completed_ms.is_some()
            || task.reminder_version != self.reminder_version
            || task.reminder_day.is_some()
            || !task.reminder_due(now_ms)
        {
            return Err(Error::Stale);
        }
        Ok(task.delivery == Some(Delivery::Pending))
    }
}

impl Library {
    pub fn due_reminders(&self, access: Access, now_ms: i64) -> Result<Vec<DeliverReminder>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let mut query = self.0.prepare(
            "SELECT t.id,t.reminder_version FROM tasks t
             WHERE t.completed_ms IS NULL AND t.reminder_ms<=?
             AND NOT EXISTS (SELECT 1 FROM reminder_deliveries d
                 WHERE d.task_id=t.id AND d.reminder_version=t.reminder_version)
             ORDER BY t.reminder_ms,t.id LIMIT 32",
        )?;
        Ok(query
            .query_map([now_ms], |row| {
                Ok(DeliverReminder {
                    task_id: row.get(0)?,
                    reminder_version: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn deliver_reminder(
        &mut self,
        access: Access,
        command: &DeliverReminder,
        now_ms: i64,
    ) -> Result<Option<Notification>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let tx = self.begin_write()?;
        let task = tx
            .query_row(
                &format!("{TASK_SELECT} WHERE t.id=?"),
                [&command.task_id],
                task,
            )
            .optional()?
            .ok_or(Error::Missing)?;
        if !command.should_post(&task, now_ms)? {
            return Ok(None);
        }
        let id = tx.query_row(
            "INSERT INTO reminder_deliveries(task_id,reminder_version,attempted_ms)
             VALUES(?,?,?) RETURNING notification_id",
            params![task.id, task.reminder_version, now_ms],
            |row| row.get(0),
        )?;
        tx.commit()?;
        Ok(Some(Notification {
            id,
            title: task.title,
        }))
    }

    pub fn confirm_delivery(&mut self, access: Access, id: &str, now_ms: i64) -> Result<bool> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.write(|tx|Ok(tx.execute(
            "UPDATE reminder_deliveries SET confirmed_ms=? WHERE notification_id=? AND confirmed_ms IS NULL",
            params![now_ms, id],
        )? == 1))
    }
}

impl Library {
    pub fn reconcile_reminders(
        &mut self,
        access: Access,
        native: NativeReminders,
        now: i64,
    ) -> Result<bool> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let Some(observation) = native.observation() else {
            return Ok(false);
        };
        if !self.can_run_shared_jobs()? {
            return Ok(false);
        }
        let tx = self.begin_write()?;
        let mut changed = false;
        for id in &observation.delivered {
            // Requeue late deliveries for a superseded version, never its replacement.
            tx.execute("INSERT OR IGNORE INTO notification_removals
                SELECT d.notification_id FROM reminder_deliveries d JOIN tasks t ON t.id=d.task_id
                WHERE d.notification_id=? AND (t.reminder_version<>d.reminder_version OR t.reminder_ms IS NULL)",[id])?;
            changed |= tx.execute(
                "UPDATE reminder_deliveries SET confirmed_ms=?
                WHERE notification_id=? AND confirmed_ms IS NULL",
                params![now, id],
            )? != 0;
        }
        for id in observation.withdrawn {
            if tx.execute(
                "DELETE FROM notification_removals WHERE notification_id=?",
                [&id],
            )? != 0
            {
                tx.execute("DELETE FROM reminder_deliveries WHERE notification_id=? AND NOT EXISTS
                    (SELECT 1 FROM tasks t WHERE t.id=reminder_deliveries.task_id AND t.reminder_version=reminder_deliveries.reminder_version AND t.reminder_ms IS NOT NULL)",[&id])?;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn notification_removals(&self, access: Access) -> Result<Vec<String>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.check_authority()?;
        let mut query = self
            .0
            .prepare("SELECT notification_id FROM notification_removals")?;
        Ok(query
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn removal_requested(&mut self, access: Access, ids: &[String]) -> Result<()> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let tx = self.begin_write()?;
        for id in ids {
            tx.execute(
                "DELETE FROM notification_removals WHERE notification_id=?",
                [id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
