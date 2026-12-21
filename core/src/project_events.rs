use super::*;

#[derive(Clone, Copy)]
pub enum ProjectEventKind {
    Capture,
    Note,
    Mention,
    Assignment,
}

pub struct ProjectEvent {
    pub sequence: i64,
    pub timestamp: String,
    pub task_id: String,
    pub source_id: String,
}

impl Library {
    pub fn project_event_head(&self, access: Access) -> Result<i64> {
        let Access::ProjectReader(project) = access else {
            return Err(Error::Denied);
        };
        if project == agents::LIBRARY_SCOPE {
            if !participants::is_library_agent(&self.0)? {
                return Err(Error::Denied);
            }
        } else if !self
            .0
            .prepare_cached("SELECT 1 FROM projects WHERE id=? AND completion_id IS NULL")?
            .exists([project])?
        {
            return Err(Error::Denied);
        }
        self.event_head()
    }

    pub(super) fn event_head(&self) -> Result<i64> {
        Ok(self
            .0
            .query_row("SELECT coalesce(max(sequence),0) FROM changes", [], |r| {
                r.get::<_, i64>(0)
            })?
            .max(0))
    }

    pub fn project_events(
        &self,
        access: Access,
        kind: ProjectEventKind,
        after: i64,
    ) -> Result<Vec<ProjectEvent>> {
        let Access::ProjectReader(project) = access else {
            return Err(Error::Denied);
        };
        let filter = match kind {
            ProjectEventKind::Capture => "CaptureTask",
            ProjectEventKind::Note => "AppendNote",
            ProjectEventKind::Mention => "Mention",
            ProjectEventKind::Assignment => "Assignment",
        };
        let mut stmt=self.0.prepare_cached(
            "SELECT c.sequence,strftime('%Y-%m-%dT%H:%M:%fZ',c.at_ms/1000.0,'unixepoch'),t.id,
                    CASE ?1 WHEN 'Mention' THEN m.id WHEN 'Assignment' THEN c.operation_id ELSE coalesce(n.id,t.id) END
             FROM changes c JOIN tasks t ON c.task_id=t.id
             LEFT JOIN projects p ON p.id=t.project_id AND p.completion_id IS NULL
             LEFT JOIN notes n ON c.operation_id=n.operation_id
             LEFT JOIN mentions m ON ?1='Mention' AND m.handle=current_agent() AND
                 (m.kind,m.source)=(CASE WHEN n.id IS NULL THEN 'task' ELSE 'note' END,coalesce(n.id,t.id))
             WHERE (p.id=?2 OR (?2='' AND agent_project()='')) AND c.sequence>?3 AND
               ((?1='Assignment' AND agent_project()=?2 AND c.actor='local-owner'
                 AND c.kind IN ('CaptureTask','SetAssignment')
                 AND NOT EXISTS(SELECT 1 FROM authors WHERE operation_id=c.operation_id)
                 AND (t.project_id IS NULL OR p.id IS NOT NULL)
                 AND (SELECT role FROM host)='active' AND t.completed_ms IS NULL
                 AND NOT EXISTS(SELECT 1 FROM task_drops WHERE task_id=t.id)
                 AND NOT EXISTS(SELECT 1 FROM reference_tasks WHERE task_id=t.id)
                 AND EXISTS(SELECT 1 FROM assignment_refs JOIN participants USING(handle)
                    WHERE kind='tasks' AND source=t.id AND handle=current_agent() AND agent)
                 AND c.sequence=(SELECT max(a.sequence) FROM changes a WHERE a.task_id=t.id
                    AND a.kind IN ('CaptureTask','SetAssignment')
                    AND CASE a.kind WHEN 'CaptureTask' THEN
                        CASE WHEN json_valid(a.intent) THEN participant_handle(json_extract(a.intent,'$[2]'))=current_agent() END
                    WHEN 'SetAssignment' THEN a.revision>json_extract(a.intent,'$[0]') ELSE 0 END))
                OR (?1='CaptureTask' AND c.kind='CaptureTask') OR
                (?1='AppendNote' AND c.kind='AppendNote' AND n.id IS NOT NULL) OR
                (?1='Mention' AND agent_project()=?2 AND m.id IS NOT NULL AND
                 (n.id IS NOT NULL OR c.sequence=(SELECT max(sequence) FROM changes
                    WHERE task_id=t.id AND kind IN ('CaptureTask','RenameTask')))))
             ORDER BY c.sequence LIMIT 32")?;
        Ok(stmt
            .query_map(params![filter, project, after.max(0)], |r| {
                Ok(ProjectEvent {
                    sequence: r.get(0)?,
                    timestamp: r.get(1)?,
                    task_id: r.get(2)?,
                    source_id: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
}
