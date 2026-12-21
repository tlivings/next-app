use super::LIBRARY_SCOPE;
use crate::*;
#[path = "../invitations.rs"]
mod invitations;
pub use invitations::{
    ApprovalOffer, Claim, Directory, EnrollmentState, Invitation, InvitationOffer, LIFETIME_MS,
    Manage,
};
use rusqlite::TransactionBehavior::Immediate;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Permission {
    Off,
    Read,
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CodexPoll {
    Disabled,
    Idle(i64),
    Assigned {
        sequence: i64,
        operation: String,
        task_id: String,
        title: String,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Client {
    pub id: i64,
    pub name: String,
    pub project: String,
    pub permission: Permission,
    pub revision: i64,
    pub last_use: Option<String>,
    #[serde(default)]
    pub assignment_events: bool,
    #[serde(default)]
    pub codex_notifications: bool,
    #[serde(default)]
    pub registered_codex: bool,
    #[serde(default)]
    pub notification_epoch: Option<String>,
}

impl Client {
    pub fn permission_offer(&self, permission: Permission) -> Option<Change> {
        (permission != self.permission).then_some(Change::SetPermission {
            id: self.id,
            revision: self.revision,
            permission,
        })
    }
}

pub struct Registry(Connection);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentAccess {
    Edit,
    ReadOnly,
    Paused,
    Revoked,
    MissingIdentity,
    ClosedScope,
}

impl AgentAccess {
    fn decide(
        grant: Permission,
        identity_valid: bool,
        role: replication::InstallationRole,
        scope_open: bool,
    ) -> Self {
        let active = matches!(
            role,
            replication::InstallationRole::Active | replication::InstallationRole::Replica(_)
        );
        match grant {
            Permission::Off => Self::Revoked,
            _ if !identity_valid => Self::MissingIdentity,
            _ if !active || !scope_open => Self::ClosedScope,
            Permission::Edit => Self::Edit,
            Permission::Read => Self::ReadOnly,
        }
    }

    pub fn permission(self) -> Result<Permission> {
        match self {
            Self::Edit => Ok(Permission::Edit),
            Self::ReadOnly => Ok(Permission::Read),
            _ => Err(Error::Denied),
        }
    }
}

fn binding(db: &Connection, project: &str, key: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT handle FROM clients JOIN bindings ON client=clients.id
         WHERE project=? AND credential=?",
            params![project, key],
            |r| r.get(0),
        )
        .optional()?)
}

fn effective(
    registry: &Connection,
    library: &Library,
    project: &str,
    key: Option<&str>,
) -> Result<AgentAccess> {
    let grant = permission(registry, project, key)?;
    if grant == Permission::Off {
        return Ok(if enabled(registry)? {
            AgentAccess::Revoked
        } else {
            AgentAccess::Paused
        });
    }
    let bound = key
        .map(|k| binding(registry, project, k))
        .transpose()?
        .flatten();
    let db = &library.0;
    let role = library.installation_role()?;
    let identity_valid = match bound {
        Some(handle) => db
            .prepare(
                "SELECT 1 FROM participants WHERE agent AND handle=? AND handle=current_agent()
             AND agent_project()=?",
            )?
            .exists(params![handle, project])?,
        None => {
            project != LIBRARY_SCOPE
                && role.replica_scope() != Some(replication::ReplicaScope::PairedProject)
                && db
                    .prepare("SELECT 1 WHERE current_agent() IS NULL")?
                    .exists([])?
        }
    };
    let scope_open = project == LIBRARY_SCOPE
        || db
            .prepare("SELECT 1 FROM projects WHERE id=? AND completion_id IS NULL")?
            .exists([project])?;
    Ok(AgentAccess::decide(grant, identity_valid, role, scope_open))
}

#[derive(Clone, Copy)]
pub enum Change {
    SetEnabled(bool),
    SetPermission {
        id: i64,
        revision: i64,
        permission: Permission,
    },
}

impl Registry {
    fn path(library: &Path) -> Result<std::path::PathBuf> {
        let mut path = library
            .canonicalize()
            .map_err(|_| Error::Missing)?
            .into_os_string();
        path.push(".agents");
        Ok(path.into())
    }

    /// Request path after host initialization. Never recreate a missing registry.
    pub fn open_existing(library: &Path) -> Result<Self> {
        Ok(Self(Connection::open_with_flags(
            Self::path(library)?,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?))
    }

    pub fn open(library: &Path) -> Result<Self> {
        let path = Self::path(library)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(&path)
                .map_err(|_| Error::Denied)?;
        }
        let db = Connection::open(path)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS clients(
            id INTEGER PRIMARY KEY, name TEXT NOT NULL COLLATE NOCASE, project TEXT NOT NULL,
            credential TEXT UNIQUE NOT NULL DEFAULT (lower(hex(randomblob(32)))),
            permission INTEGER NOT NULL CHECK(permission BETWEEN 0 AND 2),
            revision INTEGER NOT NULL DEFAULT 1, tool TEXT, used_ms INTEGER,
            UNIQUE(project,name)
        ) STRICT;
        CREATE TABLE IF NOT EXISTS bindings(
            client INTEGER PRIMARY KEY REFERENCES clients(id),
            handle TEXT NOT NULL
        ) STRICT;
        CREATE TABLE IF NOT EXISTS control (
            id INTEGER PRIMARY KEY CHECK(id=1), enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
        ) STRICT;
        CREATE TABLE IF NOT EXISTS gateway(id INTEGER PRIMARY KEY,library TEXT NOT NULL,endpoint TEXT NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS invitations(
            id TEXT PRIMARY KEY,library TEXT NOT NULL,project TEXT NOT NULL,handle TEXT UNIQUE NOT NULL,
            edit INTEGER NOT NULL,secret TEXT UNIQUE,expires INTEGER NOT NULL,code TEXT,credential TEXT
        ) STRICT;
        CREATE TABLE IF NOT EXISTS invited(client INTEGER PRIMARY KEY REFERENCES clients(id),library TEXT NOT NULL) STRICT;
        CREATE TABLE IF NOT EXISTS assignment_streams(
            client INTEGER PRIMARY KEY REFERENCES invited(client) ON DELETE CASCADE,
            epoch TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))), after_sequence INTEGER NOT NULL
        ) STRICT;
        CREATE TABLE IF NOT EXISTS codex_notifications(
            client INTEGER PRIMARY KEY REFERENCES assignment_streams(client) ON DELETE CASCADE,
            epoch TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))), after_sequence INTEGER NOT NULL
        ) STRICT;
        CREATE TRIGGER IF NOT EXISTS stop_codex AFTER DELETE ON assignment_streams
        BEGIN DELETE FROM codex_notifications WHERE client=old.client; END;
        CREATE TABLE IF NOT EXISTS registered_notifications(
            client INTEGER PRIMARY KEY REFERENCES clients(id), library TEXT NOT NULL,
            epoch TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))), after_sequence INTEGER NOT NULL
        ) STRICT;
        CREATE VIEW IF NOT EXISTS codex_streams AS
            SELECT client,library,epoch,after_sequence FROM registered_notifications
            UNION ALL SELECT client,library,epoch,after_sequence FROM codex_notifications JOIN invited USING(client);
        CREATE TRIGGER IF NOT EXISTS stop_revoked_notifications AFTER UPDATE OF permission ON clients
        WHEN new.permission=0 BEGIN
            DELETE FROM registered_notifications WHERE client=new.id;
            DELETE FROM assignment_streams WHERE client=new.id;
        END;
        CREATE TABLE IF NOT EXISTS enrollment_outcomes(
            id TEXT PRIMARY KEY, library TEXT NOT NULL,
            outcome TEXT NOT NULL CHECK(outcome IN ('consumed','expired','cancelled'))
        ) STRICT;
        INSERT OR IGNORE INTO control VALUES(1,1);",
        )?;
        Ok(Self(db))
    }

    pub fn enroll(
        &self,
        owner: Access,
        project: &str,
        name: &str,
        permission: Permission,
        store_key: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Result<()> {
        if !matches!(owner, Access::Owner) {
            return Err(Error::Denied);
        }
        let name = name.trim();
        if project == LIBRARY_SCOPE
            || name.is_empty()
            || name.len() > 64
            || name.contains(char::is_control)
        {
            return Err(Error::Invalid);
        }
        let tx = self.0.unchecked_transaction()?;
        let key: String = tx
            .query_row(
                "INSERT INTO clients(name,project,permission) VALUES(?,?,?)
             ON CONFLICT(project,name) DO NOTHING RETURNING credential",
                params![name, project, permission as i64],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(Error::NameTaken)?;
        store_key(&key).map_err(|_| Error::Denied)?;
        tx.commit()?;
        Ok(())
    }

    pub fn clients(&self, owner: Access) -> Result<Vec<Client>> {
        if !matches!(owner, Access::Owner) {
            return Err(Error::Denied);
        }
        read_clients(&self.0)
    }

    pub fn enabled(&self) -> Result<bool> {
        enabled(&self.0)
    }

    /// Bind a dedicated connection to the current grant. Never expose its key to a replica.
    pub fn poll_codex(
        &self,
        mut db: Library,
        owner: Access,
        epoch: &str,
        after: i64,
    ) -> Result<CodexPoll> {
        let library = db.pairing_library(owner)?;
        let tx = self.0.unchecked_transaction()?;
        let grant=tx.query_row(
            "SELECT project,credential,after_sequence FROM codex_streams JOIN clients ON id=client
             WHERE library=? AND epoch=? AND permission>0",
            params![library,epoch], |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?))
        ).optional()?;
        let Some((project, key, floor)) = grant else {
            return Ok(CodexPoll::Disabled);
        };
        if !enabled(&tx)? {
            return Err(Error::Denied);
        }
        if db.bind_agent(self, &project, &key)?.as_deref() != Some("codex") {
            return Ok(CodexPoll::Disabled);
        }
        self.access(&db, &project, Some(&key))?.permission()?;
        db.read_snapshot(|q| {
            let scope = Access::ProjectReader(&project);
            let head = q.project_event_head(scope)?;
            if after > head {
                return Err(Error::Stale);
            }
            let Some(event) = q
                .project_events(scope, ProjectEventKind::Assignment, after.max(floor))?
                .into_iter()
                .next()
            else {
                return Ok(CodexPoll::Idle(head));
            };
            let task = q.detail(scope, &event.task_id)?.ok_or(Error::Missing)?;
            Ok(CodexPoll::Assigned {
                sequence: event.sequence,
                operation: event.source_id,
                task_id: event.task_id,
                title: task.title,
            })
        })
    }

    pub fn apply(&self, owner: Access, change: Change) -> Result<()> {
        if !matches!(owner, Access::Owner) {
            return Err(Error::Denied);
        }
        let changed = match change {
            Change::SetEnabled(on) => self
                .0
                .execute("UPDATE control SET enabled=? WHERE id=1", [on])?,
            Change::SetPermission {
                id,
                revision,
                permission,
            } => self.0.execute(
                "UPDATE clients SET permission=?,revision=revision+1 WHERE id=? AND revision=?",
                params![permission as i64, id, revision],
            )?,
        };
        if changed == 0 {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn link_agent(&self, access: Access, project: &str, key: &str, handle: &str) -> Result<()> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let changed = self.0.execute(
            "INSERT INTO bindings SELECT id,? FROM clients WHERE project=? AND credential=?
            ON CONFLICT(client) DO UPDATE SET handle=excluded.handle WHERE handle=excluded.handle",
            params![handle, project, key],
        )?;
        if changed == 0 {
            return Err(Error::Denied);
        }
        Ok(())
    }

    pub(crate) fn agent_handle(&self, project: &str, key: &str) -> Result<Option<String>> {
        if self.permission(project, Some(key))? == Permission::Off {
            return Err(Error::Denied);
        }
        binding(&self.0, project, key)
    }

    pub fn permission(&self, project: &str, credential: Option<&str>) -> Result<Permission> {
        permission(&self.0, project, credential)
    }

    pub fn access(
        &self,
        library: &Library,
        project: &str,
        key: Option<&str>,
    ) -> Result<AgentAccess> {
        effective(&self.0, library, project, key)
    }

    pub fn invoke_agent<T>(
        &mut self,
        library: &mut Library,
        project: &str,
        key: Option<&str>,
        tool: &str,
        now: i64,
        call: impl FnOnce(&mut Library, Permission) -> Result<T>,
    ) -> Result<T> {
        self.record_call(key, tool, now, |tx| {
            let permission = effective(tx, library, project, key)?.permission()?;
            call(library, permission)
        })
    }

    pub fn invoke<T>(
        &mut self,
        project: &str,
        credential: Option<&str>,
        write: bool,
        tool: &str,
        now: i64,
        call: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        self.record_call(credential, tool, now, |tx| {
            match permission(tx, project, credential)? {
                Permission::Off => return Err(Error::Denied),
                Permission::Read if write => return Err(Error::Denied),
                _ => {}
            }
            call()
        })
    }

    fn record_call<T>(
        &mut self,
        credential: Option<&str>,
        tool: &str,
        now: i64,
        call: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        let tx = self.0.transaction_with_behavior(Immediate)?;
        let result = call(&tx)?;
        if let Some(key) = credential {
            tx.execute(
                "UPDATE clients SET tool=?,used_ms=? WHERE credential=?",
                params![tool, now, key],
            )?;
        }
        tx.commit()?;
        Ok(result)
    }
}

