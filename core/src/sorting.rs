use super::*;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::HashMap;

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum SortView {
    All,
    Next,
    Later,
    Project(String),
    Projects,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum SortMode {
    #[default]
    Created,
    Updated,
    Custom,
}

#[derive(Default)]
pub struct Ordering {
    pub project_only: bool,
    modes: HashMap<SortView, SortMode>,
    slots: HashMap<String, (i64, i64, i64)>,
    projects: HashMap<String, i64>,
}

impl Ordering {
    pub fn mode(&self, view: &SortView) -> SortMode {
        self.modes.get(view).copied().unwrap_or_default()
    }

    pub fn sort_projects(&self, projects: &mut [Project]) {
        projects.sort_by_key(|p| Reverse(self.projects.get(&p.id).copied()));
    }

    pub fn sort(&self, view: &SortView, rows: &mut [&Task]) {
        let mode = self.mode(view);
        if mode == SortMode::Custom && matches!(view, SortView::All | SortView::Next) {
            return;
        }
        rows.sort_by_cached_key(|t| {
            let (created, project, later) = self.slots.get(&t.id).copied().unwrap_or_default();
            Reverse((
                match mode {
                    SortMode::Created => t.created_ms,
                    SortMode::Updated => t.last_activity_ms,
                    SortMode::Custom if view == &SortView::Later => later,
                    SortMode::Custom => project,
                },
                created,
            ))
        });
        if matches!(view, SortView::Project(_)) {
            rows.sort_by_key(|t| (t.maybe_later, !t.next));
        }
    }
}

impl Library {
    pub fn ordering(&self, access: Access) -> Result<Ordering> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let project_only = self.installation_role()?.project_only();
        let mut order = Ordering {
            project_only,
            ..Ordering::default()
        };
        let mut q = self.0.prepare("SELECT view,mode FROM sort_preferences")?;
        for pair in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (key, value) = pair?;
            order.modes.insert(
                serde_json::from_str(&key).map_err(|_| Error::Invalid)?,
                serde_json::from_str(&value).map_err(|_| Error::Invalid)?,
            );
        }
        order.slots = self
            .0
            .prepare("SELECT id,created,project_rank,later_rank FROM task_slots")?
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?
            .collect::<rusqlite::Result<_>>()?;
        order.projects = self
            .0
            .prepare("SELECT id,position FROM sidebar_order WHERE completion_id IS NULL")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(order)
    }

    pub fn set_sort(&mut self, access: Access, view: SortView, mode: SortMode) -> Result<()> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        if view == SortView::Projects {
            return Err(Error::Invalid);
        }
        save_sort(&self.0, &view, mode)
    }
}

pub(crate) fn save_sort(db: &Connection, view: &SortView, mode: SortMode) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO sort_preferences VALUES(?,?)",
        params![
            serde_json::to_string(view).unwrap(),
            serde_json::to_string(&mode).unwrap()
        ],
    )?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MoveSource {
    One(String),
    Selection(Vec<String>),
}

impl MoveSource {
    pub(crate) fn ids(&self) -> &[String] {
        match self {
            Self::One(id) => std::slice::from_ref(id),
            Self::Selection(ids) => ids,
        }
    }
}

