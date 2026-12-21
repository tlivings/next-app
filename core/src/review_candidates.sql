SELECT t.id,t.revision,coalesce(max(r.sequence),0) AS last_review
FROM eligible t
LEFT JOIN review_receipts r ON r.task_id=t.id AND r.reversed=0
WHERE (?2 IS NULL OR t.effective_area_id=?2) AND (t.rediscover OR ?3)
GROUP BY t.id
ORDER BY last_review,t.last_activity_ms,t.created_ms,t.id
