use super::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub task_id: String,
    pub sequence: i64,
    pub actor: String,
    pub at_ms: i64,
    pub kind: String,
    pub body: Option<String>,
    pub next: bool,
    pub title: String,
    pub project: Option<String>,
    pub area: Option<String>,
    pub area_id: Option<String>,
    pub unseen: bool,
    pub local_time: String,
    pub action: &'static str,
    pub detail: Option<String>,
}

pub fn record(tx: &Connection, access: Access, sequence: i64, body: Option<&str>) -> Result<()> {
    if matches!(access, Access::Agent) {
        tx.execute(
            "INSERT INTO review_activity(sequence,body) VALUES (?,?)",
            params![sequence, body],
        )?;
    }
    Ok(())
}

pub fn validate_event(tx: &Connection, task: &str, sequence: i64) -> Result<()> {
    let mut event = tx.prepare_cached(
        "SELECT 1 FROM review_activity JOIN changes USING(sequence)
         WHERE task_id=? AND sequence=? AND kind!='Redacted'",
    )?;
    if !event.exists(params![task, sequence])? {
        return Err(Error::Invalid);
    }
    Ok(())
}

pub fn acknowledge(tx: &Connection, task_id: &str, through: i64) -> Result<()> {
    let changed = tx.execute(
        "INSERT INTO seen(task_id,through)
         SELECT task_id, sequence FROM review_activity JOIN changes USING(sequence)
         WHERE task_id=? AND sequence=?
         ON CONFLICT(task_id) DO UPDATE SET through=max(seen.through,excluded.through)",
        params![task_id, through],
    )?;
    if changed == 0 {
        return Err(Error::Invalid);
    }
    Ok(())
}

// One location lookup batch per activity read, only when an event needs it.
#[derive(Default)]
struct Places(Option<std::collections::HashMap<String, String>>);

impl Places {
    fn name(&mut self, db: &Connection, value: &str) -> Result<String> {
        if !value.contains(':') {
            return Ok("Unfiled".into());
        }
        if self.0.is_none() {
            let mut stmt = db.prepare_cached(
                "SELECT 'project:' || id,name FROM projects UNION ALL SELECT 'area:' || id,name FROM areas"
            )?;
            self.0 = Some(
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?,
            );
        }
        Ok(self
            .0
            .as_ref()
            .and_then(|names| names.get(value))
            .cloned()
            .unwrap_or_else(|| "Removed location".into()))
    }
}

fn activity_sql(source: &str) -> String {
    let history = format!(include_str!("activity.sql"), source = source);
    // Capture stores a pair, while reminder changes may also carry a scalar.
    let date = |field: &str| {
        format!(
            "CASE WHEN kind='SetReminder' AND json_valid({field}) THEN
         CASE WHEN json_type({field},'$[1]')='array'
              THEN coalesce(json_extract({field},'$[1][0]'),json_extract({field},'$[1][1]'))
              ELSE json_extract({field},'$[1]') END END"
        )
    };
    let stamp = |field: &str| {
        format!(
        "CASE typeof({field}) WHEN 'integer' THEN strftime('%Y-%m-%d %H:%M',{field}/1000,'unixepoch','localtime')
         WHEN 'text' THEN {field} ELSE 'Off' END"
    )
    };
    format!(
        "SELECT *, {} AS old_time, {} AS new_time FROM
        (SELECT *, {} AS prior_date, {} AS new_date FROM ({history})) ORDER BY sequence DESC",
        stamp("prior_date"),
        stamp("new_date"),
        date("last_reminder"),
        date("intent")
    )
}

#[derive(Default)]
pub struct AutomationSummary {
    pub removed_from_next: std::collections::HashSet<String>,
    pub completion_expiry: std::collections::HashMap<String, String>,
    pub last_cleanup: Option<CleanupRun>,
}

pub struct CleanupRun {
    pub local_time: String,
    pub completed: usize,
    pub dropped: usize,
}

impl Library {
    pub fn automation_summary(&self, access: Access) -> Result<AutomationSummary> {
        let policy = self.retention_policy(access)?;
        let mut removed = self.0.prepare(
            "SELECT t.id FROM changes c JOIN tasks t ON t.id=c.task_id AND t.revision=c.revision
             WHERE c.kind='ApplyInactivity' AND t.maybe_later=0 AND t.completed_ms IS NULL",
        )?;
        let removed_from_next = removed
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut completion_expiry = std::collections::HashMap::new();
        if let Some(days) = policy.completed {
            let mut deadlines = self.0.prepare(
                "SELECT id, strftime('%Y-%m-%d %H:%M', (completed_ms + ?1)/1000, 'unixepoch','localtime')
                 FROM tasks WHERE completed_ms IS NOT NULL",
            )?;
            let mut rows = deadlines.query([i64::from(days) * retention::DAY_MS])?;
            while let Some(row) = rows.next()? {
                if let Some(stamp) = row.get(1)? {
                    completion_expiry.insert(row.get(0)?, stamp);
                }
            }
        }
        Ok(AutomationSummary {
            removed_from_next,
            completion_expiry,
            last_cleanup: self.last_cleanup()?,
        })
    }

