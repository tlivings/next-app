-- Schema 36 baseline. Keep column order stable for owner replication.

CREATE TABLE task_order (
    task_id TEXT PRIMARY KEY REFERENCES tasks(id),
    all_rank INTEGER NOT NULL,
    next_rank INTEGER NOT NULL
) STRICT;

CREATE TABLE "notes" (
    id TEXT PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE REFERENCES changes(operation_id),
    body TEXT NOT NULL,
    sources TEXT NOT NULL CHECK (json_valid(sources) AND json_type(sources)='array'),
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE corrections (
    operation_id TEXT PRIMARY KEY REFERENCES changes(operation_id),
    note_id TEXT NOT NULL REFERENCES "notes"(id),
    previous_body TEXT NOT NULL
) STRICT;

CREATE TABLE review_activity (
    sequence INTEGER PRIMARY KEY REFERENCES changes(sequence),
    body TEXT
) STRICT;

CREATE TABLE seen (
    task_id TEXT PRIMARY KEY REFERENCES tasks(id),
    through INTEGER NOT NULL REFERENCES review_activity(sequence)
) STRICT;

CREATE TABLE areas (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    operation_id TEXT NOT NULL UNIQUE REFERENCES changes(operation_id)
, assignment TEXT) STRICT;

CREATE TABLE projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    area_id TEXT REFERENCES areas(id),
    operation_id TEXT NOT NULL UNIQUE REFERENCES changes(operation_id)
, completion_id TEXT REFERENCES changes(operation_id), assignment TEXT) STRICT;

CREATE TABLE deleted_areas (
    id TEXT PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE REFERENCES changes(operation_id)
) STRICT;

CREATE TABLE deleted_tasks (
    id TEXT PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE REFERENCES changes(operation_id)
) STRICT;

CREATE TABLE "deleted_notes" (
    id TEXT PRIMARY KEY
) STRICT;

CREATE TABLE reminder_deliveries (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    reminder_version INTEGER NOT NULL,
    notification_id TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
    attempted_ms INTEGER NOT NULL,
    confirmed_ms INTEGER,
    PRIMARY KEY (task_id, reminder_version)
) STRICT;

CREATE TABLE notification_removals (notification_id TEXT PRIMARY KEY) STRICT;

CREATE TABLE inactivity_policy (
    id INTEGER PRIMARY KEY CHECK (id=1),
    revision INTEGER NOT NULL,
    next_days INTEGER CHECK (next_days>0),
    later_days INTEGER CHECK (later_days>0)
) STRICT;

CREATE TABLE task_drops (
    task_id TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
    drop_id TEXT NOT NULL UNIQUE REFERENCES changes(operation_id) DEFERRABLE INITIALLY DEFERRED,
    expires_ms INTEGER,
    disposition TEXT NOT NULL CHECK(disposition IN ('active','next','later','auto')),
    prior_ms INTEGER,
    prior_day TEXT
) STRICT;

CREATE TABLE review_windows (
    scope TEXT PRIMARY KEY,
    area_id TEXT REFERENCES areas(id) ON DELETE CASCADE,
    token TEXT NOT NULL REFERENCES review_receipts(operation_id)
, include_active INTEGER) STRICT;

CREATE TABLE review_queue (
    scope TEXT NOT NULL REFERENCES review_windows(scope) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    decision TEXT REFERENCES review_receipts(operation_id),
    PRIMARY KEY(scope,position),
    UNIQUE(scope,task_id)
) STRICT;

CREATE TABLE search_keys (
    doc INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    id TEXT NOT NULL,
    UNIQUE(kind,id)
) STRICT;

CREATE VIRTUAL TABLE library_fts USING fts5(title,body,author,project_name,area_name,
    tokenize='unicode61 remove_diacritics 2',prefix='2 3');

CREATE TABLE retention_policy (
    id INTEGER PRIMARY KEY CHECK(id=1),
    revision INTEGER NOT NULL,
    days INTEGER CHECK(days>0)
, completed_days INTEGER CHECK(completed_days>0)) STRICT;

CREATE TABLE host (
    id INTEGER PRIMARY KEY CHECK(id=1),
    library TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    name TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    generation TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    epoch INTEGER NOT NULL DEFAULT 1 CHECK(epoch>0),
    role TEXT NOT NULL DEFAULT 'active' CHECK(role IN ('active','replica','frozen','staged','prepared','released')),
    scope TEXT,
    floor INTEGER NOT NULL DEFAULT 0,
    authority_key BLOB,
    transfer TEXT,
    target TEXT
, deletion_pending INTEGER NOT NULL DEFAULT 0) STRICT;

