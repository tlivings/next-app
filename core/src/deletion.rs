use super::*;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DeleteTask {
    pub operation_id: String,
    pub task_id: String,
    pub revision: i64,
    pub notes: Vec<(String, i64)>,
}

impl DeleteTask {
    pub(crate) fn check(&self, revision: i64, notes: &[(String, i64)]) -> Result<()> {
        if revision != self.revision || notes != self.notes {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn preview(operation_id: String, task: &Task, records: &[NoteRecord]) -> Self {
        let mut notes: Vec<_> = records
            .iter()
            .filter(|e| e.task_id.as_ref() == Some(&task.id))
            .map(|e| (e.id.clone(), e.revision))
            .collect();
        notes.sort();
        Self {
            operation_id,
            task_id: task.id.clone(),
            revision: task.revision,
            notes,
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Deletion {
    Task(DeleteTask),
    Note {
        operation_id: String,
        note_id: String,
        revision: i64,
    },
}

impl Library {
    pub fn delete(&mut self, access: Access, input: Deletion, now: i64) -> Result<i64> {
        self.write_affected(replication::Affected::deletion(&input), |tx| {
            Self::delete_one(tx, access, input, now)
        })
    }

    pub fn delete_many(
        &mut self,
        access: Access,
        inputs: impl IntoIterator<Item = Deletion>,
        now: i64,
    ) -> Result<Vec<i64>> {
        let inputs: Vec<_> = inputs.into_iter().collect();
        let affected =
            replication::Affected::combine(inputs.iter().map(replication::Affected::deletion));
        self.write_affected(affected, |tx| {
            inputs
                .into_iter()
                .map(|input| Self::delete_one(tx, access, input, now))
                .collect()
        })
    }

    pub(super) fn delete_one(
        tx: &rusqlite::Transaction<'_>,
        access: Access,
        input: Deletion,
        now: i64,
    ) -> Result<i64> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let actor = access.authorize()?;
        let (op, kind, intent) = match &input {
            Deletion::Task(task) => (
                &task.operation_id,
                "DeleteTask",
                serde_json::to_string(&(&task.task_id, task.revision, &task.notes)).unwrap(),
            ),
            Deletion::Note {
                operation_id,
                note_id,
                revision,
            } => (
                operation_id,
                "DeleteNote",
                serde_json::to_string(&(note_id, revision)).unwrap(),
            ),
        };
        if op.trim().is_empty() {
            return Err(Error::Invalid);
        }
        if let Some(sequence) = prior_change(tx, op, kind, &intent, actor)? {
            return Ok(sequence);
        }
        let sequence = record_change(tx, op, kind, &intent, actor, now)?;
        match &input {
            Deletion::Task(task) => delete_task(tx, task)?,
            Deletion::Note {
                note_id, revision, ..
            } => {
                tx.execute("UPDATE tasks SET last_activity_ms=?, activity_sequence=? WHERE id=(SELECT task_id FROM note_history WHERE id=?)",params![now,sequence,note_id])?;
                delete_note(tx, note_id, *revision)?;
            }
        }
        Ok(sequence)
    }
}

pub(super) fn linked_notes(tx: &Connection, id: &str) -> Result<Vec<(String, i64)>> {
    Ok(tx
        .prepare("SELECT id,revision FROM note_history WHERE task_id=? ORDER BY id")?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

fn delete_task(tx: &Connection, input: &DeleteTask) -> Result<()> {
    let id = &input.task_id;
    let op = &input.operation_id;
    let revision = tx
        .query_row("SELECT revision FROM task_detail WHERE id=?", [id], |r| {
            r.get::<_, i64>(0)
        })
        .optional()?
        .ok_or(Error::Missing)?;
    let notes = linked_notes(tx, id)?;
    input.check(revision, &notes)?;
    tx.execute("INSERT INTO deleted_tasks VALUES(?,?)", params![id, op])?;
    tx.execute(
        "INSERT INTO deleted_notes SELECT id FROM note_history WHERE task_id=?",
        [id],
    )?;
    tx.execute(
        "DELETE FROM corrections WHERE note_id IN (SELECT id FROM note_history WHERE task_id=?)",
        [id],
    )?;
    tx.execute("DELETE FROM notes WHERE operation_id IN (SELECT operation_id FROM changes WHERE task_id=?)",[id])?;
    tx.execute("DELETE FROM seen WHERE task_id=?", [id])?;
    tx.execute("DELETE FROM review_activity WHERE sequence IN (SELECT sequence FROM changes WHERE task_id=?)",[id])?;
    tx.execute("DELETE FROM task_order WHERE task_id=?", [id])?;
    tx.execute("UPDATE changes SET task_id=NULL,kind='Redacted',intent='',title=NULL,is_next=NULL WHERE task_id=?",[id])?;
    tx.execute("DELETE FROM tasks WHERE id=?", [id])?;
    Ok(())
}

fn delete_note(tx: &Connection, id: &str, expected: i64) -> Result<()> {
    let revision = tx
        .query_row("SELECT revision FROM notes WHERE id=?", [id], |r| {
            r.get::<_, i64>(0)
        })
        .optional()?
        .ok_or(Error::Missing)?;
    if revision != expected {
        return Err(Error::Stale);
    }
    tx.execute("INSERT INTO deleted_notes VALUES(?)", [id])?;
    tx.execute("UPDATE review_activity SET body=NULL WHERE sequence IN (
        SELECT sequence FROM changes WHERE operation_id IN (
            SELECT operation_id FROM notes WHERE id=?1 UNION ALL SELECT operation_id FROM corrections WHERE note_id=?1
        ))",[id])?;
    tx.execute(
        "UPDATE changes SET intent='redacted',
        kind=CASE WHEN kind IN ('CompleteTask','PutBack') THEN kind ELSE 'Redacted' END
        WHERE operation_id IN (SELECT operation_id FROM notes WHERE id=?1
            UNION ALL SELECT operation_id FROM corrections WHERE note_id=?1)",
        [id],
    )?;
    tx.execute("DELETE FROM corrections WHERE note_id=?", [id])?;
    tx.execute("DELETE FROM notes WHERE id=?", [id])?;
    Ok(())
}
