use super::*;
use rusqlite::Transaction;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Conversion {
    ToNote {
        operation_id: String,
        task_id: String,
        revision: i64,
        entries: Vec<(String, i64)>,
    },
    ToTask {
        operation_id: String,
        subject: String,
        entries: Vec<(String, i64)>,
        undo: Option<String>,
    },
}

impl Conversion {
    pub fn note(op: String, t: &Task, notes: &[NoteRecord]) -> Self {
        let preview = DeleteTask::preview(op, t, notes);
        Self::ToNote {
            operation_id: preview.operation_id,
            task_id: preview.task_id,
            revision: preview.revision,
            entries: preview.notes,
        }
    }
    pub fn task(op: String, subject: String, notes: &[NoteRecord]) -> Self {
        let key = NoteSubject::Independent(subject.clone());
        let mut entries: Vec<_> = notes
            .iter()
            .filter(|n| n.subject == key)
            .map(|n| (n.id.clone(), n.revision))
            .collect();
        entries.sort();
        Self::ToTask {
            operation_id: op,
            subject,
            entries,
            undo: None,
        }
    }
    pub fn operation_id(&self) -> &str {
        match self {
            Self::ToNote { operation_id, .. } | Self::ToTask { operation_id, .. } => operation_id,
        }
    }
    pub fn undo(&self, op: String) -> Option<Self> {
        let Self::ToNote {
            operation_id,
            entries,
            ..
        } = self
        else {
            return None;
        };
        let subject = format!("converted:{operation_id}");
        Some(Self::ToTask {
            operation_id: op,
            subject: subject.clone(),
            entries: if entries.is_empty() {
                vec![(subject, 1)]
            } else {
                entries.clone()
            },
            undo: Some(operation_id.clone()),
        })
    }
    pub(super) fn apply(&self, tx: &Transaction, now: i64) -> Result<i64> {
        let op = self.operation_id();
        if op.trim().is_empty() {
            return Err(Error::Invalid);
        }
        let intent = serde_json::to_string(self).unwrap();
        let actor = Access::Owner.authorize()?;
        let kind = match self {
            Self::ToNote { .. } => "ConvertToNote",
            Self::ToTask { undo: Some(_), .. } => "UndoConversion",
            _ => "ConvertToTask",
        };
        if let Some((sequence,same))=tx.query_row("SELECT sequence,kind=?2 AND intent=?3 AND actor=?4 FROM changes WHERE operation_id=?1",params![op,kind,intent,actor],|r|Ok((r.get(0)?,r.get::<_,bool>(1)?))).optional()?{
            return if same{Ok(sequence)}else{Err(Error::OperationConflict)}
        }
        let record = |task: &str| -> Result<i64> {
            Ok(tx.query_row("INSERT INTO changes(operation_id,task_id,kind,intent,title,is_next,revision,actor,version,at_ms)
                SELECT ?,id,?,?,title,is_next,revision,?,1,? FROM tasks WHERE id=? RETURNING sequence",
                params![op,kind,intent,actor,now,task],|r|r.get(0))?)
        };
        match self {
            Self::ToNote {
                task_id: id,
                revision,
                entries,
                ..
            } => {
                if !tx
                    .prepare("SELECT 1 FROM open_tasks WHERE id=? AND revision=?")?
                    .exists(params![id, revision])?
                    || deletion::linked_notes(tx, id)? != *entries
                {
                    return Err(Error::Stale);
                }
                let subject = format!("converted:{op}");
                if tx.prepare("SELECT 1 FROM notes WHERE id=?1 UNION ALL SELECT 1 FROM note_filing WHERE subject=?1")?.exists([&subject])?{return Err(Error::NoteExists)}
                let expected = if entries.is_empty() {
                    vec![(subject.clone(), 1)]
                } else {
                    entries.clone()
                };
                tx.execute("INSERT INTO reference_tasks SELECT id,?,?,?,is_next,maybe_later,auto_shelved,assignment,reminder_ms,reminder_day FROM tasks WHERE id=?",
                    params![subject,op,serde_json::to_string(&expected).unwrap(),id])?;
                tx.execute("UPDATE tasks SET revision=revision+1,is_next=0,maybe_later=0,auto_shelved=0,assignment=NULL,
                    reminder_ms=NULL,reminder_day=NULL,reminder_version=reminder_version+1 WHERE id=?",[id])?;
                let sequence = record(id)?;
                // A title-only reference uses the conversion event itself, never an append.
                if entries.is_empty() {
                    let title: String =
                        tx.query_row("SELECT title FROM tasks WHERE id=?", [id], |r| r.get(0))?;
                    notes::insert(tx, &subject, op, &title, &[])?;
                }
                tx.execute(
                    "INSERT INTO note_filing SELECT n.id,?,0,t.project_id,t.area_id,t.title
                    FROM note_history n JOIN tasks t ON t.id=n.task_id WHERE t.id=?",
                    params![subject, id],
                )?;
                tx.execute(
                    "UPDATE tasks SET project_id=NULL,area_id=NULL WHERE id=?",
                    [id],
                )?;
                Ok(sequence)
            }
            Self::ToTask {
                subject,
                entries,
                undo,
                ..
            } => {
                let (location, title) = topic(tx, subject, entries)?;
                let archived = tx
                    .query_row(
                        "SELECT task_id,conversion,expected FROM reference_tasks WHERE subject=?",
                        [subject],
                        |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                            ))
                        },
                    )
                    .optional()?;
                let id = if let Some((id, conversion, expected)) = archived {
                    let (area, project) = location.ids();
                    if let Some(prior) = undo {
                        if *prior != conversion
                            || expected != serde_json::to_string(entries).unwrap()
                        {
                            return Err(Error::Stale);
                        }
                        let changed=tx.execute("UPDATE tasks SET (is_next,maybe_later,auto_shelved,assignment,reminder_ms,reminder_day)=
                            (SELECT was_next,later,automatic,assignment,reminder_ms,reminder_day FROM reference_tasks WHERE task_id=?1)
                            WHERE id=?1 AND EXISTS (SELECT 1 FROM reference_tasks WHERE task_id=?1 AND (reminder_ms IS NULL OR reminder_ms>?2)
                                AND (reminder_day IS NULL OR reminder_day>=date(?2/1000,'unixepoch','localtime')))",params![id,now])?;
                        if changed == 0 {
                            return Err(Error::Stale);
                        }
                    }
                    tx.execute("UPDATE tasks SET area_id=?,project_id=?,revision=revision+1,reminder_version=reminder_version+1 WHERE id=?",params![area,project,id])?;
                    tx.execute("DELETE FROM reference_tasks WHERE task_id=?", [&id])?;
                    tx.execute(
                        "DELETE FROM notes WHERE operation_id=? AND revision=1",
                        [conversion],
                    )?;
                    id
                } else {
                    if undo.is_some() {
                        return Err(Error::Stale);
                    }
                    let task_id = format!("task:{op}");
                    let operation_id = format!("capture:{op}");
                    if edit::RecordedChange::read(tx, &operation_id)?.is_some() {
                        return Err(Error::OperationConflict);
                    }
                    Library::capture_one(
                        tx,
                        Access::Owner,
                        CaptureTask {
                            task_id: task_id.clone(),
                            operation_id,
                            title,
                            next: false,
                        },
                        location,
                        None,
                        None,
                        now,
                    )?;
                    task_id
                };
                attach(tx, &id, entries)?;
                let sequence = record(&id)?;
                if undo.is_none() {
                    inactivity::touch(tx, &id, sequence, now)?;
                }
                Ok(sequence)
            }
        }
    }
}

