//! Shared SQLite connection, integrity, and online-backup primitives.
use crate::{CharacterId, CoreError};
use rusqlite::{backup::Backup, params, Connection, OpenFlags, OptionalExtension};
use std::{
    fs::File,
    path::Path,
    time::Duration,
};

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

pub fn open_read_only(path: &Path) -> Result<Connection, CoreError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

pub fn open_read_write_create(path: &Path) -> Result<Connection, CoreError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

pub fn verify_integrity(connection: &Connection) -> Result<(), CoreError> {
    let result: String =
        connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if result != "ok" {
        return Err(CoreError::Integrity(result));
    }
    let mut statement = connection.prepare("PRAGMA foreign_key_check")?;
    let mut violations = statement.query([])?;
    if violations.next()?.is_some() {
        return Err(CoreError::Integrity(
            "foreign-key integrity check failed".to_owned(),
        ));
    }
    Ok(())
}

/// Create a consistent SQLite online backup, verify it, and flush it to disk.
/// Domain-specific character/schema checks remain caller-owned.
pub fn create_online_backup(
    source: &Connection,
    destination: &Path,
) -> Result<(), CoreError> {
    let mut target = Connection::open(destination)?;
    target.busy_timeout(BUSY_TIMEOUT)?;
    {
        let backup = Backup::new(source, &mut target)?;
        backup.run_to_completion(16, Duration::from_millis(10), None)?;
    }
    target.execute_batch("PRAGMA journal_mode=DELETE;")?;
    let journal_mode: String =
        target.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    if !journal_mode.eq_ignore_ascii_case("delete") {
        return Err(CoreError::Integrity(format!(
            "backup journal mode must be delete, found {journal_mode}"
        )));
    }
    verify_integrity(&target)?;
    drop(target);
    File::open(destination)?.sync_all()?;
    Ok(())
}

/// Verify the shared character-scope invariant for a domain database.
pub fn verify_character_scope(
    connection: &Connection,
    character_id: &CharacterId,
) -> Result<(), CoreError> {
    let required_tables: i64 = connection.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('meta','characters')",
        [],
        |row| row.get(0),
    )?;
    if required_tables != 2 {
        return Err(CoreError::Integrity(
            "required identity tables are missing".to_owned(),
        ));
    }
    let actual: Option<String> = connection.query_row(
        "SELECT value FROM meta WHERE key='character_id'",
        [],
        |row| row.get(0),
    ).optional()?;
    let actual = actual.ok_or_else(|| {
        CoreError::Integrity("database character identity is missing".to_owned())
    })?;
    if actual != character_id.as_str() {
        return Err(CoreError::CharacterMismatch {
            expected: character_id.to_string(),
            actual,
        });
    }
    let character_row: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM characters WHERE character_id=?1)",
        params![character_id.as_str()],
        |row| row.get(0),
    )?;
    if !character_row {
        return Err(CoreError::Integrity(
            "character identity row is missing".to_owned(),
        ));
    }
    Ok(())
}

/// Restore an existing SQLite connection from a verified source connection.
/// The caller remains responsible for domain identity checks and journal policy.
pub fn restore_online_backup(
    source: &Connection,
    destination: &mut Connection,
) -> Result<(), CoreError> {
    let backup = Backup::new(source, destination)?;
    backup.run_to_completion(16, Duration::from_millis(10), None)?;
    verify_integrity(destination)?;
    Ok(())
}

/// Enable the shared WAL/foreign-key settings used by character databases.
pub fn configure_wal(connection: &Connection) -> Result<(), CoreError> {
    connection.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL; PRAGMA journal_mode=WAL;",
    )?;
    let journal_mode: String =
        connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    if !journal_mode.eq_ignore_ascii_case("wal") {
        return Err(CoreError::JournalMode {
            expected: "wal".to_owned(),
            actual: journal_mode,
        });
    }
    let foreign_keys: i64 =
        connection.query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
    if foreign_keys != 1 {
        return Err(CoreError::Integrity(
            "SQLite foreign-key enforcement is unavailable".to_owned(),
        ));
    }
    Ok(())
}

pub fn checkpoint_truncate(connection: &Connection) -> Result<(), CoreError> {
    connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    Ok(())
}

/// Preserve a damaged database and its WAL sidecars without deleting any bytes.
pub fn preserve_corrupt_file(path: &Path) -> Result<(), CoreError> {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    if !path.exists() {
        return Ok(());
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let stamp = format!("{nanos:032x}-{}", std::process::id());
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| CoreError::Integrity("database filename is invalid".to_owned()))?;
    let damaged = path.with_file_name(format!("{file_name}.corrupt.{stamp}"));
    fs::rename(path, damaged)?;
    for suffix in ["-wal", "-shm"] {
        let sidecar = std::path::PathBuf::from(format!("{}{suffix}", path.display()));
        if sidecar.exists() {
            let preserved =
                std::path::PathBuf::from(format!("{}.{stamp}.corrupt", sidecar.display()));
            fs::rename(sidecar, preserved)?;
        }
    }
    Ok(())
}

