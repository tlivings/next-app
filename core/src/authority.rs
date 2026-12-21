use super::*;
use crate::{Access, Deletion, Edit, Library, LibraryWrite, Location, TaskWrite, Update};
use client::Response;
use outbox::{Dispatch, Request};
use rusqlite::{OptionalExtension, Transaction};
use std::collections::BTreeMap;
use sync::{Group, Note, Page, Task};

pub(super) type Rows = BTreeMap<String, Task>;

// Resolve note parents before deletion. The same IDs must constrain both reads,
// even when a task moves out of a grant or is no longer present after the write.
#[derive(Default)]
pub(crate) struct Affected {
    tasks: Vec<String>,
    notes: Vec<String>,
    all: bool,
}

impl Affected {
    pub(crate) fn task(id: Option<&str>) -> Self {
        Self {
            tasks: id.into_iter().map(str::to_owned).collect(),
            ..Self::default()
        }
    }

    pub(crate) fn update(u: &Update) -> Self {
        if matches!(u.edit, Edit::ReorderTask { .. }) {
            return Self {
                all: true,
                ..Self::default()
            };
        }
        Self::task(Some(&u.task_id))
    }

    pub(crate) fn note(id: &str) -> Self {
        Self {
            notes: vec![id.into()],
            ..Self::default()
        }
    }

    pub(crate) fn deletion(d: &Deletion) -> Self {
        match d {
            Deletion::Task(t) => Self::task(Some(&t.task_id)),
            Deletion::Note { note_id, .. } => Self::note(note_id),
        }
    }

    fn reorder(r: &crate::ReorderView) -> Self {
        Self {
            tasks: r.visible.clone(),
            all: r.visible.is_empty() || r.view == crate::SortView::Projects,
            ..Self::default()
        }
    }

    fn write(w: &TaskWrite) -> Self {
        match w {
            TaskWrite::Update(u) => Self::update(u),
            TaskWrite::Correct(n) => Self::note(&n.note_id),
            TaskWrite::FileNote(..) => Self::default(),
            TaskWrite::Delete(d) => Self::deletion(d),
            TaskWrite::Reorder(r) => Self::reorder(r),
            TaskWrite::Capture { .. } | TaskWrite::Append(_) => Self::task(w.task_id()),
        }
    }

    pub(crate) fn combine(parts: impl Iterator<Item = Self>) -> Self {
        let mut affected = Self::default();
        for part in parts {
            if part.all {
                return part;
            }
            affected.tasks.extend(part.tasks);
            affected.notes.extend(part.notes);
        }
        affected
    }

    pub(super) fn batch(writes: &[LibraryWrite]) -> Self {
        Self::combine(writes.iter().map(|write| match write {
            LibraryWrite::Task { write, .. } | LibraryWrite::AssignAgent(write) => {
                Self::write(write)
            }
            LibraryWrite::ReorderView(r) => Self::reorder(r),
            _ => Self {
                all: true,
                ..Self::default()
            },
        }))
    }

    fn command(command: &Command) -> Self {
        match command {
            Command::LibraryV1(w) => Self::batch(std::slice::from_ref(w.as_ref())),
            Command::TaskV1(w) | Command::ProjectV1 { write: w, .. } => Self::write(w),
            Command::CaptureV1(c) => Self::task(Some(&c.task_id)),
            Command::AppendV1(n) => Self::task(n.task_id.as_deref()),
            Command::RenameV1 { task_id, .. } => Self::task(Some(task_id)),
        }
    }

    fn resolve(mut self, db: &Connection) -> Result<Option<String>> {
        if self.all {
            return Ok(None);
        }
        if !self.notes.is_empty() {
            let mut q = db.prepare("SELECT task_id FROM note_history WHERE id IN (SELECT value FROM json_each(?)) AND task_id IS NOT NULL")?;
            for id in q.query_map([serde_json::to_string(&self.notes).unwrap()], |r| {
                r.get::<_, String>(0)
            })? {
                self.tasks.push(id?);
            }
        }
        Ok(Some(serde_json::to_string(&self.tasks).unwrap()))
    }
}

struct Publication {
    ids: Option<String>,
    before: Rows,
}

impl Publication {
    fn start(tx: &Transaction, affected: Affected) -> Result<Self> {
        let ids = affected.resolve(tx)?;
        let before = selected_rows(tx, None, ids.as_deref())?;
        Ok(Self { ids, before })
    }
}

