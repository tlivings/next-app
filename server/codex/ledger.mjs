import { DatabaseSync } from 'node:sqlite'

const hour = 3600000

// One listener per local account. Reserve before contacting Codex, even on crash.
export function ledger(path) {
  const db = new DatabaseSync(path)
  db.exec(`
    PRAGMA busy_timeout=3000;
    CREATE TABLE IF NOT EXISTS control (
      id INTEGER PRIMARY KEY CHECK(id=1), worker INTEGER, source TEXT, cursor TEXT
    );
    INSERT OR IGNORE INTO control(id) VALUES(1);
    CREATE TABLE IF NOT EXISTS deliveries (
      event TEXT PRIMARY KEY, at INTEGER NOT NULL, outcome TEXT NOT NULL
    );
  `)
  const state = () => db.prepare('SELECT * FROM control').get()
  function transaction(fn) {
    db.exec('BEGIN IMMEDIATE')
    try {
      const value = fn()
      db.exec('COMMIT')
      return value
    } catch (error) {
      db.exec('ROLLBACK')
      throw error
    }
  }
  const active = () => state().worker === process.pid
  function check() {
    if (!active()) throw Error('Stopped')
  }
  function advance(cursor) {
    db.prepare('UPDATE control SET cursor=? WHERE worker=?').run(cursor, process.pid)
  }
  function counts(now) {
    return db.prepare(`SELECT count(*) AS day, count(*) FILTER (WHERE at>?) AS hour
      FROM deliveries WHERE at>? AND outcome!='limited'`).get(now-hour, now-24*hour)
  }
  return {
    active, check, advance,
    status: () => ({ worker: state().worker, ...counts(Date.now()),
      pending: db.prepare("SELECT count(*) AS n FROM deliveries WHERE outcome='pending'").get().n }),
    start(source) {
      return transaction(() => {
        const {worker, source: previous, cursor} = state()
        if (worker) throw Error('Listener registered. Check status or stop first.')
        if (this.status().pending) throw Error('Check Codex for uncertain delivery, then acknowledge.')
        const resume = previous === source ? cursor : null
        db.prepare('UPDATE control SET worker=?, source=?, cursor=?').run(process.pid, source, resume)
        return resume
      })
    },
    stop: () => db.exec('UPDATE control SET worker=NULL, cursor=NULL'),
    release: () => db.prepare('UPDATE control SET worker=NULL WHERE worker=?').run(process.pid),
    acknowledge() {
      db.exec(`UPDATE deliveries SET outcome='uncertain'
        WHERE outcome='pending' AND (SELECT worker FROM control) IS NULL`)
    },
    reserve(event, cursor, now) {
      return transaction(() => {
        check()
        advance(cursor)
        if (db.prepare('SELECT 1 FROM deliveries WHERE event=?').get(event)) return false
        if (this.status().pending) throw Error('Delivery in progress')
        const used = counts(now)
        const limited = used.hour >= 3 || used.day >= 10
        db.prepare('INSERT INTO deliveries VALUES(?,?,?)').run(event, now, limited ? 'limited' : 'pending')
        return !limited
      })
    },
    finish: event => db.prepare("UPDATE deliveries SET outcome='sent' WHERE event=?").run(event),
    close: () => db.close()
  }
}