fn topic(tx: &Transaction, subject: &str, entries: &[(String, i64)]) -> Result<(Location, String)> {
    let mut stmt=tx.prepare("SELECT n.id,n.revision,f.project_id,CASE WHEN p.area_id IS NULL THEN f.area_id END,f.title,n.body
        FROM note_history n LEFT JOIN note_filing f ON f.note_id=n.id LEFT JOIN projects p ON p.id=f.project_id
        WHERE n.task_id IS NULL AND coalesce(f.direct,0)=0 AND coalesce(f.subject,n.id)=? ORDER BY n.sequence")?;
    let mut rows = stmt.query([subject])?;
    let Some(first) = rows.next()? else {
        return Err(Error::Missing);
    };
    let location = Location::from_ids(first.get(2)?, first.get(3)?);
    location.validate_capture(tx, Access::Owner)?;
    let body: String = first.get(5)?;
    let title = first
        .get::<_, Option<String>>(4)?
        .unwrap_or_else(|| body.trim().lines().next().unwrap_or_default().to_owned());
    let mut actual = vec![(first.get::<_, String>(0)?, first.get::<_, i64>(1)?)];
    while let Some(r) = rows.next()? {
        actual.push((r.get(0)?, r.get(1)?))
    }
    actual.sort();
    if actual != entries {
        return Err(Error::Stale);
    }
    Ok((location, title))
}

fn attach(tx: &Transaction, id: &str, entries: &[(String, i64)]) -> Result<()> {
    for (entry, _) in entries {
        tx.execute(
            "INSERT INTO adopted_notes SELECT n.id FROM notes n JOIN changes c USING(operation_id)
                        WHERE n.id=? AND c.task_id IS NULL",
            [entry],
        )?;
        tx.execute("UPDATE changes SET task_id=?1 WHERE task_id IS NULL AND operation_id IN
                        (SELECT operation_id FROM notes WHERE id=?2 UNION ALL SELECT operation_id FROM corrections WHERE note_id=?2)",params![id,entry])?;
        tx.execute("DELETE FROM note_filing WHERE note_id=?", [entry])?;
        tx.execute(
            "UPDATE search_keys SET id=id WHERE kind='note' AND id=?",
            [entry],
        )?;
    }
    Ok(())
}
