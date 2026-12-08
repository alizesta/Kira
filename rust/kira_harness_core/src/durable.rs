//! Durable Run state beyond a bare status (KRP-015). Additive schema v4: per-Run scope and remaining
//! budget, bounded checkpoints, a migration log, atomic multi-record transitions and verified backups.
//! v1–v3 rows are never touched. The RunStore remains the only Run writer; Chat/Memory/Emotion/Settings
//! data never lands here.

use crate::store::{RunRecord, RunStore, StoreError};
use crate::{transition, Status};
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const CHECKPOINT_LIMIT: usize = 256_000;

pub(crate) const SCHEMA_V4: &str = "
CREATE TABLE IF NOT EXISTS run_scope (
    run_id TEXT PRIMARY KEY REFERENCES runs(run_id), session TEXT NOT NULL, conversation TEXT NOT NULL,
    profile TEXT NOT NULL, policy_version TEXT NOT NULL, turns_left INTEGER NOT NULL,
    remaining_ms INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS checkpoints (
    run_id TEXT NOT NULL REFERENCES runs(run_id), boundary TEXT NOT NULL, body TEXT NOT NULL,
    updated_at INTEGER NOT NULL, PRIMARY KEY (run_id, boundary));
CREATE TABLE IF NOT EXISTS migrations (
    name TEXT PRIMARY KEY, source_hash TEXT NOT NULL, outcome TEXT NOT NULL, detail TEXT NOT NULL,
    applied_at INTEGER NOT NULL);";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub session: String,
    pub conversation: String,
    pub profile: String,
    pub policy_version: String,
    pub turns_left: u32,
    pub remaining_ms: u64,
}

