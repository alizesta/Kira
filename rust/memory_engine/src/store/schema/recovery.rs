use super::*;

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
    kira_core::sqlite::preserve_corrupt_file(path)?;
    Ok(())
}

pub(in crate::store) fn memory_error_to_core(error: MemoryError) -> kira_core::CoreError {
    match error {
        MemoryError::CharacterMismatch { expected, actual } => {
            kira_core::CoreError::CharacterMismatch { expected, actual }
        }
        MemoryError::SchemaVersion { found, supported } => {
            kira_core::CoreError::SchemaVersion { found, supported }
        }
        MemoryError::CorruptDatabase(message) => kira_core::CoreError::Integrity(message),
        MemoryError::Sqlite(error) => kira_core::CoreError::Sqlite(error),
        MemoryError::Io(error) => kira_core::CoreError::Io(error),
        other => kira_core::CoreError::Integrity(other.to_string()),
    }
}

pub(in crate::store) fn validate_memory_database(
    connection: &Connection,
    character_id: &CharacterId,
) -> Result<(), kira_core::CoreError> {
    verify_integrity(connection).map_err(memory_error_to_core)?;
    verify_identity(connection, character_id).map_err(memory_error_to_core)
}

pub(in crate::store) fn restore_backup_file(
    directory: &Path,
    database_path: &Path,
    character_id: &CharacterId,
) -> Result<(), MemoryError> {
    kira_core::sqlite::restore_latest_backup(
        directory,
        database_path,
        "memory.backup.",
        ".sqlite3",
        |connection| validate_memory_database(connection, character_id),
    )
    .map(|_| ())
    .map_err(|error| match error {
        kira_core::CoreError::Integrity(message)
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
    Ok(kira_core::sqlite::create_rotating_backup(
        source,
        directory,
        "memory.backup.",
        ".sqlite3",
        BACKUP_RETENTION,
        |connection| validate_memory_database(connection, character_id),
    )?)
}

pub(in crate::store) fn backup_candidates(directory: &Path) -> Result<Vec<PathBuf>, MemoryError> {
    kira_core::sqlite::backup_candidates(directory, "memory.backup.", ".sqlite3")
        .map_err(MemoryError::from)
}

pub(in crate::store) fn open_read_only_file(path: &Path) -> Result<Connection, MemoryError> {
    Ok(kira_core::sqlite::open_read_only(path)?)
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
    for candidate in backup_candidates(directory)? {
        if open_verified_backup(&candidate, character_id).is_ok() {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}
