use super::*;
use crate::interactive::Submission;
use crate::{Access, CommandStatus, Library, SaveResult, TaskWrite, WriteReceipt};
use authority::Rows;
use client::{Client, Response};
use outbox::{Dispatch, Policy};
use rusqlite::{OptionalExtension, Transaction};
use std::collections::BTreeMap;

fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| Error::Invalid)
}
fn load<T: DeserializeOwned>(db: &Connection, sql: &str) -> Result<Vec<T>> {
    let mut q = db.prepare(sql)?;
    q.query_map([], |r| r.get::<_, Vec<u8>>(0))?
        .map(|body| serde_json::from_slice(&body?).map_err(|_| Error::Invalid))
        .collect()
}
pub(super) fn checkpoint(db: &Connection) -> Result<Option<Client>> {
    Ok(load(
        db,
        "SELECT state FROM checkpoint JOIN host USING(id) WHERE role='replica' AND version=2",
    )?
    .pop())
}

fn metadata(db: &Connection) -> Result<Client> {
    let mut c = checkpoint(db)?.ok_or(Error::Denied)?;
    c.sync.edits = load(db, "SELECT body FROM sync_intents ORDER BY ordinal")?;
    c.outbox.entries =
        load::<outbox::Entry>(db, "SELECT body FROM sync_queue ORDER BY ordinal")?.into();
    Ok(c)
}

fn read(db: &Connection) -> Result<Client> {
    let mut c = metadata(db)?;
    load_base(db, &mut c)?;
    Ok(c)
}

fn load_base(db: &Connection, c: &mut Client) -> Result<()> {
    if c.sync.owner.is_some() {
        if c.sync.cursor().is_some() {
            c.sync.owner = Some(OwnerSnapshot::load(db)?);
        }
    } else {
        for task in load::<sync::Task>(db, "SELECT body FROM sync_base")? {
            c.sync.tasks.insert(task.id.clone(), task);
        }
    }
    Ok(())
}

fn persist(tx: &Transaction, c: &mut Client, old: &Client) -> Result<()> {
    if c.sync.deletion_pending() != old.sync.deletion_pending() {
        tx.execute(
            "UPDATE host SET deletion_pending=?",
            [c.sync.deletion_pending()],
        )?;
    }
    let revoked = c.sync.mode() == &sync::Mode::Revoked;
    if let Some(snapshot) = c.sync.owner.as_mut() {
        if Some(&*snapshot) != old.sync.owner.as_ref() {
            if revoked {
                tx.execute("DELETE FROM sync_base", [])?;
            } else {
                snapshot.persist(tx, old.sync.owner.as_ref().ok_or(Error::Invalid)?)?;
            }
        }
        *snapshot = OwnerSnapshot::default();
    }
    for id in old
        .sync
        .tasks
        .keys()
        .filter(|id| !c.sync.tasks.contains_key(*id))
    {
        tx.execute("DELETE FROM sync_base WHERE id=?", [id])?;
    }
    for (id, t) in std::mem::take(&mut c.sync.tasks) {
        if old.sync.tasks.get(&id) != Some(&t) {
            tx.execute(
                "INSERT OR REPLACE INTO sync_base VALUES(?,?)",
                params![id, encode(&t)?],
            )?;
        }
    }
    let mut intents = tx.prepare(
        "INSERT INTO sync_intents VALUES(?,?,?)
         ON CONFLICT(key) DO UPDATE SET ordinal=excluded.ordinal,body=excluded.body
         WHERE ordinal!=excluded.ordinal OR body!=excluded.body",
    )?;
    let compacted = c.sync.edits.len() < old.sync.edits.len();
    if compacted {
        tx.execute("DELETE FROM sync_intents", [])?;
    }
    for (ordinal, edit) in c.sync.edits.drain(..).enumerate() {
        if !compacted && old.sync.edits.get(ordinal) == Some(&edit) {
            continue;
        }
        intents.execute(params![
            serde_json::to_string(&edit.intent.key()).unwrap(),
            ordinal,
            encode(&edit)?
        ])?;
    }
    let mut queue = tx.prepare(
        "INSERT INTO sync_queue VALUES(?,?,?)
         ON CONFLICT(key) DO UPDATE SET ordinal=excluded.ordinal,body=excluded.body
         WHERE ordinal!=excluded.ordinal OR body!=excluded.body",
    )?;
    for entry in &old.outbox.entries {
        if let outbox::Request::Pull(read) = &entry.request {
            tx.execute(
                "DELETE FROM sync_queue WHERE key=?",
                [serde_json::to_string(read).unwrap()],
            )?;
        }
    }

    if revoked {
        tx.execute("DELETE FROM sync_queue", [])?;
    }
    for (ordinal, entry) in c.outbox.entries.drain(..).enumerate() {
        if !revoked
            && matches!(entry.request, outbox::Request::Push(_))
            && old.outbox.entries.get(ordinal) == Some(&entry)
        {
            continue;
        }
        let key = match &entry.request {
            outbox::Request::Push(i) => serde_json::to_string(&i.key()).unwrap(),
            outbox::Request::Pull(r) => serde_json::to_string(r).unwrap(),
        };
        queue.execute(params![key, ordinal, encode(&entry)?])?;
    }
    if let Some(stage) = &mut c.sync.stage {
        stage.persist(tx)?;
    } else if old.sync.stage.is_some() {
        tx.execute("DELETE FROM owner_parts", [])?;
    }
    tx.execute("UPDATE checkpoint SET state=? WHERE id=1", [encode(c)?])?;
    Ok(())
}

