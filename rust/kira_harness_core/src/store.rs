//! Durable RunStore (HNS-026R): the only writer of Run state.
//! Python proposes transitions; Rust validates and persists them atomically. Nothing is executed on load.

use crate::{transition, Status};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, PartialEq, Eq)]
pub enum StoreError {
    Illegal(String),
    NotFound(String),
    Exists(String),
    Db(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Illegal(m) => write!(f, "illegal transition: {m}"),
            Self::NotFound(id) => write!(f, "run not found: {id}"),
            Self::Exists(id) => write!(f, "run already exists: {id}"),
            Self::Db(m) => write!(f, "store error: {m}"),
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    pub run_id: String,
    pub character: String,
    pub status: String,
    pub sequence: u64,
}

pub struct RunStore {
    conn: Mutex<Connection>,
}

/// Bump with a migration whenever the tables change (HNS-093).
const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS runs (
    run_id TEXT PRIMARY KEY, character TEXT NOT NULL, status TEXT NOT NULL,
    sequence INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS pending (
    run_id TEXT PRIMARY KEY REFERENCES runs(run_id), payload TEXT NOT NULL);";

impl RunStore {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, StoreError> {
        let found: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if found > SCHEMA_VERSION {
            // written by a newer Kira (e.g. after a rollback): do not guess at it
            return Err(StoreError::Db(format!("run store schema {found} is newer than {SCHEMA_VERSION}")));
        }
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        let store = Self { conn: Mutex::new(conn) };
        store.recover_interrupted()?;
        Ok(store)
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, StoreError> {
        self.conn.lock().map_err(|_| StoreError::Db("store lock poisoned".into()))
    }

    /// A run that was live when the process died has an unknown outcome: it is never resumed or retried.
    fn recover_interrupted(&self) -> Result<(), StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT run_id, status, sequence FROM runs")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);
        for (id, status, seq) in rows {
            let live = Status::parse(&status).is_some_and(|s| !s.is_terminal());
            // A run paused for approval keeps its pending ticket; the owner decides after restart.
            // A paused run whose ticket is gone was already answered or dropped: it cannot continue.
            let has_ticket = conn
                .query_row("SELECT 1 FROM pending WHERE run_id=?1", params![id], |_| Ok(()))
                .optional()?
                .is_some();
            if live && !(status == "paused" && has_ticket) {
                conn.execute(
                    "UPDATE runs SET status='recovery_required', sequence=?1 WHERE run_id=?2",
                    params![seq + 1, id],
                )?;
                conn.execute("DELETE FROM pending WHERE run_id=?1", params![id])?;
            }
        }
        Ok(())
    }

    pub fn create(&self, run_id: &str, character: &str, now: i64) -> Result<RunRecord, StoreError> {
        let conn = self.lock()?;
        let n = conn.execute(
            "INSERT OR IGNORE INTO runs (run_id, character, status, sequence, updated_at) VALUES (?1,?2,'created',0,?3)",
            params![run_id, character, now],
        )?;
        if n == 0 {
            return Err(StoreError::Exists(run_id.into()));
        }
        Ok(RunRecord { run_id: run_id.into(), character: character.into(), status: "created".into(), sequence: 0 })
    }

    pub fn get(&self, run_id: &str) -> Result<RunRecord, StoreError> {
        let conn = self.lock()?;
        Self::fetch(&conn, run_id)
    }

    fn fetch(conn: &Connection, run_id: &str) -> Result<RunRecord, StoreError> {
        conn.query_row(
            "SELECT character, status, sequence FROM runs WHERE run_id=?1",
            params![run_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)),
        )
        .optional()?
        .map(|(character, status, seq)| RunRecord {
            run_id: run_id.into(),
            character,
            status,
            sequence: u64::try_from(seq).unwrap_or(0),
        })
        .ok_or_else(|| StoreError::NotFound(run_id.into()))
    }

    /// Validate and persist one transition. `expected` is the sequence the caller last saw.
    pub fn apply(&self, run_id: &str, to: &str, expected: u64, now: i64) -> Result<RunRecord, StoreError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let cur = Self::fetch(&tx, run_id)?;
        let next = transition(&cur.status, to, cur.sequence, expected).map_err(StoreError::Illegal)?;
        tx.execute(
            "UPDATE runs SET status=?1, sequence=?2, updated_at=?3 WHERE run_id=?4",
            params![to, next as i64, now, run_id],
        )?;
        if Status::parse(to).is_some_and(Status::is_terminal) {
            tx.execute("DELETE FROM pending WHERE run_id=?1", params![run_id])?;
        }
        tx.commit()?;
        Ok(RunRecord { run_id: run_id.into(), character: cur.character, status: to.into(), sequence: next })
    }