/// Records that must change together with a transition, in one SQLite transaction.
#[derive(Default)]
pub struct Effects<'a> {
    pub step: Option<(&'a str, &'a str)>,
    pub pending: Option<&'a str>,
    pub checkpoint: Option<(&'a str, &'a str)>,
    pub idempotent: Option<(&'a str, &'a str)>,
    pub scope: Option<&'a Scope>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ImportOutcome {
    Imported,
    AlreadyImported,
    /// The source changed after import: the imported copy is kept, nothing is overwritten.
    SourceChanged,
    /// Not valid JSON: nothing was imported and the failure is recorded.
    Rejected,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl RunStore {
    pub fn set_scope(&self, run_id: &str, scope: &Scope, now: i64) -> Result<(), StoreError> {
        let conn = self.lock()?;
        Self::put_scope(&conn, run_id, scope, now)
    }

    fn put_scope(
        conn: &rusqlite::Connection,
        run_id: &str,
        s: &Scope,
        now: i64,
    ) -> Result<(), StoreError> {
        conn.execute(
            "INSERT INTO run_scope (run_id, session, conversation, profile, policy_version, turns_left, remaining_ms, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(run_id) DO UPDATE SET turns_left=?6, remaining_ms=?7, updated_at=?8",
            params![run_id, s.session, s.conversation, s.profile, s.policy_version, s.turns_left, s.remaining_ms as i64, now],
        )?;
        Ok(())
    }

    pub fn scope(&self, run_id: &str) -> Result<Option<Scope>, StoreError> {
        let conn = self.lock()?;
        Ok(conn
            .query_row(
                "SELECT session, conversation, profile, policy_version, turns_left, remaining_ms FROM run_scope WHERE run_id=?1",
                params![run_id],
                |r| {
                    Ok(Scope {
                        session: r.get(0)?,
                        conversation: r.get(1)?,
                        profile: r.get(2)?,
                        policy_version: r.get(3)?,
                        turns_left: r.get::<_, i64>(4)?.try_into().unwrap_or(0),
                        remaining_ms: r.get::<_, i64>(5)?.try_into().unwrap_or(0),
                    })
                },
            )
            .optional()?)
    }

    /// Validate one transition and persist it together with its related records, or none of them.
    pub fn transact(
        &self,
        run_id: &str,
        to: &str,
        expected: u64,
        now: i64,
        fx: &Effects,
    ) -> Result<RunRecord, StoreError> {
        if let Some((_, body)) = fx.checkpoint {
            if body.len() > CHECKPOINT_LIMIT {
                return Err(StoreError::TooLarge(body.len()));
            }
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let cur = Self::fetch(&tx, run_id)?;
        let next =
            transition(&cur.status, to, cur.sequence, expected).map_err(StoreError::Illegal)?;
        tx.execute(
            "UPDATE runs SET status=?1, sequence=?2, updated_at=?3 WHERE run_id=?4",
            params![to, next as i64, now, run_id],
        )?;
        if Status::parse(to).is_some_and(Status::is_terminal) {
            tx.execute("DELETE FROM pending WHERE run_id=?1", params![run_id])?;
        }
        if let Some((id, status)) = fx.step {
            tx.execute(
                "INSERT INTO steps (run_id, step_id, status, updated_at) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(run_id, step_id) DO UPDATE SET status=?3, updated_at=?4",
                params![run_id, id, status, now],
            )?;
        }
        if let Some(payload) = fx.pending {
            tx.execute(
                "INSERT INTO pending (run_id, payload) VALUES (?1,?2) ON CONFLICT(run_id) DO UPDATE SET payload=?2",
                params![run_id, payload],
            )?;
        }
        if let Some((boundary, body)) = fx.checkpoint {
            tx.execute(
                "INSERT INTO checkpoints (run_id, boundary, body, updated_at) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(run_id, boundary) DO UPDATE SET body=?3, updated_at=?4",
                params![run_id, boundary, body, now],
            )?;
        }
        if let Some((key, result)) = fx.idempotent {
            tx.execute(
                "UPDATE idempotency SET result=?2 WHERE key=?1",
                params![key, result],
            )?;
        }
        if let Some(s) = fx.scope {
            Self::put_scope(&tx, run_id, s, now)?;
        }
        tx.commit()?;
        Ok(RunRecord {
            run_id: run_id.into(),
            character: cur.character,
            status: to.into(),
            sequence: next,
        })
    }

    pub fn checkpoint(&self, run_id: &str, boundary: &str) -> Result<Option<String>, StoreError> {
        let conn = self.lock()?;
        Ok(conn
            .query_row(
                "SELECT body FROM checkpoints WHERE run_id=?1 AND boundary=?2",
                params![run_id, boundary],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Idempotent import of a legacy JSON document (e.g. `kira_tasks.json`). The source is only read:
    /// the caller keeps the original file. The imported copy, its hash and the outcome commit together.
    pub fn import_document(
        &self,
        name: &str,
        source_text: &str,
        now: i64,
    ) -> Result<ImportOutcome, StoreError> {
        let hash = hex(&Sha256::digest(source_text.as_bytes()));
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let prior: Option<(String, String)> = tx
            .query_row(
                "SELECT source_hash, outcome FROM migrations WHERE name=?1",
                params![name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((old_hash, outcome)) = prior {
            if outcome == "imported" {
                return Ok(if old_hash == hash {
                    ImportOutcome::AlreadyImported
                } else {
                    ImportOutcome::SourceChanged
                });
            }
        }
        let valid = source_text.len() <= CHECKPOINT_LIMIT * 16
            && serde_json::from_str::<serde_json::Value>(source_text).is_ok();
        let (outcome, detail) = if valid {
            ("imported", "ok")
        } else {
            ("rejected", "not valid JSON or too large")
        };
        if valid
            && tx
                .query_row(
                    "SELECT 1 FROM docs WHERE name=?1",
                    params![name],
                    |_| Ok(()),
                )
                .optional()?
                .is_none()
        {
            tx.execute(
                "INSERT INTO docs (name, body, updated_at) VALUES (?1,?2,?3)",
                params![name, source_text, now],
            )?;
        }
        tx.execute(
            "INSERT INTO migrations (name, source_hash, outcome, detail, applied_at) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(name) DO UPDATE SET source_hash=?2, outcome=?3, detail=?4, applied_at=?5",
            params![name, hash, outcome, detail, now],
        )?;
        tx.commit()?;
        Ok(if valid {
            ImportOutcome::Imported
        } else {
            ImportOutcome::Rejected
        })
    }

    /// Consistent online backup (`VACUUM INTO`) verified by opening it and running an integrity check.
    pub fn backup_to(&self, dest: &Path) -> Result<(), StoreError> {
        if dest.exists() {
            return Err(StoreError::Exists(dest.display().to_string()));
        }
        let path = dest.to_string_lossy().into_owned();
        self.lock()?.execute("VACUUM INTO ?1", params![path])?;
        let copy = rusqlite::Connection::open(dest)?;
        let ok: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if ok != "ok" {
            return Err(StoreError::Db(format!(
                "backup failed integrity check: {ok}"
            )));
        }
        Ok(())
    }
}