fn remove(tx: &Transaction, id: &str) -> Result<()> {
    for sql in [
        "DELETE FROM corrections WHERE operation_id IN (SELECT operation_id FROM changes WHERE task_id=?)",
        "DELETE FROM seen WHERE task_id=?",
        "DELETE FROM review_activity WHERE sequence IN (SELECT sequence FROM changes WHERE task_id=?)",
        "DELETE FROM notes WHERE operation_id IN (SELECT operation_id FROM changes WHERE task_id=?)",
        "DELETE FROM task_drops WHERE task_id=?",
        "DELETE FROM changes WHERE task_id=?",
        "DELETE FROM task_order WHERE task_id=?",
        "DELETE FROM tasks WHERE id=?",
    ] {
        tx.execute(sql, [id])?;
    }
    Ok(())
}
fn install(tx: &Transaction, scope: &str, t: &sync::Task) -> Result<()> {
    let d = &t.details;
    tx.execute("INSERT INTO tasks(id,title,is_next,revision,actor,project_id,created_ms,last_activity_ms,completed_ms,activity_sequence,assignment,reminder_ms,reminder_day,reminder_version,maybe_later,auto_shelved)
        VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![t.id,t.title,t.next,t.revision,t.actor,d.project_id.as_deref().unwrap_or(scope),
                d.created_ms,d.last_activity_ms,d.completed_ms,t.activity,d.assignment,d.reminder_ms,d.reminder_day,d.reminder_version,d.maybe_later,d.auto_shelved],
        )?;
    tx.execute(
        "INSERT INTO task_order VALUES(?,?,?)",
        params![t.id, t.rank, d.next_rank],
    )?;
    install_positions(tx, t)?;
    let mut links = BTreeMap::new();
    for e in &d.events {
        let op = e
            .drop_id
            .clone()
            .unwrap_or_else(|| format!("event-{}", e.sequence));
        tx.execute("INSERT INTO changes(sequence,operation_id,task_id,kind,intent,title,is_next,revision,actor,version,at_ms)
            VALUES(?,?,?,?,?,?,?,?,?,1,?)",params![e.sequence,op,t.id,e.kind,e.intent,e.title,e.next,e.revision,e.actor,e.at_ms])?;
        if let Some(handle) = &e.author {
            tx.execute(
                "INSERT OR IGNORE INTO participants(handle,name) VALUES(?1,?1)",
                [handle],
            )?;
            tx.execute("INSERT INTO authors VALUES(?,?)", params![op, handle])?;
        }
        if e.review {
            tx.execute(
                "INSERT INTO review_activity(sequence,body) VALUES(?,?)",
                params![e.sequence, e.review_body],
            )?;
        }
        if let Some(id) = &e.note_id {
            links.insert(id, op);
        }
    }
    if let Some(drop) = &d.dropped {
        if !d
            .events
            .iter()
            .any(|e| e.drop_id.as_ref() == Some(&drop.id))
        {
            tx.execute("INSERT INTO changes(sequence,operation_id,task_id,kind,intent,title,is_next,revision,actor,version,at_ms)
                SELECT min(-1,coalesce(min(sequence),0)-1),?,?,'DropTask','',?,0,?,?,1,? FROM changes",
                params![drop.id,t.id,t.title,t.revision,drop.actor,drop.at_ms])?;
        }
        let prior = drop.prior.name();
        let (ms, day) = drop
            .reminder
            .as_ref()
            .map(crate::Reminder::fields)
            .unwrap_or_default();
        tx.execute("INSERT INTO task_drops(task_id,drop_id,expires_ms,disposition,prior_ms,prior_day) VALUES(?,?,?,?,?,?)",
            params![t.id,drop.id,drop.expires_ms,prior,ms,day])?;
    }
    for sequence in &d.seen_events {
        tx.execute(
            "INSERT INTO changes(sequence,operation_id,task_id,kind,intent,title,is_next,revision,actor,version,at_ms)
             SELECT min(-1,coalesce(min(sequence),0)-1),?,?,'AcknowledgeEvent',?,?,?,0,'local-owner',1,0 FROM changes",
            params![format!("seen-{sequence}"), t.id, sequence.to_string(), t.title, t.next],
        )?;
    }
    if t.seen != 0 {
        tx.execute("INSERT INTO seen VALUES(?,?)", params![t.id, t.seen])?;
    }
    for n in &t.notes {
        let op = if let Some(op) = links.remove(&n.id) {
            op
        } else {
            let op = format!("pending-{}", n.id);
            let kind = if n.id.starts_with("result:") {
                "CompleteTask"
            } else if n.id.starts_with("putback:") {
                "PutBack"
            } else {
                "AppendNote"
            };
            tx.execute("INSERT INTO changes(sequence,operation_id,task_id,kind,intent,title,is_next,revision,actor,version,at_ms)
                SELECT min(-1,coalesce(min(sequence),0)-1),?,?,?,'',?,?,?,?,1,? FROM changes",params![op,t.id,kind,t.title,t.next,t.revision,n.actor,n.at_ms])?;
            op
        };
        tx.execute(
            "INSERT INTO notes(id,operation_id,body,sources,revision) VALUES(?,?,?,?,?)",
            params![
                n.id,
                op,
                n.body,
                serde_json::to_string(&n.sources).unwrap(),
                n.revision
            ],
        )?;
    }
    for e in &d.events {
        if let Some((id, body)) = &e.correction {
            tx.execute(
                "INSERT INTO corrections VALUES(?,?,?)",
                params![format!("event-{}", e.sequence), id, body],
            )?;
        }
    }
    Ok(())
}
fn install_positions(tx: &Transaction, t: &sync::Task) -> Result<()> {
    let d = &t.details;
    if d.project_rank.is_some() || d.later_rank.is_some() {
        tx.execute(
            "INSERT OR REPLACE INTO task_positions VALUES(?,?,?)",
            params![t.id, d.project_rank, d.later_rank],
        )?;
    }
    Ok(())
}

fn project(tx: &Transaction, scope: &str, mut before: Rows, after: Rows) -> Result<()> {
    let mut mentions = Vec::new();
    for (id, t) in &mut before {
        if let Some(current) = after.get(id)
            && t != current
        {
            t.rank = current.rank;
            t.details.next_rank = current.details.next_rank;
            let positioned = t.details.project_rank.is_some() || t.details.later_rank.is_some();
            t.details.project_rank = current.details.project_rank;
            t.details.later_rank = current.details.later_rank;
            if t == current {
                if positioned && t.details.project_rank.is_none() && t.details.later_rank.is_none()
                {
                    tx.execute("DELETE FROM task_positions WHERE task_id=?", [id])?;
                }
                install_positions(tx, t)?;
                tx.execute(
                    "UPDATE task_order SET all_rank=?,next_rank=? WHERE task_id=?",
                    params![t.rank, t.details.next_rank, id],
                )?;
            }
        }
        if after.get(id) != Some(t) {
            if after.contains_key(id) {
                let mut query = tx.prepare_cached(
                    "SELECT m.id,m.kind,m.source,m.handle,m.acknowledged,coalesce(n.body,t.title)
                     FROM mentions m LEFT JOIN note_history n ON m.kind='note' AND m.source=n.id
                     JOIN tasks t ON t.id=CASE m.kind WHEN 'task' THEN m.source ELSE n.task_id END
                     WHERE t.id=?",
                )?;
                let rows = query.query_map([id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, bool>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                })?;
                for row in rows {
                    mentions.push(row?);
                }
            }
            remove(tx, id)?;
        }
    }
    for (id, t) in after {
        if before.get(&id) != Some(&t) {
            install(tx, scope, &t)?;
        }
    }
    for (id, kind, source, handle, acknowledged, text) in mentions {
        tx.execute("UPDATE mentions SET id=?,acknowledged=? WHERE kind=? AND source=? AND handle=?
                    AND CASE kind WHEN 'task' THEN (SELECT title FROM tasks WHERE id=mentions.source)
                        ELSE (SELECT body FROM notes WHERE id=mentions.source) END=?",
                    params![id,acknowledged,kind,source,handle,text])?;
    }
    Ok(())
}

impl CommandStatus {
    fn from_progress(progress: sync::Progress, reviewed: bool, through: u64) -> Self {
        use sync::Progress;
        match progress {
            Progress::Local | Progress::Attempted | Progress::Resolved(Decision::Retry) => {
                Self::Pending
            }
            Progress::Checking | Progress::AwaitingEvidence => Self::Reconciling,
            Progress::Resolved(Decision::Accepted(at)) if at > through => Self::AwaitingProjection,
            Progress::Resolved(Decision::Accepted(_)) => Self::Confirmed,
            Progress::Resolved(Decision::Conflict) if reviewed => Self::Reviewed,
            Progress::Resolved(Decision::Conflict) => Self::Conflict,
            Progress::Resolved(Decision::Denied) => Self::Denied,
            Progress::Resolved(Decision::Uncertain) => Self::Uncertain,
        }
    }
}

fn operation_outcome(row: &rusqlite::Row, through: u64) -> Result<CommandStatus> {
    #[derive(Deserialize)]
    struct Outcome {
        progress: sync::Progress,
        #[serde(default)]
        reviewed: bool,
    }
    let outcome: Outcome =
        serde_json::from_slice(row.get_ref(0)?.as_blob().map_err(|_| Error::Invalid)?)
            .map_err(|_| Error::Invalid)?;
    Ok(CommandStatus::from_progress(
        outcome.progress,
        outcome.reviewed,
        through,
    ))
}

fn authority_status(db: &Connection, key: &Key) -> Result<Option<CommandStatus>> {
    let found = db
        .prepare(
            "SELECT 1 FROM changes WHERE actor=?1 AND operation_id=?2
         UNION ALL SELECT 1 FROM review_receipts WHERE operation_id=?2",
        )?
        .exists(params![key.actor, key.operation_id])?;
    if found {
        return Ok(Some(CommandStatus::Confirmed));
    }
    Ok(match authority::lookup(db, key, None)? {
        Decision::Accepted(_) => Some(CommandStatus::Confirmed),
        Decision::Conflict => Some(CommandStatus::Conflict),
        Decision::Denied => Some(CommandStatus::Denied),
        Decision::Uncertain => Some(CommandStatus::Uncertain),
        Decision::Retry => None,
    })
}

fn status(
    db: &Connection,
    client: Option<&Client>,
    expected: Option<&Route>,
) -> Result<Option<ReplicaStatus>> {
    let Some(c) = client else {
        return Ok(None);
    };
    if expected.is_some_and(|route| route != c.route()) {
        return Err(Error::Stale);
    }
    if c.sync.mode() != &sync::Mode::Ready {
        return Ok(Some(ReplicaStatus::Unavailable(c.sync.mode().clone())));
    }
    let mut report = SyncReport {
        through: c.sync.cursor().ok_or(Error::Stale)?,
        ..Default::default()
    };
    let mut query = db.prepare("SELECT body FROM sync_intents")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let outcome = operation_outcome(row, report.through)?;
        report.record(outcome);
    }
    Ok(Some(ReplicaStatus::Ready(report)))
}

#[derive(Debug, PartialEq)]
pub struct InstallationStatus {
    pub role: InstallationRole,
    pub replica: Option<ReplicaStatus>,
}
impl InstallationStatus {
    pub fn health(&self, progress: SyncHealth) -> SyncHealth {
        progress.recheck(self.replica.as_ref())
    }
}

pub struct Installation {
    pub library: String,
    pub generation: String,
    pub epoch: u64,
    pub role: String,
    pub installation_role: InstallationRole,
    pub granted_devices: usize,
    pub projects: Vec<crate::Project>,
    pub replica: Option<ReplicaStatus>,
}

impl Library {
    pub fn inspect(path: &Path, access: Access) -> Result<Installation> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let library = Self::check_schema(db)?;
        let tx = library.0.unchecked_transaction()?;
        let status = library.installation_status(access)?;
        let (id, generation, epoch, granted_devices) = tx.query_row(
            "SELECT library,generation,epoch,(SELECT count(*) FROM grants) FROM host WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        let result = Installation {
            library: id,
            generation,
            epoch,
            role: status.role.name().into(),
            installation_role: status.role,
            granted_devices,
            projects: library.projects(access)?,
            replica: status.replica,
        };
        tx.commit()?;
        Ok(result)
    }

    pub fn installation_status(&self, access: Access) -> Result<InstallationStatus> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.status_snapshot(|db| {
            let client = checkpoint(db)?;
            Ok(InstallationStatus {
                role: transfer::decode_role(db, client.as_ref())?,
                replica: status(db, client.as_ref(), None)?,
            })
        })
    }
    pub(crate) fn installation_role(&self) -> Result<InstallationRole> {
        self.status_snapshot(|db| transfer::decode_role(db, checkpoint(db)?.as_ref()))
    }

    pub fn replica_status(&self, access: Access) -> Result<Option<ReplicaStatus>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.read_status(None)
    }

    pub fn command_status(
        &self,
        access: Access,
        operation_id: &str,
    ) -> Result<Option<CommandStatus>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let actor = access.authorize()?;
        self.status_snapshot(|db| {
            let key = Key {
                actor: actor.into(),
                operation_id: operation_id.into(),
            };
            let Some(client) = checkpoint(db)? else {
                authority::guard(db, self.1)?;
                return authority_status(db, &key);
            };
            match client.sync.mode() {
                sync::Mode::Revoked => return Err(Error::Denied),
                sync::Mode::Restore => return Err(Error::Stale),
                _ => (),
            }
            let mut query = db.prepare("SELECT body FROM sync_intents WHERE key=?")?;
            let mut rows = query.query([authority::encode_key(&key)])?;
            rows.next()?
                .map(|row| operation_outcome(row, client.sync.cursor().unwrap_or_default()))
                .transpose()
        })
    }

    /// Reattach a restarted owner client to the outstanding review request.
    pub fn pending_review_start(&self, access: Access, area: Option<&str>) -> Result<Option<String>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.status_snapshot(|db| {
            let c = metadata(db)?;
            if c.sync.owner.is_none() { return Err(Error::Denied); }
            Ok(owner::pending_review_start(&c, area))
        })
    }

    fn read_status(&self, expected: Option<&Route>) -> Result<Option<ReplicaStatus>> {
        self.status_snapshot(|db| status(db, checkpoint(db)?.as_ref(), expected))
    }

    fn status_snapshot<T>(&self, read: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        if !self.0.is_autocommit() {
            return read(&self.0);
        }
        let tx = self.0.unchecked_transaction()?;
        let result = read(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    pub(super) fn completed_pass(&self, route: &Route) -> Result<SyncReport> {
        match self.read_status(Some(route))? {
            Some(ReplicaStatus::Ready(report)) => Ok(report),
            _ => Err(Error::Stale),
        }
    }

    pub fn deletion_pending(&self, access: Access) -> Result<bool> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        Ok(self
            .0
            .query_row("SELECT deletion_pending FROM host", [], |r| r.get(0))?)
    }

    pub fn initialize_replica(
        &mut self,
        access: Access,
        route: Route,
        project_name: &str,
        authority_key: &[u8; 32],
        policy: Policy,
    ) -> Result<()> {
        let projects = vec![(route.scope.clone(), project_name.into(), None)];
        self.initialize_projects(
            access,
            ProjectGrant {
                agents: Vec::new(),
                route,
                projects,
                previous: None,
            },
            authority_key,
            policy,
        )
    }
    pub fn initialize_projects(
        &mut self,
        access: Access,
        grant: ProjectGrant,
        authority_key: &[u8; 32],
        policy: Policy,
    ) -> Result<()> {
        self.seed_projects(access, grant, Some(authority_key), policy)
    }

    pub fn is_paired_project(&self) -> Result<bool> {
        Ok(self.installation_role()?.replica_scope() == Some(ReplicaScope::PairedProject))
    }

    pub fn initialize_paired_project(
        &mut self,
        access: Access,
        grant: ProjectGrant,
        project: &str,
        policy: Policy,
    ) -> Result<()> {
        if grant.projects.len() != 1
            || grant.projects[0].0 != project
            || grant.route.scope != project
            || grant.previous.is_some()
        {
            return Err(Error::Denied);
        }
        self.seed_projects(access, grant, None, policy)
    }

    fn seed_projects(
        &mut self,
        access: Access,
        grant: ProjectGrant,
        authority_key: Option<&[u8; 32]>,
        policy: Policy,
    ) -> Result<()> {
        let ProjectGrant {
            route, projects, ..
        } = grant;
        if !matches!(access, Access::Owner)
            || route.authority == route.installation
            || route.epoch == 0
        {
            return Err(Error::Denied);
        }
        let tx = self.begin_write()?;
        let initialized=tx.execute("UPDATE host SET role='replica',name=?,library=?,scope=?,generation=?,epoch=?,authority_key=?
             WHERE scope IS NULL AND NOT EXISTS(SELECT 1 FROM changes) AND NOT EXISTS(SELECT 1 FROM review_receipts)",
            params![route.installation,route.library,route.scope,route.generation,route.epoch,authority_key])?;
        if initialized != 1 {
            return Err(Error::Denied);
        }
        if authority_key.is_none() {
            for handle in grant.agents {
                tx.execute(
                    "INSERT INTO participants(handle,name,agent) VALUES(?1,?1,1)",
                    [handle],
                )?;
            }
        }
        Self::seed_replica(&tx, route, projects, policy)?;
        tx.commit()
    }

    pub fn install_project_grant(&mut self, access: Access, grant: ProjectGrant) -> Result<()> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.control(|tx| {
            let c = read(tx)?;
            let current = c.route();
            let mut expected = current.clone();
            expected.scope = grant.route.scope.clone();
            if c.sync.owner.is_some()
                || grant.previous.as_ref() != Some(current)
                || expected != grant.route
                || grant.projects.is_empty()
            {
                return Err(Error::Denied);
            }
            if c.sync.edits.iter().any(|e| {
                !matches!(
                    c.status(&e.intent.key()),
                    Some(outbox::Status::Settled(Decision::Accepted(_)))
                )
            }) {
                return Err(Error::Stale);
            }
            apply_in(tx, |client| {
                client.revoke();
                Ok(())
            })?;
            tx.execute_batch(
                "DELETE FROM sync_intents; DELETE FROM sync_queue; DELETE FROM checkpoint",
            )?;
            tx.execute("UPDATE host SET scope=?", [&grant.route.scope])?;
            Self::seed_replica(tx, grant.route, grant.projects, c.outbox.policy)
        })
    }

    pub(super) fn seed_replica(
        tx: &Transaction,
        route: Route,
        projects: Vec<(String, String, Option<String>)>,
        policy: Policy,
    ) -> Result<()> {
        let multi = projects.len() > 1 || projects.first().is_some_and(|p| p.0 != route.scope);
        let mut client = Client::new(route, policy);
        if projects.is_empty() {
            client.sync.owner = Some(OwnerSnapshot::default());
        }
        for (index, (id, name, assignment)) in projects.into_iter().enumerate() {
            let op = format!("scope-{index}");
            tx.execute("INSERT INTO changes(sequence,operation_id,kind,intent,revision,actor,version,at_ms)
             VALUES(?,?,'CreateProject','',1,?,1,0)",params![-1-index as i64,op,client.route().authority])?;
            tx.execute(
                "INSERT INTO projects(id,name,operation_id,assignment) VALUES(?,?,?,?)",
                params![id, name, op, assignment],
            )?;
            if multi {
                client.sync.projects.push(id);
            }
        }
        tx.execute("INSERT INTO checkpoint VALUES(1,2,?)", [encode(&client)?])?;
        Ok(())
    }
    pub fn replication_route(&self) -> Result<Route> {
        Ok(checkpoint(&self.0)?.ok_or(Error::Denied)?.route().clone())
    }

    pub(super) fn replication_mode(&self) -> Result<sync::Mode> {
        Ok(checkpoint(&self.0)?
            .ok_or(Error::Denied)?
            .sync
            .mode()
            .clone())
    }

    pub fn start_replication_pass(&self) -> Result<SyncPass> {
        self.status_snapshot(|db| {
            let mut c = checkpoint(db)?.ok_or(Error::Denied)?;
            c.sync.edits = load(db, "SELECT body FROM sync_intents ORDER BY ordinal")?;
            Ok(c.start_pass())
        })
    }

    pub fn replication_state(&self) -> Result<Client> {
        self.status_snapshot(|db| {
            let mut state = read(db)?;
            if let Some(stage) = &mut state.sync.stage {
                stage.hydrate(db)?;
            }
            Ok(state)
        })
    }
    pub(super) fn apply<T>(&mut self, change: impl FnOnce(&mut Client) -> Result<T>) -> Result<T> {
        self.control(|tx| apply_in(tx, change))
    }
    pub fn restart_replication(&mut self) -> Result<()> {
        self.control(|tx| {
            update_metadata(tx, |c| {
                c.restart();
                Ok(())
            })
        })
    }
    pub fn resume_replication(&mut self) -> Result<()> {
        self.control(|tx| {
            update_metadata(tx, |c| {
                c.resume();
                Ok(())
            })
        })
    }
    pub fn revoke_replica(&mut self) -> Result<()> {
        self.apply(|c| {
            c.revoke();
            Ok(())
        })
    }
    pub fn write_task(
        &mut self,
        access: Access,
        project: Option<&str>,
        write: TaskWrite,
        now: i64,
    ) -> Result<WriteReceipt> {
        self.write_tasks(access, project, vec![write], now)?
            .pop()
            .ok_or(Error::Invalid)
    }

    pub fn write_tasks(
        &mut self,
        access: Access,
        project: Option<&str>,
        writes: Vec<TaskWrite>,
        now: i64,
    ) -> Result<Vec<WriteReceipt>> {
        self.write_batch(
            access,
            writes
                .into_iter()
                .map(|write| crate::LibraryWrite::Task {
                    project: project.map(str::to_owned),
                    write,
                })
                .collect(),
            now,
        )
        .map(|results| results.into_iter().map(|r| r.receipt).collect())
    }
    pub fn write_library(
        &mut self,
        access: Access,
        write: crate::LibraryWrite,
        now: i64,
    ) -> Result<WriteReceipt> {
        Ok(self
            .write_batch(access, vec![write], now)?
            .remove(0)
            .receipt)
    }
    pub(crate) fn write_batch(
        &mut self,
        access: Access,
        writes: Vec<crate::LibraryWrite>,
        now: i64,
    ) -> Result<Vec<Submission>> {
        let actor = access.authorize()?;
        let epoch = self.1;
        let tx = self.command_transaction()?;
        let replica: Option<String> = tx
            .query_row("SELECT scope FROM host WHERE role='replica'", [], |r| {
                r.get(0)
            })
            .optional()?;
        for write in &writes {
            if writes.len() > 1
                && let crate::LibraryWrite::Task { write, .. }
                | crate::LibraryWrite::AssignAgent(write) = write
                && write.assigns_agent(&tx)?
            {
                return Err(Error::Denied);
            }
            if let crate::LibraryWrite::ReorderView(r) = write
                && r.view != crate::SortView::Projects
            {
                let key = Key {
                    actor: actor.into(),
                    operation_id: r.operation_id.clone(),
                };
                let replay = tx
                    .prepare(
                        "SELECT 1 FROM changes WHERE operation_id=?
                    UNION ALL SELECT 1 FROM sync_intents WHERE key=?",
                    )?
                    .exists(params![
                        r.operation_id,
                        serde_json::to_string(&key).unwrap()
                    ])?;
                if !replay {
                    crate::sorting::save_sort(&tx, &r.view, crate::SortMode::Custom)?;
                }
            }
        }
        if replica.is_none() {
            let tx = authority::Write::scoped(tx, epoch, Affected::batch(&writes))?;
            let mut receipts = Vec::with_capacity(writes.len());
            for write in writes {
                let operation_id = write.operation_id().to_owned();
                let (receipt, changes) = write.execute(&tx, access, now)?;
                receipts.push(Submission {
                    operation_id,
                    receipt,
                    changes,
                });
            }
            tx.commit()?;
            return Ok(receipts);
        };

        // Review preparation reads the already-projected SQLite rows. Queueing it
        // appends an intent without changing the replicated base or older previews.
        if let [write @ crate::LibraryWrite::Review {
            command: crate::ReviewCommand::PrepareRediscover, ..
        }] = writes.as_slice() {
            let receipt = update_metadata(&tx, |c| {
                if c.sync.owner.is_none() {
                    return Err(Error::Denied);
                }
                let receipt = owner::queue(&tx, c, access, write.clone(), now)?;
                receipt.saved()?;
                Ok(receipt)
            })?;
            tx.commit()?;
            return Ok(vec![Submission {
                operation_id: write.operation_id().to_owned(),
                receipt,
                changes: crate::Changes::Snapshot,
            }]);
        }

        let receipts = apply_in(&tx, |c| {
            let mut view = c.sync.visible();
            let mut receipts = Vec::with_capacity(writes.len());
            for write in writes {
                let operation_id = write.operation_id().to_owned();
                let changes = match &write {
                    crate::LibraryWrite::Task { write, .. } => write.targets(),
                    _ => crate::Changes::Snapshot,
                };
                if c.sync.owner.is_some() {
                    let receipt = owner::queue(&tx, c, access, write, now)?;
                    receipt.saved()?;
                    receipts.push(Submission {
                        operation_id,
                        receipt,
                        changes,
                    });
                    continue;
                }
                let (write, project) = match write {
                    crate::LibraryWrite::Task { write, project } => (write, project),
                    crate::LibraryWrite::ReorderView(r) if r.view != crate::SortView::Projects => {
                        (TaskWrite::Reorder(r), None)
                    }
                    _ => return Err(Error::Denied),
                };
                let project = project.as_deref();
                write.check_input(&tx, access, project)?;
                if matches!(access, Access::Owner) && write.assigns_agent(&tx)? {
                    return Err(Error::Denied);
                }
                let named: Option<String> = if matches!(access, Access::Agent) {
                    tx.query_row(
                        "SELECT 'agent:' || current_agent() WHERE agent_project()=?",
                        [project],
                        |r| r.get(0),
                    )
                    .optional()?
                } else {
                    None
                };
                let actor = named.as_deref().unwrap_or(actor);
                let mut intent = Intent {
                    actor: actor.into(),
                    command: c.sync.command(actor, project, write, &view)?,
                    after: None,
                };
                intent.after = c.sync.dependency(&intent, &view);
                let state = queue(c, intent, now, &mut view)?;
                let receipt = WriteReceipt {
                    state,
                    sequence: None,
                    revision: None,
                };
                receipt.saved()?;
                receipts.push(Submission {
                    operation_id,
                    receipt,
                    changes,
                });
            }
            Ok(receipts)
        })?;
        tx.commit()?;
        Ok(receipts)
    }

    pub fn submit(
        &mut self,
        access: Access,
        project: &str,
        intent: Intent,
        now: i64,
    ) -> Result<SaveResult> {
        let actor = access.authorize()?;
        if matches!(
            intent.command,
            Command::LibraryV1(_) | Command::TaskV1(_) | Command::ProjectV1 { .. }
        ) || (intent.actor == Access::Owner.authorize()? && intent.actor != actor)
        {
            return Err(Error::Denied);
        }
        let epoch = self.1;
        self.control(|tx| {
            let role: String = tx
                .query_row("SELECT role FROM host WHERE scope=?", [project], |r| {
                    r.get(0)
                })
                .optional()?
                .ok_or(Error::Denied)?;
            if role == "replica" {
                return apply_in(tx, |c| {
                    let mut view = c.sync.visible();
                    queue(c, intent, now, &mut view)
                });
            }
            authority::guard(tx, epoch)?;
            Ok(outcome(&authority::commit(
                tx, project, now, access, &intent, None,
            )?))
        })
    }
    pub fn poll_replication(&mut self) -> Result<Option<Dispatch>> {
        self.control(|tx| update_metadata(tx, Client::poll))
    }
    pub fn tick_replication(&mut self, ms: u64) -> Result<()> {
        #[derive(Deserialize)]
        struct TimerProbe {
            status: outbox::Status,
        }

        self.control(|tx| {
            checkpoint(tx)?.ok_or(Error::Denied)?;
            // Skip request payloads and stop at the first running timer.
            let mut query = tx.prepare("SELECT body FROM sync_queue")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                let body = row.get_ref(0)?.as_blob().map_err(|_| Error::Invalid)?;
                let probe: TimerProbe = serde_json::from_slice(body).map_err(|_| Error::Invalid)?;
                if probe.status.has_timer() {
                    drop(rows);
                    return update_metadata(tx, |c| c.tick(ms));
                }
            }
            Ok(())
        })
    }
    pub fn receive_replication(&mut self, sent: &Dispatch, response: Response) -> Result<bool> {
        if matches!(response, Response::VerifiedSuccessor(_)) {
            return Err(Error::Denied);
        }
        self.control(|tx| {
            let bookkeeping = match &response {
                Response::Current(_)
                | Response::Unknown
                | Response::NotDelivered { .. }
                | Response::Decision(_) => true,
                Response::Changes(page) => page.groups.is_empty() && page.next == page.base,
                Response::OwnerPage(page) => !page.complete(),
                _ => false,
            };
            if bookkeeping {
                return update_metadata(tx, |c| c.receive(sent, response));
            }
            apply_in(tx, |c| {
                if c.outbox.active(sent)
                    && matches!(&response,Response::OwnerPage(p) if p.complete())
                    && let Some(stage) = &mut c.sync.stage
                {
                    stage.hydrate(tx)?;
                }
                c.receive(sent, response)
            })
        })
    }
}
// Dispatch, deadlines and receipts never change the replicated base. A receipt
// can still remove a preview or unblock a dependent edit.
pub(super) fn update_metadata<T>(
    tx: &Transaction,
    change: impl FnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    let mut old = metadata(tx)?;
    let mut c = old.clone();
    let result = change(&mut c)?;
    let cursor = old.sync.cursor().unwrap_or_default();
    if old
        .sync
        .edits
        .iter()
        .zip(&c.sync.edits)
        .any(|(before, after)| {
            before.progress != after.progress && !(before.preview(cursor) && after.preview(cursor))
        })
    {
        load_base(tx, &mut old)?;
        c.sync.owner.clone_from(&old.sync.owner);
        c.sync.tasks.clone_from(&old.sync.tasks);
        project_client(tx, &old, &mut c)?;
    }
    persist(tx, &mut c, &old)?;
    Ok(result)
}

