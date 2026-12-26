//! Shared SQLite connection, integrity, and online-backup primitives.
use aone_core::CharacterId;
use std::fmt;

/// Storage failures of the SQLite primitives (moved out of `aone_core::SqliteError`).
#[derive(Debug)]
pub enum SqliteError {
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
    Integrity(String),
    SchemaVersion { found: i64, supported: i64 },
    JournalMode { expected: String, actual: String },
    CharacterMismatch { expected: String, actual: String },
}


impl fmt::Display for SqliteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) => write!(f, "SQLite error: {error}"),
            Self::Io(error) => write!(f, "filesystem error: {error}"),
            Self::Integrity(message) => write!(f, "SQLite integrity check failed: {message}"),
            Self::SchemaVersion { found, supported } => write!(
                f,
                "database schema version {found} is newer than supported version {supported}"
            ),
            Self::JournalMode { expected, actual } => write!(
                f,
                "SQLite journal mode mismatch: expected {expected}, found {actual}"
            ),
            Self::CharacterMismatch { expected, actual } => write!(
                f,
                "database character mismatch: expected {expected}, found {actual}"
            ),
        }
    }
}

impl std::error::Error for SqliteError {}

impl From<rusqlite::Error> for SqliteError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sqlite(value)
    }
}

impl From<std::io::Error> for SqliteError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}
use rusqlite::{backup::Backup, params, Connection, OpenFlags, OptionalExtension};
use std::{fs::OpenOptions, path::Path, time::Duration};

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Flush a completed database file using a handle with write access.
/// Windows requires GENERIC_WRITE for FlushFileBuffers, which backs sync_all.
fn sync_file(path: &Path) -> Result<(), SqliteError> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?
        .sync_all()?;
    Ok(())
}

pub fn open_read_only(path: &Path) -> Result<Connection, SqliteError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

pub fn open_read_write_create(path: &Path) -> Result<Connection, SqliteError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

pub fn verify_integrity(connection: &Connection) -> Result<(), SqliteError> {
    let result: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if result != "ok" {
        return Err(SqliteError::Integrity(result));
    }
    let mut statement = connection.prepare("PRAGMA foreign_key_check")?;
    let mut violations = statement.query([])?;
    if violations.next()?.is_some() {
        return Err(SqliteError::Integrity(
            "foreign-key integrity check failed".to_owned(),
        ));
    }
    Ok(())
}

/// Create a consistent SQLite online backup, verify it, and flush it to disk.
/// Domain-specific character/schema checks remain caller-owned.
pub fn create_online_backup(source: &Connection, destination: &Path) -> Result<(), SqliteError> {
    let mut target = Connection::open(destination)?;
    target.busy_timeout(BUSY_TIMEOUT)?;
    {
        let backup = Backup::new(source, &mut target)?;
        backup.run_to_completion(16, Duration::from_millis(10), None)?;
    }
    target.execute_batch("PRAGMA journal_mode=DELETE;")?;
    let journal_mode: String = target.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    if !journal_mode.eq_ignore_ascii_case("delete") {
        return Err(SqliteError::Integrity(format!(
            "backup journal mode must be delete, found {journal_mode}"
        )));
    }
    verify_integrity(&target)?;
    drop(target);
    sync_file(destination)?;
    Ok(())
}

