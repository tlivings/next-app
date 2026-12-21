use super::*;
use owner::{OwnerSnapshot, TABLES};
use rusqlite::Transaction;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Debug)]
pub(super) struct Record(pub usize, pub String, pub Option<String>);

fn key_columns(index: usize) -> usize {
    if matches!(TABLES[index].0, "review_queue" | "assignment_refs") {
        2
    } else {
        1
    }
}

fn object(fields: &[&str], source: &str) -> String {
    let pairs = fields
        .iter()
        .map(|c| format!("'{c}',{source}{c}"))
        .collect::<Vec<_>>();
    format!("json_object('_v',1,{})", pairs.join(","))
}

pub(super) fn insert_sql(table: &str, fields: &[&str]) -> String {
    let values = fields
        .iter()
        .map(|c| format!("json_extract(?1,'$.{c}')"))
        .collect::<Vec<_>>();
    format!(
        "INSERT INTO {table}({}) VALUES({})",
        fields.join(","),
        values.join(",")
    )
}

// The old wire format and schema 36 both encode the frozen column list as an array.
impl Record {
    pub(super) fn from_v1(mut self) -> Result<Self> {
        let (table, columns) = TABLES.get(self.0).ok_or(Error::Invalid)?;
        if let Some(body) = &mut self.2 {
            let mut values: Vec<Value> = serde_json::from_str(body).map_err(|_| Error::Invalid)?;
            // Schema 36 can retain rows last replicated before nullable fields
            // were appended in 32 and 33. Never infer defaults for other shapes.
            if matches!(
                (*table, values.len()),
                ("review_receipts", 7) | ("review_windows", 3) | ("retention_policy", 3)
            ) {
                values.resize(columns.len(), Value::Null);
            }
            if values.len() != columns.len() {
                return Err(Error::Invalid);
            }
            let mut row = serde_json::Map::new();
            row.insert("_v".into(), 1.into());
            for (name, value) in columns.iter().zip(values) {
                row.insert((*name).into(), value);
            }
            *body = Value::Object(row).to_string();
            if identity(self.0, body)? != self.1 {
                return Err(Error::Invalid);
            }
        }
        Ok(self)
    }

    pub(super) fn into_v1(mut self) -> Result<Self> {
        let (_, columns) = TABLES.get(self.0).ok_or(Error::Invalid)?;
        if let Some(body) = &mut self.2 {
            let row = named_row(self.0, body)?;
            let values = columns.iter().map(|name| &row[*name]).collect::<Vec<_>>();
            *body = serde_json::to_string(&values).map_err(|_| Error::Invalid)?;
        }
        Ok(self)
    }
}

pub(crate) fn upgrade(tx: &Transaction) -> Result<()> {
    // A frozen checkpoint includes schema and row contents. Complete or cancel
    // the handoff with its original build before changing either.
    if !tx
        .prepare("SELECT 1 FROM host WHERE role IN ('active','replica','released')")?
        .exists([])?
    {
        return Err(Error::Stale);
    }
    rewrite_rows(tx, "owner_changes")?;
    if store::checkpoint(tx)?.is_some_and(|c| c.sync.owner.is_some()) {
        rewrite_rows(tx, "sync_base")?;
    }
    if tx.prepare("SELECT 1 FROM sqlite_schema WHERE name='owner_0_insert' UNION ALL SELECT 1 FROM owner_grants")?.exists([])? {
        for index in 0..TABLES.len() {
            for action in ["insert", "update", "delete"] {
                tx.execute_batch(&format!("DROP TRIGGER IF EXISTS owner_{index}_{action}"))?;
            }
        }
        install_tracking(tx)?;
    }
    Ok(())
}

// Bound conversion memory to one row. Finalize each read before changing the
// same table, and keep the journal position and replica key intact.
fn rewrite_rows(tx: &Transaction, table: &str) -> Result<()> {
    use rusqlite::OptionalExtension;
    let (fields, value) = if table == "sync_base" {
        (
            "substr(id,1,instr(id,':')-1),substr(id,instr(id,':')+1),cast(body AS TEXT)",
            "cast(? AS BLOB)",
        )
    } else {
        ("cast(relation AS TEXT),identity,body", "?")
    };
    let mut read = tx.prepare(&format!("SELECT rowid,{fields} FROM {table} WHERE rowid>? AND body IS NOT NULL ORDER BY rowid LIMIT 1"))?;
    let mut update = tx.prepare(&format!("UPDATE {table} SET body={value} WHERE rowid=?"))?;
    let mut last = i64::MIN;
    while let Some((rowid, index, key, body)) = read
        .query_row([last], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get(2)?,
                r.get(3)?,
            ))
        })
        .optional()?
    {
        let record = Record(index.parse().map_err(|_| Error::Invalid)?, key, body).from_v1()?;
        update.execute(params![record.2, rowid])?;
        last = rowid;
    }
    Ok(())
}

