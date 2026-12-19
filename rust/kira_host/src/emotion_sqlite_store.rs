//! Host-owned SQLite adapter for the Emotion checkpoint persistence port.
//!
//! The adapter preserves the existing on-disk schema, journal, backup and recovery semantics.
//! Read APIs open SQLite read-only and never create directories, checkpoints, backups, or WAL files.
use kira_emotional_engine::{CharacterId, EmotionCheckpointStore, AGGREGATE_SNAPSHOT_SCHEMA};
use kira_sqlite::{
    configure_wal, create_rotating_backup, open_read_only, open_read_write_create,
    verify_character_scope, verify_integrity, verify_schema_contract, SchemaContract,
    SqliteError as CoreError,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Existing SQLite files remain at the same per-character paths under this directory.
pub struct EmotionSqliteCheckpointStore {
    directory: PathBuf,
}

const SCHEMA_VERSION: i64 = 1;
const JOURNAL_LIMIT: i64 = 4096;
const BACKUP_INTERVAL: i64 = 16;
const REQUIRED_TABLES: &[&str] = &[
    "meta",
    "characters",
    "emotion_checkpoint",
    "emotion_journal",
];
const NON_NEGATIVE_META: &[&str] = &["generation"];

fn contract() -> SchemaContract<'static> {
    SchemaContract {
        supported_version: SCHEMA_VERSION,
        required_tables_at_current: REQUIRED_TABLES,
        non_negative_meta_keys_at_current: NON_NEGATIVE_META,
    }
}

fn db_path(directory: &Path, id: &CharacterId) -> PathBuf {
    directory.join(format!("{}.emotion.sqlite3", id.as_str()))
}

fn backup_prefix(id: &CharacterId) -> String {
    format!("{}.emotion.backup.", id.as_str())
}

/// True when at least one rotating backup file exists for this character.
fn has_backup(directory: &Path, id: &CharacterId) -> bool {
    let prefix = backup_prefix(id);
    fs::read_dir(directory)
        .map(|entries| {
            entries.flatten().any(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with(&prefix) && name.ends_with(".sqlite3")
            })
        })
        .unwrap_or(false)
}

fn validate(connection: &Connection, id: &CharacterId) -> Result<(), CoreError> {
    verify_integrity(connection)?;
    verify_character_scope(connection, id)?;
    verify_schema_contract(connection, &contract())?;
    Ok(())
}