pub(super) fn apply_in<T>(
    tx: &Transaction,
    change: impl FnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    let old = read(tx)?;
    let mut c = old.clone();
    let result = change(&mut c)?;
    project_client(tx, &old, &mut c)?;
    persist(tx, &mut c, &old)?;
    Ok(result)
}

fn project_client(tx: &Transaction, old: &Client, c: &mut Client) -> Result<()> {
    if old.sync.owner.is_some() {
        if old.sync.edits != c.sync.edits {
            owner::revalidate_reviews(c);
        }
        owner::project(tx, &old.sync, &c.sync)?;
    } else {
        if old.sync.catalog != c.sync.catalog && !c.sync.catalog.is_empty() {
            projects::refresh(tx, &c.sync.catalog)?;
        }
        project(
            tx,
            &c.route().scope,
            old.replica().visible(),
            c.replica().visible(),
        )?;
        if c.replica().mode() == &sync::Mode::Revoked
            && old.replica().mode() != &sync::Mode::Revoked
        {
            tx.execute(
                "DELETE FROM search_keys WHERE kind='project' AND id IN (SELECT id FROM projects)",
                [],
            )?;
            tx.execute("DELETE FROM sort_preferences", [])?;
            tx.execute("DELETE FROM projects", [])?;
            tx.execute("DELETE FROM participants", [])?;
            tx.execute("DELETE FROM changes WHERE kind='CloseProject'", [])?;
            tx.execute("DELETE FROM changes WHERE kind='CreateProject'", [])?;
        }
    }
    Ok(())
}
impl Library {
    pub(super) fn command_transaction(&mut self) -> Result<Transaction<'_>> {
        Ok(self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?)
    }
    pub(super) fn control<T>(
        &mut self,
        change: impl FnOnce(&Transaction) -> Result<T>,
    ) -> Result<T> {
        let tx = self.command_transaction()?;
        let result = change(&tx)?;
        tx.commit()?;
        Ok(result)
    }
}

fn outcome(decision: &Decision) -> SaveResult {
    match decision {
        Decision::Accepted(_) => SaveResult::Accepted,
        Decision::Conflict => SaveResult::Conflict,
        Decision::Denied => SaveResult::Denied,
        Decision::Uncertain => SaveResult::Uncertain,
        Decision::Retry => SaveResult::Pending,
    }
}
pub(super) fn queue(
    c: &mut Client,
    intent: Intent,
    now: i64,
    view: &mut Rows,
) -> Result<SaveResult> {
    let key = intent.key();
    c.sync.stage_at(intent.clone(), now, view)?;
    c.outbox.queue(intent)?;
    Ok(match c.status(&key) {
        Some(outbox::Status::Settled(d)) => outcome(d),
        _ => SaveResult::Pending,
    })
}