    fn last_cleanup(&self) -> Result<Option<CleanupRun>> {
        let sql = "SELECT strftime('%Y-%m-%d %H:%M',at_ms/1000,'unixepoch','localtime'),
                    sum(operation_id GLOB 'expire-completed:*'), sum(operation_id GLOB 'expire:*')
             FROM deleted_tasks JOIN changes USING(operation_id)
             WHERE operation_id GLOB 'expire-completed:*' OR operation_id GLOB 'expire:*'
             GROUP BY at_ms ORDER BY at_ms DESC LIMIT 1";
        Ok(self
            .0
            .query_row(sql, [], |r| {
                Ok(CleanupRun {
                    local_time: r.get(0)?,
                    completed: r.get(1)?,
                    dropped: r.get(2)?,
                })
            })
            .optional()?)
    }
}

impl Activity {
    pub fn mark_seen(&self) -> Edit {
        Edit::AcknowledgeEvent {
            sequence: self.sequence,
        }
    }

    pub fn mark_through(&self) -> Edit {
        Edit::AcknowledgeActivity {
            through: self.sequence,
        }
    }

    pub fn automatic(&self) -> bool {
        self.kind == "ApplyInactivity"
    }

    pub fn author(&self) -> &str {
        match self.actor.as_str() {
            "local-owner" => "You",
            "local-agent" => "Local agent",
            "inactivity" => "Inactivity policy",
            actor => actor,
        }
    }

