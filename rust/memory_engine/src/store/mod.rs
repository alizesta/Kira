//! Per-character SQLite store, transactional primitives, and verified recovery.
mod schema;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{
    backup::Backup, params, Connection, OpenFlags, OptionalExtension, TransactionBehavior,
};

use crate::{CharacterId, FactId, MemoryError};

pub use schema::SCHEMA_VERSION;

const BACKUP_COUNT: usize = 3;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub struct FactDraft {
    pub subject: String,
    pub predicate: String,
    pub value: String,
    pub text: String,
    pub category: String,
    pub status: String,
    pub tier: String,
    pub source_kind: String,
    pub valid_from: Option<i64>,
    pub valid_to: Option<i64>,
    pub supersedes: Option<String>,
    pub legacy: bool,
    pub origin_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FactRecord {
    pub id: String,
    pub character_id: String,
    pub subject: String,
    pub predicate: String,
    pub value: String,
    pub text: String,
    pub category: String,
    pub status: String,
    pub tier: String,
    pub source_kind: String,
    pub valid_from: Option<i64>,
    pub valid_to: Option<i64>,
    pub supersedes: Option<String>,
    pub legacy: bool,
    pub origin_key: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// One writer connection and independently opened read-only connections for one character.
pub struct MemoryStore {
    character_id: CharacterId,
    path: PathBuf,
    backup_dir: PathBuf,
    writer: Mutex<Connection>,
}

impl MemoryStore {
    /// Open or create the versioned database under memory_v2/<character_id>.
    pub fn open(data_dir: impl AsRef<Path>, character_id: CharacterId) -> Result<Self, MemoryError> {
        let directory = data_dir.as_ref().join("memory_v2").join(character_id.as_str());
        fs::create_dir_all(&directory)?;
        let path = directory.join("memory.sqlite3");
        let backup_dir = directory.join("backups");
        fs::create_dir_all(&backup_dir)?;

        let connection = if path.exists() {
            match Self::open_checked(&path, &character_id) {
                Ok(connection) => connection,
                Err(error) if Self::is_corruption(&error) => {
                    Self::preserve_damaged_files(&path)?;
                    Self::restore_backup_file(&path, &backup_dir, &character_id)?;
                    Self::open_checked(&path, &character_id)?
                }
                Err(error) => return Err(error),
            }
        } else if Self::has_valid_backup(&backup_dir, &character_id)? {
            Self::restore_backup_file(&path, &backup_dir, &character_id)?;
            Self::open_checked(&path, &character_id)?
        } else {
            Self::open_checked(&path, &character_id)?
        };

        Ok(Self { character_id, path, backup_dir, writer: Mutex::new(connection) })
    }

    pub fn character_id(&self) -> &CharacterId { &self.character_id }
    pub fn database_path(&self) -> &Path { &self.path }

    fn open_checked(path: &Path, character_id: &CharacterId) -> Result<Connection, MemoryError> {
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        Self::check_integrity(&connection)?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        let _: String = connection.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
        schema::initialize(&mut connection, character_id)?;
        Self::verify_character(&connection, character_id)?;
        Ok(connection)
    }

    fn open_reader(&self) -> Result<Connection, MemoryError> {
        let connection = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "query_only", "ON")?;
        Self::verify_character(&connection, &self.character_id)?;
        Ok(connection)
    }

    fn writer(&self) -> Result<std::sync::MutexGuard<'_, Connection>, MemoryError> {
        self.writer.lock().map_err(|_| MemoryError::LockPoisoned)
    }

    fn verify_character(connection: &Connection, expected: &CharacterId) -> Result<(), MemoryError> {
        let actual: String = connection.query_row(
            "SELECT value FROM meta WHERE key='character_id'", [], |row| row.get(0),
        ).optional()?.ok_or(MemoryError::InvalidInput("database has no character identity"))?;
        if actual != expected.as_str() {
            return Err(MemoryError::CharacterMismatch { expected: expected.to_string(), actual });
        }
        Ok(())
    }

    fn check_integrity(connection: &Connection) -> Result<(), MemoryError> {
        let result: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        if result != "ok" { return Err(MemoryError::CorruptDatabase(result)); }
        Ok(())
    }

    fn is_corruption(error: &MemoryError) -> bool {
        match error {
            MemoryError::CorruptDatabase(_) => true,
            MemoryError::Sqlite(rusqlite::Error::SqliteFailure(code, _)) => matches!(
                code.code, rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase
            ),
            _ => false,
        }
    }

    fn backup_path(directory: &Path, index: usize) -> PathBuf {
        directory.join(format!("memory-{index:03}.sqlite3"))
    }

    fn verify_backup(path: &Path, expected: &CharacterId) -> Result<(), MemoryError> {
        let connection = Connection::open_with_flags(
            path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Self::check_integrity(&connection)?;
        Self::verify_character(&connection, expected)
    }

    fn has_valid_backup(directory: &Path, expected: &CharacterId) -> Result<bool, MemoryError> {
        for index in 0..BACKUP_COUNT {
            let path = Self::backup_path(directory, index);
            if path.is_file() && Self::verify_backup(&path, expected).is_ok() { return Ok(true); }
        }
        Ok(false)
    }

    fn preserve_damaged_files(path: &Path) -> Result<(), MemoryError> {
        if !path.exists() { return Ok(()); }
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let damaged = path.with_file_name(format!("memory.corrupt-{stamp}-{nanos}.sqlite3"));
        fs::rename(path, &damaged)?;
        for suffix in ["-wal", "-shm"] {
            let sidecar = PathBuf::from(format!("{}{suffix}", path.display()));
            if sidecar.exists() {
                let preserved = PathBuf::from(format!("{}{suffix}", damaged.display()));
                fs::rename(sidecar, preserved)?;
            }
        }
        Ok(())
    }

    fn restore_backup_file(
        destination: &Path, directory: &Path, expected: &CharacterId,
    ) -> Result<(), MemoryError> {
        let mut selected = None;
        for index in 0..BACKUP_COUNT {
            let candidate = Self::backup_path(directory, index);
            if candidate.is_file() && Self::verify_backup(&candidate, expected).is_ok() {
                selected = Some(candidate);
                break;
            }
        }
        let source = selected.ok_or_else(|| MemoryError::RecoveryUnavailable(format!(
            "no verified backup exists for character {}", expected
        )))?;
        let temporary = destination.with_extension("restore.tmp");
        if temporary.exists() { fs::remove_file(&temporary)?; }
        fs::copy(&source, &temporary)?;
        Self::verify_backup(&temporary, expected)?;
        fs::rename(&temporary, destination)?;
        Ok(())
    }

    /// Create a verified online SQLite backup and rotate previous generations.
    pub fn backup_now(&self) -> Result<(), MemoryError> {
        let writer = self.writer()?;
        writer.execute_batch("PRAGMA wal_checkpoint(PASSIVE)")?;
        let temporary = self.backup_dir.join("memory-backup.tmp.sqlite3");
        if temporary.exists() { fs::remove_file(&temporary)?; }
        {
            let mut destination = Connection::open(&temporary)?;
            destination.busy_timeout(BUSY_TIMEOUT)?;
            let mut backup = Backup::new(&writer, &mut destination)?;
            backup.run_to_completion(5, Duration::from_millis(100), None)?;
        }
        Self::verify_backup(&temporary, &self.character_id)?;

        let oldest = Self::backup_path(&self.backup_dir, BACKUP_COUNT - 1);
        if oldest.exists() { fs::remove_file(oldest)?; }
        for index in (0..BACKUP_COUNT - 1).rev() {
            let current = Self::backup_path(&self.backup_dir, index);
            if current.exists() {
                fs::rename(current, Self::backup_path(&self.backup_dir, index + 1))?;
            }
        }
        fs::rename(temporary, Self::backup_path(&self.backup_dir, 0))?;
        Ok(())
    }

    pub fn integrity_check(&self) -> Result<(), MemoryError> {
        Self::check_integrity(&*self.writer()?)
    }

    pub fn insert_fact(&self, draft: &FactDraft, now: i64) -> Result<FactId, MemoryError> {
        if draft.predicate.trim().is_empty() || draft.text.trim().is_empty() {
            return Err(MemoryError::InvalidInput("fact predicate and text must be non-empty"));
        }
        if draft.valid_to.zip(draft.valid_from).is_some_and(|(end, start)| end < start) {
            return Err(MemoryError::InvalidInput("fact validity range is inverted"));
        }
        if !matches!(draft.category.as_str(), "permanent" | "temporary" | "event" | "unverified")
            || !matches!(draft.status.as_str(), "active" | "superseded" | "uncertain" | "retracted")
            || !matches!(draft.tier.as_str(), "active" | "archive") {
            return Err(MemoryError::InvalidInput("unsupported fact category, status, or tier"));
        }
        let id = FactId::generate();
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(supersedes) = draft.supersedes.as_deref() {
            let belongs_to_character: bool = transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM facts WHERE id=?1 AND character_id=?2)",
                params![supersedes, self.character_id.as_str()],
                |row| row.get(0),
            )?;
            if !belongs_to_character {
                return Err(MemoryError::InvalidInput("superseded fact must belong to this character"));
            }
        }
        transaction.execute(
            "INSERT INTO facts(
                id,character_id,subject,predicate,value,text,category,status,tier,source_kind,
                valid_from,valid_to,supersedes,legacy,origin_key,created_at,updated_at
             ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?16)",
            params![
                id.as_str(), self.character_id.as_str(), draft.subject, draft.predicate,
                draft.value, draft.text, draft.category, draft.status, draft.tier,
                draft.source_kind, draft.valid_from, draft.valid_to, draft.supersedes,
                draft.legacy, draft.origin_key, now
            ],
        )?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn get_fact(&self, id: &FactId) -> Result<Option<FactRecord>, MemoryError> {
        let reader = self.open_reader()?;
        let mut statement = reader.prepare(
            "SELECT id,character_id,subject,predicate,value,text,category,status,tier,source_kind,
                    valid_from,valid_to,supersedes,legacy,origin_key,created_at,updated_at
             FROM facts WHERE id=?1 AND character_id=?2"
        )?;
        statement.query_row(params![id.as_str(), self.character_id.as_str()], Self::row_to_fact)
            .optional().map_err(MemoryError::from)
    }

    pub fn list_facts(&self, include_archived: bool) -> Result<Vec<FactRecord>, MemoryError> {
        let reader = self.open_reader()?;
        let mut statement = reader.prepare(
            "SELECT id,character_id,subject,predicate,value,text,category,status,tier,source_kind,
                    valid_from,valid_to,supersedes,legacy,origin_key,created_at,updated_at
             FROM facts WHERE character_id=?1 AND (?2=1 OR tier='active')
             ORDER BY updated_at DESC,id"
        )?;
        let rows = statement.query_map(
            params![self.character_id.as_str(), include_archived], Self::row_to_fact,
        )?;
        rows.collect::<Result<Vec<_>, _>>().map_err(MemoryError::from)
    }

    fn row_to_fact(row: &rusqlite::Row<'_>) -> rusqlite::Result<FactRecord> {
        Ok(FactRecord {
            id: row.get(0)?, character_id: row.get(1)?, subject: row.get(2)?,
            predicate: row.get(3)?, value: row.get(4)?, text: row.get(5)?,
            category: row.get(6)?, status: row.get(7)?, tier: row.get(8)?,
            source_kind: row.get(9)?, valid_from: row.get(10)?, valid_to: row.get(11)?,
            supersedes: row.get(12)?, legacy: row.get(13)?, origin_key: row.get(14)?,
            created_at: row.get(15)?, updated_at: row.get(16)?,
        })
    }

    /// Editing text never changes the fact ID.
    pub fn update_fact_text(&self, id: &FactId, text: &str, now: i64) -> Result<bool, MemoryError> {
        if text.trim().is_empty() { return Err(MemoryError::InvalidInput("fact text must be non-empty")); }
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "UPDATE facts SET text=?1,updated_at=?2 WHERE id=?3 AND character_id=?4",
            params![text, now, id.as_str(), self.character_id.as_str()],
        )?;
        transaction.commit()?;
        Ok(changed == 1)
    }

    pub fn delete_fact(&self, id: &FactId) -> Result<bool, MemoryError> {
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "DELETE FROM facts WHERE id=?1 AND character_id=?2",
            params![id.as_str(), self.character_id.as_str()],
        )?;
        transaction.commit()?;
        Ok(changed == 1)
    }

    pub fn insert_evidence(
        &self, fact_id: &FactId, message_id: &str, speaker: &str, quote: &str, created_at: i64,
    ) -> Result<bool, MemoryError> {
        if message_id.trim().is_empty() || quote.trim().is_empty() {
            return Err(MemoryError::InvalidInput("evidence message id and quote must be non-empty"));
        }
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "INSERT OR IGNORE INTO evidence(fact_id,message_id,speaker,quote,created_at)
             SELECT id,?2,?3,?4,?5 FROM facts WHERE id=?1 AND character_id=?6",
            params![fact_id.as_str(), message_id, speaker, quote, created_at, self.character_id.as_str()],
        )?;
        transaction.commit()?;
        Ok(changed == 1)
    }

    /// Atomically claim a message for processing. Replays return false.
    pub fn mark_message_processed(&self, message_id: &str, processed_at: i64) -> Result<bool, MemoryError> {
        if message_id.trim().is_empty() { return Err(MemoryError::InvalidInput("message id must be non-empty")); }
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "INSERT OR IGNORE INTO processed_messages(message_id,character_id,processed_at)
             VALUES(?1,?2,?3)",
            params![message_id, self.character_id.as_str(), processed_at],
        )?;
        transaction.commit()?;
        Ok(changed == 1)
    }

    pub fn is_message_processed(&self, message_id: &str) -> Result<bool, MemoryError> {
        let reader = self.open_reader()?;
        let exists: bool = reader.query_row(
            "SELECT EXISTS(SELECT 1 FROM processed_messages WHERE message_id=?1 AND character_id=?2)",
            params![message_id, self.character_id.as_str()], |row| row.get(0),
        )?;
        Ok(exists)
    }

    pub fn put_meta(&self, key: &str, value: &str) -> Result<(), MemoryError> {
        if key.trim().is_empty() || matches!(key, "character_id" | "schema_version") {
            return Err(MemoryError::InvalidInput("reserved or empty metadata key"));
        }
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO meta(key,value) VALUES(?1,?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>, MemoryError> {
        let reader = self.open_reader()?;
        reader.query_row("SELECT value FROM meta WHERE key=?1", [key], |row| row.get(0))
            .optional().map_err(MemoryError::from)
    }

    pub fn insert_summary(
        &self, id: &str, text: &str, ts: i64, count: u64, source_ids_json: &str,
    ) -> Result<(), MemoryError> {
        if id.trim().is_empty() || text.trim().is_empty() {
            return Err(MemoryError::InvalidInput("summary id and text must be non-empty"));
        }
        let sources: serde_json::Value = serde_json::from_str(source_ids_json)?;
        if !sources.is_array() {
            return Err(MemoryError::InvalidInput("summary source ids must be a JSON array"));
        }
        let count = i64::try_from(count).map_err(|_| MemoryError::InvalidInput("summary count is too large"))?;
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO summaries(id,character_id,text,ts,count,source_ids) VALUES(?1,?2,?3,?4,?5,?6)",
            params![id, self.character_id.as_str(), text, ts, count, source_ids_json],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn list_summaries(&self) -> Result<Vec<(String, String, i64, u64, String)>, MemoryError> {
        let reader = self.open_reader()?;
        let mut statement = reader.prepare(
            "SELECT id,text,ts,count,source_ids FROM summaries
             WHERE character_id=?1 ORDER BY ts DESC,id"
        )?;
        let rows = statement.query_map([self.character_id.as_str()], |row| {
            let count: i64 = row.get(3)?;
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, count as u64, row.get(4)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(MemoryError::from)
    }

    pub fn delete_summary(&self, id: &str) -> Result<bool, MemoryError> {
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "DELETE FROM summaries WHERE id=?1 AND character_id=?2",
            params![id, self.character_id.as_str()],
        )?;
        transaction.commit()?;
        Ok(changed == 1)
    }

    pub fn insert_voice_sample(&self, id: &str, text: &str, ts: i64) -> Result<(), MemoryError> {
        if id.trim().is_empty() || text.trim().is_empty() {
            return Err(MemoryError::InvalidInput("voice sample id and text must be non-empty"));
        }
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO voice_samples(id,character_id,text,ts) VALUES(?1,?2,?3,?4)",
            params![id, self.character_id.as_str(), text, ts],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn list_voice_samples(&self) -> Result<Vec<(String, String, i64)>, MemoryError> {
        let reader = self.open_reader()?;
        let mut statement = reader.prepare(
            "SELECT id,text,ts FROM voice_samples WHERE character_id=?1 ORDER BY ts DESC,id"
        )?;
        let rows = statement.query_map([self.character_id.as_str()], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(MemoryError::from)
    }

    pub fn delete_voice_sample(&self, id: &str) -> Result<bool, MemoryError> {
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "DELETE FROM voice_samples WHERE id=?1 AND character_id=?2",
            params![id, self.character_id.as_str()],
        )?;
        transaction.commit()?;
        Ok(changed == 1)
    }

    pub fn upsert_habits(
        &self, hour_buckets_json: &str, messages: u64, chars: u64,
        first_seen: Option<i64>, distinct_days: u64,
    ) -> Result<(), MemoryError> {
        let buckets: serde_json::Value = serde_json::from_str(hour_buckets_json)?;
        if !buckets.as_array().is_some_and(|items| items.len() == 24 && items.iter().all(|item| item.as_u64().is_some())) {
            return Err(MemoryError::InvalidInput("habit hour buckets must be an array of 24 non-negative integers"));
        }
        let messages = i64::try_from(messages).map_err(|_| MemoryError::InvalidInput("habit message count is too large"))?;
        let chars = i64::try_from(chars).map_err(|_| MemoryError::InvalidInput("habit character count is too large"))?;
        let distinct_days = i64::try_from(distinct_days).map_err(|_| MemoryError::InvalidInput("habit day count is too large"))?;
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO habits(character_id,hour_buckets,messages,chars,first_seen,distinct_days)
             VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(character_id) DO UPDATE SET
                hour_buckets=excluded.hour_buckets,messages=excluded.messages,
                chars=excluded.chars,first_seen=excluded.first_seen,distinct_days=excluded.distinct_days",
            params![self.character_id.as_str(), hour_buckets_json, messages, chars, first_seen, distinct_days],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn get_habits(&self) -> Result<Option<(String, u64, u64, Option<i64>, u64)>, MemoryError> {
        let reader = self.open_reader()?;
        reader.query_row(
            "SELECT hour_buckets,messages,chars,first_seen,distinct_days
             FROM habits WHERE character_id=?1",
            [self.character_id.as_str()],
            |row| {
                let messages: i64 = row.get(1)?;
                let chars: i64 = row.get(2)?;
                let days: i64 = row.get(4)?;
                Ok((row.get(0)?, messages as u64, chars as u64, row.get(3)?, days as u64))
            },
        ).optional().map_err(MemoryError::from)
    }

    pub fn quarantine(&self, reason: &str, payload: &str, created_at: i64) -> Result<i64, MemoryError> {
        if reason.trim().is_empty() {
            return Err(MemoryError::InvalidInput("quarantine reason must be non-empty"));
        }
        let mut writer = self.writer()?;
        let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO quarantine(character_id,reason,payload,created_at) VALUES(?1,?2,?3,?4)",
            params![self.character_id.as_str(), reason, payload, created_at],
        )?;
        let id = transaction.last_insert_rowid();
        transaction.commit()?;
        Ok(id)
    }

    pub fn checkpoint_and_backup(&self) -> Result<(), MemoryError> {
        self.writer()?.execute_batch("PRAGMA wal_checkpoint(FULL)")?;
        self.backup_now()
    }
}

impl Drop for MemoryStore {
    fn drop(&mut self) {
        let _ = self.backup_now();
    }
}