CREATE TABLE grants(id TEXT PRIMARY KEY, public_key BLOB, full_library INTEGER NOT NULL DEFAULT 0) STRICT;

CREATE TABLE actor_grants(device TEXT REFERENCES grants(id) ON DELETE CASCADE, actor TEXT NOT NULL,
    PRIMARY KEY(device,actor)) STRICT;

CREATE TABLE succession(epoch INTEGER PRIMARY KEY, proof BLOB NOT NULL) STRICT;

CREATE TABLE receipts(key TEXT PRIMARY KEY, intent BLOB NOT NULL, decision BLOB) STRICT;

CREATE TABLE feed(pos INTEGER PRIMARY KEY, origin TEXT UNIQUE, body BLOB NOT NULL) STRICT;

CREATE TABLE checkpoint(id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL, state BLOB NOT NULL) STRICT;

CREATE TABLE sync_base(id TEXT PRIMARY KEY, body BLOB NOT NULL) STRICT;

CREATE TABLE sync_intents(key TEXT PRIMARY KEY, ordinal INTEGER NOT NULL, body BLOB NOT NULL) STRICT;

CREATE TABLE sync_queue(key TEXT PRIMARY KEY, ordinal INTEGER NOT NULL, body BLOB NOT NULL) STRICT;

CREATE TABLE move_destinations (
    device TEXT REFERENCES grants(id) ON DELETE CASCADE,
    destination TEXT NOT NULL,
    PRIMARY KEY(device,destination)
) STRICT;