impl From<&str> for MoveSource {
    fn from(id: &str) -> Self {
        Self::One(id.into())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReorderView {
    pub operation_id: String,
    pub view: SortView,
    pub source: MoveSource,
    pub anchor: String,
    pub side: Placement,
    pub visible: Vec<String>,
    pub mode: SortMode,
    pub grouped: bool,
}

impl ReorderView {
    fn slots(&mut self, db: &Connection) -> Result<Vec<(String, i64)>> {
        let (rank, filter, project) = match &self.view {
            SortView::Projects => {
                db.execute(
                    "INSERT OR IGNORE INTO sidebar_positions SELECT id,position FROM sidebar_order",
                    [],
                )?;
                let mut projects = db.prepare(
                    "SELECT id,position FROM sidebar_order WHERE completion_id IS NULL ORDER BY position DESC"
                )?;
                return Ok(projects
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?);
            }
            SortView::All => ("all_rank", "NOT maybe_later", None),
            SortView::Next => ("next_rank", "is_next AND NOT maybe_later", None),
            SortView::Later => ("later_rank", "maybe_later", None),
            SortView::Project(id) => ("project_rank", "project_id=?1", Some(id)),
        };
        if self.visible.is_empty() && self.mode != SortMode::Custom {
            let date = if self.mode == SortMode::Created {
                "created_ms"
            } else {
                "last_activity_ms"
            };
            self.visible = db
                .prepare(&format!(
                    "SELECT id FROM task_slots WHERE {filter} ORDER BY {date} DESC,created DESC"
                ))?
                .query_map(rusqlite::params_from_iter(project), |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        let mut q = db.prepare(&format!(
            "SELECT id,{rank},project_id,is_next,maybe_later FROM task_slots
             WHERE {filter} ORDER BY {rank} DESC,id"
        ))?;
        let mut rows = q.query(rusqlite::params_from_iter(project))?;
        let mut slots = vec![];
        let mut section = None;
        let moving: std::collections::HashSet<_> = self.source.ids().iter().collect();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            if moving.contains(&id) || id == self.anchor {
                let key = match self.view {
                    SortView::Project(_) => (None, row.get::<_, bool>(3)?, row.get::<_, bool>(4)?),
                    SortView::All if self.grouped => {
                        (row.get::<_, Option<String>>(2)?, false, false)
                    }
                    _ => (None, false, false),
                };
                if section.as_ref().is_some_and(|s| s != &key) {
                    return Err(Error::Stale);
                }
                section = Some(key);
            }
            slots.push((id, row.get(1)?));
        }
        Ok(slots)
    }

    pub(crate) fn apply(mut self, db: &Connection, now: i64) -> Result<i64> {
        let actor = Access::Owner.authorize()?;
        if self.operation_id.trim().is_empty()
            || (self.view == SortView::Projects
                && (self.mode != SortMode::Custom || self.source.ids().len() != 1))
        {
            return Err(Error::Invalid);
        }
        let body = serde_json::to_vec(&self).unwrap();
        let hash = ring::digest::digest(&ring::digest::SHA256, &body);
        let intent = serde_json::to_string(hash.as_ref()).unwrap();
        if let Some(seq) = prior_change(db, &self.operation_id, "ReorderView", &intent, actor)? {
            return Ok(seq);
        }
        let slots = self.slots(db)?;
        let moves = self.plan(slots)?;
        let sql = match self.view {
            SortView::Projects => "UPDATE sidebar_positions SET rank=?2 WHERE project_id=?1",
            SortView::All => "UPDATE task_order SET all_rank=?2 WHERE task_id=?1",
            SortView::Next => "UPDATE task_order SET next_rank=?2 WHERE task_id=?1",
            SortView::Later => {
                "INSERT INTO task_positions(task_id,later_rank) VALUES(?,?) ON CONFLICT DO UPDATE SET later_rank=excluded.later_rank"
            }
            SortView::Project(_) => {
                "INSERT INTO task_positions(task_id,project_rank) VALUES(?,?) ON CONFLICT DO UPDATE SET project_rank=excluded.project_rank"
            }
        };
        let mut update = db.prepare(sql)?;
        for (id, rank) in moves {
            update.execute(params![id, rank])?;
        }
        if self.view == SortView::Projects {
            db.execute(
                "UPDATE project_grants SET floor=coalesce((SELECT max(pos) FROM feed),0)+1
                 WHERE device IN (SELECT device FROM project_grants GROUP BY device HAVING count(*)>1)",
                 []
            )?;
        }
        record_change(db, &self.operation_id, "ReorderView", &intent, actor, now)
    }

    pub(crate) fn plan(&self, mut slots: Vec<(String, i64)>) -> Result<Vec<(String, i64)>> {
        if !self.visible.is_empty() {
            let ids: std::collections::HashSet<_> = self.visible.iter().collect();
            if ids.len() != self.visible.len() {
                return Err(Error::Invalid);
            }
            slots.retain(|(id, _)| ids.contains(id));
            if slots.len() != self.visible.len() {
                return Err(Error::Stale);
            }
        }
        let ids = if self.mode == SortMode::Custom {
            slots.iter().map(|(id, _)| id.as_str()).collect()
        } else {
            self.visible.iter().map(String::as_str).collect()
        };
        let sources = self.source.ids().iter().map(String::as_str).collect();
        order::arrange(&slots, ids, sources, &self.anchor, self.side)
    }
}
