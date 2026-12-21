WITH eligible AS (
    SELECT t.id,t.revision,t.activity_sequence,t.effective_area_id,t.last_activity_ms,t.created_ms,
           (t.maybe_later OR t.last_activity_ms<=?1) AS rediscover
    FROM task_detail t
    WHERE t.completed_ms IS NULL AND t.is_next=0
      AND t.reminder_ms IS NULL AND t.reminder_day IS NULL
      AND NOT EXISTS (SELECT 1 FROM task_drops WHERE task_id=t.id)
      AND NOT EXISTS (SELECT 1 FROM projects WHERE id=t.project_id AND completion_id IS NOT NULL)
)
