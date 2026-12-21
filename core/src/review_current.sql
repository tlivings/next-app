, windows AS MATERIALIZED (
    SELECT w.*,
        EXISTS(SELECT 1 FROM eligible e
            WHERE (w.area_id IS NULL OR e.effective_area_id=w.area_id)
              AND (e.rediscover OR NOT EXISTS(
                SELECT 1 FROM task_detail n WHERE n.is_next
                  AND (w.area_id IS NULL OR n.effective_area_id=w.area_id)
              ))) AS available
    FROM review_windows w WHERE (?2 IS NULL OR w.scope=?2)
)
SELECT w.area_id,w.token,w.include_active,w.available,r.task_id AS previous_id,r.choice,
       q.task_id,q.decision,e.revision,e.activity_sequence,
       CASE WHEN e.id IS NOT NULL AND t.maybe_later THEN (
           SELECT CASE WHEN (c.kind='SetMaybeLater' AND c.intent LIKE '%:true')
                         OR (c.kind='ApplyInactivity' AND c.intent LIKE '%"Shelve"]')
                       THEN c.at_ms END
           FROM changes c WHERE c.task_id=t.id
             AND c.kind NOT IN ('AppendNote','CorrectNote','RenameTask','SetAssignment','MoveTask','SetTaskArea')
           ORDER BY c.sequence DESC LIMIT 1
       ) END AS later_since_ms,
       (p.choice='next' AND t.is_next AND t.revision=q.revision
          AND t.activity_sequence=p.picked_sequence AND t.completed_ms IS NULL
          AND (w.area_id IS NULL OR t.effective_area_id=w.area_id)) AS can_return
FROM windows w
JOIN review_receipts r ON r.operation_id=w.token
LEFT JOIN review_queue q ON q.scope=w.scope
LEFT JOIN task_detail t ON t.id=q.task_id
LEFT JOIN review_receipts p ON p.operation_id=q.decision
LEFT JOIN eligible e ON e.id=q.task_id AND q.decision IS NULL
    AND (w.area_id IS NULL OR e.effective_area_id=w.area_id)
    AND (w.include_active OR e.rediscover)
ORDER BY w.scope,q.position