/// Verify the shared character-scope invariant for a domain database.
pub fn verify_character_scope(
    connection: &Connection,
    character_id: &CharacterId,
) -> Result<(), SqliteError> {
    let required_tables: i64 = connection.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('meta','characters')",
        [],
        |row| row.get(0),
    )?;
    if required_tables != 2 {
        return Err(SqliteError::Integrity(
            "required identity tables are missing".to_owned(),
        ));
    }
    let actual: Option<String> = connection
        .query_row(
            "SELECT value FROM meta WHERE key='character_id'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let actual = actual
        .ok_or_else(|| SqliteError::Integrity("database character identity is missing".to_owned()))?;
    if actual != character_id.as_str() {
        return Err(SqliteError::CharacterMismatch {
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
        return Err(SqliteError::Integrity(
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
) -> Result<(), SqliteError> {
    {
        let backup = Backup::new(source, destination)?;
        backup.run_to_completion(16, Duration::from_millis(10), None)?;
    }
    verify_integrity(destination)?;
    Ok(())
}

/// Enable the shared WAL/foreign-key settings used by character databases.
pub fn configure_wal(connection: &Connection) -> Result<(), SqliteError> {
    connection.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL; PRAGMA journal_mode=WAL;",
    )?;
    let journal_mode: String = connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    if !journal_mode.eq_ignore_ascii_case("wal") {
        return Err(SqliteError::JournalMode {
            expected: "wal".to_owned(),
            actual: journal_mode,
        });
    }
    let foreign_keys: i64 = connection.query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
    if foreign_keys != 1 {
        return Err(SqliteError::Integrity(
            "SQLite foreign-key enforcement is unavailable".to_owned(),
        ));
    }
    Ok(())
}

pub fn checkpoint_truncate(connection: &Connection) -> Result<(), SqliteError> {
    connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    Ok(())
}

/// Preserve a damaged database and its WAL sidecars without deleting any bytes.
pub fn preserve_corrupt_file(path: &Path) -> Result<(), SqliteError> {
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
        .ok_or_else(|| SqliteError::Integrity("database filename is invalid".to_owned()))?;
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
) -> Result<Vec<std::path::PathBuf>, SqliteError> {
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
) -> Result<i64, SqliteError> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > contract.supported_version {
        return Err(SqliteError::SchemaVersion {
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
        return Err(SqliteError::Integrity(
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
                return Err(SqliteError::Integrity(format!(
                    "required schema table '{table}' is missing"
                )));
            }
        }
        for key in contract.non_negative_meta_keys_at_current {
            let raw: String = connection
                .query_row("SELECT value FROM meta WHERE key=?1", params![key], |row| {
                    row.get(0)
                })
                .optional()?
                .ok_or_else(|| {
                    SqliteError::Integrity(format!("required metadata key '{key}' is missing"))
                })?;
            let value = raw.parse::<i64>().map_err(|_| {
                SqliteError::Integrity(format!("metadata key '{key}' is not an integer"))
            })?;
            if value < 0 {
                return Err(SqliteError::Integrity(format!(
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
) -> Result<std::path::PathBuf, SqliteError>
where
    F: Fn(&Connection) -> Result<(), SqliteError>,
{
    if retention == 0 {
        return Err(SqliteError::Integrity(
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
    sync_file(&temporary)?;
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
            Err(SqliteError::Integrity(_)) | Err(SqliteError::Sqlite(_)) => continue,
            Err(error) => return Err(error),
        }
    }
    for old in verified.into_iter().skip(retention) {
        std::fs::remove_file(old)?;
    }
    Ok(destination)
}

/// Restore the newest valid backup through a verified temporary file in the
/// destination directory. Keeping the temporary file beside the destination
/// avoids cross-volume rename failures; stale WAL/SHM sidecars are preserved
/// under unique names before the database is atomically replaced.
pub fn restore_latest_backup<F>(
    directory: &Path,
    database_path: &Path,
    prefix: &str,
    suffix: &str,
    validate: F,
) -> Result<std::path::PathBuf, SqliteError>
where
    F: Fn(&Connection) -> Result<(), SqliteError>,
{
    let parent = database_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let file_name = database_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| SqliteError::Integrity("database filename is invalid".to_owned()))?;

    for backup in backup_candidates(directory, prefix, suffix)? {
        let validation = (|| {
            let connection = open_read_only(&backup)?;
            verify_integrity(&connection)?;
            validate(&connection)
        })();
        match validation {
            Ok(()) => {
                let stamp = unique_file_stamp();
                let temporary = parent.join(format!(".{file_name}.restore.{stamp}.tmp"));
                std::fs::copy(&backup, &temporary)?;
                let staged_validation = (|| {
                    let restored = open_read_only(&temporary)?;
                    verify_integrity(&restored)?;
                    validate(&restored)
                })();
                if let Err(error) = staged_validation {
                    let _ = std::fs::remove_file(&temporary);
                    return Err(error);
                }
                sync_file(&temporary)?;

                let mut preserved_sidecars: Vec<(std::path::PathBuf, std::path::PathBuf)> =
                    Vec::new();
                for sidecar_suffix in ["-wal", "-shm"] {
                    let mut sidecar = database_path.as_os_str().to_os_string();
                    sidecar.push(sidecar_suffix);
                    let sidecar = std::path::PathBuf::from(sidecar);
                    if sidecar.exists() {
                        let mut preserved = database_path.as_os_str().to_os_string();
                        preserved.push(format!(".restore-old.{stamp}{sidecar_suffix}"));
                        let preserved = std::path::PathBuf::from(preserved);
                        if let Err(error) = std::fs::rename(&sidecar, &preserved) {
                            for (original, saved) in preserved_sidecars.iter().rev() {
                                let _ = std::fs::rename(saved, original);
                            }
                            let _ = std::fs::remove_file(&temporary);
                            return Err(SqliteError::Io(error));
                        }
                        preserved_sidecars.push((sidecar, preserved));
                    }
                }

                if let Err(error) = replace_database_file(&temporary, database_path) {
                    for (original, saved) in preserved_sidecars.iter().rev() {
                        let _ = std::fs::rename(saved, original);
                    }
                    let _ = std::fs::remove_file(&temporary);
                    return Err(SqliteError::Io(error));
                }
                return Ok(backup);
            }
            Err(SqliteError::Integrity(_)) | Err(SqliteError::Sqlite(_)) => continue,
            Err(error) => return Err(error),
        }
    }
    Err(SqliteError::Integrity(
        "no verified backup is available".to_owned(),
    ))
}

#[cfg(windows)]
fn replace_database_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "Kernel32")]
    extern "system" {
        fn MoveFileExW(existing_name: *const u16, new_name: *const u16, flags: u32) -> i32;
    }

    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination_wide: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let result = unsafe {
        MoveFileExW(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_database_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(source, destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn restore_replaces_existing_database_and_preserves_stale_sidecars() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("aone-core-restore-{nonce}"));
        std::fs::create_dir_all(&directory).unwrap();
        let backup = directory.join("memory.backup.001.sqlite3");
        let database = directory.join("memory.sqlite3");

        let source = Connection::open(&backup).unwrap();
        source.execute_batch(
            "CREATE TABLE payload(value TEXT NOT NULL); INSERT INTO payload VALUES('restored');",
        ).unwrap();
        drop(source);

        let existing = Connection::open(&database).unwrap();
        existing
            .execute_batch(
                "CREATE TABLE payload(value TEXT NOT NULL); INSERT INTO payload VALUES('old');",
            )
            .unwrap();
        drop(existing);

        let wal = std::path::PathBuf::from(format!("{}-wal", database.display()));
        std::fs::write(&wal, b"stale wal sidecar").unwrap();

        let restored = restore_latest_backup(
            &directory,
            &database,
            "memory.backup.",
            ".sqlite3",
            |connection| {
                let _: String =
                    connection.query_row("SELECT value FROM payload", [], |row| row.get(0))?;
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(restored, backup);
        let connection = Connection::open(&database).unwrap();
        let value: String = connection
            .query_row("SELECT value FROM payload", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, "restored");
        assert!(!wal.exists());
        assert!(std::fs::read_dir(&directory)
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with("memory.sqlite3.restore-old.") && name.ends_with("-wal")
            }));

        drop(connection);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