    /// Global stop: every live run becomes `cancelled`. Returns how many were stopped.
    pub fn stop_all(&self, now: i64) -> Result<usize, StoreError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let ids = {
            let mut stmt = tx.prepare("SELECT run_id, status FROM runs")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows.into_iter()
                .filter(|(_, s)| Status::parse(s).is_some_and(|st| !st.is_terminal()))
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };
        for id in &ids {
            tx.execute(
                "UPDATE runs SET status='cancelled', sequence=sequence+1, updated_at=?1 WHERE run_id=?2",
                params![now, id],
            )?;
            tx.execute("DELETE FROM pending WHERE run_id=?1", params![id])?;
        }
        tx.commit()?;
        Ok(ids.len())
    }

    /// Store the paused invocation. The caller must have redacted secrets already.
    pub fn save_pending(&self, run_id: &str, payload: &str) -> Result<(), StoreError> {
        let conn = self.lock()?;
        Self::fetch(&conn, run_id)?;
        conn.execute(
            "INSERT INTO pending (run_id, payload) VALUES (?1,?2) ON CONFLICT(run_id) DO UPDATE SET payload=?2",
            params![run_id, payload],
        )?;
        Ok(())
    }

    /// Every approval still waiting, as (run_id, payload). Nothing is executed by listing.
    pub fn pending_all(&self) -> Result<Vec<(String, String)>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT run_id, payload FROM pending ORDER BY run_id")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// An approval is consumed exactly once: the second call returns `None`.
    pub fn take_pending(&self, run_id: &str) -> Result<Option<String>, StoreError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let payload = tx
            .query_row("SELECT payload FROM pending WHERE run_id=?1", params![run_id], |r| r.get::<_, String>(0))
            .optional()?;
        tx.execute("DELETE FROM pending WHERE run_id=?1", params![run_id])?;
        tx.commit()?;
        Ok(payload)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn newer_schema_is_refused() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        assert!(super::RunStore::init(conn).is_err());
    }

    use super::*;

    fn run_to_paused(s: &RunStore, id: &str) -> RunRecord {
        let mut r = s.create(id, "kira", 1).unwrap();
        for to in ["admitted", "context_ready", "model_turn", "action_pending", "policy_check", "approval_required", "paused"] {
            r = s.apply(id, to, r.sequence, 2).unwrap();
        }
        r
    }

    #[test]
    fn rejects_illegal_and_stale() {
        let s = RunStore::in_memory().unwrap();
        s.create("r1", "kira", 1).unwrap();
        assert!(matches!(s.apply("r1", "completed", 0, 2), Err(StoreError::Illegal(_))));
        assert!(matches!(s.apply("r1", "admitted", 5, 2), Err(StoreError::Illegal(_))));
        assert_eq!(s.apply("r1", "admitted", 0, 2).unwrap().sequence, 1);
        assert!(matches!(s.create("r1", "kira", 3), Err(StoreError::Exists(_))));
        assert!(matches!(s.get("nope"), Err(StoreError::NotFound(_))));
    }

    #[test]
    fn approval_is_consumed_once() {
        let s = RunStore::in_memory().unwrap();
        run_to_paused(&s, "r1");
        s.save_pending("r1", "{\"tool\":\"x\"}").unwrap();
        assert_eq!(s.take_pending("r1").unwrap().as_deref(), Some("{\"tool\":\"x\"}"));
        assert_eq!(s.take_pending("r1").unwrap(), None);
    }

    #[test]
    fn stop_all_cancels_only_live_runs() {
        let s = RunStore::in_memory().unwrap();
        run_to_paused(&s, "live");
        s.save_pending("live", "{}").unwrap();
        let mut d = s.create("done", "ren", 1).unwrap();
        d = s.apply("done", "failed", d.sequence, 2).unwrap();
        assert_eq!(d.status, "failed");
        assert_eq!(s.stop_all(3).unwrap(), 1);
        assert_eq!(s.get("live").unwrap().status, "cancelled");
        assert_eq!(s.get("done").unwrap().status, "failed");
        assert_eq!(s.take_pending("live").unwrap(), None);
        assert!(s.apply("live", "failed", 8, 4).is_err());
    }

    #[test]
    fn restart_marks_interrupted_runs_and_keeps_paused() {
        let dir = std::env::temp_dir().join(format!("kira_store_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&dir);
        {
            let s = RunStore::open(&dir).unwrap();
            let mut r = s.create("mid", "kira", 1).unwrap();
            r = s.apply("mid", "admitted", r.sequence, 2).unwrap();
            s.apply("mid", "context_ready", r.sequence, 2).unwrap();
            run_to_paused(&s, "waiting");
            s.save_pending("waiting", "{\"tool\":\"x\"}").unwrap();
            run_to_paused(&s, "orphan");
        }
        let s = RunStore::open(&dir).unwrap();
        assert_eq!(s.get("mid").unwrap().status, "recovery_required");
        assert_eq!(s.get("waiting").unwrap().status, "paused");
        assert_eq!(s.get("orphan").unwrap().status, "recovery_required");
        assert_eq!(s.pending_all().unwrap(), vec![("waiting".to_string(), "{\"tool\":\"x\"}".to_string())]);
        assert!(s.take_pending("waiting").unwrap().is_some());
        let _ = std::fs::remove_file(&dir);
    }
}
