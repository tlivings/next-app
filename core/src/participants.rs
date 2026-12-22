use super::*;
use rusqlite::functions::FunctionFlags;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Participant {
    pub handle: String,
    pub name: String,
    pub agent: bool,
}

impl Participant {
    pub fn matches(&self, prefix: &str) -> bool {
        let prefix = prefix.trim_start_matches('@').to_lowercase();
        self.handle.starts_with(&prefix) || self.name.to_lowercase().starts_with(&prefix)
    }
}

#[derive(Debug, serde::Serialize)]
pub struct Mention {
    pub mention_id: String,
    pub task_id: String,
    pub note_id: Option<String>,
    pub title: String,
    pub text: String,
    pub author: String,
    pub at_ms: i64,
    pub unread: bool,
}

fn part(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-')
}

pub fn participant_handle(name: &str) -> String {
    let name = name.trim();
    if let Some(h) = name
        .strip_prefix('@')
        .filter(|h| !h.is_empty() && h.chars().all(part))
    {
        return h.to_lowercase();
    }
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        match c {
            ' ' => out.push('-'),
            c if c.is_alphanumeric() || c == '_' => out.push(c),
            c => out.push_str(&format!("_x{:x}_", c as u32)),
        }
    }
    out
}

pub(super) fn is_agent(db: &Connection, assignment: Option<&str>) -> Result<bool> {
    let Some(value) = assignment.filter(|s| !s.trim().is_empty()) else {
        return Ok(false);
    };
    Ok(db
        .prepare_cached("SELECT 1 FROM participants WHERE handle=? AND agent")?
        .exists([participant_handle(value)])?)
}

pub(super) fn mentioned(row: &rusqlite::Row) -> rusqlite::Result<Vec<String>> {
    Ok(optional_text(row, "mentioned")?
        .map(|s| s.split(',').map(str::to_owned).collect())
        .unwrap_or_default())
}

pub(crate) fn mention_offsets(text: &str) -> BTreeMap<String, Vec<(usize, usize)>> {
    let mut matches = BTreeMap::<String, Vec<_>>::new();
    for (start, _) in text.match_indices('@') {
        if text[..start].ends_with(|c: char| part(c) || c == '@' || c == '.') {
            continue;
        }
        let rest = &text[start + 1..];
        let handle = &rest[..rest.find(|c| !part(c)).unwrap_or(rest.len())];
        if !handle.is_empty() {
            matches
                .entry(handle.to_lowercase())
                .or_default()
                .push((start, start + 1 + handle.len()));
        }
    }
    matches
}

pub(super) fn functions(db: &Connection) -> Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function("participant_handle", 1, flags, |ctx| {
        Ok(ctx
            .get::<Option<String>>(0)?
            .filter(|v| !v.is_empty())
            .map(|v| participant_handle(&v)))
    })?;
    db.create_scalar_function("mention_offsets", 1, flags, |ctx| {
        Ok(serde_json::to_string(&mention_offsets(&ctx.get::<String>(0)?)).unwrap())
    })?;
    db.create_scalar_function("agent_project", 0, FunctionFlags::SQLITE_UTF8, |_| {
        Ok(None::<String>)
    })?;
    db.create_scalar_function("current_agent", 0, FunctionFlags::SQLITE_UTF8, |_| {
        Ok(None::<String>)
    })?;
    Ok(())
}

pub(super) fn is_library_agent(db: &Connection) -> Result<bool> {
    Ok(db
        .prepare("SELECT 1 WHERE agent_project()=? AND current_agent() IS NOT NULL")?
        .exists([agents::LIBRARY_SCOPE])?)
}

