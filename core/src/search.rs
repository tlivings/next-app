use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKind {
    Project,
    Task,
    Note,
    Activity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SearchGroup {
    Projects,
    Tasks,
    Notes,
    Completed,
    Activity,
}

impl SearchGroup {
    fn name(self) -> &'static str {
        match self {
            Self::Projects => "project",
            Self::Tasks => "task",
            Self::Notes => "note",
            Self::Activity => "activity",
            Self::Completed => "completed",
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct SearchHit {
    pub event: Option<Activity>,
    pub id: String,
    pub kind: SearchKind,
    pub group: SearchGroup,
    pub title: Option<String>,
    pub excerpt: Option<String>,
    pub author: Option<String>,
    pub project: Option<String>,
    pub area: Option<String>,
    pub area_id: Option<String>,
    pub day: Option<String>,
    pub next: bool,
    pub later: bool,
    pub dropped: bool,
}

#[derive(Default, Debug, PartialEq)]
pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub more: bool,
}

fn hit(row: &rusqlite::Row<'_>) -> rusqlite::Result<SearchHit> {
    let (kind, group) = match row.get::<_, String>("kind")?.as_str() {
        "project" => (SearchKind::Project, SearchGroup::Projects),
        "task" => (SearchKind::Task, SearchGroup::Tasks),
        _ => (SearchKind::Note, SearchGroup::Notes),
    };
    let group = if row.get::<_, String>("section")? == "completed" {
        SearchGroup::Completed
    } else {
        group
    };
    Ok(SearchHit {
        event: None,
        id: row.get("id")?,
        kind,
        group,
        title: row.get("title")?,
        excerpt: row.get("excerpt")?,
        author: row.get("author")?,
        project: row.get("project_name")?,
        area: row.get("area_name")?,
        area_id: row.get("area_id")?,
        day: row.get("day")?,
        next: row.get("is_next")?,
        later: row.get("maybe_later")?,
        dropped: row.get("dropped")?,
    })
}

impl Library {
    pub fn search(
        &self,
        access: Access,
        query: &str,
        area: Option<&str>,
        group: Option<SearchGroup>,
        limit: usize,
    ) -> Result<SearchPage> {
        if group == Some(SearchGroup::Activity) {
            return self.activity(access, query, area, None, limit);
        }
        let scope = access.read_scope()?;
        let query = query.trim();
        let mut words = query.split_whitespace();
        let first = words.next().unwrap_or_default();
        if let Some((relation, handle)) = first.split_once('@')
            && matches!(relation, "" | "assigned:" | "mentions:" | "by:")
            && !handle.is_empty()
        {
            let mut unread = false;
            let text = words
                .filter(|w| {
                    if *w == "is:unread" {
                        unread = true;
                        false
                    } else {
                        true
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            let mut stmt = self
                .0
                .prepare_cached(include_str!("participant_search.sql"))?;
            let mut hits = stmt
                .query_map(
                    params![
                        handle.to_lowercase(),
                        scope,
                        area,
                        group.map(SearchGroup::name),
                        relation.trim_end_matches(':'),
                        limit.saturating_add(1),
                        unread,
                        text
                    ],
                    hit,
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let more = hits.len() > limit;
            hits.truncate(limit);
            return Ok(SearchPage { hits, more });
        }
        let tokens = query
            .split_whitespace()
            .filter(|s| s.chars().any(char::is_alphanumeric))
            .map(|s| format!("\"{}\"*", s.replace('"', "\"\"")))
            .collect::<Vec<_>>();
        if tokens.is_empty() {
            return Ok(SearchPage::default());
        }
        let count = i64::try_from(limit)
            .ok()
            .and_then(|n| n.checked_add(1))
            .ok_or(Error::Invalid)?;
        let mut stmt = self.0.prepare_cached(include_str!("search.sql"))?;
        let mut hits = stmt
            .query_map(
                params![
                    tokens.join(" AND "),
                    scope,
                    area,
                    group.map(SearchGroup::name),
                    query,
                    count
                ],
                hit,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let more = hits.len() > limit;
        hits.truncate(limit);
        Ok(SearchPage { hits, more })
    }
}