    fn read(db: &Connection, places: &mut Places, r: &rusqlite::Row<'_>) -> Result<Self> {
        let kind: String = r.get("kind")?;
        let body: Option<String> = r.get("body")?;
        let next = r.get("next")?;
        let intent: String = r.get("intent")?;
        let mut detail = body.clone();
        let action = match kind.as_str() {
            "AppendNote" => "added a note",
            "CorrectNote" | "RenameTask" => {
                let rename = kind == "RenameTask";
                let old: Option<String> =
                    r.get(if rename { "old_title" } else { "previous_body" })?;
                if let (Some(old), Some(new)) = (old, &body) {
                    detail = Some(format!("{old} → {new}"));
                }
                if rename {
                    "renamed the task"
                } else {
                    "edited a note"
                }
            }
            "CompleteTask" => "completed the task",
            "ReopenTask" => "reopened the task",
            "PutBack" => "put the task back",
            "CaptureTask" => {
                if detail.as_ref() == Some(&r.get::<_, String>("title")?) {
                    detail = None;
                }
                if next {
                    "created the task in Next"
                } else {
                    "created the task"
                }
            }
            "SetTaskArea" => {
                let (_, area): (i64, Option<String>) =
                    serde_json::from_str(&intent).map_err(|_| Error::Invalid)?;
                if let Some(id) = area {
                    detail = Some(places.name(db, &format!("area:{id}"))?);
                    "set the task area"
                } else {
                    "cleared the task area"
                }
            }
            "MoveTask" => {
                if let Ok((from, to)) = serde_json::from_str::<(String, String)>(&intent) {
                    detail = Some(format!(
                        "{} → {}",
                        places.name(db, &from)?,
                        places.name(db, &to)?
                    ));
                }
                "moved the task"
            }
            "SetAssignment" => {
                let (_, value): (i64, Option<String>) =
                    serde_json::from_str(&intent).map_err(|_| Error::Invalid)?;
                detail = value.map(|s| s.trim().to_owned());
                match detail.as_deref() {
                    None => "restored the default assignment",
                    Some("") => {
                        detail = None;
                        "cleared the assignment"
                    }
                    Some(_) => "changed the assignee",
                }
            }
            "SetReminder" => {
                let new: String = r.get("new_time")?;
                let old: String = r.get("old_time")?;
                detail = Some(format!("{old} → {new}"));
                if new == "Off" {
                    "cleared the reminder"
                } else {
                    "set a reminder"
                }
            }
            "AcknowledgeReminder" => "acknowledged the reminder",
            "SetNext" if next => "moved to Next",
            "SetNext" => "removed from Next",
            "SetMaybeLater" if intent.ends_with(":true") => "moved to Maybe Later",
            "SetMaybeLater" => "returned from Maybe Later",
            "ApplyInactivity" if intent.ends_with(r#""Shelve"]"#) => "moved to Maybe Later",
            "ApplyInactivity" => "removed from Next",
            "DropTask" => "dropped the task",
            "RestoreTask" => "restored the task",
            "ConvertToNote" => "converted the task to a note",
            "ConvertToTask" => "converted the note to a task",
            "UndoConversion" => "undid the conversion to a note",
            _ => "updated the task",
        };
        Ok(Self {
            task_id: r.get("task_id")?,
            sequence: r.get("sequence")?,
            actor: r.get("actor")?,
            at_ms: r.get("at_ms")?,
            kind,
            body,
            next,
            title: r.get("title")?,
            project: r.get("project")?,
            area: r.get("area")?,
            area_id: r.get("area_id")?,
            local_time: r.get("stamp")?,
            unseen: r.get("unseen")?,
            action,
            detail,
        })
    }

    pub fn hit(self) -> SearchHit {
        SearchHit {
            id: self.sequence.to_string(),
            kind: SearchKind::Activity,
            group: SearchGroup::Activity,
            title: Some(self.title.clone()),
            excerpt: self.detail.clone(),
            author: Some(self.actor.clone()),
            project: self.project.clone(),
            area: self.area.clone(),
            area_id: self.area_id.clone(),
            day: Some(self.local_time[..10].into()),
            next: self.next,
            later: false,
            dropped: false,
            event: Some(self),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct TaskEvent {
    pub sequence: i64,
    pub actor: String,
    pub kind: String,
    pub at_ms: i64,
}

impl Library {
    pub fn task_events(
        &self,
        access: Access,
        task: &str,
        before: Option<i64>,
    ) -> Result<Vec<TaskEvent>> {
        let scope = access.read_scope()?;
        let sql = format!(
            include_str!("activity.sql"),
            source = "changes c LEFT JOIN review_activity r ON r.sequence=c.sequence"
        );
        let mut stmt = self.0.prepare_cached(&format!(
            "SELECT sequence,actor,kind,at_ms FROM ({sql}) WHERE (?5 IS NULL OR sequence < ?5) ORDER BY sequence DESC LIMIT 50"
        ))?;
        Ok(stmt
            .query_map(params![None::<String>, task, false, scope, before], |row| {
                Ok(TaskEvent {
                    sequence: row.get(0)?,
                    actor: row.get(1)?,
                    kind: row.get(2)?,
                    at_ms: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn unseen(&self, access: Access) -> Result<Vec<Activity>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let mut places = Places::default();
        let mut stmt = self.0.prepare_cached(&activity_sql(
            "review_activity r CROSS JOIN changes c ON c.sequence=r.sequence",
        ))?;
        let mut rows = stmt.query(params![
            None::<String>,
            None::<String>,
            true,
            None::<String>
        ])?;
        let mut events = Vec::new();
        while let Some(r) = rows.next()? {
            events.push(Activity::read(&self.0, &mut places, r)?);
        }
        events.reverse();
        Ok(events)
    }

    pub fn activity(
        &self,
        access: Access,
        query: &str,
        area: Option<&str>,
        task: Option<&str>,
        limit: usize,
    ) -> Result<SearchPage> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let mut places = Places::default();
        let mut stmt = self.0.prepare_cached(&activity_sql(
            "changes c LEFT JOIN review_activity r ON r.sequence=c.sequence",
        ))?;
        let mut rows = stmt.query(params![area, task, false, None::<String>])?;
        let mut page = SearchPage::default();
        let lower = query.to_lowercase();
        let mut text = String::new();
        while let Some(r) = rows.next()? {
            let e = Activity::read(&self.0, &mut places, r)?;
            if e.kind == "CorrectNote" && e.body == r.get::<_, Option<String>>("previous_body")? {
                continue;
            }
            if !lower.is_empty() {
                text.clear();
                for field in [
                    &e.title,
                    e.author(),
                    e.action,
                    e.project.as_deref().unwrap_or_default(),
                    e.area.as_deref().unwrap_or_default(),
                    e.detail.as_deref().unwrap_or_default(),
                    &e.local_time,
                ] {
                    text.push(' ');
                    if field.is_ascii() {
                        let start = text.len();
                        text.push_str(field);
                        text[start..].make_ascii_lowercase();
                    } else {
                        text.push_str(&field.to_lowercase());
                    }
                }
                if !lower.split_whitespace().all(|word| text.contains(word)) {
                    continue;
                }
            }
            if page.hits.len() == limit {
                page.more = true;
                break;
            }
            let mut hit = e.hit();
            hit.later = r.get("maybe_later")?;
            hit.dropped = r.get("dropped")?;
            page.hits.push(hit);
        }
        Ok(page)
    }
}