pub(crate) fn track(db: &Connection) -> Result<()> {
    if db
        .prepare(&format!(
            "SELECT 1 FROM sqlite_schema WHERE name='owner_{}_insert'",
            TABLES.len() - 1
        ))?
        .exists([])?
    {
        return Ok(());
    }
    install_tracking(db)
}

fn install_tracking(db: &Connection) -> Result<()> {
    for (index, (table, columns)) in TABLES.iter().enumerate() {
        for action in ["insert", "update", "delete"] {
            let deleted = action == "delete";
            let source = if deleted { "old" } else { "new" };
            let fields = columns
                .iter()
                .map(|c| format!("{source}.{c}"))
                .collect::<Vec<_>>();
            let key = fields[..key_columns(index)].join(",");
            let value = if deleted {
                "NULL".into()
            } else {
                object(columns, "new.")
            };
            let invalidate = if deleted {
                "DELETE FROM owner_exports;"
            } else {
                ""
            };
            db.execute_batch(&format!(
                "CREATE TRIGGER IF NOT EXISTS owner_{index}_{action} AFTER {action} ON {table}
                 WHEN EXISTS(SELECT 1 FROM owner_grants) AND (SELECT role FROM host)='active'
                 BEGIN
                    INSERT INTO owner_changes VALUES({index},json_array({key}),0,{value})
                    ON CONFLICT(relation,identity) DO UPDATE SET position=0,body=excluded.body;
                    {invalidate}
                 END;"
            ))?;
        }
    }
    Ok(())
}

pub(super) fn since(
    db: &Connection,
    base: u64,
    mut add: impl FnMut(Record) -> Result<()>,
) -> Result<()> {
    let mut q=db.prepare("SELECT relation,identity,body FROM owner_changes WHERE position>? ORDER BY position,relation,identity")?;
    for row in q.query_map([base], |r| Ok(Record(r.get(0)?, r.get(1)?, r.get(2)?)))? {
        add(row?)?;
    }
    Ok(())
}

pub(super) fn named_row(index: usize, body: &str) -> Result<Value> {
    let (_, fields) = TABLES.get(index).ok_or(Error::Invalid)?;
    let row: Value = serde_json::from_str(body).map_err(|_| Error::Invalid)?;
    if row.get("_v") != Some(&Value::from(1)) || fields.iter().any(|name| row.get(*name).is_none())
    {
        return Err(Error::Invalid);
    }
    Ok(row)
}

fn identity(index: usize, body: &str) -> Result<String> {
    let row = named_row(index, body)?;
    let key = TABLES[index].1[..key_columns(index)]
        .iter()
        .map(|name| &row[*name])
        .collect::<Vec<_>>();
    serde_json::to_string(&key).map_err(|_| Error::Invalid)
}

pub(super) fn baseline(db: &Connection, mut add: impl FnMut(Record) -> Result<()>) -> Result<()> {
    for (index, (table, columns)) in TABLES.iter().enumerate() {
        let fields = object(columns, "");
        let mut q = db.prepare(&format!("SELECT {fields} FROM {table} ORDER BY rowid"))?;
        for row in q.query_map([], |r| r.get::<_, String>(0))? {
            let body = row?;
            add(Record(index, identity(index, &body)?, Some(body)))?;
        }
    }
    Ok(())
}

impl OwnerSnapshot {
    pub(super) fn task_title(&self, id: &str) -> Result<Option<String>> {
        let tasks = TABLES
            .iter()
            .position(|(table, _)| *table == "tasks")
            .unwrap();
        let key = serde_json::to_string(&[id]).unwrap();
        let Some(body) = self.rows[tasks].get(&key) else {
            return Ok(None);
        };
        let row: serde_json::Value = serde_json::from_str(body).map_err(|_| Error::Invalid)?;
        row["title"]
            .as_str()
            .map(|title| Some(title.to_owned()))
            .ok_or(Error::Invalid)
    }

    fn empty() -> Self {
        Self {
            rows: vec![BTreeMap::new(); TABLES.len()],
        }
    }

