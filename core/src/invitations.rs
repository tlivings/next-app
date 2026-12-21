use super::*;
use ring::{
    digest::{SHA256, digest},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};

pub const LIFETIME_MS: i64 = 300_000;

#[derive(Clone, Serialize, Deserialize)]
pub enum Manage {
    List,
    StopAssignmentEvents,
    CodexNotifications {
        id: i64,
        revision: i64,
        enabled: bool,
    },
    Invite {
        project: String,
        handle: String,
        edit: bool,
    },
    InviteLibrary {
        handle: String,
        edit: bool,
    },
    ApproveLibrary {
        id: String,
        code: String,
    },
    Cancel(String),
    Approve {
        id: String,
        code: String,
    },
    Revoke {
        id: i64,
        revision: i64,
    },
    AssignmentEvents {
        id: i64,
        revision: i64,
        enabled: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnrollmentState {
    Issued,
    Claimed,
    Expired,
    Consumed,
    Cancelled,
}

#[derive(Serialize, Deserialize)]
pub struct Invitation {
    pub id: String,
    pub project: String,
    pub handle: String,
    pub edit: bool,
    pub claimed: bool,
    pub expires: i64,
}

#[derive(Serialize, Deserialize)]
pub struct Directory {
    pub endpoint: Option<String>,
    pub projects: Vec<(String, String)>,
    pub pending: Vec<Invitation>,
    pub clients: Vec<Client>,
    pub ticket: Option<String>,
    pub enabled: bool,
}

pub struct InvitationOffer(String);
impl InvitationOffer {
    pub fn command(&self, handle: String, edit: bool) -> Manage {
        if self.0 == LIBRARY_SCOPE {
            Manage::InviteLibrary { handle, edit }
        } else {
            Manage::Invite {
                project: self.0.clone(),
                handle,
                edit,
            }
        }
    }
}

pub struct ApprovalOffer {
    id: String,
    whole: bool,
}

impl ApprovalOffer {
    pub fn command(&self, code: String) -> Manage {
        let id = self.id.clone();
        if self.whole {
            Manage::ApproveLibrary { id, code }
        } else {
            Manage::Approve { id, code }
        }
    }
}

impl Directory {
    pub fn connection_check(&self) -> Option<String> {
        let endpoint = self.endpoint.as_deref()?;
        let host = endpoint.split_once("://")?.1.split('/').next()?;
        let name = host.split(':').next()?;
        let route = if matches!(name, "localhost" | "127.0.0.1") {
            "This address is local. Run on the server or use an approved local tunnel."
        } else if name.ends_with(".ts.net") {
            "Check whether your environment has access to this Tailscale address and port."
        } else {
            "Check that your environment can reach this host and port. A private network may be required."
        };
        Some(format!(
            "{route} From the MCP client's environment, POST to {endpoint}/claim without credentials or a body. Expect HTTP 401. Do not follow redirects or disable TLS verification. If the check fails, stop and report the problem. Do not change network settings."
        ))
    }

    pub fn invitation_prompt(&self) -> Option<String> {
        let ticket = self.ticket.as_deref()?;
        let check = self.connection_check()?;
        Some(format!(
            "Connect yourself to my Next task manager's MCP server.\n\n\
             {check}\n\n\
             Use the one-time invitation below. Confirm the host with me if unfamiliar. POST to claim with Authorization: Bearer <secret> using the invitation secret. Never follow redirects. Store the returned token securely and give me only the verification code (code). Wait for my approval. The five-minute window starts at issuance. If the claim response is lost, ask for a new invitation.\n\n\
             Once approved, configure a persistent MCP connection named gtd using the mcp URL, Streamable HTTP and bearer authentication with the returned token. Verify it survives a restart. If you cannot configure it, explain the manual steps.\n\n\
             List available tools, check get_access and read authorized tasks with list_tasks. Do not modify tasks during verification. Never display secrets or tokens, log them or commit credentials to source control.\n\n\
             One-time invitation\n{ticket}"
        ))
    }

    pub fn can_invite(&self) -> bool {
        self.enabled && self.endpoint.is_some() && self.ticket.is_none()
    }

    pub fn invite_offer(&self, project: &str) -> Option<InvitationOffer> {
        (self.can_invite()
            && (project == LIBRARY_SCOPE || self.projects.iter().any(|(id, _)| id == project)))
        .then(|| InvitationOffer(project.into()))
    }

    pub fn approval_offer(&self, invitation: &Invitation, now: i64) -> Option<ApprovalOffer> {
        let whole = invitation.project == LIBRARY_SCOPE;
        (self.enabled && invitation.approval(whole, now).is_ok()).then(|| ApprovalOffer {
            id: invitation.id.clone(),
            whole,
        })
    }
}

impl Client {
    pub fn codex_notifications_offer(&self) -> Option<Manage> {
        (self.registered_codex || (self.assignment_events && self.name == "codex")).then_some(
            Manage::CodexNotifications {
                id: self.id,
                revision: self.revision,
                enabled: !self.codex_notifications,
            },
        )
    }

    pub fn assignment_events_offer(&self) -> Manage {
        Manage::AssignmentEvents {
            id: self.id,
            revision: self.revision,
            enabled: !self.assignment_events,
        }
    }

    pub fn revoke_offer(&self) -> Manage {
        Manage::Revoke {
            id: self.id,
            revision: self.revision,
        }
    }
}

#[derive(Serialize)]
pub struct Claim {
    pub code: String,
    pub token: String,
}

fn random(bytes: usize) -> Result<String> {
    let mut data = vec![0; bytes];
    SystemRandom::new()
        .fill(&mut data)
        .map_err(|_| Error::Denied)?;
    Ok(hex(&data))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn fingerprint(value: &str) -> String {
    hex(digest(&SHA256, value.as_bytes()).as_ref())
}

fn credential(token: &str) -> String {
    format!("invited:{}", fingerprint(token))
}

fn invite(row: &rusqlite::Row) -> rusqlite::Result<Invitation> {
    Ok(Invitation {
        id: row.get(0)?,
        project: row.get(1)?,
        handle: row.get(2)?,
        edit: row.get(3)?,
        claimed: row.get(4)?,
        expires: row.get(5)?,
    })
}

impl Invitation {
    fn approval(&self, whole: bool, now: i64) -> Result<Permission> {
        if self.state_at(now) != EnrollmentState::Claimed {
            return Err(Error::Stale);
        }
        if (self.project == LIBRARY_SCOPE) != whole {
            return Err(Error::Denied);
        }
        Ok(if self.edit {
            Permission::Edit
        } else {
            Permission::Read
        })
    }

    pub fn state_at(&self, now: i64) -> EnrollmentState {
        if self.expires <= now {
            EnrollmentState::Expired
        } else if self.claimed {
            EnrollmentState::Claimed
        } else {
            EnrollmentState::Issued
        }
    }
}

impl Registry {
    // Receipts carry no secret, token or verification code. Consumption is
    // historical and grants no access after a client is revoked.
    pub fn enrollment_status(
        &self,
        db: &Library,
        access: Access,
        id: &str,
        now: i64,
    ) -> Result<Option<EnrollmentState>> {
        let library = db.pairing_library(access)?;
        let active = self
            .0
            .query_row(
                "SELECT id,project,handle,edit,code IS NOT NULL,expires FROM invitations
             WHERE id=? AND library=?",
                params![id, library],
                invite,
            )
            .optional()?;
        if let Some(invitation) = active {
            return Ok(Some(invitation.state_at(now)));
        }
        let outcome: Option<String> = self
            .0
            .query_row(
                "SELECT outcome FROM enrollment_outcomes WHERE id=? AND library=?",
                params![id, library],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match outcome.as_deref() {
            Some("consumed") => Some(EnrollmentState::Consumed),
            Some("expired") => Some(EnrollmentState::Expired),
            Some("cancelled") => Some(EnrollmentState::Cancelled),
            None => None,
            _ => return Err(Error::Invalid),
        })
    }

    pub fn publish_gateway(&self, db: &Library, endpoint: &str) -> Result<()> {
        let library = db.pairing_library(Access::Owner)?;
        self.0.execute(
            "INSERT OR REPLACE INTO gateway VALUES(1,?,?)",
            params![library, endpoint],
        )?;
        Ok(())
    }

    pub fn claim_invitation(&self, db: &Library, secret: &str, now: i64) -> Result<Claim> {
        let library = db.pairing_library(Access::Owner)?;
        let code = random(4)?;
        let token = random(32)?;
        let changed = self.0.execute(
            "UPDATE invitations SET secret=NULL,code=?,credential=?
            WHERE secret=? AND expires>? AND library=? AND (SELECT enabled FROM control)=1",
            params![code, credential(&token), fingerprint(secret), now, library],
        )?;
        if changed != 1 {
            return Err(Error::Denied);
        }
        Ok(Claim { code, token })
    }

    pub fn invited_agent(&self, db: &Library, token: &str) -> Result<(String, String, Permission)> {
        let library = db.pairing_library(Access::Owner)?;
        let key = credential(token);
        let project: String = self
            .0
            .query_row(
                "SELECT project FROM clients JOIN invited ON clients.id=invited.client
            WHERE credential=? AND library=?",
                params![key, library],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Denied)?;
        let permission = self.permission(&project, Some(&key))?;
        if permission == Permission::Off
            || (project != LIBRARY_SCOPE
                && db.projects(Access::ProjectReader(&project))?.is_empty())
        {
            return Err(Error::Denied);
        }
        Ok((project, key, permission))
    }

    pub fn assignment_stream(&self, db: &Library, key: &str) -> Result<Option<(String, i64)>> {
        self.notification_stream(db, key, false)
    }

    pub fn notification_stream(
        &self,
        db: &Library,
        key: &str,
        codex: bool,
    ) -> Result<Option<(String, i64)>> {
        let library = db.pairing_library(Access::Owner)?;
        Ok(self
            .0
            .query_row(
                "SELECT CASE WHEN ?3 THEN n.epoch ELSE s.epoch END,
                        CASE WHEN ?3 THEN n.after_sequence ELSE s.after_sequence END
             FROM assignment_streams s LEFT JOIN codex_notifications n USING(client) JOIN invited USING(client)
             JOIN clients ON clients.id=client WHERE library=?1 AND credential=?2 AND permission>0
             AND (NOT ?3 OR n.client IS NOT NULL)
             AND (SELECT enabled FROM control)=1",
                params![library, key, codex],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    pub fn directory(&self, db: &Library, access: Access, now: i64) -> Result<Directory> {
        let library = db.pairing_library(access)?;
        let tx = self.0.unchecked_transaction()?;
        let result = directory(
            &tx,
            db,
            &library,
            now,
            None,
            gateway(&tx, &library)?,
            enabled(&tx)?,
        )?;
        tx.commit()?;
        Ok(result)
    }

    pub fn manage_agents(
        &mut self,
        db: &mut Library,
        access: Access,
        action: Manage,
        now: i64,
    ) -> Result<Directory> {
        if matches!(action, Manage::List) {
            return self.directory(db, access, now);
        }
        let library = db.pairing_library(access)?;
        let tx = self.0.transaction_with_behavior(Immediate)?;
        tx.execute("INSERT INTO enrollment_outcomes SELECT id,library,'expired' FROM invitations WHERE expires<=?",[now])?;
        tx.execute("DELETE FROM invitations WHERE expires<=?", [now])?;
        let endpoint = gateway(&tx, &library)?;
        let enabled = enabled(&tx)?;
        let mut ticket = None;
        let whole = matches!(action, Manage::ApproveLibrary { .. });
        match action {
            Manage::List => unreachable!("handled as a query"),
            Manage::Invite {
                handle,
                project,
                edit,
            } => {
                let url = endpoint.as_ref().filter(|_| enabled).ok_or(Error::Denied)?;
                if project == LIBRARY_SCOPE {
                    return Err(Error::Invalid);
                }
                ticket = Some(issue(&tx, db, url, &library, &handle, &project, edit, now)?);
            }
            Manage::InviteLibrary { handle, edit } => {
                let url = endpoint.as_ref().filter(|_| enabled).ok_or(Error::Denied)?;
                ticket = Some(issue(
                    &tx,
                    db,
                    url,
                    &library,
                    &handle,
                    LIBRARY_SCOPE,
                    edit,
                    now,
                )?);
            }
            Manage::Cancel(id) => {
                if tx.execute(
                    "DELETE FROM invitations WHERE library=? AND id=?",
                    params![library, id],
                )? != 1
                {
                    return Err(Error::Stale);
                }
                tx.execute(
                    "INSERT INTO enrollment_outcomes VALUES(?,?,'cancelled')",
                    params![id, library],
                )?;
            }
            Manage::Approve { id, code } | Manage::ApproveLibrary { id, code } => {
                if !enabled {
                    return Err(Error::Denied);
                }
                approve(&tx, db, &library, &id, &code, whole, now)?;
                tx.execute(
                    "INSERT INTO enrollment_outcomes VALUES(?,?,'consumed')",
                    params![id, library],
                )?;
            }
            Manage::CodexNotifications {
                id,
                revision,
                enabled: on,
            } => {
                if on && !enabled {
                    return Err(Error::Denied);
                }
                let registered = tx
                    .prepare(
                        "SELECT 1 FROM bindings WHERE client=?1 AND handle='codex'
                    AND NOT EXISTS(SELECT 1 FROM invited WHERE client=?1)",
                    )?
                    .exists([id])?;
                if tx.execute(
                    "UPDATE clients SET revision=revision+1 WHERE id=? AND revision=? AND permission>0
                     AND (? OR (name='codex' AND id IN (SELECT client FROM invited JOIN assignment_streams USING(client) WHERE library=?)))",
                    params![id,revision,registered,library],
                )? != 1 {return Err(Error::Stale);}
                if on && registered {
                    tx.execute("INSERT INTO registered_notifications(client,library,after_sequence) VALUES(?,?,?)",
                        params![id,library,db.event_head()?])?;
                } else if on {
                    tx.execute(
                        "INSERT INTO codex_notifications(client,after_sequence) VALUES(?,?)",
                        params![id, db.event_head()?],
                    )?;
                } else {
                    tx.execute("DELETE FROM codex_notifications WHERE client=?", [id])?;
                    tx.execute("DELETE FROM registered_notifications WHERE client=?", [id])?;
                }
            }
            Manage::StopAssignmentEvents => {
                // Invalidate even pending enable offers from another owner device.
                tx.execute(
                    "UPDATE clients SET revision=revision+1 WHERE id IN
                     (SELECT client FROM invited WHERE library=? UNION SELECT client FROM bindings WHERE handle='codex')",
                    [&library],
                )?;
                tx.execute(
                    "DELETE FROM registered_notifications WHERE library=?",
                    [&library],
                )?;
                tx.execute(
                    "DELETE FROM assignment_streams WHERE client IN
                     (SELECT client FROM invited WHERE library=?)",
                    [&library],
                )?;
            }
            Manage::AssignmentEvents {
                id,
                revision,
                enabled: on,
            } => {
                if on && !enabled {
                    return Err(Error::Denied);
                }
                if tx.execute(
                    "UPDATE clients SET revision=revision+1 WHERE id=? AND revision=?
                     AND id IN (SELECT client FROM invited WHERE library=?)",
                    params![id, revision, library],
                )? != 1
                {
                    return Err(Error::Stale);
                }
                if on {
                    let head = db.event_head()?;
                    tx.execute(
                        "INSERT INTO assignment_streams(client,after_sequence) VALUES(?,?)",
                        params![id, head],
                    )?;
                } else {
                    tx.execute("DELETE FROM assignment_streams WHERE client=?", [id])?;
                }
            }
            Manage::Revoke { id, revision } => {
                if tx.execute("UPDATE clients SET permission=0,revision=revision+1,credential=lower(hex(randomblob(32)))
                    WHERE id=? AND revision=? AND id IN (SELECT client FROM invited WHERE library=?)",params![id,revision,library])?!=1{return Err(Error::Stale);}
                tx.execute("DELETE FROM assignment_streams WHERE client=?", [id])?;
                tx.execute("DELETE FROM invited WHERE client=?", [id])?;
            }
        }
        let result = directory(&tx, db, &library, now, ticket, endpoint, enabled)?;
        tx.commit()?;
        Ok(result)
    }
}

fn gateway(tx: &Connection, library: &str) -> Result<Option<String>> {
    Ok(tx
        .query_row(
            "SELECT endpoint FROM gateway WHERE library=?",
            [library],
            |r| r.get(0),
        )
        .optional()?)
}

fn directory(
    tx: &Connection,
    db: &Library,
    library: &str,
    now: i64,
    ticket: Option<String>,
    endpoint: Option<String>,
    enabled: bool,
) -> Result<Directory> {
    let pending = tx
        .prepare(
            "SELECT id,project,handle,edit,code IS NOT NULL,expires FROM invitations
         WHERE library=? AND expires>? ORDER BY expires",
        )?
        .query_map(params![library, now], invite)?
        .collect::<rusqlite::Result<_>>()?;
    let ids = tx
        .prepare("SELECT client FROM invited WHERE library=?")?
        .query_map([library], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    let clients = self::read_clients(tx)?
        .into_iter()
        .filter(|c| ids.contains(&c.id) || (c.registered_codex && c.permission != Permission::Off))
        .collect();
    let projects = db
        .projects(Access::Owner)?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect();
    Ok(Directory {
        endpoint,
        ticket,
        enabled,
        projects,
        clients,
        pending,
    })
}

fn issue(
    tx: &Connection,
    db: &Library,
    url: &str,
    library: &str,
    handle: &str,
    project: &str,
    edit: bool,
    now: i64,
) -> Result<String> {
    let handle = handle.trim().trim_start_matches('@').to_ascii_lowercase();
    if handle.is_empty()
        || handle.len() > 40
        || !handle
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(Error::Invalid);
    }
    if project != LIBRARY_SCOPE && db.projects(Access::ProjectReader(project))?.is_empty() {
        return Err(Error::ProjectClosed);
    }
    let taken =
        "SELECT 1 FROM clients WHERE name=?1 UNION ALL SELECT 1 FROM bindings WHERE handle=?1
        UNION ALL SELECT 1 FROM invitations WHERE handle=?1";
    if tx.prepare(taken)?.exists([&handle])?
        || db
            .participants(Access::Owner)?
            .iter()
            .any(|p| p.handle == handle)
    {
        return Err(Error::NameTaken);
    }
    let secret = random(32)?;
    tx.execute("INSERT INTO invitations(id,library,project,handle,edit,secret,expires) VALUES(?,?,?,?,?,?,?)",
                    params![random(16)?,library,project,handle,edit,fingerprint(&secret),now+LIFETIME_MS])?;
    Ok(serde_json::json!({
        "instructions": "Connect to Next. POST to claim with the secret as a Bearer token. Store the returned token privately. Give the owner only the code. After approval connect to mcp using Streamable HTTP with the returned Bearer token. Never forward credentials.",
        "scope": if project == LIBRARY_SCOPE { "entire_library" } else { "project" },
        "claim": format!("{url}/claim"),
        "mcp": format!("{url}/mcp"),
        "secret": secret,
        "expires_ms": now + LIFETIME_MS
    }).to_string())
}

fn approve(
    tx: &Connection,
    db: &mut Library,
    library: &str,
    id: &str,
    code: &str,
    whole: bool,
    now: i64,
) -> Result<()> {
    let (invitation, key) = tx
        .query_row(
            "DELETE FROM invitations WHERE library=? AND id=? AND code=?
         RETURNING id,project,handle,edit,code IS NOT NULL,expires,credential",
            params![library, id, code.trim().to_ascii_lowercase()],
            |row| Ok((invite(row)?, row.get::<_, String>(6)?)),
        )
        .optional()?
        .ok_or(Error::Stale)?;
    let permission = invitation.approval(whole, now)?;
    let Invitation {
        project, handle, ..
    } = invitation;
    if tx
        .prepare("SELECT 1 FROM bindings WHERE handle=?")?
        .exists([&handle])?
    {
        return Err(Error::NameTaken);
    }
    let client: i64 = tx.query_row(
        "INSERT INTO clients(name,project,credential,permission) VALUES(?,?,?,?) RETURNING id",
        params![handle, project, key, permission as i64],
        |r| r.get(0),
    )?;
    tx.execute("INSERT INTO bindings VALUES(?,?)", params![client, handle])?;
    tx.execute("INSERT INTO invited VALUES(?,?)", params![client, library])?;
    db.write(|main| {
        if !whole
            && !main
                .prepare("SELECT 1 FROM projects WHERE id=? AND completion_id IS NULL")?
                .exists([&project])?
        {
            return Err(Error::ProjectClosed);
        }
        if main.execute(
            "INSERT OR IGNORE INTO participants(handle,name,agent) VALUES(?1,?1,1)",
            [&handle],
        )? != 1
        {
            return Err(Error::NameTaken);
        }
        Ok(())
    })?;
    Ok(())
}
