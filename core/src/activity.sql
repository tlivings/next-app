SELECT c.task_id,c.sequence,c.actor,c.at_ms,c.kind,coalesce(c.is_next,0) AS next,
       strftime('%Y-%m-%d %H:%M',c.at_ms/1000,'unixepoch','localtime') AS stamp,
       t.title,p.name AS project,a.name AS area,a.id AS area_id,
       d.task_id IS NOT NULL AS dropped,t.maybe_later,
       r.sequence IS NOT NULL AND d.task_id IS NULL AND c.sequence>coalesce(s.through,0)
       AND c.sequence NOT IN (
           SELECT CAST(intent AS INTEGER) FROM changes WHERE kind='AcknowledgeEvent'
       ) AS unseen,
       CASE WHEN c.kind IN ('RenameTask','CaptureTask') THEN c.title
            ELSE coalesce(r.body,
               (SELECT h.previous_body FROM corrections h JOIN changes x USING(operation_id)
                WHERE h.note_id=n.id AND x.sequence>c.sequence ORDER BY x.sequence LIMIT 1),n.body)
       END AS body,
       k.previous_body,
       CASE WHEN c.kind='RenameTask' THEN
         (SELECT x.title FROM changes x WHERE x.task_id=t.id AND x.sequence<c.sequence
          AND x.title IS NOT NULL ORDER BY x.sequence DESC LIMIT 1)
       END AS old_title,
       CASE WHEN c.kind='SetReminder' THEN
         (SELECT CASE WHEN x.kind IN ('SetReminder','CaptureTask') THEN x.intent END
          FROM changes x WHERE x.task_id=t.id
          AND x.kind IN ('SetReminder','CaptureTask','AcknowledgeReminder','DropTask','SetMaybeLater')
          AND x.sequence<c.sequence ORDER BY x.sequence DESC LIMIT 1)
       END AS last_reminder,
       c.intent
FROM {source}
JOIN tasks t ON t.id=c.task_id
LEFT JOIN reference_tasks ref ON ref.task_id=t.id
LEFT JOIN note_filing filing ON filing.note_id=(
    SELECT note_id FROM note_filing WHERE direct=0 AND subject=ref.subject LIMIT 1)
LEFT JOIN projects p ON p.id=coalesce(t.project_id,filing.project_id)
LEFT JOIN areas a ON a.id=coalesce(p.area_id,t.area_id,filing.area_id)
LEFT JOIN seen s ON s.task_id=t.id
LEFT JOIN task_drops d ON d.task_id=t.id
LEFT JOIN corrections k ON k.operation_id=c.operation_id
LEFT JOIN notes n ON n.id=k.note_id OR n.operation_id=c.operation_id
WHERE (?1 IS NULL OR a.id=?1) AND (?2 IS NULL OR t.id=?2)
  AND (?3=0 OR unseen) AND (?4 IS NULL OR t.project_id=?4)
  AND (r.sequence IS NOT NULL OR c.kind IN ('AppendNote','CorrectNote','ConvertToNote','ConvertToTask','UndoConversion')
       OR (c.kind IN ('CaptureTask','SetAssignment','RenameTask','SetNext','CompleteTask','ReopenTask','PutBack','SetReminder',
                      'AcknowledgeReminder','MoveTask','SetTaskArea','SetMaybeLater','ApplyInactivity','DropTask','RestoreTask')
           AND c.revision>coalesce((SELECT x.revision FROM changes x
             WHERE x.task_id=t.id AND x.sequence<c.sequence AND x.title IS NOT NULL
             ORDER BY x.sequence DESC LIMIT 1),0)))
  AND c.kind!='Redacted'
ORDER BY c.sequence DESC