    pub(super) fn merge(&self, records: Vec<Record>, reset: bool) -> Result<Self> {
        let mut next = if reset { Self::empty() } else { self.clone() };
        let mut seen = std::collections::BTreeSet::new();
        for Record(i, key, value) in records {
            let table = next.rows.get_mut(i).ok_or(Error::Invalid)?;
            if !seen.insert((i, key.clone())) {
                return Err(Error::Invalid);
            }
            match value {
                Some(body) if identity(i, &body)? == key => {
                    table.insert(key, body);
                }
                None if !reset => {
                    let parts: Vec<Value> =
                        serde_json::from_str(&key).map_err(|_| Error::Invalid)?;
                    if parts.len() != key_columns(i)
                        || serde_json::to_string(&parts).map_err(|_| Error::Invalid)? != key
                    {
                        return Err(Error::Invalid);
                    }
                    table.remove(&key);
                }
                _ => return Err(Error::Invalid),
            }
        }
        if TABLES
            .iter()
            .zip(&next.rows)
            .any(|((name, _), rows)| *name == "retention_policy" && rows.len() != 1)
        {
            return Err(Error::Invalid);
        }
        Ok(next)
    }

    pub(super) fn load(db: &Connection) -> Result<Self> {
        let mut snapshot = Self::empty();
        let mut q = db.prepare("SELECT id,cast(body AS TEXT) FROM sync_base")?;
        let mut records = q.query([])?;
        while let Some(r) = records.next()? {
            let id: String = r.get(0)?;
            let (index, key) = id.split_once(':').ok_or(Error::Invalid)?;
            let i = index.parse::<usize>().map_err(|_| Error::Invalid)?;
            snapshot
                .rows
                .get_mut(i)
                .ok_or(Error::Invalid)?
                .insert(key.into(), r.get(1)?);
        }
        Ok(snapshot)
    }

    pub(super) fn persist(&self, tx: &Transaction, old: &Self) -> Result<()> {
        let mut put = tx.prepare("INSERT OR REPLACE INTO sync_base VALUES(?,?)")?;
        let mut remove = tx.prepare("DELETE FROM sync_base WHERE id=?")?;
        for (i, rows) in self.rows.iter().enumerate() {
            let prior = old.rows.get(i);
            if let Some(entries) = prior {
                for key in entries.keys().filter(|k| !rows.contains_key(*k)) {
                    remove.execute([format!("{i}:{key}")])?;
                }
            }
            for (key, body) in rows {
                if prior.and_then(|m| m.get(key)) != Some(body) {
                    put.execute(params![format!("{i}:{key}"), body.as_bytes()])?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn patch(
        &self,
        tx: &Transaction,
        old: &Self,
        previews: &std::collections::BTreeSet<String>,
    ) -> Result<()> {
        tx.execute_batch("PRAGMA defer_foreign_keys=ON")?;
        for (index, (table, columns)) in TABLES.iter().enumerate() {
            let reset = *table == "tasks" && !previews.is_empty();
            if !reset && old.rows[index] == self.rows[index] {
                continue;
            }
            let old_rows = &old.rows[index];
            let new_rows = &self.rows[index];
            let fields = *columns;
            let keys = &fields[..key_columns(index)];
            let predicate = keys
                .iter()
                .enumerate()
                .map(|(i, c)| format!("{c}=json_extract(?1,'$[{i}]')"))
                .collect::<Vec<_>>()
                .join(" AND ");
            let changed = new_rows
                .iter()
                .filter_map(|(key, row)| {
                    (old_rows.get(key) != Some(row) || (reset && previews.contains(key)))
                        .then_some((key, row))
                })
                .collect::<Vec<_>>();
            let mut remove = tx.prepare(&format!("DELETE FROM {table} WHERE {predicate}"))?;
            for key in old_rows.keys().filter(|key| !new_rows.contains_key(*key)) {
                remove.execute([key])?;
            }
            if *table == "review_queue" {
                for (key, _) in &changed {
                    remove.execute([key])?;
                }
            }
            if matches!(*table, "areas" | "projects") {
                let mut rename = tx.prepare(&format!(
                    "UPDATE {table} SET name=' '||rowid WHERE {predicate}"
                ))?;
                for (key, _) in &changed {
                    rename.execute([key])?;
                }
            }
            let assignments = fields[keys.len()..]
                .iter()
                .map(|c| format!("{c}=excluded.{c}"))
                .collect::<Vec<_>>()
                .join(",");
            let conflict = if assignments.is_empty() {
                "NOTHING".into()
            } else {
                format!("UPDATE SET {assignments}")
            };
            let mut insert = tx.prepare(&format!(
                "{} ON CONFLICT({}) DO {conflict}",
                insert_sql(table, fields),
                keys.join(",")
            ))?;
            for (_, row) in changed {
                insert.execute([row])?;
            }
        }
        Ok(())
    }
}
