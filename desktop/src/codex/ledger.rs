use super::*;
use rusqlite::{Connection, TransactionBehavior::Immediate, params};

pub(super) struct Ledger(Connection);

// Same per-account attempt history and exclusion protocol as server/codex/ledger.mjs.
impl Ledger {
    pub(super) fn open(dir: &Path) -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        if !dir.exists() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        let db = Connection::open(dir.join("wake.sqlite"))?;
        db.busy_timeout(Duration::from_millis(300))?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS control(
            id INTEGER PRIMARY KEY CHECK(id=1),worker INTEGER,source TEXT,cursor TEXT);
            INSERT OR IGNORE INTO control(id) VALUES(1);
            CREATE TABLE IF NOT EXISTS deliveries(event TEXT PRIMARY KEY,at INTEGER NOT NULL,outcome TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS mac_progress(epoch TEXT PRIMARY KEY,position INTEGER NOT NULL);")?;
        Ok(Self(db))
    }

    pub(super) fn after(&self, epoch: &str) -> Result<i64> {
        Ok(self.0.query_row(
            "SELECT coalesce(max(position),0) FROM mac_progress WHERE epoch=?",
            [epoch],
            |r| r.get(0),
        )?)
    }

    pub(super) fn pending(&self) -> Result<bool> {
        Ok(self
            .0
            .prepare("SELECT 1 FROM deliveries WHERE outcome='pending'")?
            .exists([])?)
    }

    pub(super) fn acknowledge(&self) -> Result<()> {
        self.0.execute("UPDATE deliveries SET outcome='uncertain' WHERE outcome='pending' AND (SELECT worker FROM control) IS NULL",[])?;
        Ok(())
    }

    pub(super) fn advance(&self, epoch: &str, pos: i64) -> Result<()> {
        advance(&self.0, epoch, pos)
    }

    pub(super) fn reserve(&mut self, event: &str, epoch: &str, pos: i64, now: i64) -> Result<bool> {
        let tx = self.0.transaction_with_behavior(Immediate)?;
        if tx.prepare("SELECT 1 FROM control WHERE worker IS NOT NULL UNION ALL SELECT 1 FROM deliveries WHERE outcome='pending'")?.exists([])? {
            return Err("Delivery already in progress".into());
        }
        let limited: bool = tx.query_row(
            "SELECT count(*)>=10 OR count(*) FILTER(WHERE at>?1)>=3
            FROM deliveries WHERE at>?2 AND outcome!='limited'",
            params![now - 3600000, now - 86400000],
            |r| r.get(0),
        )?;
        let accepted = tx.execute(
            "INSERT OR IGNORE INTO deliveries VALUES(?,?,?)",
            params![event, now, if limited { "limited" } else { "pending" }],
        )? == 1
            && !limited;
        advance(&tx, epoch, pos)?;
        tx.commit()?;
        Ok(accepted)
    }

    pub(super) fn finish(&self, event: &str) -> Result<()> {
        self.0.execute(
            "UPDATE deliveries SET outcome='sent' WHERE event=? AND outcome='pending'",
            [event],
        )?;
        Ok(())
    }
}

fn advance(db: &Connection, epoch: &str, pos: i64) -> Result<()> {
    db.execute("INSERT INTO mac_progress VALUES(?,?) ON CONFLICT(epoch) DO UPDATE SET position=max(position,excluded.position)",params![epoch,pos])?;
    Ok(())
}
