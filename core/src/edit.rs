use super::*;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Edit {
    SetTaskArea {
        revision: i64,
        area: Option<String>,
    },
    SetAssignment {
        revision: i64,
        assignment: Option<String>,
    },
    DropTask {
        revision: i64,
    },
    RestoreTask {
        drop_id: String,
        make_next: bool,
    },
    SetNext(bool),
    SetMaybeLater {
        revision: i64,
        later: bool,
    },
    AcknowledgeReminder {
        expected_version: i64,
        make_next: bool,
    },
    SetReminder {
        expected_version: i64,
        at_ms: Option<i64>,
    },
    SetReminderDay {
        expected_version: i64,
        day: String,
    },
    MoveTask {
        expected: Location,
        destination: Location,
    },
    AcknowledgeEvent {
        sequence: i64,
    },
    AcknowledgeActivity {
        through: i64,
    },
    PutBack {
        revision: i64,
        body: Option<String>,
    },
    ReorderTask {
        list: List,
        anchor: String,
        side: Placement,
    },
    RenameTask {
        expected: String,
        title: String,
    },
    ReopenTask {
        revision: i64,
        prior: PriorDisposition,
        reminder: Option<Reminder>,
        inherit_assignment: bool,
    },
    CompleteTask {
        result: Option<CompletionResult>,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CompletionResult {
    pub revision: i64,
    pub next: bool,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Update {
    pub operation_id: String,
    pub task_id: String,
    pub edit: Edit,
}

#[derive(Debug, PartialEq)]
pub struct Change {
    pub sequence: i64,
    pub revision: i64,
    pub task_id: String,
}

pub(crate) struct RecordedChange {
    pub sequence: i64,
    pub revision: i64,
    pub(crate) task_id: Option<String>,
    kind: String,
    actor: String,
    intent: String,
    version: i64,
}

impl RecordedChange {
    pub fn read(db: &Connection, operation: &str) -> Result<Option<Self>> {
        Ok(db.query_row(
            "SELECT sequence,revision,task_id,kind,actor,intent,version FROM changes WHERE operation_id=?",
            [operation],
            |r| Ok(Self {
                sequence: r.get(0)?, revision: r.get(1)?, task_id: r.get(2)?,
                kind: r.get(3)?, actor: r.get(4)?, intent: r.get(5)?, version: r.get(6)?,
            })
        ).optional()?)
    }

    pub fn verify(
        &self,
        actor: &str,
        kind: &str,
        intent: &str,
        version: i64,
        task: Option<&str>,
    ) -> Result<()> {
        if self.actor != actor
            || self.kind != kind
            || self.intent != intent
            || self.version != version
            || (kind != "CorrectNote" && self.task_id.as_deref() != task)
        {
            return Err(Error::OperationConflict);
        }
        Ok(())
    }
}

impl Task {
    fn clear_reminder(&mut self) {
        if self.reminder_ms.take().is_some() {
            self.reminder_day = None;
            self.reminder_version += 1;
        }
    }
}

// Eligibility depends only on observed state. Input and stale comparisons
// stay with the command, after the idempotency check.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum EditRule {
    Rename,
    Assign,
    CompleteWithResult,
    Reopen,
    Open,
    Restore,
    Schedule,
    Settle,
    PutBack,
    Acknowledge,
}

impl EditRule {
    pub(crate) fn offered_to(self, audience: Audience) -> bool {
        audience == Audience::Owner
            || (audience == Audience::AgentEditor
                && matches!(self, Self::Rename | Self::Assign | Self::CompleteWithResult))
    }

    pub(crate) fn check(self, state: TaskDisposition, due: bool) -> Result<()> {
        let eligible = match self {
            Self::Rename | Self::Assign | Self::CompleteWithResult | Self::Open => state.editable(),
            Self::Reopen => state == TaskDisposition::Completed,
            Self::Restore => state == TaskDisposition::Dropped,
            Self::Schedule => state.schedulable(),
            Self::Settle => state.schedulable() && due,
            Self::PutBack => state == TaskDisposition::Next,
            Self::Acknowledge => state != TaskDisposition::Dropped,
        };
        if eligible {
            Ok(())
        } else if state == TaskDisposition::Completed {
            Err(Error::Completed)
        } else {
            Err(Error::Stale)
        }
    }
}

impl Edit {
    fn rule(&self) -> EditRule {
        match self {
            Self::SetAssignment { .. } => EditRule::Assign,
            Self::RenameTask { .. } => EditRule::Rename,
            Self::CompleteTask { result: Some(_) } => EditRule::CompleteWithResult,
            Self::ReopenTask { .. } => EditRule::Reopen,
            Self::RestoreTask { .. } => EditRule::Restore,
            Self::SetReminder { .. } | Self::SetReminderDay { .. } => EditRule::Schedule,
            Self::AcknowledgeReminder { .. } => EditRule::Settle,
            Self::PutBack { .. } => EditRule::PutBack,
            Self::AcknowledgeActivity { .. } | Self::AcknowledgeEvent { .. } => {
                EditRule::Acknowledge
            }
            Self::SetTaskArea { .. }
            | Self::DropTask { .. }
            | Self::SetNext(_)
            | Self::SetMaybeLater { .. }
            | Self::MoveTask { .. }
            | Self::ReorderTask { .. }
            | Self::CompleteTask { result: None } => EditRule::Open,
        }
    }

    pub(crate) fn agent_allowed(&self) -> bool {
        self.rule().offered_to(Audience::AgentEditor)
    }

    pub(crate) fn reminder(&self) -> Option<Reminder> {
        match self {
            Self::ReopenTask { reminder, .. } => reminder.clone(),
            Self::SetReminder { at_ms, .. } => at_ms.map(Reminder::At),
            Self::SetReminderDay { day, .. } => Some(Reminder::Day(day.clone())),
            _ => None,
        }
    }

    fn intent(&self) -> (&'static str, String) {
        match self {
            Self::SetTaskArea { revision, area } => (
                "SetTaskArea",
                serde_json::to_string(&(revision, area)).unwrap(),
            ),
            Self::SetAssignment {
                revision,
                assignment,
            } => (
                "SetAssignment",
                serde_json::to_string(&(revision, assignment)).unwrap(),
            ),
            Self::MoveTask {
                expected,
                destination,
            } => (
                "MoveTask",
                serde_json::to_string(&(expected.intent(), destination.intent())).unwrap(),
            ),
            Self::AcknowledgeReminder {
                expected_version,
                make_next,
            } => (
                "AcknowledgeReminder",
                format!("{expected_version}:{make_next}"),
            ),
            Self::DropTask { revision } => ("DropTask", revision.to_string()),
            Self::RestoreTask { drop_id, make_next } => (
                "RestoreTask",
                serde_json::to_string(&(drop_id, make_next)).unwrap(),
            ),
            Self::AcknowledgeEvent { sequence } => ("AcknowledgeEvent", sequence.to_string()),
            Self::AcknowledgeActivity { through } => ("AcknowledgeActivity", through.to_string()),
            Self::ReorderTask { list, anchor, side } => (
                "ReorderTask",
                format!(
                    "{}:{}:{anchor}",
                    match list {
                        List::All => "all",
                        List::Next => "next",
                        List::Dropped => "dropped",
                        List::History => "history",
                        List::Reminders => "reminders",
                        List::MaybeLater => "maybe-later",
                    },
                    if *side == Placement::Before {
                        "before"
                    } else {
                        "after"
                    }
                ),
            ),
            Self::PutBack { revision, body } => {
                ("PutBack", serde_json::to_string(&(revision, body)).unwrap())
            }
            Self::SetReminder {
                expected_version,
                at_ms,
            } => (
                "SetReminder",
                serde_json::to_string(&(expected_version, at_ms)).unwrap(),
            ),
            Self::SetReminderDay {
                expected_version,
                day,
            } => (
                "SetReminder",
                serde_json::to_string(&(expected_version, day)).unwrap(),
            ),
            Self::SetMaybeLater { revision, later } => {
                ("SetMaybeLater", format!("{revision}:{later}"))
            }
            Self::SetNext(next) => ("SetNext", next.to_string()),
            Self::RenameTask { expected, title } => (
                "RenameTask",
                format!("{}:{expected}{title}", expected.len()),
            ),
            Self::ReopenTask { .. } => ("ReopenTask", serde_json::to_string(self).unwrap()),
            Self::CompleteTask { result } => (
                "CompleteTask",
                result
                    .as_ref()
                    .map(|r| format!("{}:{}:{}", r.revision, r.next, r.body))
                    .unwrap_or_default(),
            ),
        }
    }

    pub(crate) fn apply(&self, mut current: Task, now_ms: i64) -> Result<Task> {
        self.rule()
            .check(current.disposition(), current.reminder_due(now_ms))?;
        match self {
            Self::SetTaskArea { revision, area } => {
                if current.revision != *revision {
                    return Err(Error::Stale);
                }
                if current.area_id == *area {
                    return Ok(current);
                }
                current.area_id = area.clone();
            }
            Self::SetAssignment {
                revision,
                assignment,
            } => {
                if current.revision != *revision {
                    return Err(Error::Stale);
                }
                let value = assignment.as_deref().map(str::trim);
                if current.assignment.as_deref() == value
                    || current
                        .assignment
                        .as_deref()
                        .zip(value)
                        .is_some_and(|(old, new)| {
                            !old.is_empty() && participant_handle(old) == participant_handle(new)
                        })
                {
                    return Ok(current);
                }
                current.assignment = value.map(str::to_owned);
            }
            Self::DropTask { revision } => {
                if current.revision != *revision {
                    return Err(Error::Stale);
                }
                current.clear_reminder();
                current.next = false;
                current.maybe_later = false;
                current.auto_shelved = false;
            }
            Self::RestoreTask { drop_id, make_next } => current.restore(drop_id, *make_next)?,
            Self::MoveTask {
                expected,
                destination,
            } => {
                if current.location() != *expected {
                    return Err(Error::Stale);
                }
                if expected == destination {
                    return Ok(current);
                }
            }
            Self::PutBack { revision, body } => {
                if current.revision != *revision {
                    return Err(Error::Stale);
                }
                if body.as_ref().is_some_and(|s| s.trim().is_empty()) {
                    return Err(Error::Invalid);
                }
                current.next = false;
            }
            Self::AcknowledgeActivity { .. } | Self::AcknowledgeEvent { .. } => return Ok(current),
            Self::AcknowledgeReminder {
                expected_version,
                make_next,
            } => {
                if current.reminder_version != *expected_version {
                    return Err(Error::Stale);
                }
                current.clear_reminder();
                current.next |= *make_next;
            }
            Self::ReorderTask { .. } => {}
            Self::SetReminder {
                expected_version, ..
            }
            | Self::SetReminderDay {
                expected_version, ..
            } => {
                if current.reminder_version != *expected_version {
                    return Err(Error::Stale);
                }
                let (ms, day) = self
                    .reminder()
                    .as_ref()
                    .map(|r| {
                        let (ms, day) = r.fields();
                        (ms, day.map(str::to_owned))
                    })
                    .unwrap_or_default();
                if current.reminder_day == day && (day.is_some() || current.reminder_ms == ms) {
                    return Ok(current);
                }
                current.reminder_ms = ms;
                current.reminder_day = day;
                current.reminder_version += 1;
            }
            Self::SetNext(next) if current.next == *next => return Ok(current),
            Self::SetNext(next) => {
                current.next = *next;
                current.maybe_later = false;
            }
            Self::SetMaybeLater { revision, later } => {
                if current.revision != *revision {
                    return Err(Error::Stale);
                }
                if current.maybe_later == *later {
                    return Ok(current);
                }
                current.maybe_later = *later;
                current.next = false;
                current.clear_reminder();
            }
            Self::RenameTask { expected, title } => {
                if title.trim().is_empty() {
                    return Err(Error::Invalid);
                }
                if current.title == *title {
                    return Ok(current);
                }
                if current.title != *expected {
                    return Err(Error::TitleConflict(current.title));
                }
                current.title = title.clone();
            }
            Self::ReopenTask {
                revision,
                prior,
                reminder,
                inherit_assignment,
            } => {
                if *revision != current.revision {
                    return Err(Error::Stale);
                }
                current.completed_ms = None;
                current.result = None;
                current.next = *prior == PriorDisposition::Next;
                current.maybe_later = matches!(
                    prior,
                    PriorDisposition::MaybeLater | PriorDisposition::AutoShelved
                );
                current.auto_shelved = *prior == PriorDisposition::AutoShelved;
                if *inherit_assignment {
                    current.assignment = None;
                }
                if let Some(value) = reminder {
                    if current.maybe_later {
                        return Err(Error::Invalid);
                    }
                    let (ms, day) = value.fields();
                    current.reminder_ms = ms;
                    current.reminder_day = day.map(str::to_owned);
                    current.reminder_version += 1;
                }
            }
            Self::CompleteTask { result } => {
                if let Some(r) = result {
                    if r.revision != current.revision || r.next != current.next {
                        return Err(Error::Stale);
                    }
                    if r.body.trim().is_empty() {
                        return Err(Error::Invalid);
                    }
                    current.result = Some(r.body.clone());
                }
                current.reminder_day = None;
                current.reminder_ms = None;
                current.maybe_later = false;
                current.completed_ms = Some(now_ms);
                current.next = false;
            }
        }
        current.revision += 1;
        Ok(current)
    }
}

impl Library {
    pub fn update(&mut self, access: Access, input: Update, now_ms: i64) -> Result<Change> {
        self.write_affected(replication::Affected::update(&input), |tx| {
            Self::update_one(tx, access, input, now_ms)
        })
    }

    pub fn update_in_project(
        &mut self,
        project: &str,
        input: Update,
        now_ms: i64,
    ) -> Result<Change> {
        if !input.edit.agent_allowed() {
            return Err(Error::Denied);
        }
        self.write_affected(replication::Affected::update(&input), |tx| {
            if !tx
                .prepare("SELECT 1 FROM tasks WHERE id=? AND project_id=?")?
                .exists(params![input.task_id, project])?
            {
                return Err(Error::Missing);
            }
            Self::update_one(tx, Access::Agent, input, now_ms)
        })
    }

    pub fn update_many(
        &mut self,
        access: Access,
        inputs: impl IntoIterator<Item = Update>,
        now_ms: i64,
    ) -> Result<Vec<Change>> {
        let inputs: Vec<_> = inputs.into_iter().collect();
        let affected =
            replication::Affected::combine(inputs.iter().map(replication::Affected::update));
        self.write_affected(affected, |tx| {
            if inputs.len() > 1 {
                for input in &inputs {
                    if input.assigns_agent(tx)? {
                        return Err(Error::Denied);
                    }
                }
            }
            inputs
                .into_iter()
                .map(|input| Self::update_one(tx, access, input, now_ms))
                .collect()
        })
    }

    pub(super) fn update_one(
        tx: &rusqlite::Transaction<'_>,
        access: Access,
        input: Update,
        now_ms: i64,
    ) -> Result<Change> {
        Self::update_scoped(tx, access, input, now_ms, None).map(|(change, _)| change)
    }

    pub(super) fn update_scoped(
        tx: &rusqlite::Transaction<'_>,
        access: Access,
        input: Update,
        now_ms: i64,
        project: Option<&str>,
    ) -> Result<(Change, bool)> {
        let actor = access.authorize()?;
        if matches!(
            input.edit,
            Edit::SetTaskArea { .. }
                | Edit::AcknowledgeActivity { .. }
                | Edit::AcknowledgeEvent { .. }
                | Edit::DropTask { .. }
                | Edit::RestoreTask { .. }
                | Edit::ReopenTask { .. }
                | Edit::AcknowledgeReminder { .. }
                | Edit::SetMaybeLater { .. }
        ) && !matches!(access, Access::Owner)
        {
            return Err(Error::Denied);
        }
        if input.operation_id.trim().is_empty() {
            return Err(Error::Invalid);
        }
        let (kind, intent) = input.edit.intent();
        let version = if matches!(input.edit, Edit::RestoreTask { .. }) {
            2
        } else {
            1
        };
        if let Some(prior) = RecordedChange::read(tx, &input.operation_id)? {
            prior.verify(actor, kind, &intent, version, Some(&input.task_id))?;
            return Ok((
                Change {
                    sequence: prior.sequence,
                    revision: prior.revision,
                    task_id: input.task_id,
                },
                true,
            ));
        }
        // A converted conversation retains its manual review cursor. All other
        // commands still require a visible task.
        let source = if matches!(
            input.edit,
            Edit::AcknowledgeEvent { .. } | Edit::AcknowledgeActivity { .. }
        ) {
            "WITH task_detail AS (SELECT * FROM task_history_detail)"
        } else {
            ""
        };
        let current = tx
            .query_row(
                &format!("{source} {TASK_SELECT} WHERE t.id=?"),
                [&input.task_id],
                task,
            )
            .optional()?
            .ok_or(Error::Missing)?;
        if let Edit::AcknowledgeEvent { sequence } = input.edit {
            activity::validate_event(tx, &input.task_id, sequence)?;
        }
        if let Some(reminder) = input.edit.reminder() {
            reminder.validate(tx)?;
        }
        if let Edit::SetTaskArea { area, .. } = &input.edit {
            if project.is_some() {
                return Err(Error::Denied);
            }
            if tx
                .prepare("SELECT 1 FROM projects WHERE id=? AND area_id IS NOT NULL")?
                .exists([&current.project_id])?
            {
                return Err(Error::Stale);
            }
            if let Some(id) = area {
                Location::Area(id.clone()).validate(tx)?;
            }
        }
        let before = current.revision;
        let edit_effects::TaskEffect {
            dropped_from,
            task: mut updated,
            mut changed,
            review,
            note,
        } = input.edit.decide(current, now_ms)?;
        retention::persist(tx, &input, dropped_from, now_ms)?;
        if updated.completed_ms.is_some()
            && updated.assignment.is_none()
            && updated.assigned_to.is_some()
            && changed
        {
            tx.execute(
                "UPDATE tasks SET assignment=? WHERE id=?",
                params![
                    updated
                        .assignee_id
                        .as_ref()
                        .map(|h| format!("@{h}"))
                        .or(updated.assigned_to.clone()),
                    updated.id
                ],
            )?;
        }
        if matches!(input.edit, Edit::SetTaskArea { .. }) && changed {
            tx.execute(
                "UPDATE tasks SET area_id=? WHERE id=?",
                params![updated.area_id, updated.id],
            )?;
        }
        if matches!(input.edit, Edit::ReopenTask { .. }) {
            updated.location().validate(tx)?;
            tx.execute("DELETE FROM frozen_names WHERE task_id=?", [&updated.id])?;
        }
        if matches!(
            input.edit,
            Edit::SetAssignment { .. } | Edit::ReopenTask { .. }
        ) && changed
        {
            tx.execute(
                "UPDATE tasks SET assignment=? WHERE id=?",
                params![updated.assignment, updated.id],
            )?;
        }
        if let Edit::ReorderTask { list, anchor, side } = &input.edit
            && !order::reorder(tx, *list, &updated.id, anchor, *side, project)?
        {
            updated.revision = before;
            changed = false;
        }
        if let Edit::MoveTask { destination, .. } = &input.edit
            && changed
        {
            destination.validate(tx)?;
            let (area, project) = destination.ids();
            tx.execute(
                "UPDATE tasks SET area_id=CASE WHEN EXISTS(
                    SELECT 1 FROM projects WHERE id=?2 AND area_id IS NULL
                 ) THEN area_id ELSE ?1 END,project_id=?2 WHERE id=?3",
                params![area, project, updated.id],
            )?;
        }
        if changed {
            tx.execute(
                "UPDATE tasks SET title=?,completed_ms=?, is_next=?, maybe_later=?, auto_shelved=?, revision=?, reminder_ms=?, reminder_day=?, reminder_version=? WHERE id=?",
                params![
                    updated.title,
                    updated.completed_ms,
                    updated.next,
                    updated.maybe_later,
                    updated.maybe_later && updated.auto_shelved,
                    updated.revision,
                    updated.reminder_ms.filter(|_| updated.reminder_day.is_none()),
                    updated.reminder_day,
                    updated.reminder_version,
                    updated.id
                ],
            )?;
        }
        let sequence=tx.query_row(
            "INSERT INTO changes(operation_id,task_id,kind,intent,title,is_next,revision,actor,version,at_ms)
             VALUES(?,?,?,?,?,?,?,?,?,?) RETURNING sequence",
            params![input.operation_id,updated.id,kind,intent,updated.title,updated.next,updated.revision,actor,version,now_ms],
            |r|r.get(0))?;
        if changed {
            inactivity::touch(tx, &updated.id, sequence, now_ms)?;
        }
        if let Edit::AcknowledgeActivity { through } = input.edit {
            activity::acknowledge(tx, &updated.id, through)?;
        }
        if review {
            activity::record(tx, access, sequence, note.map(|(_, body)| body))?;
        }
        if let Some((prefix, body)) = note {
            notes::insert(
                tx,
                &format!("{prefix}:{}", input.operation_id),
                &input.operation_id,
                body,
                &[],
            )?;
        }
        // Acknowledgements change review state without advancing the task revision.
        let refresh = changed
            || matches!(
                input.edit,
                Edit::AcknowledgeActivity { .. } | Edit::AcknowledgeEvent { .. }
            );
        Ok((
            Change {
                sequence,
                revision: updated.revision,
                task_id: updated.id,
            },
            refresh,
        ))
    }
}
