WITH hits AS (
    SELECT k.kind,k.id,f.title,f.author,f.project_name,f.area_name,
           coalesce(p.area_id,t.area_id,nf.area_id) AS area_id,
           coalesce(t.is_next,0) AS is_next,coalesce(t.maybe_later,0) AS maybe_later,
           d.task_id IS NOT NULL AS dropped,
           k.doc,
           coalesce(n.at_ms,t.completed_ms,done.at_ms) AS stamp,
           CASE WHEN k.kind='note' THEN 'note'
                WHEN t.completed_ms IS NOT NULL OR done.at_ms IS NOT NULL THEN 'completed'
                ELSE k.kind END AS section,
           bm25(library_fts,8,3,1,1,1) AS score
    FROM library_fts f JOIN search_keys k ON k.doc=f.rowid
    LEFT JOIN notes e ON k.kind='note' AND e.id=k.id
    LEFT JOIN changes n ON n.operation_id=e.operation_id
    LEFT JOIN tasks t ON t.id=CASE k.kind WHEN 'task' THEN k.id ELSE n.task_id END
    LEFT JOIN note_filing nf ON nf.note_id=e.id
    LEFT JOIN projects p ON p.id=CASE k.kind WHEN 'project' THEN k.id ELSE coalesce(t.project_id,nf.project_id) END
    LEFT JOIN changes done ON k.kind='project' AND done.operation_id=p.completion_id
    LEFT JOIN task_drops d ON d.task_id=t.id
    WHERE library_fts MATCH ?1 AND (?2 IS NULL OR (p.id=?2 AND nf.note_id IS NULL))
      AND (?3 IS NULL OR coalesce(p.area_id,t.area_id,nf.area_id)=?3)
), ranked AS MATERIALIZED (
SELECT * FROM hits WHERE ?4 IS NULL OR section=?4
ORDER BY dropped,CASE WHEN kind='note' THEN 2 WHEN title=?5 COLLATE NOCASE THEN 0
    WHEN instr(lower(title),lower(?5))>0 THEN 1 ELSE 3 END,
    section='completed' OR maybe_later,score,stamp DESC,kind,id
LIMIT ?6
)
SELECT *,date(stamp/1000,'unixepoch','localtime') AS day,
       CASE WHEN kind='note' THEN (
           SELECT snippet(library_fts,1,'','','…',16)
           FROM library_fts WHERE rowid=ranked.doc AND library_fts MATCH ?1
       ) END AS excerpt
FROM ranked