fn initialize(connection: &Connection, id: &CharacterId) -> Result<(), CoreError> {
    configure_wal(connection)?;
    connection.execute_batch(
        "BEGIN IMMEDIATE;
         CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS characters(
             character_id TEXT PRIMARY KEY CHECK(length(character_id) BETWEEN 1 AND 80)
         );
         CREATE TABLE IF NOT EXISTS emotion_checkpoint(
             character_id TEXT PRIMARY KEY REFERENCES characters(character_id),
             generation INTEGER NOT NULL CHECK(generation >= 0),
             captured_at REAL NOT NULL CHECK(captured_at >= 0),
             payload TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS emotion_journal(
             sequence INTEGER PRIMARY KEY AUTOINCREMENT,
             character_id TEXT NOT NULL REFERENCES characters(character_id),
             generation INTEGER NOT NULL CHECK(generation >= 0),
             captured_at REAL NOT NULL CHECK(captured_at >= 0),
             event_kind TEXT NOT NULL,
             payload TEXT NOT NULL
         );
         INSERT OR IGNORE INTO meta(key,value) VALUES ('schema_version', '1');
         INSERT OR IGNORE INTO meta(key,value) VALUES ('generation', '0');
         PRAGMA user_version=1;",
    )?;
    connection.execute(
        "INSERT OR IGNORE INTO characters(character_id) VALUES (?1)",
        params![id.as_str()],
    )?;
    connection.execute(
        "INSERT OR IGNORE INTO meta(key,value) VALUES ('character_id', ?1)",
        params![id.as_str()],
    )?;
    connection.execute_batch("COMMIT;")?;
    verify_character_scope(connection, id)?;
    verify_schema_contract(connection, &contract())?;
    Ok(())
}

fn save_checkpoint(
    directory: &Path,
    id: &CharacterId,
    captured_at: f64,
    aggregate_json: &str,
) -> Result<PathBuf, String> {
    save_checkpoint_with_backup(
        directory,
        id,
        captured_at,
        aggregate_json,
        |connection, directory, id| {
            let prefix = backup_prefix(id);
            create_rotating_backup(connection, directory, &prefix, ".sqlite3", 3, |backup| {
                validate(backup, id)
            })
            .map(|_| ())
            .map_err(|error| error.to_string())
        },
    )
}

fn save_checkpoint_with_backup<F>(
    directory: &Path,
    id: &CharacterId,
    captured_at: f64,
    aggregate_json: &str,
    backup: F,
) -> Result<PathBuf, String>
where
    F: FnOnce(&Connection, &Path, &CharacterId) -> Result<(), String>,
{
    if !captured_at.is_finite() || captured_at < 0.0 {
        return Err("emotion checkpoint timestamp is invalid".to_owned());
    }
    let payload: Value = serde_json::from_str(aggregate_json)
        .map_err(|error| format!("emotion aggregate JSON is invalid: {error}"))?;
    if payload.get("schema_version").and_then(Value::as_u64)
        != Some(u64::from(AGGREGATE_SNAPSHOT_SCHEMA))
        || payload.get("character_id").and_then(Value::as_str) != Some(id.as_str())
        || payload
            .get("captured_at")
            .and_then(Value::as_f64)
            .is_none_or(|value| (value - captured_at).abs() > 1e-6)
    {
        return Err("emotion checkpoint must contain a canonical schema-v5 aggregate for this character and timestamp".to_owned());
    }
    fs::create_dir_all(directory)
        .map_err(|error| format!("cannot create emotion store directory: {error}"))?;
    let path = db_path(directory, id);
    let mut connection = open_read_write_create(&path).map_err(|error| error.to_string())?;
    initialize(&connection, id).map_err(|error| error.to_string())?;
    validate(&connection, id).map_err(|error| error.to_string())?;

    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| format!("cannot begin emotion journal transaction: {error}"))?;
    let current: i64 = transaction
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM meta WHERE key='generation'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| format!("cannot read emotion generation: {error}"))?;
    let existing: Option<(i64, f64)> = transaction
        .query_row(
            "SELECT generation,captured_at FROM emotion_checkpoint WHERE character_id=?1",
            params![id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| format!("cannot inspect emotion checkpoint: {error}"))?;
    if let Some((_, previous_time)) = existing {
        if previous_time > captured_at {
            return Err("refusing to overwrite a newer emotion checkpoint".to_owned());
        }
    }
    let generation = current
        .checked_add(1)
        .ok_or_else(|| "emotion checkpoint generation overflow".to_owned())?;
    transaction
        .execute(
            "INSERT INTO emotion_journal(character_id,generation,captured_at,event_kind,payload)
         VALUES(?1,?2,?3,'checkpoint',?4)",
            params![id.as_str(), generation, captured_at, aggregate_json],
        )
        .map_err(|error| format!("cannot append emotion journal: {error}"))?;
    transaction.execute(
        "INSERT INTO emotion_checkpoint(character_id,generation,captured_at,payload)
         VALUES(?1,?2,?3,?4)
         ON CONFLICT(character_id) DO UPDATE SET
           generation=excluded.generation,captured_at=excluded.captured_at,payload=excluded.payload",
        params![id.as_str(), generation, captured_at, aggregate_json],
    ).map_err(|error| format!("cannot update emotion checkpoint: {error}"))?;
    transaction
        .execute(
            "UPDATE meta SET value=?1 WHERE key='generation'",
            params![generation.to_string()],
        )
        .map_err(|error| format!("cannot advance emotion generation: {error}"))?;
    transaction
        .execute(
            "DELETE FROM emotion_journal WHERE sequence <= (
            SELECT COALESCE(MAX(sequence),0)-?1 FROM emotion_journal WHERE character_id=?2
         ) AND character_id=?2",
            params![JOURNAL_LIMIT, id.as_str()],
        )
        .map_err(|error| format!("cannot bound emotion journal: {error}"))?;
    transaction
        .commit()
        .map_err(|error| format!("cannot commit emotion checkpoint: {error}"))?;

    // BUG-016: the checkpoint is durable from here on. A failure of the post-commit
    // verification or of the backup must NOT be reported as a failed save, otherwise the
    // in-memory aggregate stays on the old state while the database holds the new one.
    // Both problems are surfaced as warnings; load_checkpoint re-validates and restores from
    // a verified backup, and a missing backup is retried on the next save.
    if let Err(error) = validate(&connection, id) {
        eprintln!("kira-emotion: post-commit validation failed after durable commit: {error}");
    }
    if generation == 1 || generation % BACKUP_INTERVAL == 0 || !has_backup(directory, id) {
        // The checkpoint transaction is already committed. Backup failure is a degraded
        // recovery signal, not a failed state transition: callers must publish the new
        // in-memory aggregate so Runtime and SQLite cannot diverge.
        if let Err(error) = backup(&connection, directory, id) {
            eprintln!("kira-emotion: verified emotion backup failed after durable commit: {error}");
        }
    }
    Ok(path)
}

