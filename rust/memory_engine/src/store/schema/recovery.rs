use super::*;

const PENDING_FORGET_FILE: &str = "memory.forget-all.pending";

/// Returns the durable watermark for an interrupted Forget All operation.
/// A malformed marker uses the maximum watermark: recovery completes the purge
/// and never backfills history that may contain data the user asked to erase.
pub(in crate::store) fn pending_forget_watermark(
    directory: &Path,
) -> Result<Option<String>, MemoryError> {
    let path = directory.join(PENDING_FORGET_FILE);
    let value = match fs::read_to_string(path) {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    // If a crash interrupted marker writing, choose the most conservative
    // possible watermark. This still completes the purge and prevents history
    // backfill from recreating anything that the user explicitly forgot.
    let watermark = value
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|value| *value >= 0)
        .unwrap_or(i64::MAX);
    Ok(Some(watermark.to_string()))
}

/// Persist intent before changing the database. If the process stops at any
/// later point, startup can finish the purge before enabling backup recovery.
pub(in crate::store) fn persist_pending_forget(
    directory: &Path,
    requested_watermark: &str,
) -> Result<i64, MemoryError> {
    use std::io::Write;
    let requested = requested_watermark.parse::<i64>().map_err(|_| {
        MemoryError::InvalidInput("history watermark must be a non-negative chat message ID")
    })?;
    if requested < 0 {
        return Err(MemoryError::InvalidInput(
            "history watermark must be a non-negative chat message ID",
        ));
    }
    let path = directory.join(PENDING_FORGET_FILE);
    let existing = match fs::read_to_string(&path) {
        Ok(value) => value
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|value| *value >= 0)
            .unwrap_or(i64::MAX),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error.into()),
    };
    let watermark = existing.max(requested);
    let mut marker = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(path)?;
    marker.write_all(watermark.to_string().as_bytes())?;
    marker.sync_all()?;
    Ok(watermark)
}

pub(in crate::store) fn clear_pending_forget(directory: &Path) -> Result<(), MemoryError> {
    let path = directory.join(PENDING_FORGET_FILE);
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(in crate::store) fn is_corruption(error: &MemoryError) -> bool {
    match error {
        MemoryError::CorruptDatabase(_) => true,
        MemoryError::Sqlite(rusqlite::Error::SqliteFailure(code, _)) => {
            matches!(
                code.code,
                rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase
            )
        }
        _ => false,
    }
}

pub(in crate::store) fn preserve_damaged_database(path: &Path) -> Result<(), MemoryError> {
    kira_sqlite::preserve_corrupt_file(path)?;
    Ok(())
}

pub(in crate::store) fn memory_error_to_core(error: MemoryError) -> kira_sqlite::SqliteError {
    match error {
        MemoryError::CharacterMismatch { expected, actual } => {
            kira_sqlite::SqliteError::CharacterMismatch { expected, actual }
        }
        MemoryError::SchemaVersion { found, supported } => {
            kira_sqlite::SqliteError::SchemaVersion { found, supported }
        }
        MemoryError::CorruptDatabase(message) => kira_sqlite::SqliteError::Integrity(message),
        MemoryError::Sqlite(error) => kira_sqlite::SqliteError::Sqlite(error),
        MemoryError::Io(error) => kira_sqlite::SqliteError::Io(error),
        other => kira_sqlite::SqliteError::Integrity(other.to_string()),
    }
}

pub(in crate::store) fn validate_memory_database(
    connection: &Connection,
    character_id: &CharacterId,
) -> Result<(), kira_sqlite::SqliteError> {
    verify_integrity(connection).map_err(memory_error_to_core)?;
    verify_identity(connection, character_id).map_err(memory_error_to_core)
}

pub(in crate::store) fn restore_backup_file(
    directory: &Path,
    database_path: &Path,
    character_id: &CharacterId,
) -> Result<(), MemoryError> {
    if pending_forget_watermark(directory)?.is_some() {
        return Err(MemoryError::RecoveryUnavailable(
            "Forget All is incomplete; refusing to restore an older memory backup".to_owned(),
        ));
    }
    kira_sqlite::restore_latest_backup(
        directory,
        database_path,
        "memory.backup.",
        ".sqlite3",
        |connection| validate_memory_database(connection, character_id),
    )
    .map(|_| ())
    .map_err(|error| match error {
        kira_sqlite::SqliteError::Integrity(message)
            if message == "no verified backup is available" =>
        {
            MemoryError::RecoveryUnavailable(message)
        }
        other => MemoryError::from(other),
    })
}

pub(in crate::store) fn create_verified_backup(
    source: &Connection,
    directory: &Path,
    character_id: &CharacterId,
) -> Result<PathBuf, MemoryError> {
    Ok(kira_sqlite::create_rotating_backup(
        source,
        directory,
        "memory.backup.",
        ".sqlite3",
        BACKUP_RETENTION,
        |connection| validate_memory_database(connection, character_id),
    )?)
}

pub(in crate::store) fn backup_candidates(directory: &Path) -> Result<Vec<PathBuf>, MemoryError> {
    kira_sqlite::backup_candidates(directory, "memory.backup.", ".sqlite3")
        .map_err(MemoryError::from)
}

pub(in crate::store) fn open_read_only_file(path: &Path) -> Result<Connection, MemoryError> {
    Ok(kira_sqlite::open_read_only(path)?)
}

pub(in crate::store) fn open_verified_backup(
    path: &Path,
    character_id: &CharacterId,
) -> Result<Connection, MemoryError> {
    let connection = open_read_only_file(path)?;
    validate_memory_database(&connection, character_id).map_err(MemoryError::from)?;
    Ok(connection)
}

pub(in crate::store) fn latest_valid_backup(
    directory: &Path,
    character_id: &CharacterId,
) -> Result<Option<PathBuf>, MemoryError> {
    if pending_forget_watermark(directory)?.is_some() {
        return Err(MemoryError::RecoveryUnavailable(
            "Forget All is incomplete; refusing to expose older memory backups".to_owned(),
        ));
    }
    for candidate in backup_candidates(directory)? {
        if open_verified_backup(&candidate, character_id).is_ok() {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}
