use super::*;
use crate::{Access, Edit, Library, LibraryWrite, TaskWrite, Update};
use sync::{Mode, Progress};

#[derive(Debug, Serialize)]
pub struct Conflict {
    pub key: Key,
    pub draft: Command,
    pub current_title: Option<String>,
    pub offers: ConflictOffers,
}

#[derive(Debug, Serialize)]
pub struct ConflictOffers {
    pub keep: Key,
    pub replace: Option<Replacement>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Replacement {
    pub key: Key,
    pub expected: String,
}

impl Replacement {
    pub fn command(&self, operation_id: String, title: String) -> Resolution {
        Resolution::Rename {
            operation_id,
            expected: self.expected.clone(),
            title,
        }
    }
}

pub enum Resolution {
    KeepServer,
    Rename {
        operation_id: String,
        expected: String,
        title: String,
    },
}

fn rename(command: &Command) -> Option<(&str, &str)> {
    let write = match command {
        Command::RenameV1 { task_id, title, .. } => return Some((task_id, title)),
        Command::ProjectV1 { write, .. } | Command::TaskV1(write) => write,
        Command::LibraryV1(command) => match command.as_ref() {
            LibraryWrite::Task { write, .. } => write,
            _ => return None,
        },
        _ => return None,
    };
    match write {
        TaskWrite::Update(Update {
            task_id,
            edit: Edit::RenameTask { title, .. },
            ..
        }) => Some((task_id, title)),
        _ => None,
    }
}

impl sync::Replica {
    fn confirmed_title(&self, id: &str) -> Result<Option<String>> {
        match &self.owner {
            Some(snapshot) => snapshot.task_title(id),
            None => Ok(self.tasks.get(id).map(|task| task.title.clone())),
        }
    }
}

impl Conflict {
    pub fn draft_summary(&self) -> String {
        match &self.draft {
            Command::CaptureV1(task) => task.title.clone(),
            Command::AppendV1(note) => note.body.clone(),
            Command::RenameV1 { title, .. } => title.clone(),
            Command::TaskV1(write) | Command::ProjectV1 { write, .. } => match write {
                TaskWrite::Capture { input, .. } => input.title.clone(),
                TaskWrite::Append(note) | TaskWrite::FileNote(note, _) => note.body.clone(),
                TaskWrite::Correct(note) => note.body.clone(),
                TaskWrite::Reorder(_) => "Local task order".into(),
                TaskWrite::Delete(_) => "Local deletion".into(),
                TaskWrite::Update(update) => match &update.edit {
                    Edit::RenameTask { title, .. } => title.clone(),
                    Edit::CompleteTask {
                        result: Some(result),
                    } => result.body.clone(),
                    Edit::PutBack {
                        body: Some(body), ..
                    } => body.clone(),
                    Edit::SetAssignment { assignment, .. } => format!(
                        "Assignee · {}",
                        assignment.as_deref().unwrap_or("Unassigned")
                    ),
                    _ => format!("Task change · {}", update.task_id),
                },
            },
            Command::LibraryV1(_) => "Local library change".into(),
        }
    }

    pub fn proposed_title(&self) -> Option<&str> {
        rename(&self.draft).map(|(_, title)| title)
    }
}

impl sync::Edit {
    fn disputed(&self) -> bool {
        !self.reviewed && self.progress == Progress::Resolved(Decision::Conflict)
    }
}

impl Library {
    pub fn replication_conflicts(&self, access: Access) -> Result<Vec<Conflict>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let c = self.replication_state()?;
        if c.sync.mode() != &Mode::Ready {
            return Err(Error::Stale);
        }
        c.sync
            .edits
            .iter()
            .filter(|e| e.disputed())
            .map(|e| {
                let key = e.intent.key();
                let mut current_title = None;
                let mut replace = None;
                if let Some((id, _)) = rename(&e.intent.command) {
                    current_title = c.sync.confirmed_title(id)?;
                    if let Some(expected) = &current_title
                        && let Some(task) = self.detail(access, id)?
                        && task.title == *expected
                        && task.disposition().editable()
                    {
                        replace = Some(Replacement {
                            key: key.clone(),
                            expected: expected.clone(),
                        });
                    }
                }
                Ok(Conflict {
                    key: key.clone(),
                    draft: e.intent.command.clone(),
                    current_title,
                    offers: ConflictOffers { keep: key, replace },
                })
            })
            .collect()
    }

    pub fn resolve_replication(
        &mut self,
        access: Access,
        key: &Key,
        resolution: Resolution,
        now: i64,
    ) -> Result<()> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.control(|tx| {
            store::apply_in(tx, |client| resolve_in(tx, client, key, resolution, now))
        })
    }
}

fn review_edit(edit: &sync::Edit) -> Option<(&Option<String>, &crate::ReviewCommand)> {
    let Command::LibraryV1(write) = &edit.intent.command else { return None };
    let LibraryWrite::Review { area, command, .. } = write.as_ref() else { return None };
    Some((area, command))
}