pub(super) fn install_triggers(db: &Connection) -> Result<()> {
    for table in ["tasks", "projects", "areas"] {
        db.execute_batch(&format!(
            "CREATE TRIGGER remember_{table}_delete AFTER DELETE ON {table}
            BEGIN DELETE FROM assignment_refs WHERE kind='{table}' AND source=old.id; END;"
        ))?;
        for (key, event) in [("insert", "INSERT"), ("update", "UPDATE OF assignment")] {
            db.execute_batch(&format!("CREATE TRIGGER remember_{table}_{key} AFTER {event} ON {table}
             WHEN NOT EXISTS(SELECT 1 FROM installing_directory)
             BEGIN
                DELETE FROM assignment_refs WHERE kind='{table}' AND source=new.id;
                INSERT INTO participants(handle,name)
                  SELECT participant_handle(new.assignment),new.assignment WHERE nullif(new.assignment,'') IS NOT NULL
                  ON CONFLICT DO NOTHING;
                INSERT INTO assignment_refs SELECT '{table}',new.id,participant_handle(new.assignment)
                  WHERE nullif(new.assignment,'') IS NOT NULL;
             END;"))?;
        }
    }
    for (table, kind, column) in [("tasks", "task", "title"), ("notes", "note", "body")] {
        let remove = format!("DELETE FROM mentions WHERE kind='{kind}' AND source=old.id;");
        let insert = format!(
            "INSERT INTO mentions(kind,source,handle,offsets)
          SELECT '{kind}',new.id,p.handle,j.value FROM json_each(mention_offsets(new.{column})) j
          JOIN participants p ON p.handle=j.key;"
        );
        db.execute_batch(&format!("CREATE TRIGGER mention_{kind} AFTER INSERT ON {table} WHEN NOT EXISTS(SELECT 1 FROM installing_directory) BEGIN {insert} END;
          CREATE TRIGGER edit_{kind}_mentions AFTER UPDATE OF {column} ON {table}
          WHEN NOT EXISTS(SELECT 1 FROM installing_directory) AND old.{column}!=new.{column} BEGIN {remove} {insert} END;
          CREATE TRIGGER forget_{kind}_mentions AFTER DELETE ON {table} BEGIN {remove} END;"))?;
    }
    Ok(())
}

impl Library {
    pub(super) fn retire_agent_defaults(&mut self) -> Result<()> {
        if self
            .0
            .prepare(
                "SELECT 1 FROM assignment_refs JOIN participants USING(handle)
             WHERE kind IN ('projects','areas') AND agent AND (SELECT role FROM host)='active'",
            )?
            .exists([])?
        {
            self.write(|tx| clear_agent_defaults(tx))?;
        }
        Ok(())
    }

    pub fn participants(&self, access: Access) -> Result<Vec<Participant>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let mut stmt = self
            .0
            .prepare("SELECT handle,name,agent FROM participants ORDER BY name COLLATE NOCASE")?;
        Ok(stmt
            .query_map([], |r| {
                Ok(Participant {
                    handle: r.get(0)?,
                    name: r.get(1)?,
                    agent: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_participant(&mut self, access: Access, person: Participant) -> Result<()> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        if person.name.trim().is_empty()
            || person.handle.is_empty()
            || !person.handle.chars().all(part)
        {
            return Err(Error::Invalid);
        }
        self.write(|tx|{
            tx.execute("INSERT INTO participants VALUES(?,?,?) ON CONFLICT(handle) DO UPDATE SET name=excluded.name,agent=excluded.agent",
                params![person.handle.to_lowercase(),person.name.trim(),person.agent])?;
            if person.agent {
                clear_agent_defaults(tx)?;
            }
            Ok(())
        })
    }

    #[cfg(feature = "agent-host")]
    pub fn bind_agent(
        &mut self,
        registry: &agents::Registry,
        project: &str,
        key: &str,
    ) -> Result<Option<String>> {
        let Some(handle) = registry.agent_handle(project, key)? else {
            return Ok(None);
        };
        if !self
            .0
            .prepare("SELECT 1 FROM participants WHERE handle=? AND agent")?
            .exists([&handle])?
        {
            return Ok(None);
        }
        let scope = project.to_owned();
        self.0.create_scalar_function(
            "agent_project",
            0,
            FunctionFlags::SQLITE_UTF8,
            move |_| Ok(scope.clone()),
        )?;
        let author = handle.clone();
        self.0.create_scalar_function(
            "current_agent",
            0,
            FunctionFlags::SQLITE_UTF8,
            move |_| Ok(author.clone()),
        )?;
        Ok(Some(handle))
    }

    pub fn list_mentions(
        &self,
        project: &str,
        unread_only: bool,
        offset: usize,
    ) -> Result<Vec<Mention>> {
        let mut stmt=self.0.prepare("SELECT m.id,t.id,n.id,t.title,coalesce(n.body,t.title),coalesce(a.handle,n.actor,c.actor,t.actor),coalesce(n.at_ms,c.at_ms,t.created_ms),NOT m.acknowledged
          FROM mentions m LEFT JOIN note_history n ON m.kind='note' AND n.id=m.source
          JOIN tasks t ON t.id=CASE m.kind WHEN 'task' THEN m.source ELSE n.task_id END
          LEFT JOIN changes c ON c.sequence=(SELECT max(sequence) FROM changes
            WHERE task_id=t.id AND kind IN ('CaptureTask','RenameTask'))
          LEFT JOIN authors a ON a.operation_id=coalesce(n.operation_id,c.operation_id)
          WHERE agent_project()=?1 AND (?1='' OR t.project_id=?1) AND m.handle=current_agent() AND (?=0 OR NOT m.acknowledged)
          ORDER BY 7 DESC,m.id LIMIT 51 OFFSET ?")?;
        Ok(stmt
            .query_map(params![project, unread_only, offset], |r| {
                Ok(Mention {
                    mention_id: r.get(0)?,
                    task_id: r.get(1)?,
                    note_id: r.get(2)?,
                    title: r.get(3)?,
                    text: r.get(4)?,
                    author: r.get(5)?,
                    at_ms: r.get(6)?,
                    unread: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn acknowledge_mention(&mut self, project: &str, id: &str) -> Result<()> {
        let apply = |tx: &rusqlite::Transaction<'_>| {
            if tx.execute("UPDATE mentions SET acknowledged=1 WHERE id=? AND handle=current_agent()
              AND EXISTS(SELECT 1 FROM tasks WHERE agent_project()=?2 AND (?2='' OR project_id=?2) AND id=CASE mentions.kind WHEN 'task' THEN mentions.source ELSE (SELECT task_id FROM note_history WHERE id=mentions.source) END)",params![id,project])?==0{return Err(Error::Missing)}
            Ok(())
        };
        if self.is_paired_project()? {
            let tx = self.0.transaction()?;
            apply(&tx)?;
            tx.commit()?;
            return Ok(());
        }
        self.write(apply)
    }
}

fn clear_agent_defaults(db: &Connection) -> Result<()> {
    for table in ["projects", "areas"] {
        db.execute(
            &format!(
                "UPDATE {table} SET assignment=NULL WHERE id IN (
                SELECT source FROM assignment_refs JOIN participants USING(handle)
                WHERE kind=? AND agent)"
            ),
            [table],
        )?;
    }
    Ok(())
}

pub fn assignment_value(people: &[Participant], value: &str) -> String {
    let mut matches = people.iter().filter(|p| p.name.eq_ignore_ascii_case(value));
    if let Some(person) = matches.next()
        && matches.next().is_none()
    {
        return format!("@{}", person.handle);
    }
    value.to_owned()
}
