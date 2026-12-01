//! Character-scoped SQLite persistence for the emotion aggregate.
//!
//! The store is append-oriented: commits enter the bounded journal in the same
//! transaction as the current checkpoint. Read APIs open SQLite read-only and
//! never create directories, checkpoints, backups, or WAL files.
use kira_core::{CharacterId, CoreError};
use kira_core::sqlite::{
    configure_wal, create_rotating_backup, open_read_only, open_read_write_create,
    verify_character_scope, verify_integrity, verify_schema_contract, SchemaContract,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const SCHEMA_VERSION: i64 = 1;
const JOURNAL_LIMIT: i64 = 4096;
const BACKUP_INTERVAL: i64 = 16;
const REQUIRED_TABLES: &[&str] = &["meta", "characters", "emotion_checkpoint", "emotion_journal"];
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
         INSERT OR IGNORE INTO characters(character_id) VALUES (?1);
         INSERT OR IGNORE INTO meta(key,value) VALUES ('character_id', ?1);
         INSERT OR IGNORE INTO meta(key,value) VALUES ('schema_version', '1');
         INSERT OR IGNORE INTO meta(key,value) VALUES ('generation', '0');
         PRAGMA user_version=1;
         COMMIT;",
    )?;
    verify_character_scope(connection, id)?;
    verify_schema_contract(connection, &contract())?;
    Ok(())
}

pub fn save_checkpoint(
    directory: &Path,
    id: &CharacterId,
    captured_at: f64,
    aggregate_json: &str,
) -> Result<PathBuf, String> {
    if !captured_at.is_finite() || captured_at < 0.0 {
        return Err("emotion checkpoint timestamp is invalid".to_owned());
    }
    let payload: Value = serde_json::from_str(aggregate_json)
        .map_err(|error| format!("emotion aggregate JSON is invalid: {error}"))?;
    if payload.get("character_id").and_then(Value::as_str) != Some(id.as_str())
        || payload.get("captured_at").and_then(Value::as_f64)
            .is_none_or(|value| (value - captured_at).abs() > 1e-6)
    {
        return Err("emotion checkpoint failed character or timestamp validation".to_owned());
    }
    fs::create_dir_all(directory).map_err(|error| format!("cannot create emotion store directory: {error}"))?;
    let path = db_path(directory, id);
    let mut connection = open_read_write_create(&path).map_err(|error| error.to_string())?;
    initialize(&connection, id).map_err(|error| error.to_string())?;
    validate(&connection, id).map_err(|error| error.to_string())?;

    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| format!("cannot begin emotion journal transaction: {error}"))?;
    let current: i64 = transaction.query_row(
        "SELECT CAST(value AS INTEGER) FROM meta WHERE key='generation'", [], |row| row.get(0),
    ).map_err(|error| format!("cannot read emotion generation: {error}"))?;
    let existing: Option<(i64, f64)> = transaction.query_row(
        "SELECT generation,captured_at FROM emotion_checkpoint WHERE character_id=?1",
        params![id.as_str()], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional().map_err(|error| format!("cannot inspect emotion checkpoint: {error}"))?;
    if let Some((_, previous_time)) = existing {
        if previous_time > captured_at {
            return Err("refusing to overwrite a newer emotion checkpoint".to_owned());
        }
    }
    let generation = current.checked_add(1)
        .ok_or_else(|| "emotion checkpoint generation overflow".to_owned())?;
    transaction.execute(
        "INSERT INTO emotion_journal(character_id,generation,captured_at,event_kind,payload)
         VALUES(?1,?2,?3,'checkpoint',?4)",
        params![id.as_str(), generation, captured_at, aggregate_json],
    ).map_err(|error| format!("cannot append emotion journal: {error}"))?;
    transaction.execute(
        "INSERT INTO emotion_checkpoint(character_id,generation,captured_at,payload)
         VALUES(?1,?2,?3,?4)
         ON CONFLICT(character_id) DO UPDATE SET
           generation=excluded.generation,captured_at=excluded.captured_at,payload=excluded.payload",
        params![id.as_str(), generation, captured_at, aggregate_json],
    ).map_err(|error| format!("cannot update emotion checkpoint: {error}"))?;
    transaction.execute(
        "UPDATE meta SET value=?1 WHERE key='generation'", params![generation.to_string()],
    ).map_err(|error| format!("cannot advance emotion generation: {error}"))?;
    transaction.execute(
        "DELETE FROM emotion_journal WHERE sequence <= (
            SELECT COALESCE(MAX(sequence),0)-?1 FROM emotion_journal WHERE character_id=?2
         ) AND character_id=?2",
        params![JOURNAL_LIMIT, id.as_str()],
    ).map_err(|error| format!("cannot bound emotion journal: {error}"))?;
    transaction.commit().map_err(|error| format!("cannot commit emotion checkpoint: {error}"))?;

    validate(&connection, id).map_err(|error| error.to_string())?;
    if generation == 1 || generation % BACKUP_INTERVAL == 0 {
        let prefix = backup_prefix(id);
        create_rotating_backup(
            &connection, directory, &prefix, ".sqlite3", 3,
            |backup| validate(backup, id),
        ).map_err(|error| format!("verified emotion backup failed: {error}"))?;
    }
    Ok(path)
}

pub fn load_checkpoint(
    directory: &Path,
    id: &CharacterId,
) -> Result<Option<(f64, String)>, String> {
    let path = db_path(directory, id);
    if !path.exists() {
        return Ok(None);
    }
    let connection = open_read_only(&path)
        .map_err(|error| format!("cannot open emotion database read-only: {error}"))?;
    if let Err(validation_error) = validate(&connection, id) {
        drop(connection);
        // Preserve the damaged primary and WAL/SHM bytes before attempting a
        // verified backup restore. A failed recovery never deletes the damaged copy.
        kira_core::sqlite::preserve_corrupt_file(&path)
            .map_err(|error| format!("database is corrupt ({validation_error}); preservation failed: {error}"))?;
        let prefix = backup_prefix(id);
        kira_core::sqlite::restore_latest_backup(
            directory, &path, &prefix, ".sqlite3",
            |backup| validate(backup, id),
        ).map_err(|error| format!(
            "database was preserved after validation failure ({validation_error}); verified backup restore failed: {error}"
        ))?;
        return load_checkpoint(directory, id);
    }
    let row: Option<(f64, String)> = connection.query_row(
        "SELECT captured_at,payload FROM emotion_checkpoint WHERE character_id=?1",
        params![id.as_str()], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional().map_err(|error| format!("cannot read emotion checkpoint: {error}"))?;
    if let Some((captured_at, payload)) = row {
        let decoded: Value = serde_json::from_str(&payload)
            .map_err(|error| format!("stored emotion checkpoint JSON is invalid: {error}"))?;
        if decoded.get("character_id").and_then(Value::as_str) != Some(id.as_str())
            || decoded.get("captured_at").and_then(Value::as_f64)
                .is_none_or(|value| (value - captured_at).abs() > 1e-6)
        {
            return Err("stored emotion checkpoint failed scope or timestamp validation".to_owned());
        }
        Ok(Some((captured_at, payload)))
    } else {
        Ok(None)
    }
}

pub fn has_database(directory: &Path, id: &CharacterId) -> bool {
    db_path(directory, id).exists()
}

pub fn preserve_corrupt_database(directory: &Path, id: &CharacterId) -> Result<(), String> {
    let path = db_path(directory, id);
    kira_core::sqlite::preserve_corrupt_file(&path)
        .map_err(|error| format!("cannot preserve corrupt emotion database: {error}"))
}