impl Library {
    /// Recover a duplicate start selected by the owner. Each expected decision
    /// must be unsent and still apply to the exact accepted window it displayed.
    pub fn recover_duplicate_review(
        &mut self, access: Access, conflict: &str, decisions: &[String],
    ) -> Result<()> {
        use crate::ReviewCommand::{DecideReviewItem, PrepareRediscover};
        if !matches!(access, Access::Owner) { return Err(Error::Denied); }
        self.control(|tx| {
            store::apply_in(tx, |c| {
                if c.sync.owner.is_none() || c.sync.mode() != &Mode::Ready { return Err(Error::Denied); }
                let edits = &c.sync.edits;
                let index = edits.iter().position(|e| e.intent.key().operation_id == conflict).ok_or(Error::Missing)?;
                let duplicate = &edits[index];
                let Some((scope, PrepareRediscover)) = review_edit(duplicate) else { return Err(Error::Invalid) };
                if duplicate.progress != Progress::Resolved(Decision::Conflict) { return Err(Error::Stale); }
                if duplicate.reviewed { return Ok(()); }
                let parent = duplicate.intent.after.clone().ok_or(Error::Stale)?;
                let accepted = edits.iter().find(|e| e.intent.key() == parent).ok_or(Error::Stale)?;
                if !matches!(accepted.progress, Progress::Resolved(Decision::Accepted(_)))
                    || !matches!(review_edit(accepted), Some((area, PrepareRediscover)) if area == scope)
                { return Err(Error::Stale); }
                let mut after = duplicate.intent.key();
                let children = |key: &Key| edits.iter().filter(|e| e.intent.after.as_ref() == Some(key)).count();
                if decisions.is_empty() {
                    if children(&after) != 0 { return Err(Error::Stale); }
                    c.sync.edits[index].reviewed = true;
                    return Ok(());
                }
                let unsent = |e: &sync::Edit| e.progress == Progress::Local
                    && c.outbox.entries.iter().any(|entry| entry.unsent(&e.intent));
                let extra = edits.iter().find(|e| e.intent.after.as_ref() == Some(&after)).ok_or(Error::Stale)?;
                if children(&after) != 1 || !unsent(extra)
                    || !matches!(review_edit(extra), Some((area, PrepareRediscover)) if area == scope)
                { return Err(Error::Stale); }
                let extra_key = extra.intent.key();
                after = extra_key.clone();
                let mut token = parent.operation_id.as_str();
                for id in decisions {
                    let decision = edits.iter().find(|e| e.intent.key().operation_id == *id).ok_or(Error::Stale)?;
                    if children(&after) != 1 || decision.intent.after.as_ref() != Some(&after) || !unsent(decision)
                        || !matches!(review_edit(decision), Some((area, DecideReviewItem(item, _))) if area == scope && item.token == token)
                    { return Err(Error::Stale); }
                    after = decision.intent.key();
                    token = id;
                }
                if children(&after) != 0 { return Err(Error::Stale); }
                let first = c.sync.edits.iter_mut().find(|e| e.intent.key().operation_id == decisions[0]).unwrap();
                first.intent.after = Some(parent);
                for entry in &mut c.outbox.entries {
                    if let outbox::Request::Push(i) = &mut entry.request
                        && i.key() == first.intent.key()
                    { i.after.clone_from(&first.intent.after); }
                }
                c.sync.edits[index].reviewed = true;
                c.sync.edits.retain(|e| e.intent.key() != extra_key);
                c.outbox.entries.retain(|e| !matches!(&e.request, outbox::Request::Push(i) if i.key() == extra_key));
                tx.execute("DELETE FROM sync_queue WHERE key=?", [authority::encode_key(&extra_key)])?;
                Ok(())
            })?;
            // Reprojection runs the ordinary decision preconditions. Roll back the
            // entire repair if even one of the requested previews could not apply.
            for id in decisions {
                if !tx.prepare("SELECT 1 FROM review_receipts WHERE operation_id=? AND choice IN ('keep','next','drop')")?.exists([id])? {
                    return Err(Error::Stale);
                }
            }
            Ok(())
        })
    }
}

fn resolution_plan(
    replica: &sync::Replica,
    key: &Key,
    resolution: Resolution,
) -> Result<(usize, Option<TaskWrite>)> {
    if replica.mode() != &Mode::Ready {
        return Err(Error::Stale);
    }
    let index = replica
        .edits
        .iter()
        .position(|e| e.intent.key() == *key && e.disputed())
        .ok_or(Error::Stale)?;
    let Resolution::Rename {
        operation_id,
        expected,
        title,
    } = resolution
    else {
        return Ok((index, None));
    };
    let task_id = rename(&replica.edits[index].intent.command)
        .ok_or(Error::Invalid)?
        .0
        .to_string();
    if replica.confirmed_title(&task_id)?.as_deref() != Some(&expected) {
        return Err(Error::Stale);
    }
    let actor = Access::Owner.authorize()?;
    if replica
        .progress(&Key {
            actor: actor.into(),
            operation_id: operation_id.clone(),
        })
        .is_some()
    {
        return Err(Error::OperationConflict);
    }
    let write = TaskWrite::Update(Update {
        operation_id,
        task_id,
        edit: Edit::RenameTask { expected, title },
    });
    Ok((index, Some(write)))
}

fn resolve_in(
    tx: &rusqlite::Transaction,
    client: &mut client::Client,
    key: &Key,
    resolution: Resolution,
    now: i64,
) -> Result<()> {
    let (index, replacement) = resolution_plan(&client.sync, key, resolution)?;
    client.sync.edits[index].reviewed = true;
    let Some(write) = replacement else {
        return Ok(());
    };
    if client.sync.owner.is_some() {
        let command = LibraryWrite::Task {
            project: None,
            write,
        };
        return owner::queue(tx, client, Access::Owner, command, now)?.saved();
    }
    let mut view = client.sync.visible();
    let actor = Access::Owner.authorize()?;
    let mut intent = Intent {
        actor: actor.into(),
        command: client.sync.command(actor, None, write, &view)?,
        after: None,
    };
    intent.after = client.sync.dependency(&intent, &view);
    store::queue(client, intent, now, &mut view)?;
    Ok(())
}