fn load_checkpoint(directory: &Path, id: &CharacterId) -> Result<Option<(f64, String)>, String> {
    let path = db_path(directory, id);
    if !path.exists() {
        // BUG-015: a lost primary file must not discard valid backups. Only when no backup
        // exists is "no checkpoint" (Ok(None)) correct. Reads never create anything when
        // the directory or the backups are absent.
        if !has_backup(directory, id) {
            return Ok(None);
        }
        let prefix = backup_prefix(id);
        kira_sqlite::restore_latest_backup(directory, &path, &prefix, ".sqlite3", |backup| {
            validate(backup, id)
        })
        .map_err(|error| {
            format!("emotion database is missing; verified backup restore failed: {error}")
        })?;
        return load_checkpoint(directory, id);
    }
    let connection = match open_read_only(&path) {
        Ok(connection) => connection,
        Err(open_error) => {
            kira_sqlite::preserve_corrupt_file(&path).map_err(|error| {
                format!("emotion database open failed ({open_error}); preservation failed: {error}")
            })?;
            let prefix = backup_prefix(id);
            kira_sqlite::restore_latest_backup(
                directory, &path, &prefix, ".sqlite3",
                |backup| validate(backup, id),
            ).map_err(|error| format!("unreadable emotion database was preserved; verified backup restore failed: {error}"))?;
            return load_checkpoint(directory, id);
        }
    };
    if let Err(validation_error) = validate(&connection, id) {
        drop(connection);
        // Preserve the damaged primary and WAL/SHM bytes before attempting a
        // verified backup restore. A failed recovery never deletes the damaged copy.
        kira_sqlite::preserve_corrupt_file(&path).map_err(|error| {
            format!("database is corrupt ({validation_error}); preservation failed: {error}")
        })?;
        let prefix = backup_prefix(id);
        kira_sqlite::restore_latest_backup(
            directory, &path, &prefix, ".sqlite3",
            |backup| validate(backup, id),
        ).map_err(|error| format!(
            "database was preserved after validation failure ({validation_error}); verified backup restore failed: {error}"
        ))?;
        return load_checkpoint(directory, id);
    }
    let row: Option<(f64, String)> = connection
        .query_row(
            "SELECT captured_at,payload FROM emotion_checkpoint WHERE character_id=?1",
            params![id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| format!("cannot read emotion checkpoint: {error}"))?;
    if let Some((captured_at, payload)) = row {
        let decoded: Value = serde_json::from_str(&payload)
            .map_err(|error| format!("stored emotion checkpoint JSON is invalid: {error}"))?;
        if decoded.get("character_id").and_then(Value::as_str) != Some(id.as_str())
            || decoded
                .get("captured_at")
                .and_then(Value::as_f64)
                .is_none_or(|value| (value - captured_at).abs() > 1e-6)
        {
            return Err(
                "stored emotion checkpoint failed scope or timestamp validation".to_owned(),
            );
        }
        Ok(Some((captured_at, payload)))
    } else {
        Ok(None)
    }
}

/// True when the primary database exists, or a backup exists that `load_checkpoint` can restore.
fn has_database(directory: &Path, id: &CharacterId) -> bool {
    db_path(directory, id).exists() || has_backup(directory, id)
}

impl EmotionSqliteCheckpointStore {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }
}

impl EmotionCheckpointStore for EmotionSqliteCheckpointStore {
    fn has_database(&self, character_id: &CharacterId) -> bool {
        has_database(&self.directory, character_id)
    }

    fn load_checkpoint(&self, character_id: &CharacterId) -> Result<Option<(f64, String)>, String> {
        load_checkpoint(&self.directory, character_id)
    }

    fn save_checkpoint(
        &self,
        character_id: &CharacterId,
        captured_at: f64,
        aggregate_json: &str,
    ) -> Result<(), String> {
        save_checkpoint(&self.directory, character_id, captured_at, aggregate_json).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_directory() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("kira-emotion-sqlite-{nonce}"));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn character(value: &str) -> CharacterId {
        CharacterId::new(value.to_owned()).unwrap()
    }

    fn aggregate(id: &CharacterId, timestamp: f64) -> String {
        serde_json::json!({
            "schema_version": AGGREGATE_SNAPSHOT_SCHEMA,
            "character_id": id.as_str(),
            "captured_at": timestamp,
            "profile": {},
            "emotional_state": {},
            "runtime_config": {},
            "self_model": {},
            "emotional_memories": [],
            "learning": {}
        })
        .to_string()
    }

