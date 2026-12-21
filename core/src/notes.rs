use super::*;
use rusqlite::{Row, Transaction};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum NoteTarget {
    Independent {
        location: Location,
        title: Option<String>,
    },
    Project(String),
    Reply(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NoteSubject {
    Task(String),
    Project(String),
    Independent(String),
}

impl NoteTarget {
    fn file(self, tx: &Transaction<'_>, id: &str) -> Result<()> {
        let (subject, direct, location, title) = match self {
            Self::Independent { location, title } => (
                id.to_owned(),
                false,
                location,
                title.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()),
            ),
            Self::Project(project) => (project.clone(), true, Location::Project(project), None),
            Self::Reply(root) => {
                let (project, area, title): (Option<String>, Option<String>, Option<String>) = tx.query_row(
                    "SELECT f.project_id,CASE WHEN p.area_id IS NULL THEN f.area_id END,f.title FROM note_history n
                     LEFT JOIN note_filing f ON f.note_id=n.id
                     LEFT JOIN projects p ON p.id=f.project_id
                     WHERE n.task_id IS NULL AND coalesce(f.direct,0)=0 AND n.id<>?2
                     AND coalesce(f.subject,n.id)=?1 LIMIT 1",
                    params![root,id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                ).optional()?.ok_or(Error::Missing)?;
                let location = Location::from_ids(project, area);
                (root, false, location, title)
            }
        };
        location.validate_capture(tx, Access::Owner)?;
        let (area, project) = location.ids();
        tx.execute("INSERT INTO note_filing(note_id,subject,direct,project_id,area_id,title) VALUES(?,?,?,?,?,?)",
            params![id,subject,direct,project,area,title])?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AppendNote {
    pub operation_id: String,
    pub note_id: String,
    pub task_id: Option<String>,
    pub body: String,
    pub sources: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub struct NoteReceipt {
    pub note_id: String,
    pub operation_id: String,
    pub sequence: i64,
    pub revision: i64,
}

#[derive(Debug, PartialEq)]
pub struct NoteRecord {
    pub review_task_id: Option<String>,
    pub title_only: bool,
    pub updated_sequence: i64,
    pub updated_local: String,
    pub subject: NoteSubject,
    pub project_id: Option<String>,
    pub subject_title: Option<String>,
    pub sequence: i64,
    pub area_id: Option<String>,
    pub id: String,
    pub task_id: Option<String>,
    pub task_title: Option<String>,
    pub mentioned: Vec<String>,
    pub author_handle: Option<String>,
    pub actor: String,
    pub at_ms: i64,
    pub local_time: String,
    pub revision: i64,
    pub body: String,
    pub sources: Vec<String>,
    pub completion: bool,
}

impl AppendNote {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.note_id.starts_with("result:")
            || self.note_id.starts_with("putback:")
            || [&self.note_id, &self.operation_id, &self.body]
                .into_iter()
                .chain(&self.sources)
                .any(|v| v.trim().is_empty())
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

pub(super) fn trim_body(body: &str) -> &str {
    let mut text = body.trim_end();
    while let Some((line, rest)) = text.split_once(['\r', '\n'])
        && line.trim().is_empty()
    {
        text = rest;
    }
    text
}

pub(super) fn insert(
    tx: &Transaction<'_>,
    id: &str,
    op: &str,
    body: &str,
    sources: &[String],
) -> Result<()> {
    if tx
        .prepare("SELECT 1 FROM deleted_notes WHERE id=?")?
        .exists([id])?
    {
        return Err(Error::NoteExists);
    }
    insert_body(tx, id, op, body, sources)
}

fn insert_body(
    tx: &Transaction<'_>,
    id: &str,
    op: &str,
    body: &str,
    sources: &[String],
) -> Result<()> {
    let encoded = serde_json::to_string(sources).expect("string array");
    tx.execute(
        "INSERT INTO notes(id,operation_id,body,sources) VALUES(?,?,?,?)",
        params![id, op, body, encoded],
    )?;
    Ok(())
}

fn record(row: &Row<'_>) -> rusqlite::Result<NoteRecord> {
    let sources = serde_json::from_str(&row.get::<_, String>("sources")?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(
            row.as_ref().column_index("sources").unwrap(),
            rusqlite::types::Type::Text,
            Box::new(e),
        )
    })?;
    let task_id: Option<String> = row.get("task_id")?;
    let id: String = row.get("id")?;
    let subject = match (&task_id, row.get::<_, Option<String>>("subject")?) {
        (Some(task), _) => NoteSubject::Task(task.clone()),
        (_, Some(key)) if row.get::<_, bool>("direct")? => NoteSubject::Project(key),
        (_, key) => NoteSubject::Independent(key.unwrap_or_else(|| id.clone())),
    };
    Ok(NoteRecord {
        updated_sequence: row.get("updated_sequence")?,
        updated_local: row.get("updated_local")?,
        review_task_id: row.get("review_task_id")?,
        title_only: row.get::<_, String>("kind")? == "ConvertToNote"
            && row.get::<_, i64>("revision")? == 1,
        subject,
        project_id: row.get("project_id")?,
        subject_title: row.get("subject_title")?,
        sequence: row.get("sequence")?,
        area_id: row.get("effective_area_id")?,
        id,
        task_id,
        task_title: row.get("task_title")?,
        mentioned: participants::mentioned(row)?,
        author_handle: optional_text(row, "author_handle")?,
        actor: row.get("actor")?,
        at_ms: row.get("at_ms")?,
        local_time: row.get("local_time")?,
        revision: row.get("revision")?,
        body: row.get("body")?,
        sources,
        completion: row.get::<_, String>("kind")? == "CompleteTask",
    })
}

const READ: &str = "SELECT * FROM (SELECT n.*,f.subject,f.direct,p.id AS project_id,
    coalesce(n.task_id,ref.task_id) AS review_task_id,
    coalesce(edited.sequence,n.sequence) AS updated_sequence,
    strftime('%Y-%m-%d  %H:%M',coalesce(edited.at_ms,n.at_ms)/1000,'unixepoch','localtime') AS updated_local,
    coalesce(n.task_title,f.title,CASE WHEN f.direct THEN p.name END) AS subject_title,
    coalesce(p.area_id,t.area_id,f.area_id) AS effective_area_id,
    strftime('%Y-%m-%d  %H:%M',n.at_ms/1000,'unixepoch','localtime') AS local_time
    FROM note_history n LEFT JOIN tasks t ON t.id=n.task_id
    LEFT JOIN changes edited ON edited.sequence=(
        SELECT max(c.sequence) FROM corrections k JOIN changes c USING(operation_id)
        WHERE k.note_id=n.id AND k.previous_body<>n.body
    )
    LEFT JOIN note_filing f ON f.note_id=n.id
    LEFT JOIN reference_tasks ref ON f.direct=0 AND ref.subject=f.subject
    LEFT JOIN projects p ON p.id=coalesce(t.project_id,f.project_id))";

const SCOPED_READ: &str = "(?1 IS NULL OR task_id IN (SELECT id FROM tasks WHERE project_id=?1))";

impl Library {
    pub fn append(
        &mut self,
        access: Access,
        input: AppendNote,
        now_ms: i64,
    ) -> Result<NoteReceipt> {
        self.append_checked(access, input, now_ms, None)
    }

    pub fn append_in_project(
        &mut self,
        access: Access,
        project_id: &str,
        input: AppendNote,
        now_ms: i64,
    ) -> Result<NoteReceipt> {
        self.append_checked(access, input, now_ms, Some(project_id))
    }

    fn append_checked(
        &mut self,
        access: Access,
        input: AppendNote,
        now_ms: i64,
        project: Option<&str>,
    ) -> Result<NoteReceipt> {
        self.write_affected(
            replication::Affected::task(input.task_id.as_deref()),
            |tx| Self::append_one(tx, access, input, now_ms, project),
        )
    }

    pub(super) fn append_one(
        tx: &rusqlite::Transaction<'_>,
        access: Access,
        input: AppendNote,
        now_ms: i64,
        project: Option<&str>,
    ) -> Result<NoteReceipt> {
        Self::append_to(tx, access, input, now_ms, project, None)
    }

    pub(super) fn append_to(
        tx: &Transaction<'_>,
        access: Access,
        input: AppendNote,
        now_ms: i64,
        project: Option<&str>,
        target: Option<NoteTarget>,
    ) -> Result<NoteReceipt> {
        let actor = access.authorize()?;
        if target.is_some()
            && (!matches!(access, Access::Owner) || project.is_some() || input.task_id.is_some())
        {
            return Err(Error::Denied);
        }
        if let Some(project) = project
            && !tx
                .prepare("SELECT 1 FROM tasks WHERE id=? AND project_id=?")?
                .exists(params![input.task_id, project])?
        {
            return Err(Error::Missing);
        }
        let fields = (&input.note_id, &input.body, &input.sources);
        let intent = match &target {
            None => serde_json::to_string(&fields),
            Some(destination) => serde_json::to_string(&(fields, destination)),
        }
        .expect("note fields");
        let sequence = match edit::RecordedChange::read(tx, &input.operation_id)? {
            Some(prior) => {
                let mut prior = prior;
                if tx
                    .prepare("SELECT 1 FROM adopted_notes WHERE note_id=?")?
                    .exists([&input.note_id])?
                {
                    prior.task_id = None;
                }
                prior.verify(actor, "AppendNote", &intent, 1, input.task_id.as_deref())?;
                prior.sequence
            }
            None => {
                let parent_exists = match &input.task_id {
                    Some(task) => tx
                        .prepare("SELECT 1 FROM task_detail WHERE id=?")?
                        .exists([task])?,
                    None => false,
                };
                let occupied = tx
                    .prepare("SELECT 1 FROM notes WHERE id=?1 UNION ALL SELECT 1 FROM deleted_notes WHERE id=?1")?
                    .exists([&input.note_id])?;
                let body = input.decide(parent_exists, occupied)?;
                let sequence=tx.query_row(
                    "INSERT INTO changes(operation_id,task_id,kind,intent,revision,actor,version,at_ms)
                     VALUES(?,?,'AppendNote',?,1,?,1,?) RETURNING sequence",
                    params![input.operation_id,input.task_id,intent,actor,now_ms],|r|r.get(0))?;
                insert_body(
                    tx,
                    &input.note_id,
                    &input.operation_id,
                    body,
                    &input.sources,
                )?;
                if let Some(target) = target {
                    target.file(tx, &input.note_id)?;
                }
                if let Some(id) = &input.task_id {
                    inactivity::touch(tx, id, sequence, now_ms)?;
                    activity::record(tx, access, sequence, Some(body))?;
                }
                sequence
            }
        };
        Ok(NoteReceipt {
            note_id: input.note_id,
            operation_id: input.operation_id,
            sequence,
            revision: 1,
        })
    }

    pub fn note(&self, access: Access, id: &str) -> Result<Option<NoteRecord>> {
        let scope = access.read_scope()?;
        Ok(self
            .0
            .query_row(
                &format!("{READ} WHERE {SCOPED_READ} AND id=?2"),
                params![scope, id],
                record,
            )
            .optional()?)
    }

    pub fn task_notes(&self, access: Access, task_id: &str) -> Result<Vec<NoteRecord>> {
        let scope = access.read_scope()?;
        let mut stmt = self.0.prepare_cached(&format!(
            "{READ} WHERE {SCOPED_READ} AND task_id=?2 ORDER BY sequence DESC"
        ))?;
        Ok(stmt
            .query_map(params![scope, task_id], record)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn search_notes(&self, access: Access, query: &str) -> Result<Vec<NoteRecord>> {
        let scope = access.read_scope()?;
        let mut stmt = self.0.prepare_cached(&format!(
            "{READ} WHERE {SCOPED_READ} ORDER BY sequence DESC"
        ))?;
        let mut rows = stmt.query([scope])?;
        let needle = query.to_lowercase();
        let mut matches = Vec::new();
        while let Some(row) = rows.next()? {
            // Token-prefix FTS cannot represent arbitrary substrings or source URLs.
            let no_sources = row.get_ref("sources")? == rusqlite::types::ValueRef::Text(b"[]");
            if !needle.is_empty()
                && no_sources
                && !text_matches(
                    &row.get::<_, String>("body")?,
                    row.get::<_, Option<String>>("subject_title")?.as_deref(),
                    &needle,
                )
            {
                continue;
            }
            let note = record(row)?;
            if no_sources || note.matches(&needle) {
                matches.push(note);
            }
        }
        Ok(matches)
    }
}

fn text_matches(body: &str, title: Option<&str>, needle: &str) -> bool {
    body.to_lowercase().contains(needle) || title.is_some_and(|s| s.to_lowercase().contains(needle))
}

impl NoteRecord {
    pub fn matches(&self, needle: &str) -> bool {
        self.matches_content(needle)
            || self
                .subject_title
                .as_ref()
                .is_some_and(|title| title.to_lowercase().contains(needle))
    }

    pub fn matches_entry(&self, needle: &str) -> bool {
        !self.title_only
            && (self.matches_content(needle)
                || self.author_key().to_lowercase().contains(needle)
                || match self.author_key() {
                    "local-owner" => "you".contains(needle),
                    "local-agent" => "local agent".contains(needle),
                    _ => false,
                })
    }

    pub fn matches_content(&self, needle: &str) -> bool {
        needle.is_empty()
            || self.body.to_lowercase().contains(needle)
            || self
                .sources
                .iter()
                .any(|s| s.to_lowercase().contains(needle))
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CorrectNote {
    pub operation_id: String,
    pub note_id: String,
    pub revision: i64,
    pub body: String,
}

impl Library {
    pub fn correct(
        &mut self,
        access: Access,
        input: CorrectNote,
        now_ms: i64,
    ) -> Result<NoteReceipt> {
        self.write_affected(replication::Affected::note(&input.note_id), |tx| {
            Self::correct_one(tx, access, input, now_ms)
        })
    }
    pub(super) fn correct_one(
        tx: &Transaction,
        access: Access,
        input: CorrectNote,
        now_ms: i64,
    ) -> Result<NoteReceipt> {
        let actor = access.authorize()?;
        let intent = serde_json::to_string(&(&input.note_id, input.revision, &input.body))
            .expect("correction fields");
        let (sequence, revision) = match edit::RecordedChange::read(tx, &input.operation_id)? {
            Some(prior) => {
                prior.verify(actor, "CorrectNote", &intent, 1, None)?;
                (prior.sequence, prior.revision)
            }
            None => {
                let current = tx
                    .query_row(&format!("{READ} WHERE id=?"), [&input.note_id], record)
                    .optional()?
                    .ok_or(Error::Missing)?;
                let edit_effects::Correction {
                    body,
                    revision,
                    changed,
                } = input.decide(&current.body, current.revision)?;
                let sequence=tx.query_row(
                    "INSERT INTO changes(operation_id,task_id,kind,intent,revision,actor,version,at_ms)
                     VALUES(?,?,'CorrectNote',?,?,?,1,?) RETURNING sequence",
                    params![input.operation_id,current.task_id,intent,revision,actor,now_ms],|r|r.get(0))?;
                tx.execute(
                    "INSERT INTO corrections VALUES(?,?,?)",
                    params![input.operation_id, input.note_id, current.body],
                )?;
                tx.execute(
                    "UPDATE notes SET body=?,revision=? WHERE id=?",
                    params![body, revision, input.note_id],
                )?;
                if let Some(id) = &current.task_id
                    && changed
                {
                    inactivity::touch(tx, id, sequence, now_ms)?;
                    activity::record(tx, access, sequence, Some(body))?;
                }
                (sequence, revision)
            }
        };
        Ok(NoteReceipt {
            note_id: input.note_id,
            operation_id: input.operation_id,
            sequence,
            revision,
        })
    }
}
