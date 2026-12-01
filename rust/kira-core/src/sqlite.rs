//! Shared SQLite connection, integrity, and online-backup primitives.
use crate::CoreError;
use rusqlite::{backup::Backup, Connection, OpenFlags};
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