    #[test]
    fn checkpoint_port_round_trips_through_the_host_sqlite_adapter() {
        let directory = test_directory();
        let store = EmotionSqliteCheckpointStore::new(directory.clone());
        let kira = character("kira");
        let payload = aggregate(&kira, 42.0);

        store.save_checkpoint(&kira, 42.0, &payload).unwrap();

        assert!(store.has_database(&kira));
        assert_eq!(store.load_checkpoint(&kira).unwrap(), Some((42.0, payload)));
        assert!(!store.has_database(&character("ren")));

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn missing_store_read_does_not_create_directory_or_database() {
        let root = test_directory();
        let absent = root.join("not-created");
        assert_eq!(load_checkpoint(&absent, &character("kira")).unwrap(), None);
        assert!(!absent.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn checkpoint_is_character_scoped_and_latest_generation_is_restored() {
        let directory = test_directory();
        let kira = character("kira");
        let ren = character("ren");
        save_checkpoint(&directory, &kira, 10.0, &aggregate(&kira, 10.0)).unwrap();
        save_checkpoint(&directory, &kira, 11.0, &aggregate(&kira, 11.0)).unwrap();

        let (captured_at, payload) = load_checkpoint(&directory, &kira).unwrap().unwrap();
        assert_eq!(captured_at, 11.0);
        let decoded: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(decoded["character_id"], "kira");
        assert!(load_checkpoint(&directory, &ren).unwrap().is_none());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn older_checkpoint_cannot_replace_newer_generation() {
        let directory = test_directory();
        let kira = character("kira");
        save_checkpoint(&directory, &kira, 12.0, &aggregate(&kira, 12.0)).unwrap();
        assert!(save_checkpoint(&directory, &kira, 11.0, &aggregate(&kira, 11.0)).is_err());
        let (captured_at, _) = load_checkpoint(&directory, &kira).unwrap().unwrap();
        assert_eq!(captured_at, 12.0);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn backup_failure_after_commit_does_not_fail_or_rollback_checkpoint() {
        let directory = test_directory();
        let kira = character("kira");
        let first = aggregate(&kira, 30.0);
        let second = aggregate(&kira, 31.0);

        save_checkpoint_with_backup(&directory, &kira, 30.0, &first, |_, _, _| Ok(())).unwrap();

        let result = save_checkpoint_with_backup(&directory, &kira, 31.0, &second, |_, _, _| {
            Err("injected backup failure".to_owned())
        });
        assert!(
            result.is_ok(),
            "durable commit must remain successful: {result:?}"
        );

        let (captured_at, payload) = load_checkpoint(&directory, &kira)
            .unwrap()
            .expect("committed primary checkpoint remains readable");
        assert_eq!(captured_at, 31.0);
        assert_eq!(payload, second);

        // A later successful write retries the missing/failed backup path.
        save_checkpoint(&directory, &kira, 32.0, &aggregate(&kira, 32.0)).unwrap();
        assert!(has_backup(&directory, &kira));
        let (latest, _) = load_checkpoint(&directory, &kira).unwrap().unwrap();
        assert_eq!(latest, 32.0);

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn corrupt_primary_is_preserved_and_recovered_from_a_verified_backup() {
        let directory = test_directory();
        let store = EmotionSqliteCheckpointStore::new(directory.clone());
        let kira = character("kira");
        let payload = aggregate(&kira, 50.0);
        store.save_checkpoint(&kira, 50.0, &payload).unwrap();

        fs::write(db_path(&directory, &kira), b"corrupt primary database").unwrap();

        assert_eq!(store.load_checkpoint(&kira).unwrap(), Some((50.0, payload)));
        let preserved = fs::read_dir(&directory)
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| entry.file_name().to_string_lossy().contains(".corrupt."));
        assert!(
            preserved,
            "the damaged primary database must remain preserved"
        );

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn missing_primary_database_is_restored_from_a_valid_backup() {
        let directory = test_directory();
        let kira = character("kira");
        save_checkpoint(&directory, &kira, 20.0, &aggregate(&kira, 20.0)).unwrap();
        assert!(has_backup(&directory, &kira));
        let primary = db_path(&directory, &kira);
        for suffix in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{suffix}", primary.display()));
        }
        assert!(!primary.exists());
        assert!(has_database(&directory, &kira));
        let (captured_at, _) = load_checkpoint(&directory, &kira).unwrap().unwrap();
        assert_eq!(captured_at, 20.0);
        fs::remove_dir_all(directory).unwrap();
    }
}
