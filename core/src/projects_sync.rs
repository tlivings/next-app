use super::*;
use crate::{Access, Library, Location};
use rusqlite::OptionalExtension;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectGrant {
    pub route: Route,
    #[serde(default)]
    pub(super) agents: Vec<String>,
    pub(super) previous: Option<Route>,
    pub(super) projects: Vec<(String, String, Option<String>)>,
}

impl Library {
    pub fn pairing_library(&self, access: Access) -> Result<String> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.check_authority()?;
        Ok(self
            .0
            .query_row("SELECT library FROM host", [], |r| r.get(0))?)
    }

    pub fn grant_replication(
        &mut self,
        access: Access,
        scope: &str,
        device: &str,
        actors: &[&str],
    ) -> Result<Route> {
        Ok(self.grant_projects(access, &[scope], device, actors)?.route)
    }

    pub fn grant_projects(
        &mut self,
        access: Access,
        projects: &[&str],
        device: &str,
        actors: &[&str],
    ) -> Result<ProjectGrant> {
        self.bind_projects(access, projects, device, actors, None)
    }

    pub fn replace_project_grant(
        &mut self,
        access: Access,
        current: &Route,
        projects: &[&str],
        actors: &[&str],
    ) -> Result<ProjectGrant> {
        self.bind_projects(
            access,
            projects,
            &current.installation,
            actors,
            Some(current),
        )
    }

    fn bind_projects(
        &mut self,
        access: Access,
        projects: &[&str],
        device: &str,
        actors: &[&str],
        previous: Option<&Route>,
    ) -> Result<ProjectGrant> {
        if !matches!(access, Access::Owner) || projects.is_empty() || device.trim().is_empty() {
            return Err(Error::Denied);
        }
        let mut ids = projects.to_vec();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != projects.len() {
            return Err(Error::Invalid);
        }
        let epoch = self.1;
        self.control(|tx| {
            authority::guard(tx, epoch)?;
            if tx.prepare("SELECT 1 FROM owner_grants WHERE device=?")?.exists([device])? {
                return Err(Error::Denied)
            }
            if let Some(r)=previous {
                let removed=tx.execute("DELETE FROM project_grants WHERE device=? AND scope=?
                    AND EXISTS(SELECT 1 FROM host WHERE library=? AND name=? AND generation=? AND epoch=?)",
                    params![device,r.scope,r.library,r.authority,r.generation,r.epoch])?;
                if removed==0{return Err(Error::Stale)}
                tx.execute("DELETE FROM move_destinations WHERE device=?",[device])?;
            }
            let mut metadata = Vec::new();
            for id in &ids {
                Location::Project(id.to_string()).validate(tx)?;
                metadata.push(tx.query_row(
                    "SELECT id,name,assignment FROM projects WHERE id=?",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?);
            }
            if tx.execute(
                "UPDATE host SET scope=coalesce(scope,?) WHERE name!=?",
                params![ids[0], device],
            )? != 1
            {
                return Err(Error::Denied);
            }
            let old = granted(tx, device)?;
            if !old.is_empty() && old != ids {
                return Err(Error::Denied);
            }
            let prior: Option<String> = tx
                .query_row(
                    "SELECT scope FROM project_grants WHERE device=?",
                    [device],
                    |r| r.get(0),
                )
                .optional()?;
            let scope = match prior {
                Some(scope) => scope,
                None if previous.is_none() && ids.len() == 1 => ids[0].to_owned(),
                None => tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?,
            };
            tx.execute("INSERT OR IGNORE INTO grants(id) VALUES(?)", [device])?;
            for id in ids {
                tx.execute(
                    "INSERT OR IGNORE INTO project_grants VALUES(?,?,?,coalesce((SELECT max(pos) FROM feed),0))",
                    params![device, scope, id],
                )?;
            }
            tx.execute("DELETE FROM actor_grants WHERE device=?", [device])?;
            for actor in actors {
                tx.execute(
                    "INSERT INTO actor_grants VALUES(?,?)",
                    params![device, actor],
                )?;
            }
            let route =
                tx.query_row("SELECT library,name,generation,epoch FROM host", [], |r| {
                    Ok(Route {
                        library: r.get(0)?,
                        authority: r.get(1)?,
                        generation: r.get(2)?,
                        epoch: r.get(3)?,
                        scope,
                        installation: device.into(),
                    })
                })?;
            Ok(ProjectGrant {
                route,
                agents: actors.iter().filter_map(|a| a.strip_prefix("agent:").map(str::to_owned)).collect(),
                projects: metadata, previous:previous.cloned(),
            })
        })
    }
}

pub(super) fn granted(db: &Connection, device: &str) -> Result<Vec<String>> {
    Ok(db
        .prepare("SELECT project FROM project_grants WHERE device=? ORDER BY project")?
        .query_map([device], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub(super) id: String,
    name: String,
    assignment: Option<String>,
    closed: Option<i64>,
    #[serde(default)]
    position: Option<i64>,
}

pub(super) fn catalog(db: &Connection, device: &str) -> Result<Vec<ProjectInfo>> {
    let mut q = db.prepare(
        "SELECT p.id,p.name,coalesce(p.assignment,a.assignment),c.at_ms,
        row_number() OVER (ORDER BY so.position DESC)
        FROM project_grants g JOIN projects p ON p.id=g.project
        JOIN sidebar_order so ON so.id=p.id
        LEFT JOIN areas a ON a.id=p.area_id LEFT JOIN changes c ON c.operation_id=p.completion_id
        WHERE g.device=? ORDER BY p.id",
    )?;
    Ok(q.query_map([device], |r| {
        Ok(ProjectInfo {
            id: r.get(0)?,
            name: r.get(1)?,
            assignment: r.get(2)?,
            closed: r.get(3)?,
            position: r.get(4)?,
        })
    })?
    .collect::<rusqlite::Result<_>>()?)
}

pub(super) fn refresh(tx: &Connection, infos: &[ProjectInfo]) -> Result<()> {
    tx.execute("UPDATE projects SET name=' '||rowid,completion_id=NULL", [])?;
    tx.execute("DELETE FROM changes WHERE kind='CloseProject'", [])?;
    for info in infos {
        if let Some(position) = info.position {
            tx.execute(
                "INSERT OR REPLACE INTO sidebar_positions VALUES(?,?)",
                params![info.id, -position],
            )?;
        }
        let close = info.closed.map(|_| format!("closed-{}", info.id));
        if let Some(at) = info.closed {
            tx.execute("INSERT INTO changes(sequence,operation_id,kind,intent,revision,actor,version,at_ms)
                SELECT min(-1,coalesce(min(sequence),0)-1),?,'CloseProject','',1,'local-owner',1,? FROM changes",params![close,at])?;
        }
        tx.execute(
            "UPDATE projects SET name=?,assignment=?,completion_id=? WHERE id=?",
            params![info.name, info.assignment, close, info.id],
        )?;
    }
    Ok(())
}