pub(crate) struct Write<'a> {
    tx: Transaction<'a>,
    before: Option<Publication>,
    changes: u64,
}
impl<'a> std::ops::Deref for Write<'a> {
    type Target = Transaction<'a>;
    fn deref(&self) -> &Self::Target {
        &self.tx
    }
}
impl<'a> Write<'a> {
    pub(super) fn start(tx: Transaction<'a>, epoch: u64) -> Result<Self> {
        Self::scoped(
            tx,
            epoch,
            Affected {
                all: true,
                ..Affected::default()
            },
        )
    }

    pub(super) fn scoped(tx: Transaction<'a>, epoch: u64, affected: Affected) -> Result<Self> {
        guard(&tx, epoch)?;
        let scope: Option<String> = tx.query_row("SELECT scope FROM host", [], |r| r.get(0))?;
        let before = if scope.is_some() {
            Some(Publication::start(&tx, affected)?)
        } else {
            None
        };
        Ok(Write {
            changes: tx.total_changes(),
            tx,
            before,
        })
    }

    pub(crate) fn commit(self) -> Result<()> {
        if let Some(before) = self.before {
            let changed = self.tx.total_changes() != self.changes
                && self
                    .tx
                    .prepare("SELECT 1 FROM owner_changes WHERE position=0")?
                    .exists([])?;
            publish(&self.tx, before, None, changed)?;
        }
        Ok(self.tx.commit()?)
    }
}
pub(super) fn guard(db: &Connection, epoch: u64) -> Result<()> {
    if !db
        .prepare("SELECT 1 FROM host WHERE role='active' AND epoch=?")?
        .exists([epoch])?
    {
        return Err(Error::Stale);
    }
    Ok(())
}

impl Library {
    pub(crate) fn from_connection(db: Connection) -> Result<Self> {
        let epoch = db.query_row("SELECT epoch FROM host", [], |r| r.get(0))?;
        Ok(Self(db, epoch))
    }
    pub fn can_run_shared_jobs(&self) -> Result<bool> {
        match self.check_authority() {
            Ok(()) => Ok(true),
            Err(Error::Stale) => Ok(false),
            Err(e) => Err(e),
        }
    }
    pub fn check_authority(&self) -> Result<()> {
        guard(&self.0, self.1)
    }
    pub(crate) fn begin_write(&mut self) -> Result<Write<'_>> {
        let epoch = self.1;
        let tx = self.command_transaction()?;
        Write::start(tx, epoch)
    }

    pub(crate) fn write_affected<T>(
        &mut self,
        affected: Affected,
        apply: impl FnOnce(&Transaction) -> Result<T>,
    ) -> Result<T> {
        let epoch = self.1;
        let tx = Write::scoped(self.command_transaction()?, epoch, affected)?;
        let result = apply(&tx)?;
        tx.commit()?;
        Ok(result)
    }
    pub fn set_move_destinations(
        &mut self,
        access: Access,
        device: &str,
        destinations: &[Location],
    ) -> Result<()> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.write(|tx| {
            if !tx
                .prepare("SELECT 1 FROM grants WHERE id=?")?
                .exists([device])?
            {
                return Err(Error::Missing);
            }
            tx.execute("DELETE FROM move_destinations WHERE device=?", [device])?;
            for destination in destinations {
                destination.validate(tx)?;
                tx.execute(
                    "INSERT OR IGNORE INTO move_destinations VALUES(?,?)",
                    params![device, destination.intent()],
                )?;
            }
            Ok(())
        })
    }

    pub fn revoke_replication(&mut self, access: Access, device: &str) -> Result<()> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.write(|tx| {
            tx.execute("DELETE FROM grants WHERE id=?", [device])?;
            tx.execute(
                "DELETE FROM owner_changes WHERE NOT EXISTS(SELECT 1 FROM owner_grants)",
                [],
            )?;
            Ok(())
        })
    }
}
pub(super) fn shared_rows(db: &Connection, project: Option<&str>) -> Result<Rows> {
    selected_rows(db, project, None)
}

