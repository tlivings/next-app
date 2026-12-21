use super::*;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChangeArea {
    pub operation_id: String,
    pub area_id: String,
    pub expected_name: String,
    pub edit: AreaEdit,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum AreaEdit {
    Rename(String),
    Delete {
        projects: BTreeSet<String>,
        tasks: BTreeSet<String>,
    },
}

impl AreaEdit {
    fn apply(&self, tx: &Connection, id: &str, operation: &str) -> Result<()> {
        match self {
            Self::Rename(name) => {
                if tx.execute(
                    "UPDATE OR IGNORE areas SET name=? WHERE id=?",
                    params![name.trim(), id],
                )? == 0
                {
                    return Err(Error::NameTaken);
                }
            }
            Self::Delete { projects, tasks } => {
                let members = |query: &str| -> Result<BTreeSet<String>> {
                    Ok(tx
                        .prepare(query)?
                        .query_map([id], |row| row.get(0))?
                        .collect::<rusqlite::Result<_>>()?)
                };
                if &members("SELECT id FROM projects WHERE area_id=?")? != projects
                    || &members("SELECT id FROM task_detail WHERE effective_area_id=?")? != tasks
                {
                    return Err(Error::Stale);
                }
                tx.execute("UPDATE tasks SET area_id=NULL WHERE area_id=?", [id])?;
                tx.execute("UPDATE projects SET area_id=NULL WHERE area_id=?", [id])?;
                tx.execute("DELETE FROM areas WHERE id=?", [id])?;
                tx.execute("INSERT INTO deleted_areas VALUES(?,?)", [id, operation])?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CreateArea {
    pub operation_id: String,
    pub id: String,
    pub name: String,
}

#[derive(Debug, PartialEq)]
pub struct Area {
    pub assignment: Option<String>,
    pub id: String,
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CreateProject {
    pub operation_id: String,
    pub id: String,
    pub name: String,
    pub area_id: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct Project {
    pub assignment: Option<String>,
    pub id: String,
    pub name: String,
    pub area_id: Option<String>,
    pub count: usize,
    pub next_count: usize,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CloseProject {
    pub operation_id: String,
    pub project_id: String,
}

#[derive(Debug, PartialEq)]
pub struct CompletedProject {
    pub completion_id: String,
    pub id: String,
    pub name: String,
    pub area_id: Option<String>,
    pub completed_ms: i64,
    pub completed_local: String,
}

#[derive(Default, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Location {
    #[default]
    Unfiled,
    Area(String),
    Project(String),
    ProjectWithArea {
        project: String,
        area: String,
    },
}

impl Project {
    pub fn close_offer(&self, operation_id: String) -> Option<CloseProject> {
        (self.count == 0).then(|| CloseProject {
            project_id: self.id.clone(),
            operation_id,
        })
    }
}

impl CompletedProject {
    pub fn reopen_offer(&self) -> Management {
        Management::ReopenProject {
            project: self.id.clone(),
            completion: self.completion_id.clone(),
        }
    }
}

impl Location {
    pub(crate) fn from_ids(project: Option<String>, area: Option<String>) -> Self {
        match (project, area) {
            (Some(project), Some(area)) => Self::ProjectWithArea { project, area },
            (Some(project), None) => Self::Project(project),
            (None, Some(area)) => Self::Area(area),
            (None, None) => Self::Unfiled,
        }
    }
    pub(crate) fn ids(&self) -> (Option<&str>, Option<&str>) {
        match self {
            Self::Unfiled => (None, None),
            Self::Area(id) => (Some(id), None),
            Self::Project(id) => (None, Some(id)),
            Self::ProjectWithArea { project, area } => (Some(area), Some(project)),
        }
    }

    pub(crate) fn intent(&self) -> String {
        match self {
            Self::Unfiled => String::new(),
            Self::Area(id) => format!("area:{id}"),
            Self::Project(id) => format!("project:{id}"),
            Self::ProjectWithArea { .. } => serde_json::to_string(self).unwrap(),
        }
    }

    pub(crate) fn validate_capture(&self, tx: &Connection, access: Access) -> Result<()> {
        let Self::ProjectWithArea { project, area } = self else {
            return self.validate(tx);
        };
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        Self::Project(project.clone()).validate(tx)?;
        if tx.query_row(
            "SELECT area_id IS NOT NULL FROM projects WHERE id=?",
            [project],
            |r| r.get(0),
        )? {
            return Err(Error::Stale);
        }
        Self::Area(area.clone()).validate(tx)
    }

    pub(crate) fn validate(&self, tx: &Connection) -> Result<()> {
        let (query, id) = match self {
            Self::Unfiled => return Ok(()),
            Self::ProjectWithArea { .. } => return Err(Error::Invalid),
            Self::Area(id) => ("SELECT 1 FROM areas WHERE id=?", id),
            Self::Project(id) => ("SELECT completion_id IS NULL FROM projects WHERE id=?", id),
        };
        match tx
            .query_row(query, [id], |r| r.get::<_, bool>(0))
            .optional()?
        {
            Some(true) => Ok(()),
            Some(false) => Err(Error::ProjectClosed),
            None => Err(Error::Missing),
        }
    }
}

impl Task {
    pub fn location(&self) -> Location {
        if let Some(id) = &self.project_id {
            return Location::Project(id.clone());
        }
        self.area_id.clone().map(Location::Area).unwrap_or_default()
    }
}

impl Project {
    pub fn sections<'a>(
        &'a self,
        all: &'a [Task],
        next: &'a [Task],
    ) -> impl Iterator<Item = &'a Task> {
        next.iter()
            .chain(all.iter().filter(|t| !t.next))
            .filter(|t| t.project_id.as_ref() == Some(&self.id))
    }
}

pub(crate) enum PlaceKind {
    Area,
    Project(Option<String>),
}

impl Library {
    pub fn create_area(&mut self, access: Access, input: CreateArea, now: i64) -> Result<i64> {
        self.owner_change(access, LibraryWrite::CreateArea(input), now)
    }

    pub fn create_project(
        &mut self,
        access: Access,
        input: CreateProject,
        now: i64,
    ) -> Result<i64> {
        self.owner_change(access, LibraryWrite::CreateProject(input), now)
    }

    pub(crate) fn create_place(
        tx: &rusqlite::Transaction,
        access: Access,
        operation_id: &str,
        id: &str,
        name: &str,
        place: PlaceKind,
        now: i64,
    ) -> Result<i64> {
        let actor = access.authorize()?;
        let name = name.trim();
        if [name, id, operation_id].iter().any(|s| s.trim().is_empty()) {
            return Err(Error::Invalid);
        }

        let (kind, intent) = match &place {
            PlaceKind::Area => ("CreateArea", serde_json::to_string(&(id, name)).unwrap()),
            PlaceKind::Project(parent) => (
                "CreateProject",
                serde_json::to_string(&(id, name, parent)).unwrap(),
            ),
        };
        if let Some(seq) = prior_change(tx, operation_id, kind, &intent, actor)? {
            return Ok(seq);
        }
        let sequence = record_change(tx, operation_id, kind, &intent, actor, now)?;
        let inserted = if let PlaceKind::Project(area) = place {
            if let Some(id) = &area {
                Location::Area(id.clone()).validate(tx)?;
            }
            tx.execute(
                "INSERT INTO projects(id,name,area_id,operation_id) VALUES(?,?,?,?) ON CONFLICT DO NOTHING",
                params![id, name, area, operation_id],
            )?
        } else {
            if tx
                .prepare("SELECT 1 FROM deleted_areas WHERE id=?")?
                .exists([id])?
            {
                return Err(Error::Stale);
            }
            tx.execute(
                "INSERT INTO areas(id,name,operation_id) VALUES(?,?,?) ON CONFLICT DO NOTHING",
                params![id, name, operation_id],
            )?
        };
        if inserted == 0 {
            return Err(Error::NameTaken);
        }

        Ok(sequence)
    }

    pub fn change_area(&mut self, access: Access, input: ChangeArea, now: i64) -> Result<i64> {
        self.owner_change(access, LibraryWrite::ChangeArea(input), now)
    }
    pub(crate) fn apply_change_area(
        tx: &rusqlite::Transaction,
        access: Access,
        input: ChangeArea,
        now: i64,
    ) -> Result<i64> {
        let actor = access.authorize()?;
        let ChangeArea {
            operation_id,
            area_id,
            expected_name,
            edit,
        } = input;
        if [&operation_id, &area_id, &expected_name]
            .iter()
            .any(|s| s.trim().is_empty())
        {
            return Err(Error::Invalid);
        }
        let (kind, intent) = match &edit {
            AreaEdit::Rename(name) if name.trim().is_empty() => return Err(Error::Invalid),
            AreaEdit::Rename(name) => (
                "RenameArea",
                serde_json::to_string(&(&area_id, &expected_name, name.trim())).unwrap(),
            ),
            AreaEdit::Delete { projects, tasks } => (
                "DeleteArea",
                serde_json::to_string(&(&area_id, &expected_name, projects, tasks)).unwrap(),
            ),
        };

        if let Some(sequence) = prior_change(tx, &operation_id, kind, &intent, actor)? {
            return Ok(sequence);
        }
        if !tx
            .prepare("SELECT 1 FROM areas WHERE id=? AND name COLLATE BINARY=?")?
            .exists(params![area_id, expected_name])?
        {
            return Err(Error::Stale);
        }
        let sequence = record_change(tx, &operation_id, kind, &intent, actor, now)?;
        edit.apply(tx, &area_id, &operation_id)?;
        if let AreaEdit::Delete { tasks, .. } = edit {
            for task in tasks {
                inactivity::touch(tx, &task, sequence, now)?;
            }
        }

        Ok(sequence)
    }

    pub fn areas(&self, access: Access) -> Result<Vec<Area>> {
        access.authorize()?;
        let mut stmt=self.0.prepare("SELECT a.*,count(t.id) AS task_count FROM areas a LEFT JOIN task_detail t ON t.effective_area_id=a.id AND t.id IN (SELECT id FROM open_tasks) GROUP BY a.id ORDER BY a.name")?;
        Ok(stmt
            .query_map([], |r| {
                Ok(Area {
                    assignment: optional_text(r, "assignment")?,
                    id: r.get(0)?,
                    name: r.get(1)?,
                    count: r.get("task_count")?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn close_project(&mut self, access: Access, input: CloseProject, now: i64) -> Result<i64> {
        self.owner_change(access, LibraryWrite::CloseProject(input), now)
    }
    pub(crate) fn apply_close_project(
        tx: &rusqlite::Transaction,
        access: Access,
        input: CloseProject,
        now: i64,
    ) -> Result<i64> {
        let actor = access.authorize()?;
        if input.operation_id.trim().is_empty() || input.project_id.trim().is_empty() {
            return Err(Error::Invalid);
        }

        let op = &input.operation_id;
        let id = &input.project_id;
        if let Some(seq) = prior_change(tx, op, "CloseProject", id, actor)? {
            return Ok(seq);
        }
        let (completed, open) = tx.query_row(
            "SELECT completion_id IS NOT NULL, EXISTS(SELECT 1 FROM open_tasks WHERE project_id=p.id)
             FROM projects p WHERE p.id=?",
            [id], |r| Ok((r.get::<_,bool>(0)?, r.get::<_,bool>(1)?))
        ).optional()?.ok_or(Error::Missing)?;
        if completed {
            return Err(Error::Completed);
        }
        if open {
            return Err(Error::OpenTasks);
        }
        let seq = record_change(tx, op, "CloseProject", id, actor, now)?;
        tx.execute(
            "UPDATE projects SET completion_id=? WHERE id=?",
            params![op, id],
        )?;

        Ok(seq)
    }

    pub fn completed_projects(&self, access: Access) -> Result<Vec<CompletedProject>> {
        let scope = access.read_scope()?;
        let mut stmt = self.0.prepare(
            "SELECT p.id,p.name,p.area_id,c.at_ms,strftime('%Y-%m-%d %H:%M',c.at_ms/1000,'unixepoch','localtime'),p.completion_id
             FROM projects p JOIN changes c ON c.operation_id=p.completion_id
             WHERE (?1 IS NULL OR p.id=?1) ORDER BY c.at_ms DESC,c.sequence DESC",
        )?;
        Ok(stmt
            .query_map([scope], |r| {
                Ok(CompletedProject {
                    completion_id: r.get(5)?,
                    id: r.get(0)?,
                    name: r.get(1)?,
                    area_id: r.get(2)?,
                    completed_ms: r.get(3)?,
                    completed_local: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn projects(&self, access: Access) -> Result<Vec<Project>> {
        let scope = access.read_scope()?;
        let mut stmt = self.0.prepare(
            "SELECT p.*,count(t.id) AS task_count,coalesce(sum(t.is_next),0) AS next_count
            FROM projects p LEFT JOIN open_tasks t ON t.project_id=p.id
            WHERE p.completion_id IS NULL AND (?1 IS NULL OR p.id=?1) GROUP BY p.id ORDER BY p.name",
        )?;
        Ok(stmt
            .query_map([scope], |r| {
                Ok(Project {
                    assignment: optional_text(r, "assignment")?,
                    id: r.get(0)?,
                    name: r.get(1)?,
                    area_id: r.get("area_id")?,
                    count: r.get("task_count")?,
                    next_count: r.get("next_count")?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SetProjectArea {
    pub operation_id: String,
    pub project_id: String,
    pub expected: Option<String>,
    pub destination: Option<String>,
}

impl Library {
    pub fn set_project_area(
        &mut self,
        access: Access,
        input: SetProjectArea,
        now: i64,
    ) -> Result<i64> {
        self.owner_change(access, LibraryWrite::SetProjectArea(input), now)
    }
    pub(crate) fn apply_set_project_area(
        tx: &rusqlite::Transaction,
        access: Access,
        input: SetProjectArea,
        now: i64,
    ) -> Result<i64> {
        let actor = access.authorize()?;
        if input.operation_id.trim().is_empty() {
            return Err(Error::Invalid);
        }
        let intent =
            serde_json::to_string(&(&input.project_id, &input.expected, &input.destination))
                .unwrap();

        if let Some(sequence) =
            prior_change(tx, &input.operation_id, "SetProjectArea", &intent, actor)?
        {
            return Ok(sequence);
        }
        if let Some(id) = &input.destination {
            Location::Area(id.clone()).validate(tx)?;
        }
        let changed = tx.execute(
            "UPDATE projects SET area_id=? WHERE id=? AND area_id IS ? AND completion_id IS NULL",
            params![input.destination, input.project_id, input.expected],
        )?;
        if changed == 0 {
            return Err(Error::Stale);
        }
        if input.destination.is_some() {
            tx.execute(
                "UPDATE tasks SET area_id=NULL WHERE project_id=? AND area_id IS NOT NULL",
                [&input.project_id],
            )?;
        }
        let sequence = record_change(
            tx,
            &input.operation_id,
            "SetProjectArea",
            &intent,
            actor,
            now,
        )?;
        if input.expected != input.destination {
            tx.execute(
                "UPDATE tasks SET last_activity_ms=?,activity_sequence=? WHERE project_id=?",
                params![now, sequence, input.project_id],
            )?;
        }

        Ok(sequence)
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Management {
    RenameProject {
        project: String,
        expected: String,
        name: String,
    },
    ReopenProject {
        project: String,
        completion: String,
    },
    SetDefaultAssignment {
        target: Location,
        expected: Option<String>,
        assignment: Option<String>,
    },
}

impl Library {
    pub fn manage(
        &mut self,
        access: Access,
        op: &str,
        command: Management,
        now: i64,
    ) -> Result<i64> {
        self.owner_change(access, LibraryWrite::Manage(op.into(), command), now)
    }
    pub(crate) fn apply_manage(
        tx: &rusqlite::Transaction,
        access: Access,
        op: &str,
        command: Management,
        now: i64,
    ) -> Result<i64> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        if op.trim().is_empty() {
            return Err(Error::Invalid);
        }
        use Management::*;
        let (kind, intent) = match &command {
            RenameProject {
                project,
                expected,
                name,
            } => (
                "RenameProject",
                serde_json::to_string(&(project, expected, name)),
            ),
            ReopenProject {
                project,
                completion,
            } => (
                "ReopenProject",
                serde_json::to_string(&(project, completion)),
            ),
            SetDefaultAssignment {
                target,
                expected,
                assignment,
            } => (
                "SetDefaultAssignment",
                serde_json::to_string(&(target.intent(), expected, assignment)),
            ),
        };
        let intent = intent.unwrap();
        let actor = access.authorize()?;

        if let Some(seq) = prior_change(tx, op, kind, &intent, actor)? {
            return Ok(seq);
        }
        command.apply(tx)?;
        record_change(tx, op, kind, &intent, actor, now)
    }
}

impl Management {
    fn apply(self, tx: &Connection) -> Result<()> {
        let changed = match self {
            Self::RenameProject {
                project,
                expected,
                name,
            } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Error::Invalid);
                }
                if tx
                    .prepare("SELECT 1 FROM projects WHERE name=? AND id<>?")?
                    .exists(params![name, project])?
                {
                    return Err(Error::NameTaken);
                }
                tx.execute(
                    "UPDATE projects SET name=? WHERE id=? AND name COLLATE BINARY=? AND completion_id IS NULL",
                    params![name,project,expected],
                )?
            }
            Self::ReopenProject {
                project,
                completion,
            } => tx.execute(
                "UPDATE projects SET completion_id=NULL WHERE id=? AND completion_id=?",
                params![project, completion],
            )?,
            Self::SetDefaultAssignment {
                target,
                expected,
                assignment,
            } => {
                if participants::is_agent(tx, assignment.as_deref())? {
                    return Err(Error::Denied);
                }
                let (sql, id) = match target {
                    Location::Project(id) => (
                        "UPDATE projects SET assignment=? WHERE id=? AND assignment IS ? AND completion_id IS NULL",
                        id,
                    ),
                    Location::Area(id) => (
                        "UPDATE areas SET assignment=? WHERE id=? AND assignment IS ?",
                        id,
                    ),
                    Location::Unfiled | Location::ProjectWithArea { .. } => {
                        return Err(Error::Invalid);
                    }
                };
                tx.execute(
                    sql,
                    params![assignment.as_deref().map(str::trim), id, expected],
                )?
            }
        };
        if changed == 0 {
            return Err(Error::Stale);
        }
        Ok(())
    }
}
