use super::*;

const DAY_MS: i64 = 86_400_000;
const SET_POLICY: &str = "SetInactivityPolicy";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InactivityPolicy {
    pub revision: i64,
    pub next_days: Option<u32>,
    pub later_days: Option<u32>,
}

impl InactivityPolicy {
    pub fn save_offer(self, operation_id: String) -> SetInactivityPolicy {
        SetInactivityPolicy {
            operation_id,
            expected_revision: self.revision,
            next_days: self.next_days,
            later_days: self.later_days,
        }
    }
}

impl Default for InactivityPolicy {
    fn default() -> Self {
        Self {
            revision: 0,
            next_days: Some(3),
            later_days: Some(14),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SetInactivityPolicy {
    pub operation_id: String,
    pub expected_revision: i64,
    pub next_days: Option<u32>,
    pub later_days: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InactivityAction {
    RemoveNext,
    Shelve,
}

impl Task {
    pub fn inactivity_action(
        &self,
        policy: InactivityPolicy,
        now_ms: i64,
    ) -> Option<InactivityAction> {
        if self.dropped.is_some() || self.completed_ms.is_some() || self.maybe_later {
            return None;
        }
        policy.active_action(
            now_ms.saturating_sub(self.last_activity_ms),
            self.next,
            self.reminder_ms.is_some() || self.reminder_day.is_some(),
        )
    }
}

impl InactivityPolicy {
    fn change(self, proposed: &SetInactivityPolicy) -> Result<Option<Self>> {
        if self.revision != proposed.expected_revision {
            return Err(Error::Stale);
        }
        if (self.next_days, self.later_days) == (proposed.next_days, proposed.later_days) {
            return Ok(None);
        }
        Ok(Some(Self {
            revision: self.revision + 1,
            next_days: proposed.next_days,
            later_days: proposed.later_days,
        }))
    }

    fn active_action(
        self,
        elapsed: i64,
        next: bool,
        has_reminder: bool,
    ) -> Option<InactivityAction> {
        let due = |days: Option<u32>| days.is_some_and(|n| elapsed >= i64::from(n) * DAY_MS);
        if next && !due(self.next_days) {
            return None;
        }
        if !has_reminder && due(self.later_days) {
            return Some(InactivityAction::Shelve);
        }
        next.then_some(InactivityAction::RemoveNext)
    }
}

pub(super) fn touch(tx: &Connection, id: &str, sequence: i64, now_ms: i64) -> Result<()> {
    tx.execute(
        "UPDATE tasks SET last_activity_ms=?,activity_sequence=? WHERE id=?",
        params![now_ms, sequence, id],
    )?;
    Ok(())
}

pub(super) fn review_cutoff(db: &Connection, now: i64) -> Result<Option<i64>> {
    Ok(policy(db)?.later_days.map(|days| {
        let interval = i64::from(days) * DAY_MS;
        let lead = DAY_MS.min(interval / 2);
        now.saturating_sub(interval - lead)
    }))
}

fn policy(db: &Connection) -> Result<InactivityPolicy> {
    Ok(db
        .query_row(
            "SELECT revision,next_days,later_days FROM inactivity_policy WHERE id=1",
            [],
            |r| {
                Ok(InactivityPolicy {
                    revision: r.get(0)?,
                    next_days: r.get(1)?,
                    later_days: r.get(2)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

impl Library {
    pub fn inactivity_policy(&self, access: Access) -> Result<InactivityPolicy> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        policy(&self.0)
    }

    pub fn set_inactivity_policy(
        &mut self,
        access: Access,
        input: SetInactivityPolicy,
        now_ms: i64,
    ) -> Result<i64> {
        self.owner_change(access, LibraryWrite::Policies(input, None), now_ms)
    }

    pub(super) fn apply_policy(
        tx: &Connection,
        access: Access,
        input: SetInactivityPolicy,
        now_ms: i64,
    ) -> Result<i64> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let actor = access.authorize()?;
        if input.operation_id.trim().is_empty()
            || input.next_days == Some(0)
            || input.later_days == Some(0)
        {
            return Err(Error::Invalid);
        }
        let intent =
            serde_json::to_string(&(input.expected_revision, input.next_days, input.later_days))
                .unwrap();
        if let Some(sequence) = prior_change(tx, &input.operation_id, SET_POLICY, &intent, actor)? {
            return Ok(sequence);
        }
        if let Some(updated) = policy(tx)?.change(&input)? {
            tx.execute(
                "INSERT OR REPLACE INTO inactivity_policy(id,revision,next_days,later_days) VALUES(1,?,?,?)",
                params![updated.revision, updated.next_days, updated.later_days],
            )?;
        }
        let sequence = record_change(tx, &input.operation_id, SET_POLICY, &intent, actor, now_ms)?;
        Ok(sequence)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyInactivity {
    pub operation_id: String,
    pub task_id: String,
    pub policy_revision: i64,
    pub activity_sequence: i64,
    pub task_revision: i64,
    pub action: InactivityAction,
}

const ACTIVE: &str = "SELECT t.id,t.revision,t.activity_sequence,t.last_activity_ms,t.is_next,
    (t.reminder_ms IS NOT NULL OR t.reminder_day IS NOT NULL) AS has_reminder,
    (SELECT sequence FROM changes WHERE task_id=t.id AND kind='CaptureTask') AS capture
    FROM open_tasks t WHERE t.maybe_later=0";

impl InactivityAction {
    fn name(self) -> &'static str {
        match self {
            Self::RemoveNext => "RemoveNext",
            Self::Shelve => "Shelve",
        }
    }
}

fn candidate(
    row: &rusqlite::Row,
    policy: InactivityPolicy,
    now_ms: i64,
) -> rusqlite::Result<Option<ApplyInactivity>> {
    let elapsed = now_ms.saturating_sub(row.get("last_activity_ms")?);
    let Some(action) = policy.active_action(elapsed, row.get("is_next")?, row.get("has_reminder")?)
    else {
        return Ok(None);
    };
    let capture: i64 = row.get("capture")?;
    let task_revision = row.get("revision")?;
    let activity_sequence = row.get("activity_sequence")?;
    let policy_revision = policy.revision;
    Ok(Some(ApplyInactivity {
        operation_id: format!(
            "inactivity:{capture}:{task_revision}:{activity_sequence}:{policy_revision}:{}",
            action.name()
        ),
        task_id: row.get("id")?,
        task_revision,
        activity_sequence,
        policy_revision,
        action,
    }))
}

impl Library {
    pub fn inactivity_candidates(
        &self,
        access: Access,
        now_ms: i64,
        limit: usize,
    ) -> Result<Vec<ApplyInactivity>> {
        let policy = self.inactivity_policy(access)?;
        let earliest = policy.next_days.into_iter().chain(policy.later_days).min();
        let Some(days) = earliest else {
            return Ok(vec![]);
        };
        let cutoff = now_ms.saturating_sub(i64::from(days) * DAY_MS);
        let mut query = self.0.prepare(&format!(
            "{ACTIVE} AND t.last_activity_ms<=? ORDER BY t.last_activity_ms,t.id"
        ))?;
        Ok(query
            .query_map([cutoff], |row| candidate(row, policy, now_ms))?
            .filter_map(std::result::Result::transpose)
            .take(limit)
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn apply_inactivity(
        &mut self,
        access: Access,
        input: ApplyInactivity,
        now_ms: i64,
    ) -> Result<Change> {
        const ACTOR: &str = "inactivity";
        const KIND: &str = "ApplyInactivity";
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let intent = serde_json::to_string(&(
            &input.task_id,
            input.task_revision,
            input.activity_sequence,
            input.policy_revision,
            input.action.name(),
        ))
        .unwrap();
        let tx = self.begin_write()?;
        if let Some(sequence) = prior_change(&tx, &input.operation_id, KIND, &intent, ACTOR)? {
            return Ok(Change {
                sequence,
                task_id: input.task_id,
                revision: input.task_revision + 1,
            });
        }
        let current = policy(&tx)?;
        let eligible = tx
            .query_row(&format!("{ACTIVE} AND t.id=?"), [&input.task_id], |row| {
                candidate(row, current, now_ms)
            })
            .optional()?
            .flatten();
        if eligible.as_ref() != Some(&input) {
            return Err(Error::Stale);
        }
        tx.execute(
            "UPDATE tasks SET is_next=0, maybe_later=?1, auto_shelved=?1, revision=revision+1 WHERE id=?2",
            params![input.action==InactivityAction::Shelve,input.task_id],
        )?;
        let sequence=tx.query_row(
            "INSERT INTO changes(operation_id,task_id,kind,intent,title,is_next,revision,actor,version,at_ms)
             SELECT ?,id,?,?,title,is_next,revision,?,1,? FROM tasks WHERE id=? RETURNING sequence",
             params![input.operation_id,KIND,intent,ACTOR,now_ms,input.task_id],
             |r|r.get(0),
        )?;
        tx.commit()?;
        Ok(Change {
            sequence,
            task_id: input.task_id,
            revision: input.task_revision + 1,
        })
    }
}