fn selected_rows(db: &Connection, project: Option<&str>, ids: Option<&str>) -> Result<Rows> {
    if project.is_none() && !db.prepare("SELECT 1 FROM project_grants")?.exists([])? {
        return Ok(Rows::new());
    }
    let (scope, filter) = match ids {
        Some(ids) => (
            "t.id IN (SELECT value FROM json_each(?1)) AND t.project_id IN (SELECT project FROM project_grants)",
            Some(ids),
        ),
        None => (
            "t.project_id=?1 OR (?1 IS NULL AND t.project_id IN (SELECT project FROM project_grants))",
            project,
        ),
    };
    let author = "(SELECT handle FROM authors WHERE operation_id=c.operation_id)";
    let mut tasks = db.prepare(&format!(
        "SELECT t.id,t.title,t.is_next,t.revision,t.actor,t.completed_ms IS NOT NULL,
                o.all_rank,coalesce(s.through,0),t.activity_sequence,t.created_ms,t.last_activity_ms,t.completed_ms,o.next_rank,t.assignment,t.reminder_ms,t.reminder_day,t.reminder_version,t.maybe_later,t.auto_shelved,
                dr.drop_id,dr.disposition,dr.prior_ms,dr.prior_day,dr.expires_ms,NULL AS expires_local,
                dc.at_ms AS dropped_ms,dc.actor AS dropped_by,t.project_id,p.project_rank,p.later_rank
         FROM tasks t JOIN task_order o ON o.task_id=t.id
         LEFT JOIN task_positions p ON p.task_id=t.id
         LEFT JOIN task_drops dr ON dr.task_id=t.id LEFT JOIN changes dc ON dc.operation_id=dr.drop_id
         LEFT JOIN seen s ON s.task_id=t.id WHERE {scope}",
    ))?;
    let records = tasks.query_map([filter], |r| {
        let id: String = r.get(0)?;
        let seen = r.get(7)?;
        Ok((
            id.clone(),
            Task {
                id,
                title: r.get(1)?,
                next: r.get(2)?,
                revision: r.get(3)?,
                actor: r.get(4)?,
                completed: r.get(5)?,
                rank: r.get(6)?,
                seen,
                activity: r.get(8)?,
                details: sync::Details {
                    project_id: r.get("project_id")?,
                    dropped: crate::retention::dropped(r)?,
                    created_ms: r.get(9)?,
                    last_activity_ms: r.get(10)?,
                    completed_ms: r.get(11)?,
                    next_rank: r.get(12)?,
                    project_rank: r.get("project_rank")?,
                    later_rank: r.get("later_rank")?,
                    assignment: r.get(13)?,
                    reminder_ms: r.get(14)?,
                    reminder_day: r.get(15)?,
                    reminder_version: r.get(16)?,
                    maybe_later: r.get(17)?,
                    auto_shelved: r.get(18)?,
                    seen_events: Default::default(),
                    events: Vec::new(),
                },
                notes: Vec::new(),
            },
        ))
    })?;
    let mut rows = records.collect::<rusqlite::Result<Rows>>()?;
    if rows.is_empty() {
        return Ok(rows);
    }

    // Keep all three child queries scoped without binding one parameter per task.
    let ids = format!("SELECT t.id FROM tasks t WHERE {scope}");
    let mut acknowledgements = db.prepare(&format!(
        "SELECT c.task_id,CAST(c.intent AS INTEGER) FROM changes c
         LEFT JOIN seen s ON s.task_id=c.task_id
         WHERE c.task_id IN ({ids}) AND c.kind='AcknowledgeEvent'
           AND CAST(c.intent AS INTEGER)>coalesce(s.through,0)"
    ))?;
    let mut seen = acknowledgements.query([filter])?;
    while let Some(row) = seen.next()? {
        let id: String = row.get(0)?;
        let task = rows.get_mut(&id).ok_or(Error::Invalid)?;
        task.details.seen_events.insert(row.get(1)?);
    }
    let mut events = db.prepare(&format!(
        "SELECT c.sequence,c.kind,c.actor,c.at_ms,r.sequence IS NOT NULL,c.title,c.revision,n.id,c.is_next,
                CASE WHEN c.kind IN ('SetAssignment','SetReminder','SetMaybeLater','ApplyInactivity') THEN c.intent
                     WHEN c.kind='CaptureTask' AND json_valid(c.intent) THEN json_array('',json_extract(c.intent,'$[1]'))
                     ELSE '' END,k.note_id,k.previous_body,r.body,d.drop_id,{author},c.task_id
         FROM changes c LEFT JOIN review_activity r USING(sequence)
         LEFT JOIN notes n USING(operation_id) LEFT JOIN corrections k USING(operation_id) LEFT JOIN task_drops d ON d.drop_id=c.operation_id
         WHERE c.task_id IN ({ids}) AND (r.sequence IS NOT NULL OR n.id IS NOT NULL OR k.note_id IS NOT NULL
            OR c.kind IN ('CaptureTask','RenameTask','CompleteTask','ReopenTask','SetAssignment','SetReminder',
                         'SetMaybeLater','SetNext','AcknowledgeReminder','PutBack','ApplyInactivity','DropTask','RestoreTask','MoveTask'))
         ORDER BY c.task_id,c.sequence"))?;
    let mut history = events.query([filter])?;
    while let Some(e) = history.next()? {
        let id: String = e.get(15)?;
        let task = rows.get_mut(&id).ok_or(Error::Invalid)?;
        task.details.events.push(sync::Event {
            sequence: e.get(0)?,
            kind: e.get(1)?,
            actor: e.get(2)?,
            at_ms: e.get(3)?,
            review: e.get(4)?,
            title: e.get(5)?,
            revision: e.get(6)?,
            note_id: e.get(7)?,
            next: e.get(8)?,
            intent: e.get(9)?,
            correction: e.get::<_, Option<String>>(10)?.zip(e.get(11)?),
            review_body: e.get(12)?,
            drop_id: e.get(13)?,
            author: e.get(14)?,
        });
    }
    let mut notes = db.prepare(&format!(
        "SELECT id,body,actor,sources,revision,at_ms,task_id FROM note_history
         WHERE task_id IN ({ids}) ORDER BY task_id,sequence"
    ))?;
    let mut history = notes.query([filter])?;
    while let Some(n) = history.next()? {
        let id: String = n.get(6)?;
        let task = rows.get_mut(&id).ok_or(Error::Invalid)?;
        task.notes.push(Note {
            id: n.get(0)?,
            body: n.get(1)?,
            actor: n.get(2)?,
            sources: serde_json::from_str(&n.get::<_, String>(3)?)
                .map_err(|_| rusqlite::Error::InvalidQuery)?,
            revision: n.get(4)?,
            at_ms: n.get(5)?,
        });
    }
    Ok(rows)
}
pub(super) fn position(db: &Connection) -> Result<u64> {
    Ok(db.query_row("SELECT coalesce(max(pos),0) FROM feed", [], |r| r.get(0))?)
}
fn publish(
    tx: &Transaction,
    publication: Publication,
    origin: Option<&Intent>,
    force: bool,
) -> Result<u64> {
    let Publication { ids, before } = publication;
    let after = selected_rows(tx, None, ids.as_deref())?;
    let previous = position(tx)?;
    if !force
        && origin.is_none()
        && after == before
        && !tx
            .prepare("SELECT 1 FROM project_grants WHERE floor>?")?
            .exists([previous])?
    {
        return Ok(previous);
    }
    let position = previous + 1;
    tx.execute(
        "UPDATE owner_changes SET position=? WHERE position=0",
        [position],
    )?;
    let removed: Vec<_> = before
        .keys()
        .filter(|id| !after.contains_key(*id))
        .cloned()
        .collect();
    if !removed.is_empty()
        || before.iter().any(|(id, t)| {
            after.get(id).is_some_and(|current| {
                t.notes
                    .iter()
                    .any(|old| !current.notes.iter().any(|n| n.id == old.id))
            })
        })
    {
        tx.execute("DELETE FROM feed", [])?;
        tx.execute("UPDATE host SET floor=?", [position])?;
    }
    for (id, old) in &before {
        if let Some(new) = after.get(id)
            && old.details.project_id != new.details.project_id
        {
            tx.execute(
                "UPDATE project_grants SET floor=?1 WHERE project=?2 AND device NOT IN
                (SELECT device FROM project_grants WHERE project=?3)",
                params![position, old.details.project_id, new.details.project_id],
            )?;
        }
    }
    let upserts = after
        .into_values()
        .filter(|t| before.get(&t.id) != Some(t))
        .collect();
    let group = Group {
        position,
        origin: origin.map(Intent::key),
        fingerprint: origin.map(Intent::fingerprint),
        upserts,
        removed,
    };
    tx.execute(
        "INSERT INTO feed VALUES(?,?,?)",
        params![
            position,
            group.origin.as_ref().map(encode_key),
            serde_json::to_vec(&group).unwrap()
        ],
    )?;
    Ok(position)
}
impl Intent {
    pub fn fingerprint(&self) -> [u8; 32] {
        ring::digest::digest(&ring::digest::SHA256, &serde_json::to_vec(self).unwrap())
            .as_ref()
            .try_into()
            .unwrap()
    }
}
pub(super) fn encode_key(key: &Key) -> String {
    serde_json::to_string(key).unwrap()
}
fn execute(
    tx: &Transaction,
    scope: &str,
    now: i64,
    access: Access,
    intent: &Intent,
    before: &Rows,
    device: Option<&str>,
) -> Result<()> {
    let operation_id = encode_key(&intent.key());
    if tx
        .prepare("SELECT 1 FROM changes WHERE operation_id=?")?
        .exists([&operation_id])?
    {
        return Err(Error::OperationConflict);
    }
    match intent.command.clone() {
        Command::LibraryV1(w) => {
            if matches!(access, Access::Owner)
                && let LibraryWrite::Task { write, .. } = w.as_ref()
                && write.assigns_agent(tx)?
            {
                return Err(Error::Denied);
            }
            let id = w.operation_id().to_owned();
            w.execute(tx, access, now)?;
            if let Some(handle) = intent.actor.strip_prefix("agent:") {
                tx.execute("INSERT OR IGNORE INTO authors SELECT operation_id,? FROM changes WHERE operation_id=? AND actor='local-agent'",params![handle,id])?;
            }
            return Ok(());
        }
        Command::TaskV1(mut write) | Command::ProjectV1 { mut write, .. } => {
            if matches!(access, Access::Owner) && write.assigns_agent(tx)? {
                return Err(Error::Denied);
            }
            write.check_scope(tx, access, Some(scope))?;
            if let Some(device) = device
                && let crate::TaskWrite::Update(u) = &write
                && let Edit::MoveTask { destination, .. } = &u.edit
                && destination.ids().1 != Some(scope)
                && !tx
                    .prepare("SELECT 1 FROM project_grants WHERE device=? AND project=?")?
                    .exists(params![device, destination.ids().1])?
                && !tx
                    .prepare("SELECT 1 FROM move_destinations WHERE device=? AND destination=?")?
                    .exists(params![device, destination.intent()])?
            {
                return Err(Error::Denied);
            }
            write.set_operation(operation_id.clone());
            write.execute(tx, access, now, Some(scope))?;
        }
        Command::CaptureV1(mut c) => {
            c.operation_id = operation_id.clone();
            let id = c.task_id.clone();
            Library::capture_one(
                tx,
                access,
                c,
                Location::Project(scope.into()),
                None,
                None,
                now,
            )?;
            tx.execute(
                "UPDATE tasks SET actor=? WHERE id=?",
                params![intent.actor, id],
            )?;
        }
        Command::AppendV1(mut n) => {
            n.operation_id = operation_id.clone();
            Library::append_one(tx, access, n, now, Some(scope))?;
        }
        Command::RenameV1 {
            task_id,
            expected,
            title,
            ..
        } => {
            if before
                .get(&task_id)
                .and_then(|t| t.details.project_id.as_deref())
                != Some(scope)
            {
                return Err(Error::Missing);
            }
            Library::update_one(
                tx,
                access,
                Update {
                    task_id,
                    operation_id: operation_id.clone(),
                    edit: Edit::RenameTask { expected, title },
                },
                now,
            )?;
        }
    }
    if let Some(handle) = intent.actor.strip_prefix("agent:") {
        tx.execute(
            "INSERT INTO authors VALUES(?,?)",
            params![operation_id, handle],
        )?;
    } else {
        tx.execute(
            "UPDATE changes SET actor=? WHERE operation_id=?",
            params![intent.actor, operation_id],
        )?;
    }
    Ok(())
}

pub(super) fn lookup(db: &Connection, key: &Key, intent: Option<&Intent>) -> Result<Decision> {
    lookup_fingerprint(db, key, intent.map(Intent::fingerprint))
}

fn lookup_fingerprint(
    db: &Connection,
    key: &Key,
    fingerprint: Option<[u8; 32]>,
) -> Result<Decision> {
    let record: Option<(Vec<u8>, Option<Vec<u8>>)> = db
        .query_row(
            "SELECT intent,decision FROM receipts WHERE key=?",
            [encode_key(key)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((body, decision)) = record else {
        return Ok(Decision::Retry);
    };
    if fingerprint.is_some_and(|hash| hash.as_slice() != body) {
        return Err(Error::OperationConflict);
    }
    decision.map_or(Ok(Decision::Uncertain), |d| {
        serde_json::from_slice(&d).map_err(|_| Error::Invalid)
    })
}
pub(super) fn commit(
    tx: &Transaction,
    scope: &str,
    now: i64,
    access: Access,
    i: &Intent,
    device: Option<&str>,
) -> Result<Decision> {
    i.validate()?;
    let prior = lookup(tx, &i.key(), Some(i))?;
    if prior != Decision::Retry {
        return Ok(prior);
    }
    if let Some(parent) = &i.after
        && !matches!(lookup(tx, parent, None)?, Decision::Accepted(_))
    {
        return Err(Error::BrokenReference);
    }
    let publication = Publication::start(tx, Affected::command(&i.command))?;
    tx.execute_batch("SAVEPOINT action")?;
    let decision = match execute(tx, scope, now, access, i, &publication.before, device) {
        Ok(()) => {
            let owner = matches!(i.command, Command::LibraryV1(_));
            Decision::Accepted(publish(tx, publication, (!owner).then_some(i), owner)?)
        }
        Err(
            Error::TitleConflict(_)
            | Error::NameTaken
            | Error::OpenTasks
            | Error::OperationConflict
            | Error::Invalid
            | Error::Stale
            | Error::NoteConflict { .. }
            | Error::ProjectClosed
            | Error::TaskExists
            | Error::NoteExists
            | Error::Missing
            | Error::Completed
            | Error::BrokenReference,
        ) => {
            tx.execute_batch("ROLLBACK TO action")?;
            Decision::Conflict
        }
        Err(Error::Denied) => {
            tx.execute_batch("ROLLBACK TO action")?;
            Decision::Denied
        }
        Err(e) => return Err(e),
    };
    tx.execute_batch("RELEASE action")?;
    tx.execute(
        "INSERT INTO receipts VALUES(?,?,?)",
        params![
            encode_key(&i.key()),
            i.fingerprint(),
            serde_json::to_vec(&decision).unwrap()
        ],
    )?;
    Ok(decision)
}
impl Library {
    pub fn replication_request(
        &mut self,
        authenticated_device: &str,
        d: &Dispatch,
        now: i64,
    ) -> Result<Response> {
        let epoch = self.1;
        match self.control(|tx| answer(tx, epoch, authenticated_device, d, now)) {
            Err(Error::OperationConflict) => Ok(Response::Decision(Decision::Conflict)),
            result => result,
        }
    }
}
fn answer(tx: &Transaction, epoch: u64, device: &str, d: &Dispatch, now: i64) -> Result<Response> {
    let scope = d.route.scope.as_str();
    let r = &d.route;
    let actor = match &d.request {
        Request::Push(i) => Some(&i.actor),
        Request::Pull(Read::Verify { key, .. }) => Some(&key.actor),
        Request::Pull(Read::Receipt(_)) => return Err(Error::Invalid),
        _ => None,
    };
    let owner = tx
        .prepare("SELECT 1 FROM owner_grants WHERE device=? AND scope=?")?
        .exists(params![device, scope])?;
    if device != r.installation
        || !tx
            .prepare("SELECT 1 FROM host WHERE library=?")?
            .exists([&r.library])?
        || !owner
            && !tx
                .prepare("SELECT 1 FROM project_grants WHERE device=? AND scope=?")?
                .exists(params![device, scope])?
    {
        return Ok(Response::Revoked);
    }
    if !tx
        .prepare("SELECT 1 FROM host WHERE generation=?")?
        .exists([&r.generation])?
    {
        return Ok(Response::HistoryReplaced);
    }
    let role: Option<String> = tx
        .query_row(
            "SELECT role FROM host WHERE epoch=? AND name=?",
            params![r.epoch, r.authority],
            |r| r.get(0),
        )
        .optional()?;
    if epoch != r.epoch || !matches!(role.as_deref(), Some("active" | "frozen")) {
        return Ok(Response::StaleEpoch);
    }
    if role.as_deref() == Some("frozen") && matches!(d.request, Request::Push(_)) {
        return Ok(Response::NotDelivered { jitter_ms: 0 });
    }
    if let Some(actor) = actor
        && !tx
            .prepare("SELECT 1 FROM actor_grants WHERE device=? AND actor=?")?
            .exists(params![device, actor])?
    {
        return Ok(Response::Decision(match d.request {
            Request::Pull(Read::Verify { .. }) => Decision::Uncertain,
            _ => Decision::Denied,
        }));
    }
    if owner {
        pages::check_request(d)?;
        return Ok(match &d.request {
            Request::Pull(read @ (Read::Snapshot | Read::Changes { .. } | Read::OwnerPart(_))) => {
                let mut temporary = pages::FrozenExport::default();
                pages::respond(
                    tx,
                    d,
                    read,
                    (role.as_deref() == Some("frozen")).then_some(&mut temporary),
                )?
            }
            Request::Pull(Read::Verify { key, fingerprint }) => {
                Response::Decision(lookup_fingerprint(tx, key, Some(*fingerprint))?)
            }
            Request::Push(i) if matches!(i.command, Command::LibraryV1(_)) => {
                let access = if i.actor == Access::Owner.authorize()? {
                    Access::Owner
                } else {
                    Access::Agent
                };
                Response::Decision(commit(tx, scope, now, access, i, Some(device))?)
            }
            _ => return Err(Error::Denied),
        });
    }
    let projects = projects::granted(tx, device)?;
    let allowed = |t: &Task| {
        t.details
            .project_id
            .as_deref()
            .is_some_and(|id| projects.iter().any(|p| p == id))
    };
    Ok(match &d.request {
        Request::Push(i) => {
            let scope = match &i.command {
                Command::ProjectV1 { project, .. }
                    if projects.iter().any(|p| p == project.as_ref()) =>
                {
                    project.as_ref()
                }
                Command::LibraryV1(_) | Command::ProjectV1 { .. } => {
                    return Ok(Response::Decision(Decision::Denied));
                }
                _ if projects.len() == 1 => &projects[0],
                _ => return Ok(Response::Decision(Decision::Denied)),
            };
            let access = if i.actor == Access::Owner.authorize()? {
                Access::Owner
            } else {
                Access::Agent
            };
            Response::Decision(commit(tx, scope, now, access, i, Some(device))?)
        }
        Request::Pull(Read::Verify { key, fingerprint }) => {
            Response::Decision(lookup_fingerprint(tx, key, Some(*fingerprint))?)
        }
        Request::Pull(Read::Snapshot) => Response::Projects {
            catalog: projects::catalog(tx, device)?,
            position: position(tx)?,
            tasks: shared_rows(tx, None)?
                .into_values()
                .filter(allowed)
                .collect(),
        },
        Request::Pull(Read::Changes { base, through }) => {
            if tx
                .prepare("SELECT 1 FROM host WHERE floor>?1 UNION ALL SELECT 1 FROM project_grants WHERE device=?2 AND floor>?1")?
                .exists(params![base,device])?
            {
                return Ok(Response::Expired);
            }
            let head = position(tx)?;
            let through = through.unwrap_or(head);
            if through > head || *base > through {
                return Err(Error::Stale);
            }
            let next = through.min(base + 1);
            let mut q = tx.prepare("SELECT body FROM feed WHERE pos>? AND pos<=? ORDER BY pos")?;
            let mut groups: Vec<Group> = q
                .query_map(params![base, next], |r| r.get::<_, Vec<u8>>(0))?
                .map(|data| serde_json::from_slice(&data?).map_err(|_| Error::Invalid))
                .collect::<Result<_>>()?;
            for group in &mut groups {
                group.upserts.retain(allowed);
                if group.upserts.is_empty() {
                    group.origin = None;
                    group.fingerprint = None;
                }
            }
            Response::Changes(Page {
                base: *base,
                next,
                through,
                groups,
            })
        }
        Request::Pull(Read::OwnerPart(_) | Read::Successor | Read::Receipt(_)) => {
            return Err(Error::Denied);
        }
    })
}
