use super::*;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PriorDisposition {
    Active,
    Next,
    MaybeLater,
    AutoShelved,
}

impl PriorDisposition {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Next => "next",
            Self::AutoShelved => "auto",
            Self::MaybeLater => "later",
            Self::Active => "active",
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Dropped {
    pub id: String,
    pub at_ms: i64,
    pub actor: String,
    pub expires_local: Option<String>,
    pub expires_ms: Option<i64>,
    pub prior: PriorDisposition,
    pub reminder: Option<Reminder>,
}

pub(super) fn dropped(row: &rusqlite::Row) -> rusqlite::Result<Option<Dropped>> {
    let Some(id) = row.get("drop_id")? else {
        return Ok(None);
    };
    let prior = match row.get::<_, String>("disposition")?.as_str() {
        "next" => PriorDisposition::Next,
        "later" => PriorDisposition::MaybeLater,
        "auto" => PriorDisposition::AutoShelved,
        _ => PriorDisposition::Active,
    };
    let day: Option<String> = row.get("prior_day")?;
    let instant: Option<i64> = row.get("prior_ms")?;
    Ok(Some(Dropped {
        id,
        prior,
        at_ms: row.get("dropped_ms")?,
        actor: row.get("dropped_by")?,
        expires_local: row.get("expires_local")?,
        expires_ms: row.get("expires_ms")?,
        reminder: day.map(Reminder::Day).or_else(|| instant.map(Reminder::At)),
    }))
}

impl Dropped {
    pub fn restore(&self, make_next: bool) -> Edit {
        Edit::RestoreTask {
            drop_id: self.id.clone(),
            make_next,
        }
    }
}

impl Task {
    pub fn toggle_next(&self) -> Edit {
        self.next_offer().edit()
    }