fn enabled(db: &Connection) -> Result<bool> {
    Ok(db.query_row("SELECT enabled FROM control WHERE id=1", [], |r| r.get(0))?)
}

fn permission(db: &Connection, project: &str, credential: Option<&str>) -> Result<Permission> {
    if (project == LIBRARY_SCOPE && credential.is_none()) || !enabled(db)? {
        return Ok(Permission::Off);
    }
    let Some(key) = credential else {
        return Ok(
            if db
                .prepare("SELECT 1 FROM clients WHERE project=?")?
                .exists([project])?
            {
                Permission::Off
            } else {
                Permission::Edit
            },
        );
    };
    Ok(
        match db
            .query_row(
                "SELECT permission FROM clients WHERE project=? AND credential=?",
                params![project, key],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        {
            Some(2) => Permission::Edit,
            Some(1) => Permission::Read,
            _ => Permission::Off,
        },
    )
}

fn read_clients(db: &Connection) -> Result<Vec<Client>> {
    let mut stmt = db.prepare(
        "SELECT id,name,project,permission,revision,
            tool || ' · ' || strftime('%Y-%m-%d %H:%M',used_ms/1000,'unixepoch','localtime'),
            EXISTS(SELECT 1 FROM assignment_streams WHERE client=clients.id),
            (SELECT epoch FROM codex_streams WHERE client=clients.id),
            EXISTS(SELECT 1 FROM bindings WHERE client=clients.id AND handle='codex'
                AND NOT EXISTS(SELECT 1 FROM invited WHERE client=clients.id))
            FROM clients ORDER BY name,id",
    )?;
    Ok(stmt
        .query_map([], |r| {
            Ok(Client {
                id: r.get(0)?,
                name: r.get(1)?,
                project: r.get(2)?,
                permission: match r.get::<_, i64>(3)? {
                    1 => Permission::Read,
                    2 => Permission::Edit,
                    _ => Permission::Off,
                },
                revision: r.get(4)?,
                last_use: r.get(5)?,
                assignment_events: r.get(6)?,
                codex_notifications: r.get::<_, Option<String>>(7)?.is_some(),
                notification_epoch: r.get(7)?,
                registered_codex: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}
