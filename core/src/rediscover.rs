use super::*;

const WINDOW: usize = 12;
const CURRENT: &str = concat!(
    include_str!("review_eligible.sql"),
    include_str!("review_current.sql")
);
const CANDIDATES: &str = concat!(
    include_str!("review_eligible.sql"),
    include_str!("review_candidates.sql")
);

pub(super) fn scoped_window(
    db: &Connection,
    scope: &str,
    now: i64,
) -> Result<Option<ReviewWindow>> {
    Ok(windows(db, Some(scope), now)?.pop())
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReviewItem {
    pub token: String,
    pub task_id: String,
    pub revision: i64,
    pub activity_sequence: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ReviewDecision {
    Keep,
    Drop,
    SendToNext,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewUndo {
    pub operation_id: String,
    pub task_id: String,
    pub decision: ReviewDecision,
}

#[derive(Debug, PartialEq)]
pub struct ReviewWindow {
    pub later_since_ms: std::collections::BTreeMap<String, i64>,
    pub area: Option<String>,
    pub available: bool,
    pub current: Option<ReviewItem>,
    pub items: Vec<ReviewItem>,
    pub picks: Vec<ReviewUndo>,
    pub include_active: bool,
    pub undo: Option<ReviewUndo>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ReviewCommand {
    PrepareRediscover,
    DecideReviewItem(ReviewItem, ReviewDecision),
    UndoReviewDecision(String),
    ReturnReviewPick(String),
}

enum ReviewEffect {
    Prepare,
    Record(ReviewItem, Option<Edit>),
    Reverse(ReviewUndo),
}

impl ReviewCommand {
    fn decide(self, state: Option<ReviewWindow>) -> Result<ReviewEffect> {
        match self {
            Self::PrepareRediscover if state.as_ref().is_none_or(|s| s.current.is_none()) => {
                Ok(ReviewEffect::Prepare)
            }
            Self::DecideReviewItem(item, decision)
                if state.as_ref().is_some_and(|s| s.items.contains(&item)) =>
            {
                let edit = match decision {
                    ReviewDecision::Keep => None,
                    ReviewDecision::Drop => Some(Edit::DropTask {
                        revision: item.revision,
                    }),
                    ReviewDecision::SendToNext => Some(Edit::SetNext(true)),
                };
                Ok(ReviewEffect::Record(item, edit))
            }
            Self::ReturnReviewPick(token) => state
                .and_then(|w| w.picks.into_iter().find(|p| p.operation_id == token))
                .map(ReviewEffect::Reverse)
                .ok_or(Error::Stale),
            Self::UndoReviewDecision(token) => state
                .and_then(|w| w.undo)
                .filter(|u| u.operation_id == token)
                .map(ReviewEffect::Reverse)
                .ok_or(Error::Stale),
            _ => Err(Error::Stale),
        }
    }
}

impl ReviewWindow {
    pub fn decision_offer(
        &self,
        item: &ReviewItem,
        decision: ReviewDecision,
    ) -> Option<ReviewCommand> {
        self.items
            .contains(item)
            .then(|| ReviewCommand::DecideReviewItem(item.clone(), decision))
    }

    pub fn undo_offer(&self) -> Option<ReviewCommand> {
        self.undo
            .as_ref()
            .map(|u| ReviewCommand::UndoReviewDecision(u.operation_id.clone()))
    }

    pub fn return_offer(&self, pick: &ReviewUndo) -> Option<ReviewCommand> {
        self.picks
            .contains(pick)
            .then(|| ReviewCommand::ReturnReviewPick(pick.operation_id.clone()))
    }

    pub fn needs_preparation(window: Option<&Self>, next_empty: bool) -> bool {
        window.is_none_or(|w| {
            next_empty && !w.include_active && w.items.is_empty() && w.available && w.undo.is_none()
        })
    }
}

fn window(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReviewWindow> {
    let token: String = row.get("token")?;
    let decision = match row.get::<_, String>("choice")?.as_str() {
        "keep" => Some(ReviewDecision::Keep),
        "drop" => Some(ReviewDecision::Drop),
        "next" => Some(ReviewDecision::SendToNext),
        _ => None,
    };
    let undo = decision
        .zip(row.get("previous_id")?)
        .map(|(decision, task_id)| ReviewUndo {
            operation_id: token,
            task_id,
            decision,
        });
    Ok(ReviewWindow {
        later_since_ms: Default::default(),
        available: row.get("available")?,
        area: row.get("area_id")?,
        current: None,
        items: vec![],
        picks: vec![],
        include_active: row
            .get::<_, Option<bool>>("include_active")?
            .unwrap_or(false),
        undo,
    })
}

fn windows(db: &Connection, scope: Option<&str>, now: i64) -> Result<Vec<ReviewWindow>> {
    let mut query = db.prepare(CURRENT)?;
    let mut rows = query.query(params![inactivity::review_cutoff(db, now)?, scope])?;
    let mut result: Vec<ReviewWindow> = Vec::new();
    while let Some(row) = rows.next()? {
        let area: Option<String> = row.get("area_id")?;
        if result.last().is_none_or(|w| w.area != area) {
            result.push(window(row)?);
        }
        let w = result.last_mut().unwrap();
        if let Some(revision) = row.get("revision")? {
            let item = ReviewItem {
                token: row.get("token")?,
                task_id: row.get("task_id")?,
                revision,
                activity_sequence: row.get("activity_sequence")?,
            };
            if let Some(since) = row.get("later_since_ms")? {
                w.later_since_ms.insert(item.task_id.clone(), since);
            }
            w.items.push(item);
        } else if row.get::<_, Option<bool>>("can_return")? == Some(true) {
            w.picks.push(ReviewUndo {
                operation_id: row.get("decision")?,
                task_id: row.get("task_id")?,
                decision: ReviewDecision::SendToNext,
            });
        }
    }
    for window in &mut result {
        window.current = window.items.first().cloned();
    }
    Ok(result)
}

impl LibraryWrite {
    pub fn review(
        area: Option<String>,
        op: String,
        command: ReviewCommand,
        mut draw: impl FnMut() -> u64,
    ) -> Self {
        let draws = if matches!(command, ReviewCommand::PrepareRediscover) {
            (0..WINDOW / 2).map(|_| draw()).collect()
        } else {
            vec![]
        };
        Self::Review {
            area,
            op,
            command,
            draws,
        }
    }
}

impl Library {
    /// Includes the whole-library scope (None) and each area that could start a review,
    /// even when its first window has never been prepared.
    pub fn available_review_scopes(&self, access: Access, now: i64) -> Result<Vec<Option<String>>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        let mut query = self.0.prepare(concat!(
            include_str!("review_eligible.sql"),
            ", occupied AS (SELECT DISTINCT effective_area_id FROM task_detail WHERE is_next)
             SELECT NULL WHERE EXISTS (
                 SELECT 1 FROM eligible WHERE rediscover OR NOT EXISTS (SELECT 1 FROM occupied)
             )
             UNION ALL
             SELECT DISTINCT e.effective_area_id FROM eligible e
             WHERE e.effective_area_id IS NOT NULL AND (e.rediscover OR NOT EXISTS (
                 SELECT 1 FROM occupied n WHERE n.effective_area_id=e.effective_area_id
             ))"
        ))?;
        let cutoff = inactivity::review_cutoff(&self.0, now)?;
        Ok(query.query_map([cutoff], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn rediscover(&self, access: Access, now: i64) -> Result<Vec<ReviewWindow>> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        windows(&self.0, None, now)
    }

    pub fn review(
        &mut self,
        access: Access,
        area: Option<&str>,
        op: &str,
        command: ReviewCommand,
        now: i64,
        draw: impl FnMut() -> u64,
    ) -> Result<i64> {
        let write = LibraryWrite::review(area.map(str::to_owned), op.into(), command, draw);
        self.owner_change(access, write, now)
    }
    pub(crate) fn apply_review(
        tx: &rusqlite::Transaction,
        access: Access,
        area: Option<&str>,
        op: &str,
        command: ReviewCommand,
        now: i64,
        draw: impl FnMut() -> u64,
    ) -> Result<i64> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        if op.trim().is_empty() || area == Some("") {
            return Err(Error::Invalid);
        }
        let scope = area.unwrap_or("");
        let (choice, task, expected) = match &command {
            ReviewCommand::PrepareRediscover => ("prepare", None, None),
            ReviewCommand::DecideReviewItem(item, decision) => (
                match decision {
                    ReviewDecision::Keep => "keep",
                    ReviewDecision::Drop => "drop",
                    ReviewDecision::SendToNext => "next",
                },
                Some(item.task_id.as_str()),
                Some((&item.token, item.revision, item.activity_sequence)),
            ),
            ReviewCommand::UndoReviewDecision(token) => ("undo", None, Some((token, 0, 0))),
            ReviewCommand::ReturnReviewPick(token) => ("return", None, Some((token, 0, 0))),
        };
        let intent = serde_json::to_string(&(scope, choice, task, expected)).unwrap();

        let previous = tx
            .query_row(
                "SELECT sequence,intent=? FROM review_receipts WHERE operation_id=?",
                params![intent, op],
                |r| Ok((r.get(0)?, r.get::<_, bool>(1)?)),
            )
            .optional()?;
        if let Some((seq, same)) = previous {
            return if same {
                Ok(seq)
            } else {
                Err(Error::OperationConflict)
            };
        }
        let effect = command.decide(scoped_window(tx, scope, now)?)?;
        let seq = tx.query_row(
            "INSERT INTO review_receipts(operation_id,intent,choice,at_ms)
                 VALUES(?,?,?,?) RETURNING sequence",
            params![op, intent, choice, now],
            |r| r.get(0),
        )?;
        match effect {
            ReviewEffect::Prepare => prepare(tx, area, op, now, draw)?,
            ReviewEffect::Record(item, edit) => record_decision(tx, scope, op, item, edit, now)?,
            ReviewEffect::Reverse(pick) => reverse(tx, scope, op, pick, now)?,
        }
        tx.execute(
            "UPDATE review_windows SET token=? WHERE scope=?",
            params![op, scope],
        )?;
        Ok(seq)
    }
}

fn record_decision(
    tx: &rusqlite::Transaction,
    scope: &str,
    op: &str,
    item: ReviewItem,
    edit: Option<Edit>,
    now: i64,
) -> Result<()> {
    if let Some(edit) = edit {
        let picked = matches!(edit, Edit::SetNext(true));
        if picked {
            tx.execute("UPDATE review_receipts SET (prior_later,prior_auto,prior_activity_ms)=
                (SELECT maybe_later,auto_shelved,last_activity_ms FROM tasks WHERE id=?) WHERE operation_id=?",
                params![item.task_id,op])?;
        }
        let change = Library::update_one(
            tx,
            Access::Owner,
            Update {
                operation_id: op.into(),
                task_id: item.task_id.clone(),
                edit,
            },
            now,
        )?;
        if picked {
            tx.execute(
                "UPDATE review_receipts SET picked_sequence=? WHERE operation_id=?",
                params![change.sequence, op],
            )?;
        }
    }
    tx.execute(
        "UPDATE review_queue SET decision=?1,revision=(SELECT revision FROM tasks WHERE id=?2)
         WHERE scope=?3 AND task_id=?2",
        params![op, item.task_id, scope],
    )?;
    tx.execute(
        "UPDATE review_receipts SET task_id=? WHERE operation_id=?",
        params![item.task_id, op],
    )?;
    Ok(())
}

fn prepare(
    tx: &rusqlite::Transaction,
    area: Option<&str>,
    op: &str,
    now: i64,
    mut draw: impl FnMut() -> u64,
) -> Result<()> {
    let scope = area.unwrap_or("");
    let include_active = !tx
        .prepare(
            "SELECT 1 FROM task_detail WHERE is_next AND (?1 IS NULL OR effective_area_id=?1)",
        )?
        .exists([area])?;
    let mut query = tx.prepare(CANDIDATES)?;
    let mut tasks = query
        .query_map(
            params![inactivity::review_cutoff(tx, now)?, area, include_active],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    choose_window(&mut tasks, &mut draw);
    tx.execute("DELETE FROM review_windows WHERE scope=?", [scope])?;
    tx.execute(
        "INSERT INTO review_windows(scope,area_id,token,include_active) VALUES(?,?,?,?)",
        params![scope, area, op, include_active],
    )?;
    let mut insert =
        tx.prepare("INSERT INTO review_queue(scope,position,task_id,revision) VALUES(?,?,?,?)")?;
    for (index, (id, revision, _)) in tasks.into_iter().enumerate() {
        insert.execute(params![scope, index, id, revision])?;
    }
    Ok(())
}

fn choose_window(tasks: &mut Vec<(String, i64, i64)>, mut draw: impl FnMut() -> u64) {
    for index in (1..WINDOW.min(tasks.len())).step_by(2) {
        let count = tasks[index..]
            .iter()
            .take_while(|t| t.2 == tasks[index].2)
            .count();
        tasks.swap(index, index + draw() as usize % count);
    }
    tasks.truncate(WINDOW);
}

fn reverse(
    tx: &rusqlite::Transaction,
    scope: &str,
    op: &str,
    undo: ReviewUndo,
    now: i64,
) -> Result<()> {
    let id = &undo.task_id;
    let valid = tx
        .prepare(
            "SELECT 1 FROM review_queue q JOIN task_detail t ON q.task_id=t.id
        WHERE q.scope=?1 AND q.decision=?2 AND t.revision=q.revision AND t.completed_ms IS NULL
        AND (?1='' OR t.effective_area_id=?1)
        AND NOT EXISTS(SELECT 1 FROM projects WHERE id=t.project_id AND completion_id IS NOT NULL)",
        )?
        .exists(params![scope, undo.operation_id])?;
    if !valid {
        return Err(Error::Stale);
    }
    if undo.decision == ReviewDecision::SendToNext {
        return_pick(tx, op, &undo, now)?;
    }
    if undo.decision == ReviewDecision::Drop {
        let prior: String = tx
            .query_row(
                "SELECT disposition FROM task_drops WHERE task_id=? AND drop_id=?",
                params![id, undo.operation_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Stale)?;
        Library::update_one(
            tx,
            Access::Owner,
            Update {
                operation_id: op.into(),
                task_id: id.clone(),
                edit: Edit::RestoreTask {
                    drop_id: undo.operation_id.clone(),
                    make_next: prior == "next",
                },
            },
            now,
        )?;
        if matches!(prior.as_str(), "later" | "auto") {
            tx.execute(
                "UPDATE tasks SET maybe_later=1,auto_shelved=? WHERE id=?",
                params![prior == "auto", id],
            )?;
        }
    }
    tx.execute(
        "UPDATE review_receipts SET reversed=1 WHERE operation_id=?",
        [&undo.operation_id],
    )?;
    tx.execute(
        "UPDATE review_queue SET decision=NULL WHERE scope=? AND decision=?",
        params![scope, undo.operation_id],
    )?;
    Ok(())
}

fn return_pick(tx: &rusqlite::Transaction, op: &str, pick: &ReviewUndo, now: i64) -> Result<()> {
    let (later, auto, activity, revision): (bool, bool, i64, i64) = tx
        .query_row(
            "SELECT prior_later,prior_auto,prior_activity_ms,t.revision
         FROM review_receipts r JOIN tasks t ON t.id=r.task_id
         WHERE r.operation_id=? AND t.is_next AND t.activity_sequence=r.picked_sequence",
            [&pick.operation_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?
        .ok_or(Error::Stale)?;
    let edit = if later {
        Edit::SetMaybeLater {
            revision,
            later: true,
        }
    } else {
        Edit::SetNext(false)
    };
    Library::update_one(
        tx,
        Access::Owner,
        Update {
            operation_id: op.into(),
            task_id: pick.task_id.clone(),
            edit,
        },
        now,
    )?;
    tx.execute(
        "UPDATE tasks SET auto_shelved=?,last_activity_ms=? WHERE id=?",
        params![auto, activity, pick.task_id],
    )?;
    Ok(())
}
