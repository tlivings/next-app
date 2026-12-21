use super::*;
use rusqlite::Transaction;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Placement {
    Before,
    After,
}

impl List {
    pub(crate) fn rank(self) -> Result<&'static str> {
        match self {
            Self::All => Ok("all_rank"),
            Self::Next => Ok("next_rank"),
            Self::Dropped | Self::History | Self::Reminders | Self::MaybeLater => {
                Err(Error::Invalid)
            }
        }
    }
}

pub(crate) fn plan(
    slots: &[(String, i64)],
    source: &str,
    anchor: &str,
    side: Placement,
) -> Result<Vec<(String, i64)>> {
    let ids = slots.iter().map(|(id, _)| id.as_str()).collect();
    arrange(slots, ids, vec![source], anchor, side)
}

pub(crate) fn arrange<'a>(
    slots: &[(String, i64)],
    mut ids: Vec<&'a str>,
    sources: Vec<&'a str>,
    anchor: &str,
    side: Placement,
) -> Result<Vec<(String, i64)>> {
    let moving: std::collections::HashSet<_> = sources.iter().copied().collect();
    if moving.is_empty() || moving.len() != sources.len() || moving.contains(anchor) {
        return Err(Error::Invalid);
    }
    ids.retain(|id| !moving.contains(id));
    if ids.len() + sources.len() != slots.len() {
        return Err(Error::Stale);
    }
    let target = ids
        .iter()
        .position(|id| *id == anchor)
        .ok_or(Error::Stale)?;
    let at = target + usize::from(side == Placement::After);
    ids.splice(at..at, sources);
    Ok(ids
        .into_iter()
        .zip(slots)
        .filter(|(new, (old, _))| new != old)
        .map(|(new, (_, rank))| (new.to_owned(), *rank))
        .collect())
}

pub(super) fn reorder(
    tx: &Transaction<'_>,
    list: List,
    source: &str,
    anchor: &str,
    side: Placement,
    project: Option<&str>,
) -> Result<bool> {
    let rank = list.rank()?;
    let mut query = tx.prepare(&format!(
        "SELECT task_id,{rank} FROM task_order JOIN open_tasks ON task_id=id
         WHERE NOT maybe_later AND (NOT ?1 OR is_next) AND (?2 IS NULL OR project_id=?2) ORDER BY {rank} DESC,task_id"
    ))?;
    let slots = query
        .query_map(params![list == List::Next, project], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let moves = plan(&slots, source, anchor, side)?;
    let mut update = tx.prepare(&format!("UPDATE task_order SET {rank}=? WHERE task_id=?"))?;
    for (id, value) in &moves {
        update.execute(params![value, id])?;
    }
    Ok(!moves.is_empty())
}