/// Find backup files by caller-supplied naming convention, newest first.
pub fn backup_candidates(
    directory: &Path,
    prefix: &str,
    suffix: &str,
) -> Result<Vec<std::path::PathBuf>, CoreError> {
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(prefix) && name.ends_with(suffix) {
            candidates.push(entry.path());
        }
    }
    candidates.sort_by_key(|path| {
        std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .unwrap_or(std::time::UNIX_EPOCH)
    });
    candidates.reverse();
    Ok(candidates)
}

/// Generate a collision-resistant suffix for temporary and backup filenames.
pub fn unique_file_stamp() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:032x}-{sequence:08x}")
}

/// Domain-provided schema invariants checked by the shared persistence layer.
#[derive(Clone, Copy, Debug)]
pub struct SchemaContract<'a> {
    pub supported_version: i64,
    pub required_tables_at_current: &'a [&'a str],
    pub non_negative_meta_keys_at_current: &'a [&'a str],
}

pub fn verify_schema_contract(
    connection: &Connection,
    contract: &SchemaContract<'_>,
) -> Result<i64, CoreError> {
    let version: i64 =
        connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > contract.supported_version {
        return Err(CoreError::SchemaVersion {
            found: version,
            supported: contract.supported_version,
        });
    }
    let metadata_version: Option<String> = connection
        .query_row(
            "SELECT value FROM meta WHERE key='schema_version'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let expected_metadata_version = version.to_string();
    if metadata_version.as_deref() != Some(expected_metadata_version.as_str()) {
        return Err(CoreError::Integrity(
            "schema metadata does not match SQLite user_version".to_owned(),
        ));
    }
    if version == contract.supported_version {
        for table in contract.required_tables_at_current {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                params![table],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(CoreError::Integrity(format!(
                    "required schema table '{table}' is missing"
                )));
            }
        }
        for key in contract.non_negative_meta_keys_at_current {
            let raw: String = connection
                .query_row(
                    "SELECT value FROM meta WHERE key=?1",
                    params![key],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or_else(|| {
                    CoreError::Integrity(format!("required metadata key '{key}' is missing"))
                })?;
            let value = raw.parse::<i64>().map_err(|_| {
                CoreError::Integrity(format!("metadata key '{key}' is not an integer"))
            })?;
            if value < 0 {
                return Err(CoreError::Integrity(format!(
                    "metadata key '{key}' is negative"
                )));
            }
        }
    }
    Ok(version)
}

/// Create, validate, atomically publish, and rotate a bounded set of SQLite backups.
/// Invalid/corrupt backups are retained for diagnosis but are not counted toward retention.
pub fn create_rotating_backup<F>(
    source: &Connection,
    directory: &Path,
    prefix: &str,
    suffix: &str,
    retention: usize,
    validate: F,
) -> Result<std::path::PathBuf, CoreError>
where
    F: Fn(&Connection) -> Result<(), CoreError>,
{
    if retention == 0 {
        return Err(CoreError::Integrity(
            "backup retention must be at least one".to_owned(),
        ));
    }
    let stamp = unique_file_stamp();
    let temporary = directory.join(format!("{prefix}{stamp}.tmp"));
    let destination = directory.join(format!("{prefix}{stamp}{suffix}"));
    create_online_backup(source, &temporary)?;
    {
        let connection = open_read_only(&temporary)?;
        validate(&connection)?;
    }
    File::open(&temporary)?.sync_all()?;
    std::fs::rename(&temporary, &destination)?;

    let mut verified = Vec::new();
    for candidate in backup_candidates(directory, prefix, suffix)? {
        let result = (|| {
            let connection = open_read_only(&candidate)?;
            verify_integrity(&connection)?;
            validate(&connection)
        })();
        match result {
            Ok(()) => verified.push(candidate),
            Err(CoreError::Integrity(_)) | Err(CoreError::Sqlite(_)) => continue,
            Err(error) => return Err(error),
        }
    }
    for old in verified.into_iter().skip(retention) {
        std::fs::remove_file(old)?;
    }
    Ok(destination)
}

/// Restore the newest valid backup using a temporary file and atomic rename.
pub fn restore_latest_backup<F>(
    directory: &Path,
    database_path: &Path,
    prefix: &str,
    suffix: &str,
    validate: F,
) -> Result<std::path::PathBuf, CoreError>
where
    F: Fn(&Connection) -> Result<(), CoreError>,
{
    for backup in backup_candidates(directory, prefix, suffix)? {
        let validation = (|| {
            let connection = open_read_only(&backup)?;
            verify_integrity(&connection)?;
            validate(&connection)
        })();
        match validation {
            Ok(()) => {
                let temporary = directory.join(format!(
                    "restore.{}.tmp",
                    unique_file_stamp()
                ));
                std::fs::copy(&backup, &temporary)?;
                {
                    let restored = open_read_only(&temporary)?;
                    verify_integrity(&restored)?;
                    validate(&restored)?;
                }
                File::open(&temporary)?.sync_all()?;
                std::fs::rename(&temporary, database_path)?;
                return Ok(backup);
            }
            Err(CoreError::Integrity(_)) | Err(CoreError::Sqlite(_)) => continue,
            Err(error) => return Err(error),
        }
    }
    Err(CoreError::Integrity(
        "no verified backup is available".to_owned(),
    ))
}
