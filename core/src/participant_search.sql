WITH associated AS (
    SELECT s.kind,s.id,s.title,substr(s.body,1,240) AS excerpt,coalesce(a.handle,s.author) AS author,
        s.project_name,s.area_name,s.area_id,coalesce(t.is_next,0) AS is_next,
        coalesce(t.maybe_later,0) AS maybe_later,d.task_id IS NOT NULL AS dropped,
        date(coalesce(n.at_ms,t.completed_ms)/1000,'unixepoch','localtime') AS day,
        CASE WHEN s.kind='task' AND t.completed_ms IS NOT NULL THEN 'completed' ELSE s.kind END AS section,
        coalesce(n.at_ms,t.created_ms) AS stamp
    FROM search_source s
    LEFT JOIN note_history n ON s.kind='note' AND n.id=s.id
    LEFT JOIN task_detail t ON t.id=CASE s.kind WHEN 'task' THEN s.id ELSE n.task_id END
    LEFT JOIN task_drops d ON d.task_id=t.id
    LEFT JOIN changes c ON c.task_id=t.id AND c.kind='CaptureTask'
    LEFT JOIN authors a ON a.operation_id=coalesce(n.operation_id,c.operation_id)
    LEFT JOIN mentions m ON m.kind=s.kind AND m.source=s.id AND m.handle=?1
    WHERE (?2 IS NULL OR (s.project_id=?2 AND (s.kind!='note' OR n.task_id IS NOT NULL))) AND (?3 IS NULL OR s.area_id=?3)
      AND ((?5 IN ('','assigned') AND s.kind='task' AND t.assignee_id=?1)
        OR (?5 IN ('','mentions') AND m.id IS NOT NULL)
        OR (?5 IN ('','by') AND a.handle=?1))
      AND (NOT ?7 OR (m.acknowledged=0 AND (?2 IS NULL OR m.handle=current_agent())))
      AND (?8='' OR instr(lower(coalesce(s.body,s.title)),lower(?8))>0)
)
SELECT * FROM associated WHERE ?4 IS NULL OR section=?4 ORDER BY dropped,stamp DESC,kind,id LIMIT ?6