CREATE TABLE project_grants (
    device TEXT NOT NULL REFERENCES grants(id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    project TEXT NOT NULL,
    floor INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(device,project)
) STRICT;

CREATE TABLE owner_grants (
    device TEXT PRIMARY KEY REFERENCES grants(id) ON DELETE CASCADE,
    scope TEXT UNIQUE NOT NULL DEFAULT (lower(hex(randomblob(16))))
) STRICT;

CREATE TABLE owner_changes (
    relation INTEGER NOT NULL,
    identity TEXT NOT NULL,
    position INTEGER NOT NULL,
    body TEXT,
    PRIMARY KEY(relation, identity)
) STRICT;

CREATE TABLE owner_history (
    id INTEGER PRIMARY KEY CHECK(id=1),
    floor INTEGER NOT NULL
) STRICT;

CREATE TABLE owner_exports (
    device TEXT PRIMARY KEY REFERENCES owner_grants(device) ON DELETE CASCADE,
    digest BLOB NOT NULL,
    base INTEGER,
    through INTEGER NOT NULL,
    body BLOB NOT NULL
) STRICT;

CREATE TABLE owner_parts (
    offset INTEGER PRIMARY KEY,
    body TEXT NOT NULL
) STRICT;

CREATE TABLE "changes" (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    operation_id TEXT NOT NULL UNIQUE,
    task_id TEXT REFERENCES tasks(id),
    kind TEXT NOT NULL,
    intent TEXT NOT NULL,
    title TEXT,
    is_next INTEGER,
    revision INTEGER NOT NULL,
    actor TEXT NOT NULL,
    version INTEGER NOT NULL,
    at_ms INTEGER NOT NULL,
    CHECK (kind IN ('AppendNote','CorrectNote','CreateArea','CreateProject','SetProjectArea','CloseProject','RenameArea','DeleteArea','DeleteTask','DeleteNote','Redacted','SetInactivityPolicy','SetDefaultAssignment','RenameProject','ReopenProject','SetRetention','ReorderView') OR (task_id IS NOT NULL AND title IS NOT NULL AND is_next IS NOT NULL))
) STRICT;

CREATE TABLE sort_preferences (
    view TEXT PRIMARY KEY,
    mode TEXT NOT NULL
) STRICT;

CREATE TABLE task_positions (
    task_id TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
    project_rank INTEGER,
    later_rank INTEGER
) STRICT;

CREATE TABLE sidebar_positions (
    project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    rank INTEGER NOT NULL
) STRICT;

CREATE TABLE "tasks" (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    is_next INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    actor TEXT NOT NULL,
    created_ms INTEGER NOT NULL,
    completed_ms INTEGER,
    area_id TEXT REFERENCES areas(id),
    project_id TEXT REFERENCES projects(id),
    reminder_ms INTEGER,
    reminder_version INTEGER NOT NULL DEFAULT 0,
    reminder_day TEXT CHECK (reminder_day IS NULL OR reminder_ms IS NULL),
    maybe_later INTEGER NOT NULL DEFAULT 0
        CHECK (maybe_later IN (0,1) AND (NOT maybe_later OR
            (NOT is_next AND completed_ms IS NULL AND reminder_ms IS NULL AND reminder_day IS NULL))),
    last_activity_ms INTEGER NOT NULL DEFAULT 0,
    activity_sequence INTEGER NOT NULL DEFAULT 0,
    auto_shelved INTEGER NOT NULL DEFAULT 0
        CHECK (auto_shelved IN (0,1) AND (NOT auto_shelved OR maybe_later)),
    assignment TEXT
) STRICT;

CREATE TABLE installing_directory(id INTEGER PRIMARY KEY) STRICT;

CREATE TABLE participants(
    handle TEXT PRIMARY KEY COLLATE NOCASE,
    name TEXT NOT NULL,
    agent INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE assignment_refs(
    kind TEXT NOT NULL,
    source TEXT NOT NULL,
    handle TEXT NOT NULL REFERENCES participants(handle),
    PRIMARY KEY(kind,source)
) STRICT;

CREATE TABLE mentions(
    id TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
    kind TEXT NOT NULL,
    source TEXT NOT NULL,
    handle TEXT NOT NULL COLLATE NOCASE REFERENCES participants(handle),
    offsets TEXT NOT NULL,
    acknowledged INTEGER NOT NULL DEFAULT 0,
    UNIQUE(kind,source,handle)
) STRICT;

CREATE TABLE authors(
    operation_id TEXT PRIMARY KEY REFERENCES changes(operation_id) ON DELETE CASCADE,
    handle TEXT NOT NULL REFERENCES participants(handle)
) STRICT;

CREATE TABLE frozen_names(task_id TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,name TEXT NOT NULL) STRICT;

CREATE TABLE "review_receipts" (
    sequence INTEGER PRIMARY KEY,
    operation_id TEXT NOT NULL UNIQUE,
    intent TEXT NOT NULL,
    task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    choice TEXT NOT NULL CHECK(choice IN ('keep','drop','next','return','undo','prepare')),
    at_ms INTEGER NOT NULL,
    reversed INTEGER NOT NULL DEFAULT 0,
    prior_later INTEGER,
    prior_auto INTEGER,
    prior_activity_ms INTEGER,
    picked_sequence INTEGER
) STRICT;

CREATE TABLE note_filing(
    note_id TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE,
    subject TEXT NOT NULL,
    direct INTEGER NOT NULL CHECK(direct IN (0,1)),
    project_id TEXT REFERENCES projects(id),
    area_id TEXT REFERENCES areas(id) ON DELETE SET NULL,
    title TEXT,
    CHECK(direct=0 OR (project_id IS NOT NULL AND subject=project_id AND title IS NULL AND area_id IS NULL))
) STRICT;

CREATE TABLE adopted_notes(
    note_id TEXT PRIMARY KEY REFERENCES notes(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE reference_tasks(
    task_id TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
    subject TEXT NOT NULL UNIQUE,
    conversion TEXT NOT NULL UNIQUE,
    expected TEXT NOT NULL,
    was_next INTEGER NOT NULL,
    later INTEGER NOT NULL,
    automatic INTEGER NOT NULL,
    assignment TEXT,
    reminder_ms INTEGER,
    reminder_day TEXT
) STRICT;

CREATE UNIQUE INDEX project_completion ON projects(completion_id) WHERE completion_id IS NOT NULL;

CREATE INDEX expiring ON task_drops(expires_ms);

CREATE INDEX sync_admission ON sync_intents(ordinal);

CREATE INDEX sync_dispatch ON sync_queue(ordinal);

CREATE INDEX granted_project ON project_grants(project);

CREATE INDEX owner_since ON owner_changes(position);

CREATE INDEX task_changes ON changes(task_id, kind, sequence);

CREATE INDEX tasks_project ON tasks(project_id);

CREATE INDEX tasks_area ON tasks(area_id);

CREATE INDEX pending_reminders ON tasks(reminder_ms, id) WHERE reminder_ms IS NOT NULL;

CREATE INDEX active_by_attention ON tasks(last_activity_ms,id)
    WHERE completed_ms IS NULL AND maybe_later=0;

CREATE INDEX inbox ON mentions(handle,acknowledged);

CREATE INDEX reviewed_task ON review_receipts(task_id,sequence);

CREATE INDEX completed_expiry ON tasks(completed_ms,id) WHERE completed_ms IS NOT NULL;

CREATE INDEX acknowledged_events ON changes(CAST(intent AS INTEGER)) WHERE kind='AcknowledgeEvent';

CREATE INDEX inactivity_changes ON changes(task_id,revision) WHERE kind='ApplyInactivity';

CREATE INDEX note_corrections ON corrections(note_id,operation_id);

CREATE INDEX note_subject ON note_filing(direct,subject);

CREATE VIEW review_current AS
SELECT w.scope,w.area_id,w.token,q.task_id,t.revision,t.activity_sequence,
       r.task_id AS previous_id,r.choice
FROM review_windows w
JOIN review_receipts r ON r.operation_id=w.token
LEFT JOIN review_queue q ON q.scope=w.scope AND q.position=(
    SELECT min(candidate.position) FROM review_queue candidate
    JOIN task_detail item ON item.id=candidate.task_id
    WHERE candidate.scope=w.scope AND candidate.decision IS NULL
      AND item.completed_ms IS NULL
      AND (w.area_id IS NULL OR item.effective_area_id=w.area_id)
      AND NOT EXISTS (SELECT 1 FROM task_drops WHERE task_id=item.id)
)
LEFT JOIN tasks t ON t.id=q.task_id;

CREATE VIEW sidebar_order AS
SELECT p.id, p.completion_id,
       -row_number() OVER (ORDER BY r.rank DESC,p.name,p.id) AS position
FROM projects p LEFT JOIN sidebar_positions r ON p.id=r.project_id;

CREATE VIEW task_slots AS
SELECT t.id,t.project_id,t.is_next,t.maybe_later,t.created_ms,t.last_activity_ms,o.all_rank,o.next_rank,
       coalesce(p.project_rank,c.sequence,o.all_rank) AS project_rank,
       coalesce(p.later_rank,c.sequence,o.all_rank) AS later_rank,
       coalesce(c.sequence,o.all_rank) AS created
FROM open_tasks t JOIN task_order o ON o.task_id=t.id
LEFT JOIN changes c ON c.task_id=t.id AND c.kind='CaptureTask'
LEFT JOIN task_positions p ON p.task_id=t.id;

CREATE VIEW open_tasks AS SELECT * FROM tasks
WHERE completed_ms IS NULL AND NOT EXISTS (SELECT 1 FROM task_drops WHERE task_id=tasks.id)
AND NOT EXISTS (SELECT 1 FROM reference_tasks WHERE task_id=tasks.id);

CREATE VIEW note_history AS
SELECT e.*,CASE WHEN f.note_id IS NULL THEN c.task_id END AS task_id,c.actor,c.at_ms,c.sequence,c.kind,t.title AS task_title,
    (SELECT handle FROM authors WHERE operation_id=c.operation_id) AS author_handle,
    (SELECT group_concat(handle) FROM mentions WHERE kind='note' AND source=e.id) AS mentioned
FROM notes e JOIN changes c USING(operation_id)
LEFT JOIN note_filing f ON f.note_id=e.id
LEFT JOIN tasks t ON t.id=c.task_id AND f.note_id IS NULL;

CREATE VIEW search_source AS
SELECT 'project' AS kind,p.id,p.name AS title,NULL AS body,NULL AS author,
       p.id AS project_id,p.area_id,NULL AS project_name,a.name AS area_name
FROM projects p LEFT JOIN areas a ON a.id=p.area_id
UNION ALL
SELECT 'task',t.id,t.title,NULL,NULL,t.project_id,coalesce(p.area_id,t.area_id),p.name,a.name
FROM tasks t LEFT JOIN projects p ON p.id=t.project_id
LEFT JOIN areas a ON a.id=coalesce(p.area_id,t.area_id)
WHERE NOT EXISTS (SELECT 1 FROM reference_tasks WHERE task_id=t.id)
UNION ALL
SELECT 'note',n.id,coalesce(n.task_title,f.title,CASE WHEN f.direct THEN p.name END),
       n.body,n.actor,p.id,coalesce(p.area_id,t.area_id,f.area_id),p.name,a.name
FROM note_history n LEFT JOIN tasks t ON t.id=n.task_id
LEFT JOIN note_filing f ON f.note_id=n.id
LEFT JOIN projects p ON p.id=coalesce(t.project_id,f.project_id)
LEFT JOIN areas a ON a.id=coalesce(p.area_id,t.area_id,f.area_id);

CREATE VIEW task_history_detail AS
SELECT t.*,person.handle AS assignee_id,
    (SELECT group_concat(handle) FROM mentions WHERE kind='task' AND source=t.id) AS mentioned,
    coalesce(frozen.name,person.name,nullif(CASE WHEN t.completed_ms IS NULL THEN coalesce(t.assignment,p.assignment,a.assignment) ELSE t.assignment END,'')) AS assigned_to,
    CASE WHEN t.assignment IS NOT NULL THEN 'Task' WHEN t.completed_ms IS NOT NULL THEN NULL WHEN p.assignment IS NOT NULL THEN 'Project'
         WHEN a.assignment IS NOT NULL THEN 'Area' END AS assignment_source,
    coalesce(p.area_id,t.area_id) AS effective_area_id,r.body,
    strftime('%Y-%m-%d %H:%M',t.completed_ms/1000,'unixepoch','localtime') AS completed_local,
    (SELECT COUNT(*) FROM changes c JOIN notes e USING(operation_id) WHERE c.task_id=t.id) AS note_count
FROM tasks t
LEFT JOIN projects p ON p.id=t.project_id
LEFT JOIN areas a ON a.id=coalesce(p.area_id,t.area_id)
LEFT JOIN frozen_names frozen ON frozen.task_id=t.id
LEFT JOIN assignment_refs ref ON (ref.kind,ref.source)=(
    CASE WHEN t.assignment IS NOT NULL OR t.completed_ms IS NOT NULL THEN 'tasks' WHEN p.assignment IS NOT NULL THEN 'projects' ELSE 'areas' END,
    CASE WHEN t.assignment IS NOT NULL OR t.completed_ms IS NOT NULL THEN t.id WHEN p.assignment IS NOT NULL THEN p.id ELSE a.id END)
LEFT JOIN participants person ON person.handle=ref.handle
LEFT JOIN changes done ON t.completed_ms IS NOT NULL AND done.sequence=(
    SELECT max(c.sequence) FROM changes c WHERE c.task_id=t.id AND c.kind='CompleteTask'
)
LEFT JOIN notes r ON r.operation_id=done.operation_id;

CREATE VIEW task_detail AS SELECT * FROM task_history_detail t
WHERE NOT EXISTS (SELECT 1 FROM reference_tasks WHERE task_id=t.id);

CREATE TRIGGER index_document AFTER INSERT ON search_keys BEGIN
    INSERT INTO library_fts(rowid,title,body,author,project_name,area_name)
    SELECT new.doc,title,body,author,project_name,area_name
    FROM search_source WHERE kind=new.kind AND id=new.id;
END;

CREATE TRIGGER forget_document AFTER DELETE ON search_keys BEGIN
    DELETE FROM library_fts WHERE rowid=old.doc;
END;

CREATE TRIGGER index_note AFTER INSERT ON notes BEGIN
    INSERT INTO search_keys(kind,id) VALUES('note',new.id);
END;

CREATE TRIGGER forget_note AFTER DELETE ON notes BEGIN
    DELETE FROM search_keys WHERE kind='note' AND id=old.id;
END;

CREATE TRIGGER index_project AFTER INSERT ON projects BEGIN
    INSERT INTO search_keys(kind,id) VALUES('project',new.id);
END;

CREATE TRIGGER reindex_note AFTER UPDATE OF body ON notes BEGIN
    UPDATE library_fts SET body=new.body
    WHERE rowid=(SELECT doc FROM search_keys WHERE kind='note' AND id=new.id);
END;

CREATE TRIGGER refresh_document AFTER UPDATE ON search_keys BEGIN
    DELETE FROM library_fts WHERE rowid=old.doc;
    INSERT INTO library_fts(rowid,title,body,author,project_name,area_name)
    SELECT new.doc,title,body,author,project_name,area_name
    FROM search_source WHERE kind=new.kind AND id=new.id;
END;

CREATE TRIGGER reindex_project AFTER UPDATE OF name,area_id ON projects BEGIN
    UPDATE search_keys SET id=id WHERE (kind,id) IN (
        SELECT kind,id FROM search_source WHERE project_id=new.id
    );
END;

CREATE TRIGGER reindex_area AFTER UPDATE OF name ON areas BEGIN
    UPDATE search_keys SET id=id WHERE (kind,id) IN (
        SELECT kind,id FROM search_source WHERE area_id=new.id
    );
END;

CREATE TRIGGER refresh_project_grants AFTER UPDATE OF name,area_id,completion_id,assignment ON projects
BEGIN
    UPDATE project_grants SET floor=coalesce((SELECT max(pos) FROM feed),0)+1 WHERE project=new.id;
END;

CREATE TRIGGER refresh_area_grants AFTER UPDATE OF assignment ON areas
BEGIN
    UPDATE project_grants SET floor=coalesce((SELECT max(pos) FROM feed),0)+1
        WHERE project IN (SELECT id FROM projects WHERE area_id=new.id AND assignment IS NULL);
END;

CREATE TRIGGER withdraw_replaced_notification
AFTER UPDATE OF reminder_ms, reminder_version ON tasks
WHEN OLD.reminder_ms IS NOT NULL AND
    (NEW.reminder_ms IS NULL OR OLD.reminder_version != NEW.reminder_version)
BEGIN
    INSERT OR IGNORE INTO notification_removals
    SELECT notification_id FROM reminder_deliveries
    WHERE task_id=OLD.id AND reminder_version=OLD.reminder_version;
END;

CREATE TRIGGER withdraw_deleted_notification BEFORE DELETE ON tasks
BEGIN
    INSERT OR IGNORE INTO notification_removals
    SELECT notification_id FROM reminder_deliveries
    WHERE task_id=OLD.id AND reminder_version=OLD.reminder_version;
END;

CREATE TRIGGER index_task AFTER INSERT ON tasks BEGIN
    INSERT INTO search_keys(kind,id) VALUES('task',new.id);
END;

CREATE TRIGGER forget_task AFTER DELETE ON tasks BEGIN
    DELETE FROM search_keys WHERE kind='task' AND id=old.id;
END;

CREATE TRIGGER reindex_task AFTER UPDATE OF title,area_id,project_id ON tasks BEGIN
    UPDATE search_keys SET id=id WHERE (kind='task' AND id=new.id)
        OR (kind='note' AND id IN (SELECT id FROM note_history WHERE task_id=new.id));
END;

CREATE TRIGGER name_author AFTER INSERT ON changes
WHEN new.actor='local-agent' AND current_agent() IS NOT NULL AND (SELECT role FROM host)='active'
BEGIN
    INSERT INTO authors VALUES(new.operation_id,current_agent());
END;

CREATE TRIGGER redact_author AFTER UPDATE OF kind ON changes WHEN new.kind='Redacted'
BEGIN
    DELETE FROM authors WHERE operation_id=new.operation_id;
END;

CREATE TRIGGER freeze_name AFTER UPDATE OF completed_ms ON tasks WHEN NOT EXISTS(SELECT 1 FROM installing_directory) AND old.completed_ms IS NULL AND new.completed_ms IS NOT NULL
BEGIN
    INSERT INTO frozen_names SELECT id,assigned_to FROM task_detail WHERE id=new.id AND assigned_to IS NOT NULL;
END;

CREATE TRIGGER hide_reference AFTER INSERT ON reference_tasks BEGIN
    UPDATE search_keys SET id=id WHERE kind='task' AND id=new.task_id;
END;

CREATE TRIGGER show_task AFTER DELETE ON reference_tasks BEGIN
    UPDATE search_keys SET id=id WHERE kind='task' AND id=old.task_id;
END;

CREATE TRIGGER index_filing AFTER INSERT ON note_filing BEGIN
    UPDATE search_keys SET id=id WHERE kind='note' AND id=new.note_id;
END;

CREATE TRIGGER update_filing AFTER UPDATE ON note_filing BEGIN
    UPDATE search_keys SET id=id WHERE kind='note' AND id=new.note_id;
END;

CREATE TRIGGER forget_filing AFTER DELETE ON note_filing BEGIN
    UPDATE search_keys SET id=id WHERE kind='note' AND id=old.note_id;
END;

INSERT INTO host(id) VALUES(1);
INSERT INTO retention_policy(id,revision) VALUES(1,0);
INSERT INTO owner_history(id,floor) VALUES(1,0);
PRAGMA user_version=36;