    pub(super) fn restore(&mut self, drop_id: &str, make_next: bool) -> Result<()> {
        let saved = self
            .dropped
            .take()
            .filter(|d| d.id == drop_id)
            .ok_or(Error::Stale)?;
        self.next = make_next;
        if let Some(reminder) = saved.reminder {
            let (ms, day) = reminder.fields();
            self.reminder_ms = ms;
            self.reminder_day = day.map(str::to_owned);
            self.reminder_version += 1;
        }
        Ok(())
    }
}

pub(super) fn persist(
    tx: &Connection,
    input: &Update,
    prior: Option<PriorDisposition>,
    now: i64,
) -> Result<()> {
    match prior {
        Some(prior) => {
            let expiry = deadline(now, policy(tx)?.dropped)?;
            tx.execute(
                "INSERT INTO task_drops(task_id,drop_id,expires_ms,disposition,prior_ms,prior_day)
                SELECT id,?,?,?,reminder_ms,reminder_day
                FROM tasks WHERE id=?",
                params![input.operation_id, expiry, prior.name(), input.task_id],
            )?;
        }
        None if matches!(input.edit, Edit::RestoreTask { .. }) => {
            tx.execute("DELETE FROM task_drops WHERE task_id=?", [&input.task_id])?;
            tx.execute("UPDATE tasks SET area_id=coalesce((SELECT area_id FROM projects WHERE id=tasks.project_id),area_id),project_id=NULL
                WHERE id=? AND project_id IN (SELECT id FROM projects WHERE completion_id IS NOT NULL)", [&input.task_id])?;
        }
        _ => {}
    }
    Ok(())
}

pub(super) const DAY_MS: i64 = 86_400_000;

fn deadline(start: i64, days: Option<u32>) -> Result<Option<i64>> {
    days.map(|n| {
        start
            .checked_add(i64::from(n) * DAY_MS)
            .ok_or(Error::Invalid)
    })
    .transpose()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetentionPolicy {
    pub revision: i64,
    pub dropped: Option<u32>,
    pub completed: Option<u32>,
}

fn policy(db: &Connection) -> Result<RetentionPolicy> {
    Ok(db.query_row(
        "SELECT revision,days,completed_days FROM retention_policy WHERE id=1",
        [],
        |r| {
            Ok(RetentionPolicy {
                revision: r.get(0)?,
                dropped: r.get(1)?,
                completed: r.get(2)?,
            })
        },
    )?)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct CompletedPreview {
    days: Option<u32>,
    tasks: Vec<(String, i64, i64, bool)>,
    notes: Vec<(String, i64)>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RetentionPreview {
    revision: i64,
    pub due_titles: Vec<String>,
    pub days: Option<u32>,
    drops: Vec<(String, i64, Option<i64>, bool)>,
    notes: Vec<(String, i64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completed: Option<CompletedPreview>,
}

impl RetentionPreview {
    pub fn confirmation(
        self,
        policy: RetentionPolicy,
        id: impl FnOnce() -> String,
    ) -> Option<(String, Self)> {
        (policy.revision == self.revision
            && policy.dropped == self.days
            && self
                .completed
                .as_ref()
                .is_none_or(|preview| preview.days == policy.completed))
        .then(|| (id(), self))
    }

    pub fn count(&self) -> usize {
        self.drops.len()
    }
    pub fn note_count(&self) -> usize {
        self.notes.len()
    }
    pub fn completed_count(&self) -> usize {
        self.completed.as_ref().map_or(0, |p| p.tasks.len())
    }
    pub fn completed_note_count(&self) -> usize {
        self.completed.as_ref().map_or(0, |p| p.notes.len())
    }
    pub fn due(&self) -> usize {
        self.due_titles.len()
    }
}

enum PreviewScope {
    Drops,
    Completed,
    Both,
}

impl RetentionPolicy {
    /// Suggested intervals when an owner turns on a previously disabled rule.
    pub const SUGGESTED_DROPPED_DAYS: u32 = 90;
    pub const SUGGESTED_COMPLETED_DAYS: u32 = 365;

    fn preview_scope(self, proposed: Self) -> Result<PreviewScope> {
        if self.revision != proposed.revision {
            return Err(Error::Stale);
        }
        if proposed.dropped == Some(0) || proposed.completed == Some(0) {
            return Err(Error::Invalid);
        }
        // Reapplying the same period still reviews newly dropped content.
        Ok(if self.completed == proposed.completed {
            PreviewScope::Drops
        } else if self.dropped == proposed.dropped {
            PreviewScope::Completed
        } else {
            PreviewScope::Both
        })
    }
}

fn preview(db: &Connection, proposed: RetentionPolicy, now: i64) -> Result<RetentionPreview> {
    let saved = policy(db)?;
    let scope = saved.preview_scope(proposed)?;
    let days = proposed.dropped;
    let mut due_titles = Vec::new();
    let completed = if matches!(scope, PreviewScope::Completed | PreviewScope::Both) {
        Some(preview_completed(
            db,
            proposed.completed,
            now,
            &mut due_titles,
        )?)
    } else {
        None
    };
    let revision = saved.revision;
    if matches!(scope, PreviewScope::Completed) {
        return Ok(RetentionPreview {
            revision,
            days,
            due_titles,
            completed,
            drops: vec![],
            notes: vec![],
        });
    }
    let mut drops = Vec::new();
    let mut stmt=db.prepare("SELECT d.drop_id,t.revision,c.at_ms,t.title FROM task_drops d JOIN tasks t ON t.id=d.task_id JOIN changes c ON c.operation_id=d.drop_id ORDER BY d.drop_id")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let expiry = deadline(r.get(2)?, days)?;
        let due = expiry.is_some_and(|x| x <= now);
        if due {
            due_titles.push(r.get(3)?);
        }
        drops.push((r.get(0)?, r.get(1)?, expiry, due));
    }
    let notes=db.prepare("SELECT n.id,n.revision FROM note_history n JOIN task_drops USING(task_id) ORDER BY n.id")?
        .query_map([],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(RetentionPreview {
        due_titles,
        completed,
        revision,
        days,
        drops,
        notes,
    })
}

fn completed_cutoff(now: i64, days: u32) -> Option<i64> {
    now.checked_sub(i64::from(days) * DAY_MS)
}

fn preview_completed(
    db: &Connection,
    days: Option<u32>,
    now: i64,
    due_titles: &mut Vec<String>,
) -> Result<CompletedPreview> {
    let mut tasks = Vec::new();
    let mut notes = Vec::new();
    if let Some(days) = days {
        let cutoff = completed_cutoff(now, days);
        let mut stmt = db.prepare("SELECT id,revision,completed_ms,title FROM tasks WHERE completed_ms IS NOT NULL ORDER BY completed_ms,id")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let at = row.get(2)?;
            let due = cutoff.is_some_and(|end| at <= end);
            if due {
                due_titles.push(row.get(3)?);
            }
            tasks.push((row.get(0)?, row.get(1)?, at, due));
        }
        notes = db.prepare("SELECT n.id,n.revision FROM note_history n JOIN tasks t ON t.id=n.task_id WHERE t.completed_ms IS NOT NULL ORDER BY n.id")?
            .query_map([],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    }
    Ok(CompletedPreview { days, tasks, notes })
}

impl Library {
    pub fn retention_days(&self, access: Access) -> Result<Option<u32>> {
        Ok(self.retention_policy(access)?.dropped)
    }

    pub fn retention_policy(&self, access: Access) -> Result<RetentionPolicy> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        policy(&self.0)
    }

    pub fn preview_retention(
        &self,
        access: Access,
        days: Option<u32>,
        now: i64,
    ) -> Result<RetentionPreview> {
        let mut proposed = self.retention_policy(access)?;
        proposed.dropped = days;
        self.preview_cleanup(access, proposed, now)
    }

    pub fn preview_cleanup(
        &self,
        access: Access,
        proposed: RetentionPolicy,
        now: i64,
    ) -> Result<RetentionPreview> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        if !self.0.is_autocommit() {
            return preview(&self.0, proposed, now);
        }
        let tx = self.0.unchecked_transaction()?;
        let result = preview(&tx, proposed, now)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn set_retention(
        &mut self,
        access: Access,
        op: &str,
        input: &RetentionPreview,
        now: i64,
    ) -> Result<i64> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.owner_change(
            access,
            LibraryWrite::Retention(op.into(), input.clone()),
            now,
        )
    }

    pub fn save_policies(
        &mut self,
        access: Access,
        policy: SetInactivityPolicy,
        retention: Option<(&str, &RetentionPreview)>,
        now: i64,
    ) -> Result<()> {
        self.owner_change(
            access,
            LibraryWrite::Policies(
                policy,
                retention.map(|(op, plan)| (op.into(), plan.clone())),
            ),
            now,
        )
        .map(|_| ())
    }

    pub(crate) fn apply_retention(
        tx: &Connection,
        access: Access,
        op: &str,
        input: &RetentionPreview,
        now: i64,
    ) -> Result<i64> {
        if op.trim().is_empty() {
            return Err(Error::Invalid);
        }
        let actor = access.authorize()?;
        let scope = (input.revision, input.days, &input.drops, &input.notes);
        let intent = match &input.completed {
            Some(completed) => serde_json::to_string(&(scope, completed)),
            None => serde_json::to_string(&scope),
        }
        .unwrap();
        if let Some(seq) = prior_change(tx, op, "SetRetention", &intent, actor)? {
            return Ok(seq);
        }
        let proposed = RetentionPolicy {
            revision: input.revision,
            dropped: input.days,
            completed: match &input.completed {
                Some(plan) => plan.days,
                None => policy(tx)?.completed,
            },
        };
        if preview(tx, proposed, now)? != *input {
            return Err(Error::Stale);
        }
        tx.execute(
            "UPDATE retention_policy SET revision=revision+1,days=?,completed_days=?",
            params![input.days, proposed.completed],
        )?;
        for (id, _, expiry, _) in &input.drops {
            tx.execute(
                "UPDATE task_drops SET expires_ms=? WHERE drop_id=?",
                params![expiry, id],
            )?;
        }
        record_change(tx, op, "SetRetention", &intent, actor, now)
    }

    pub(super) fn expire_completed(&mut self, now: i64, limit: usize) -> Result<usize> {
        self.write(|tx| {
            let Some(days) = policy(tx)?.completed else { return Ok(0); };
            let Some(cutoff) = completed_cutoff(now, days) else { return Ok(0); };
            let due = tx.prepare("SELECT id,revision FROM tasks WHERE completed_ms<=? ORDER BY completed_ms,id LIMIT ?")?
                .query_map(params![cutoff,limit], |r| Ok((r.get::<_,String>(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let count = due.len();
            for (task_id, revision) in due {
                let input = DeleteTask {
                    operation_id: format!("expire-completed:{task_id}"),
                    notes: deletion::linked_notes(tx, &task_id)?,
                    task_id, revision,
                };
                Self::delete_one(tx, Access::Owner, Deletion::Task(input), now)?;
            }
            Ok(count)
        })
    }

    pub fn expire_dropped(&mut self, access: Access, now: i64, limit: usize) -> Result<usize> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.write(|tx| {
            let Some(days) = policy(tx)?.dropped else {
                return Ok(0);
            };
            let mut query = tx.prepare(
                "SELECT t.id,t.revision,d.drop_id,c.at_ms,d.expires_ms
                 FROM task_drops d JOIN tasks t ON t.id=d.task_id
                 JOIN changes c ON c.operation_id=d.drop_id
                 WHERE d.expires_ms<=? ORDER BY d.expires_ms,d.drop_id LIMIT ?",
            )?;
            let due = query
                .query_map(params![now, limit], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get(1)?,
                        r.get::<_, String>(2)?,
                        r.get(3)?,
                        r.get(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let count = due.len();
            for (task_id, revision, drop_id, at, expires) in due {
                if deadline(at, Some(days))? != expires {
                    return Err(Error::Stale);
                }
                let input = DeleteTask {
                    operation_id: format!("expire:{drop_id}"),
                    notes: deletion::linked_notes(tx, &task_id)?,
                    task_id,
                    revision,
                };
                Self::delete_one(tx, access, Deletion::Task(input), now)?;
            }
            Ok(count)
        })
    }
}
