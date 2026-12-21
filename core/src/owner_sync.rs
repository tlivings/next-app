use super::*;
use crate::{Access, Library, LibraryWrite};
use rusqlite::Transaction;
use sync::{Mode, Progress};

// Stable relation IDs and v1 column order. Only these fields cross the owner
// boundary. New SQLite columns stay local until explicitly added to the contract.
#[rustfmt::skip]
pub(super) const TABLES: &[(&str, &[&str])] = &[
    ("areas", &["id", "name", "operation_id", "assignment"]),
    ("projects", &["id", "name", "area_id", "operation_id", "completion_id", "assignment"]),
    ("tasks", &["id", "title", "is_next", "revision", "actor", "created_ms", "completed_ms", "area_id", "project_id", "reminder_ms", "reminder_version", "reminder_day", "maybe_later", "last_activity_ms", "activity_sequence", "auto_shelved", "assignment"]),
    ("changes", &["sequence", "operation_id", "task_id", "kind", "intent", "title", "is_next", "revision", "actor", "version", "at_ms"]),
    ("task_order", &["task_id", "all_rank", "next_rank"]),
    ("notes", &["id", "operation_id", "body", "sources", "revision"]),
    ("corrections", &["operation_id", "note_id", "previous_body"]),
    ("review_activity", &["sequence", "body"]),
    ("seen", &["task_id", "through"]),
    ("deleted_tasks", &["id", "operation_id"]),
    ("deleted_notes", &["id"]),
    ("deleted_areas", &["id", "operation_id"]),
    ("inactivity_policy", &["id", "revision", "next_days", "later_days"]),
    ("retention_policy", &["id", "revision", "days", "completed_days"]),
    ("task_drops", &["task_id", "drop_id", "expires_ms", "disposition", "prior_ms", "prior_day"]),
    ("review_receipts", &["sequence", "operation_id", "intent", "task_id", "choice", "at_ms", "reversed", "prior_later", "prior_auto", "prior_activity_ms", "picked_sequence"]),
    ("review_windows", &["scope", "area_id", "token", "include_active"]),
    ("review_queue", &["scope", "position", "task_id", "revision", "decision"]),
    ("task_positions", &["task_id", "project_rank", "later_rank"]),
    ("sidebar_positions", &["project_id", "rank"]),
    ("participants", &["handle", "name", "agent"]),
    ("assignment_refs", &["kind", "source", "handle"]),
    ("mentions", &["id", "kind", "source", "handle", "offsets", "acknowledged"]),
    ("authors", &["operation_id", "handle"]),
    ("frozen_names", &["task_id", "name"]),
    ("note_filing", &["note_id", "subject", "direct", "project_id", "area_id", "title"]),
    ("reference_tasks", &["task_id", "subject", "conversion", "expected", "was_next", "later", "automatic", "assignment", "reminder_ms", "reminder_day"]),
    ("adopted_notes", &["note_id"]),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct OwnerSnapshot {
    pub(super) rows: Vec<std::collections::BTreeMap<String, String>>,
}

impl OwnerSnapshot {
    #[cfg(test)]
    pub(super) fn read(db: &Connection) -> Result<Self> {
        let mut records = vec![];
        changes::baseline(db, |r| {
            records.push(r);
            Ok(())
        })?;
        Self::default().merge(records, true)
    }

    fn install(&self, tx: &Transaction) -> Result<()> {
        if self.rows.len() != TABLES.len() {
            return Err(Error::Invalid);
        }
        tx.execute_batch("PRAGMA defer_foreign_keys=ON; DELETE FROM search_keys; DELETE FROM sqlite_sequence WHERE name='changes';")?;
        for (table, _) in TABLES.iter().rev() {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        for ((table, fields), rows) in TABLES.iter().zip(&self.rows) {
            let mut insert = tx.prepare(&changes::insert_sql(table, fields))?;
            for row in rows.values() {
                insert.execute([row])?;
            }
        }
        Ok(())
    }
}

fn owner_route(db: &Connection, device: &str) -> Result<Option<Route>> {
    use rusqlite::OptionalExtension;
    let sql = "SELECT library,name,generation,epoch,o.scope FROM host,owner_grants o
        WHERE o.device=? AND role IN ('active','frozen')";
    Ok(db
        .query_row(sql, [device], |r| {
            Ok(Route {
                library: r.get(0)?,
                authority: r.get(1)?,
                generation: r.get(2)?,
                epoch: r.get(3)?,
                scope: r.get(4)?,
                installation: device.into(),
            })
        })
        .optional()?)
}

impl Library {
    pub fn compact_owner_changes(&mut self, access: Access, through: u64) -> Result<()> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let epoch = self.1;
        self.control(|tx| {
            authority::guard(tx, epoch)?;
            if through > authority::position(tx)? {
                return Err(Error::Stale);
            }
            tx.execute("UPDATE owner_history SET floor=max(floor,?)", [through])?;
            tx.execute("DELETE FROM owner_changes WHERE position<=?", [through])?;
            tx.execute(
                "DELETE FROM owner_exports WHERE through<?1 OR base<?1",
                [through],
            )?;
            Ok(())
        })
    }

    pub fn grant_owner_replica(&mut self, access: Access, device: &str) -> Result<Route> {
        if !matches!(access, Access::Owner) || device.trim().is_empty() {
            return Err(Error::Denied);
        }
        let epoch = self.1;
        self.control(|tx| {
            authority::guard(tx, epoch)?;
            Self::grant_owner_in(tx, device)
        })
    }

    pub(super) fn grant_owner_in(tx: &Transaction, device: &str) -> Result<Route> {
        if !projects::granted(tx, device)?.is_empty() {
            return Err(Error::Denied);
        }
        let bound = tx.execute(
            "UPDATE host SET scope=coalesce(scope,lower(hex(randomblob(16)))) WHERE name!=?",
            [device],
        )?;
        if bound != 1 {
            return Err(Error::Denied);
        }
        tx.execute("INSERT OR IGNORE INTO grants(id) VALUES(?)", [device])?;
        tx.execute(
            "INSERT OR IGNORE INTO owner_grants(device) VALUES(?)",
            [device],
        )?;
        changes::track(tx)?;
        tx.execute("INSERT OR IGNORE INTO actor_grants SELECT ?, 'agent:' || handle FROM participants WHERE agent", [device])?;
        for actor in [Access::Owner, Access::Agent] {
            tx.execute(
                "INSERT OR IGNORE INTO actor_grants VALUES(?,?)",
                params![device, actor.authorize()?],
            )?;
        }
        owner_route(tx, device)?.ok_or(Error::Denied)
    }

    pub fn owner_route(&self, device: &str) -> Result<Option<Route>> {
        owner_route(&self.0, device)
    }

    pub fn initialize_owner_replica(
        &mut self,
        access: Access,
        route: Route,
        key: &[u8; 32],
        policy: outbox::Policy,
    ) -> Result<()> {
        self.initialize_projects(
            access,
            ProjectGrant {
                agents: Vec::new(),
                route,
                projects: vec![],
                previous: None,
            },
            key,
            policy,
        )
    }
}

pub(super) fn pending(sync: &sync::Replica) -> impl DoubleEndedIterator<Item = &sync::Edit> {
    let cursor = sync.cursor().unwrap_or_default();
    sync.edits.iter().filter(move |e| e.preview(cursor))
}

fn deferred(tx: &Transaction, write: &LibraryWrite, now: i64) -> Result<bool> {
    if let LibraryWrite::Review {
        area,
        command: crate::ReviewCommand::PrepareRediscover,
        ..
    } = write
    {
        return Ok(
            crate::rediscover::scoped_window(tx, area.as_deref().unwrap_or(""), now)?
                .is_some_and(|w| w.current.is_none()),
        );
    }
    Ok(write.deletion())
}

pub(super) fn pending_review_start(c: &client::Client, scope: Option<&str>) -> Option<String> {
    let (edit, command) = c.sync.edits.iter().rev().find_map(|edit| {
        let Command::LibraryV1(write) = &edit.intent.command else { return None };
        let LibraryWrite::Review { area, command, .. } = write.as_ref() else { return None };
        (area.as_deref() == scope).then_some((edit, command))
    })?;
    let outstanding = edit.preview(c.sync.cursor().unwrap_or_default())
        || edit.progress == Progress::AwaitingEvidence;
    (outstanding && matches!(command, crate::ReviewCommand::PrepareRediscover))
        .then(|| edit.intent.key().operation_id)
}

// Plain owner renames preview only the task and an operation history row.
// Mentions, agent review, and other effects still need a full installation.
fn patch_previews(tx: &Transaction, old: &sync::Replica, new: &sync::Replica) -> Result<bool> {
    if old.cursor().is_none() || old.mode() != &Mode::Ready || new.mode() != &Mode::Ready {
        return Ok(false);
    }
    let prior = old.owner.as_ref().ok_or(Error::Denied)?;
    let current = new.owner.as_ref().ok_or(Error::Denied)?;
    let mut tasks = std::collections::BTreeSet::new();
    let mut operations = Vec::new();
    for edit in pending(old) {
        let Command::LibraryV1(w) = &edit.intent.command else {
            return Ok(false);
        };
        let LibraryWrite::Task {
            write: crate::TaskWrite::Update(u),
            ..
        } = w.as_ref()
        else {
            return Ok(false);
        };
        let crate::Edit::RenameTask { expected, title } = &u.edit else {
            return Ok(false);
        };
        if edit.intent.actor != Access::Owner.authorize()?
            || expected.contains('@')
            || title.contains('@')
            || prior
                .task_title(&u.task_id)?
                .is_none_or(|t| t.contains('@'))
        {
            return Ok(false);
        }
        tasks.insert(serde_json::to_string(&[&u.task_id]).unwrap());
        operations.push(&u.operation_id);
    }
    let history = TABLES.iter().position(|(name, _)| *name == "changes").unwrap();
    for op in operations {
        // A pull can already include the accepted operation before its receipt.
        tx.execute(
            "DELETE FROM changes WHERE operation_id=? AND NOT EXISTS
            (SELECT 1 FROM sync_base WHERE id=?||':'||json_array(changes.sequence))",
            params![op, history],
        )?;
    }
    current.patch(tx, prior, &tasks)?;
    if !tasks.is_empty() {
        tx.execute("UPDATE sqlite_sequence SET seq=coalesce((SELECT max(sequence) FROM changes),0) WHERE name='changes'",[])?;
    }
    Ok(true)
}

pub(super) fn project(tx: &Transaction, old: &sync::Replica, new: &sync::Replica) -> Result<()> {
    if new.edits.len() > old.edits.len() {
        return Ok(());
    }
    if old.owner == new.owner
        && pending(old)
            .map(|e| &e.intent)
            .eq(pending(new).map(|e| &e.intent))
        && old.mode() == new.mode()
    {
        return Ok(());
    }
    if new.mode() == &Mode::Revoked {
        tx.execute("DELETE FROM sort_preferences", [])?;
        tx.execute_batch("PRAGMA defer_foreign_keys=ON; DELETE FROM search_keys;")?;
        for (table, _) in TABLES.iter().rev() {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        tx.execute_batch("INSERT INTO inactivity_policy VALUES(1,0,3,14); INSERT INTO retention_policy(id,revision) VALUES(1,0);")?;
        return Ok(());
    }
    if new.cursor().is_none() {
        return Ok(());
    }
    tx.execute("INSERT INTO installing_directory VALUES(1)", [])?;
    if !patch_previews(tx, old, new)? {
        new.owner.as_ref().ok_or(Error::Denied)?.install(tx)?;
    }
    tx.execute("DELETE FROM installing_directory", [])?;
    let mut held = Vec::new();
    for edit in pending(new) {
        let Command::LibraryV1(write) = &edit.intent.command else {
            return Err(Error::Denied);
        };
        if edit.intent.after.as_ref().is_some_and(|k| {
            held.contains(k)
                || matches!(
                    new.progress(k),
                    Some(
                        Progress::AwaitingEvidence
                            | Progress::Resolved(
                                Decision::Conflict | Decision::Denied | Decision::Uncertain
                            )
                    )
                )
        }) {
            held.push(edit.intent.key());
            continue;
        }
        if deferred(tx, write, edit.at_ms)? {
            continue;
        }
        tx.execute_batch("SAVEPOINT preview")?;
        let access = if edit.intent.actor == Access::Owner.authorize()? {
            Access::Owner
        } else {
            Access::Agent
        };
        match write.as_ref().clone().execute(tx, access, edit.at_ms) {
            Ok(_) => (),
            Err(e @ (Error::Storage(_) | Error::NewerSchema)) => return Err(e),
            Err(_) => {
                tx.execute_batch("ROLLBACK TO preview")?;
                held.push(edit.intent.key());
            }
        }
        tx.execute_batch("RELEASE preview")?;
    }
    Ok(())
}

fn depends_on(write: &LibraryWrite, prior: &LibraryWrite) -> bool {
    use crate::{ReviewCommand, TaskWrite};
    use LibraryWrite::*;
    match write {
        CreateArea(_) => false,
        CreateProject(p) => matches!(prior,CreateArea(a) if Some(&a.id)==p.area_id.as_ref()),
        ChangeArea(a) if matches!(a.edit, crate::AreaEdit::Rename(_)) => {
            matches!(prior,CreateArea(b) if a.area_id==b.id)
                || matches!(prior,ChangeArea(b) if a.area_id==b.area_id)
        }
        Task {
            write: TaskWrite::Capture { location, .. },
            ..
        } => {
            let (area, project) = location.ids();
            matches!(prior, CreateArea(a) if area == Some(&a.id))
                || matches!(prior, CreateProject(p) if project == Some(&p.id))
                || matches!(prior, Manage(_, crate::Management::ReopenProject { project: id, .. }) if project == Some(id))
        }
        Task {
            write: TaskWrite::Append(n),
            ..
        } if n.task_id.is_none() => false,
        Policies(_, None) => matches!(prior, Policies(..)),
        Review {
            command: ReviewCommand::PrepareRediscover,
            ..
        } => !matches!(prior, Policies(..) | Retention(..)),
        _ => true,
    }
}

fn reuse_review(intent: &mut Intent, old: &sync::Edit) {
    use crate::ReviewCommand::DecideReviewItem;
    let (Command::LibraryV1(request), Command::LibraryV1(previous)) =
        (&mut intent.command, &old.intent.command)
    else {
        return;
    };
    let (
        LibraryWrite::Review { draws, command, .. },
        LibraryWrite::Review {
            draws: saved,
            command: prior,
            ..
        },
    ) = (request.as_mut(), previous.as_ref())
    else {
        return;
    };
    draws.clone_from(saved);
    if let (DecideReviewItem(item, _), DecideReviewItem(bound, _)) = (command, prior)
        && old.original_review_token.as_ref() == Some(&item.token)
    {
        item.token.clone_from(&bound.token);
    }
}

pub(super) fn queue(
    tx: &Transaction,
    c: &mut client::Client,
    access: Access,
    write: LibraryWrite,
    now: i64,
) -> Result<crate::WriteReceipt> {
    if c.sync.cursor().is_none() || c.sync.mode() == &Mode::Revoked {
        return Err(Error::Denied);
    }
    let mut actor = access.authorize()?.to_owned();
    if let (
        Access::Agent,
        LibraryWrite::Task {
            project: Some(project),
            ..
        },
    ) = (access, &write)
    {
        use rusqlite::OptionalExtension;
        if let Some(named) = tx
            .query_row(
                "SELECT 'agent:' || current_agent() WHERE agent_project()=?",
                [project],
                |r| r.get(0),
            )
            .optional()?
        {
            actor = named;
        }
    }
    let write = match write {
        LibraryWrite::Task {
            project: None,
            write,
        } if matches!(access, Access::Owner) && write.assigns_agent(tx)? => {
            LibraryWrite::AssignAgent(write)
        }
        other => other,
    };
    let mut intent = Intent {
        actor,
        command: Command::LibraryV1(Box::new(write.clone())),
        after: None,
    };
    let key = intent.key();
    if let Some(old) = c.sync.edits.iter().find(|e| e.intent.key() == key) {
        intent.after = old.intent.after.clone();
        reuse_review(&mut intent, old);
    } else {
        if let LibraryWrite::Review { area, command: crate::ReviewCommand::PrepareRediscover, .. } = &write
            && pending_review_start(c, area.as_deref()).is_some()
        {
            return Err(Error::Stale);
        }
        intent.after = pending(&c.sync).rev().find_map(|edit| {
            let Command::LibraryV1(previous) = &edit.intent.command else {
                return None;
            };
            depends_on(&write, previous).then(|| edit.intent.key())
        });
        pages::check_intent(c.route(), &intent)?;
        let wait = deferred(tx, &write, now)?;
        if wait {
            tx.execute_batch("SAVEPOINT deferred_preview")?;
        }
        write.clone().execute(tx, access, now)?;
        if wait {
            tx.execute_batch("ROLLBACK TO deferred_preview; RELEASE deferred_preview")?;
        }
    }
    let state = store::queue(c, intent, now, &mut Default::default())?;
    Ok(crate::WriteReceipt {
        state,
        sequence: None,
        revision: None,
    })
}

pub(super) fn revalidate_reviews(c: &mut client::Client) {
    use crate::ReviewCommand::DecideReviewItem;
    let mut prior = std::collections::BTreeMap::new();
    for edit in &mut c.sync.edits {
        let key = edit.intent.key();
        let Command::LibraryV1(w) = &mut edit.intent.command else {
            continue;
        };
        let LibraryWrite::Review {
            area,
            command: DecideReviewItem(item, _),
            ..
        } = w.as_mut()
        else {
            continue;
        };
        if edit.progress == Progress::Resolved(Decision::Conflict) {
            prior.insert((area.clone(), key.operation_id), item.token.clone());
            continue;
        }
        if edit.progress != Progress::Local {
            continue;
        }
        let Some(token) = prior.get(&(area.clone(), item.token.clone())) else {
            continue;
        };
        let Some(entry) = c
            .outbox
            .entries
            .iter_mut()
            .find(|e| matches!(&e.request,outbox::Request::Push(i) if i.key()==key))
        else {
            continue;
        };
        edit.original_review_token = Some(item.token.clone());
        item.token.clone_from(token);
        edit.intent.after = None;
        entry.request = outbox::Request::Push(edit.intent.clone());
    }
}

impl Library {
    pub fn authorize_owner_device(
        &mut self,
        access: Access,
        device: &str,
        key: [u8; 32],
    ) -> Result<()> {
        if !matches!(access, Access::Owner) || device.is_empty() {
            return Err(Error::Denied);
        }
        let epoch = self.1;
        self.control(|tx| {
            authority::guard(tx, epoch)?;
            if tx.execute(
                "UPDATE host SET authority_key=?1 WHERE authority_key IS NULL OR authority_key=?1",
                [key],
            )? != 1
            {
                return Err(Error::Denied);
            }
            Self::grant_owner_in(tx, device)?;
            Ok(())
        })
    }

    pub fn owner_devices(&self, access: Access) -> Result<Vec<String>> {
        self.pairing_library(access)?;
        Ok(self
            .0
            .prepare("SELECT device FROM owner_grants ORDER BY device")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn owner_signing_key(&self, device: &str) -> Result<[u8; 32]> {
        if self.owner_route(device)?.is_none() {
            return Err(Error::Denied);
        }
        Ok(self
            .0
            .query_row("SELECT authority_key FROM host", [], |r| r.get(0))?)
    }
}
