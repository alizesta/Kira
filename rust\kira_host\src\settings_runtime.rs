//! Host-owned Settings adapters (SEC-016): atomic JSON file repository, retired legacy secret
//! store and the Runtime composition of the single Settings owner. `kira_app` keeps only the
//! domain service, the repository/secret-store ports and the read port.

use kira_app::settings::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(1);
const SETTINGS_BACKUP_RETENTION: usize = 10;
const SETTINGS_BACKUP_MAX_BYTES: u64 = 64 * 1024 * 1024;
const SETTINGS_BACKUP_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

fn read_regular_file_bounded(path: &Path, max_bytes: u64) -> std::io::Result<Vec<u8>> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }

    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "backup is not a regular file",
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x0000_0400 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "backup is a reparse point",
            ));
        }
    }
    if metadata.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "backup exceeds the configured file limit",
        ));
    }

    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "backup exceeds the configured file limit",
        ));
    }
    Ok(bytes)
}

fn record_settings_latency(operation: &str, duration: Duration, status: &str, lock: &str) {
    kira_app::telemetry_runtime::record(kira_core::telemetry::RuntimeEvent {
        component: "settings".to_owned(),
        operation: operation.to_owned(),
        status: status.to_owned(),
        duration_ms: Some(duration.as_secs_f64() * 1_000.0),
        trace_id: None,
        details: vec![("lock".to_owned(), lock.to_owned())],
    });
}

/// Atomic JSON repository that retains the historical settings.json root shape. Its owner is the
/// single Runtime service; callers must not construct parallel writers for the same path.
fn version_of(value: &Value) -> Option<u64> {
    match value.get("settings_version")? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn document_version(bytes: &[u8]) -> Option<u64> {
    serde_json::from_slice::<Value>(bytes).ok().as_ref().and_then(version_of)
}

/// The backup's revision suffix is a content fingerprint. A parseable JSON document whose
/// bytes no longer match its immutable filename is not a verified recovery point.
fn backup_revision_from_path(path: &Path, settings_name: &str) -> Option<u64> {
    let name = path.file_name()?.to_str()?;
    let rolling_prefix = format!("{settings_name}.backup-");
    let migration_prefix = format!("{settings_name}.pre-migration-");
    let suffix = if let Some(value) = name.strip_prefix(&rolling_prefix) {
        value
    } else {
        name.strip_prefix(&migration_prefix)?.rsplit('-').next()?
    };
    u64::from_str_radix(suffix, 16).ok()
}

fn backup_bytes_are_verified(path: &Path, settings_name: &str, bytes: &[u8]) -> bool {
    backup_revision_from_path(path, settings_name) == Some(revision_of(bytes))
        && serde_json::from_slice::<Value>(bytes).ok().is_some_and(|value| value.is_object())
}

fn migration_marker_path(settings_path: &Path) -> PathBuf {
    let name = settings_path.file_name().and_then(|value| value.to_str()).unwrap_or("settings.json");
    settings_path.with_file_name(format!(".{name}.migration.in-progress"))
}

/// Treat every directory entry at the marker path as active, including dangling symlinks.
/// A metadata error other than NotFound fails closed and suspends cleanup.
fn migration_marker_blocks_pruning(settings_path: &Path) -> bool {
    match fs::symlink_metadata(migration_marker_path(settings_path)) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

/// Prunes only verified rolling backups. A migration marker suspends all cleanup; the
/// immutable pre-migration backup stays available until the schema-version boundary is crossed.
fn prune_settings_backups(settings_path: &Path) {
    prune_settings_backups_with_limits(
        settings_path,
        SETTINGS_BACKUP_RETENTION,
        SETTINGS_BACKUP_MAX_BYTES,
        SETTINGS_BACKUP_MAX_AGE,
        SystemTime::now(),
    );
}

fn prune_settings_backups_with_limits(
    settings_path: &Path,
    max_count: usize,
    max_bytes: u64,
    max_age: Duration,
    now: SystemTime,
) {
    if migration_marker_blocks_pruning(settings_path) {
        return;
    }
    let parent = settings_path.parent().unwrap_or_else(|| Path::new("."));
    let name = settings_path.file_name().and_then(|value| value.to_str()).unwrap_or("settings.json");
    let prefix = format!("{name}.backup-");
    let Ok(entries) = fs::read_dir(parent) else { return };

    struct Candidate {
        path: PathBuf,
        modified: SystemTime,
        size: u64,
        verified: bool,
    }

    let mut backups = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_name().to_string_lossy().starts_with(&prefix)
            || !entry.file_type().map(|kind| kind.is_file()).unwrap_or(false)
        {
            continue;
        }
        let Ok(metadata) = entry.metadata() else { continue };
        let bytes = read_regular_file_bounded(&path, SETTINGS_FILE_MAX_BYTES).ok();
        let verified = bytes.as_deref()
            .is_some_and(|bytes| backup_bytes_are_verified(&path, name, bytes));
        backups.push(Candidate {
            path,
            modified: metadata.modified().unwrap_or(UNIX_EPOCH),
            size: metadata.len(),
            verified,
        });
    }

    backups.sort_by(|left, right| {
        right.modified.cmp(&left.modified).then_with(|| right.path.cmp(&left.path))
    });
    let latest_verified = backups.iter().position(|candidate| candidate.verified);
    let mut retained_count = 0usize;
    let mut retained_bytes = 0u64;
    let effective_count = max_count.max(1);

    for (index, candidate) in backups.into_iter().enumerate() {
        let keep = if !candidate.verified {
            // Unverifiable files are only discarded once a verified recovery point exists; when none
            // does, they may be the only salvageable material and are preserved.
            latest_verified.is_none()
        } else if Some(index) == latest_verified {
            // Never delete the last known-good recovery point, even when a single document
            // is larger or older than the configured soft retention target.
            true
        } else {
            let age = now.duration_since(candidate.modified).unwrap_or_default();
            age <= max_age
                && retained_count < effective_count
                && retained_bytes.saturating_add(candidate.size) <= max_bytes
        };

        if keep {
            retained_count += 1;
            retained_bytes = retained_bytes.saturating_add(candidate.size);
        } else {
            // Cleanup happens after commit; failure does not turn a durable write into a reported failure.
            let _ = fs::remove_file(candidate.path);
        }
    }
}

pub struct JsonFileSettingsRepository {
    path: PathBuf,
}

impl JsonFileSettingsRepository {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn read_bytes(&self) -> Result<Option<Vec<u8>>, SettingsError> {
        match read_settings_file_bounded(&self.path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(SettingsError::Persistence),
        }
    }

    /// An interrupted commit can only leave a never-renamed temp file; the live document is
    /// untouched by it. The single owner removes such leftovers when it loads.
    fn remove_orphan_temp_files(&self) {
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        let prefix = format!(".{}.", self.file_name());
        let Ok(entries) = fs::read_dir(parent) else { return };
        for entry in entries.flatten() {
            let file = entry.file_name();
            let file = file.to_string_lossy();
            if file.starts_with(&prefix) && file.ends_with(".tmp") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    fn file_name(&self) -> String {
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("settings.json")
            .to_owned()
    }

    fn corrupt_backup_path(&self) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let name = self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings.json");
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        self.path.with_file_name(format!(
            "{name}.corrupt-{stamp}-{}-{sequence}",
            std::process::id()
        ))
    }

    fn pre_migration_backup_path(&self, from_version: u64, revision: u64) -> PathBuf {
        self.path.with_file_name(format!(
            "{}.pre-migration-v{from_version}-{revision:016x}",
            self.file_name()
        ))
    }

    fn begin_migration(&self, from_version: u64, backup: &Path, backup_bytes: &[u8]) -> Result<(), SettingsError> {
        let backup_name = backup.file_name().and_then(|name| name.to_str())
            .ok_or(SettingsError::BackupVerification)?;
        let marker_value = serde_json::json!({
            "from_version": from_version,
            "backup_file": backup_name,
            "backup_revision": revision_of(backup_bytes),
        });
        let marker_bytes = serde_json::to_vec(&marker_value).map_err(|_| SettingsError::Serialization)?;
        let marker = migration_marker_path(&self.path);
        if marker.exists() {
            let existing = read_regular_file_bounded(&marker, 16 * 1024)
                .map_err(|_| SettingsError::Persistence)?;
            if existing != marker_bytes {
                return Err(SettingsError::BackupVerification);
            }
        } else {
            write_backup_synced(&marker, &self.path, &marker_bytes)?;
        }
        sync_settings_directory(self.path.parent().unwrap_or_else(|| Path::new(".")))?;
        Ok(())
    }

    fn reconcile_migration_marker(&self, settings: &Value) -> Result<(), SettingsError> {
        let marker = migration_marker_path(&self.path);
        let marker_bytes = match read_regular_file_bounded(&marker, 16 * 1024) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(SettingsError::Persistence),
        };
        let value: Value = serde_json::from_slice(&marker_bytes).map_err(|_| SettingsError::BackupVerification)?;
        let from_version = value.get("from_version").and_then(Value::as_u64)
            .ok_or(SettingsError::BackupVerification)?;
        let backup_file = value.get("backup_file").and_then(Value::as_str)
            .ok_or(SettingsError::BackupVerification)?;
        let backup_revision = value.get("backup_revision").and_then(Value::as_u64)
            .ok_or(SettingsError::BackupVerification)?;
        let expected_name = format!(
            "{}.pre-migration-v{from_version}-{backup_revision:016x}",
            self.file_name()
        );
        if backup_file != expected_name
            || Path::new(backup_file).file_name().and_then(|name| name.to_str()) != Some(backup_file)
        {
            return Err(SettingsError::BackupVerification);
        }
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        let backup_path = parent.join(backup_file);
        let metadata = fs::symlink_metadata(&backup_path).map_err(|_| SettingsError::BackupVerification)?;
        if !metadata.file_type().is_file() {
            return Err(SettingsError::BackupVerification);
        }
        let backup_bytes = read_regular_file_bounded(&backup_path, SETTINGS_FILE_MAX_BYTES)
            .map_err(|_| SettingsError::BackupVerification)?;
        if revision_of(&backup_bytes) != backup_revision {
            return Err(SettingsError::BackupVerification);
        }
        let backup_settings: Value = serde_json::from_slice(&backup_bytes)
            .map_err(|_| SettingsError::BackupVerification)?;
        if !backup_settings.is_object() || version_of(&backup_settings).unwrap_or(0) != from_version {
            return Err(SettingsError::BackupVerification);
        }

        // Retire the marker only after a valid, explicit schema version proves that
        // the live document moved forward. A downgrade, malformed version or missing version
        // on a non-zero source schema must keep the rollback journal and fail closed.
        let current_version = match settings.get("settings_version") {
            Some(Value::Number(_)) | Some(Value::String(_)) => {
                version_of(settings).ok_or(SettingsError::BackupVerification)?
            }
            None if from_version == 0 => 0,
            None | Some(_) => return Err(SettingsError::BackupVerification),
        };
        if current_version < from_version {
            return Err(SettingsError::BackupVerification);
        }
        if current_version > from_version {
            // The commit crossed the schema-version boundary. Retry this cleanup on startup
            // if marker deletion itself was interrupted.
            if fs::remove_file(&marker).is_ok() {
                let _ = sync_settings_directory(parent);
            }
        }
        Ok(())
    }

    /// Deterministic fault-injection seam. An error from the hook deliberately leaves the synced
    /// temp and any migration marker behind, as a process interruption would.
    fn commit_with_hook(
        &mut self,
        expected_revision: u64,
        settings: &Value,
        after_temp_synced: impl FnOnce(&Path) -> Result<(), SettingsError>,
    ) -> Result<u64, SettingsError> {
        if !settings.is_object() {
            return Err(SettingsError::CorruptDocument);
        }
        let current_bytes = self.read_bytes()?;
        let current_revision = current_bytes.as_deref().map(revision_of).unwrap_or(0);
        if current_revision != expected_revision {
            return Err(SettingsError::ConcurrentUpdate);
        }
        // Every live document read is capped at SETTINGS_FILE_MAX_BYTES. Reject an oversized
        // next document before creating backups, migration markers or a temporary replacement.
        // Do this after the revision check so stale writers do not serialize large documents.
        let serialized =
            serde_json::to_vec_pretty(settings).map_err(|_| SettingsError::Serialization)?;
        if serialized.len() as u64 > SETTINGS_FILE_MAX_BYTES {
            return Err(SettingsError::Persistence);
        }

        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|_| SettingsError::Persistence)?;

        let mut marker = None;
        if let Some(bytes) = current_bytes.as_deref() {
            let from_version = document_version(bytes).unwrap_or(0);
            let to_version = version_of(settings).unwrap_or(from_version);
            let is_migration = from_version != to_version;
            let backup = if is_migration {
                self.pre_migration_backup_path(from_version, current_revision)
            } else {
                self.path.with_file_name(format!(
                    "{}.backup-{current_revision:016x}",
                    self.file_name()
                ))
            };
            if !backup.exists() {
                write_backup_synced(&backup, &self.path, bytes)?;
            }
            let verified = read_regular_file_bounded(&backup, SETTINGS_FILE_MAX_BYTES)
            .map_err(|_| SettingsError::Persistence)?;
            if verified != bytes {
                return Err(SettingsError::BackupVerification);
            }
            if is_migration {
                self.begin_migration(from_version, &backup, bytes)?;
                marker = Some(migration_marker_path(&self.path));
            }
        }

        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = self.path.with_file_name(format!(
            ".{}.{}.{}.tmp",
            self.file_name(),
            std::process::id(),
            sequence
        ));
        write_new_synced(&temp, &serialized)?;
        after_temp_synced(&temp)?;
        if replace_file_atomically(&temp, &self.path).is_err() {
            let _ = fs::remove_file(&temp);
            return Err(SettingsError::AtomicReplace);
        }
        sync_settings_directory(parent)?;

        if let Some(marker) = marker {
            // If deletion is interrupted, load() verifies the rollback copy and retires the
            // marker after confirming that the new schema is live.
            if fs::remove_file(&marker).is_ok() {
                let _ = sync_settings_directory(parent);
            }
        }

        prune_settings_backups(&self.path);
        Ok(revision_of(&serialized))
    }
}

impl SettingsRepository for JsonFileSettingsRepository {
    fn load(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError> {
        self.remove_orphan_temp_files();
        let Some(bytes) = self.read_bytes()? else {
            return Ok(None);
        };
        let settings: Value =
            serde_json::from_slice(&bytes).map_err(|_| SettingsError::CorruptDocument)?;
        if !settings.is_object() {
            return Err(SettingsError::CorruptDocument);
        }
        self.reconcile_migration_marker(&settings)?;
        Ok(Some(SettingsSnapshot {
            revision: revision_of(&bytes),
            settings,
        }))
    }

    fn commit(
        &mut self,
        expected_revision: u64,
        settings: &Value,
    ) -> Result<u64, SettingsError> {
        self.commit_with_hook(expected_revision, settings, |_| Ok(()))
    }


    fn preserve_corrupt(&mut self) -> Result<(), SettingsError> {
        let Some(bytes) = self.read_bytes()? else {
            return Ok(());
        };
        let backup = self.corrupt_backup_path();
        write_backup_synced(&backup, &self.path, &bytes)?;
        let verified = read_regular_file_bounded(&backup, SETTINGS_FILE_MAX_BYTES)
            .map_err(|_| SettingsError::Persistence)?;
        if verified != bytes {
            return Err(SettingsError::BackupVerification);
        }
        fs::remove_file(&self.path).map_err(|_| SettingsError::Persistence)?;
        Ok(())
    }

    fn preserve_pre_migration(&mut self, from_version: u32) -> Result<(), SettingsError> {
        let Some(bytes) = self.read_bytes()? else {
            return Ok(());
        };
        let backup = self.pre_migration_backup_path(u64::from(from_version), revision_of(&bytes));
        if !backup.exists() {
            write_backup_synced(&backup, &self.path, &bytes)?;
        }
        let verified = read_regular_file_bounded(&backup, SETTINGS_FILE_MAX_BYTES)
            .map_err(|_| SettingsError::Persistence)?;
        if verified != bytes {
            return Err(SettingsError::BackupVerification);
        }
        Ok(())
    }

    fn recover_from_backup(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError> {
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        let name = self.file_name();
        let prefixes = [format!("{name}.backup-"), format!("{name}.pre-migration-")];
        let Ok(entries) = fs::read_dir(parent) else {
            return Ok(None);
        };
        let mut candidates: Vec<(SystemTime, PathBuf)> = entries
            .flatten()
            .filter(|entry| {
                let file = entry.file_name();
                let file = file.to_string_lossy();
                prefixes.iter().any(|prefix| file.starts_with(prefix.as_str()))
            })
            .filter_map(|entry| {
                if !entry.file_type().ok()?.is_file() {
                    return None;
                }
                let modified = entry.metadata().ok()?.modified().ok()?;
                Some((modified, entry.path()))
            })
            .collect();
        // Newest first; the name breaks timestamp ties deterministically.
        candidates.sort_by(|a, b| b.cmp(a));
        for (_, path) in candidates {
            let Ok(bytes) =
                read_regular_file_bounded(&path, SETTINGS_FILE_MAX_BYTES)
            else {
                continue;
            };
            // Both JSON shape and the immutable revision suffix must agree before recovery.
            if !backup_bytes_are_verified(&path, &name, &bytes) {
                continue;
            }
            let Ok(settings) = serde_json::from_slice::<Value>(&bytes) else { continue };
            return Ok(Some(SettingsSnapshot { revision: 0, settings }));
        }
        Ok(None)
    }
}


#[cfg(windows)]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination_wide: Vec<u16> = destination.as_os_str().encode_wide().chain(Some(0)).collect();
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
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

fn sync_settings_directory(parent: &Path) -> Result<(), SettingsError> {
    #[cfg(unix)]
    {
        let directory = fs::File::open(parent).map_err(|_| SettingsError::Persistence)?;
        directory.sync_all().map_err(|_| SettingsError::Persistence)?;
    }
    #[cfg(not(unix))]
    {
        let _ = parent;
    }
    Ok(())
}

fn write_new_synced(path: &Path, bytes: &[u8]) -> Result<(), SettingsError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| SettingsError::Persistence)?;
    file.write_all(bytes).map_err(|_| SettingsError::Persistence)?;
    file.sync_all().map_err(|_| SettingsError::Persistence)?;
    Ok(())
}

/// Publishes immutable backups and migration markers without exposing a partially written
/// final pathname. The staged file is flushed first; hard_link atomically creates the final
/// name only if it does not already exist. The staging name matches startup temp cleanup.
fn write_backup_synced(
    path: &Path,
    settings_path: &Path,
    bytes: &[u8],
) -> Result<(), SettingsError> {
    let settings_name = settings_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("settings.json");
    let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temp = settings_path.with_file_name(format!(
        ".{settings_name}.{}.{}.tmp",
        std::process::id(),
        sequence
    ));
    let parent = settings_path.parent().unwrap_or_else(|| Path::new("."));

    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|_| SettingsError::Persistence)?;
        file.write_all(bytes).map_err(|_| SettingsError::Persistence)?;
        file.sync_all().map_err(|_| SettingsError::Persistence)?;
        drop(file);

        // Hard-link creation is atomic and fails rather than replacing an existing backup or
        // marker. The source and destination live in the same directory/filesystem.
        fs::hard_link(&temp, path).map_err(|_| SettingsError::Persistence)?;
        fs::remove_file(&temp).map_err(|_| SettingsError::Persistence)?;
        sync_settings_directory(parent)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Opaque content ETag for compare-and-swap only: the first 64 bits of the SHA-256 of the document.
/// It is not ordered; commit order is the persisted `settings_generation`.
fn revision_of(bytes: &[u8]) -> u64 {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut prefix = [0u8; 8];
    prefix.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(prefix)
}

/// SEC-014: the Windows DPAPI compatibility reader is retired (owner confirmed 2026-12-16).
/// Legacy `dpapi:` ciphertext in Settings is never decrypted again; it stays preserved in the
/// document and reads report it as unreadable so the user re-enters the credential. New
/// credentials are written only to the Credential Manager vault, so this store can neither
/// protect nor read anything and never falls back to plaintext.
#[derive(Clone, Copy, Debug, Default)]
pub struct RetiredLegacySecretStore;

impl SecretStore for RetiredLegacySecretStore {
    fn protect(&self, _plaintext: &[u8]) -> Result<String, SettingsError> {
        Err(SettingsError::SecretVaultUnavailable)
    }

    fn is_configured(&self, _protected: &str) -> bool {
        false
    }

    fn with_secret<T>(
        &self,
        _protected: &str,
        _consume: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, SettingsError> {
        Err(SettingsError::SecretUnavailable)
    }
}

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn MoveFileExW(existing_name: *const u16, new_name: *const u16, flags: u32) -> i32;
}

/// Collects committed Settings events so the Host can publish them only after the matching
/// immutable read snapshot is visible to readers.
#[derive(Default)]
struct PendingSettingsEvents {
    changes: Mutex<Vec<SettingsChanged>>,
}

impl PendingSettingsEvents {
    fn take(&self) -> Vec<SettingsChanged> {
        let mut changes = self.changes.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *changes)
    }
}

impl SettingsChangeSink for PendingSettingsEvents {
    fn publish(&self, change: SettingsChanged) {
        self.changes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(change);
    }
}

/// Registers the single Settings owner with the application Runtime. The authorizer is
/// injected by the capability layer; this adapter deliberately has no permissive default.
pub struct SettingsRuntimeService<A, R = JsonFileSettingsRepository, S = RetiredLegacySecretStore> {
    make_repository: Box<dyn Fn() -> R + Send>,
    secret_store: S,
    credential_vault: Option<Arc<dyn kira_app::credentials::CredentialVault>>,
    authorizer: Arc<Mutex<A>>,
    events: Option<Arc<dyn SettingsChangeSink>>,
    pending_events: Arc<PendingSettingsEvents>,
    writer_order: Arc<Mutex<()>>,
    shared: Arc<Mutex<Option<SettingsService<R, S, Arc<Mutex<A>>>>>>,
    snapshot: Arc<RwLock<Option<Arc<SettingsReadSnapshot>>>>,
}

fn map_google_vault_error(error: kira_app::credentials::CredentialVaultError) -> SettingsError {
    use kira_app::credentials::CredentialVaultError as E;
    match error {
        E::NotFound | E::Unreadable => SettingsError::SecretUnavailable,
        E::AccessDenied | E::Unavailable => SettingsError::SecretVaultUnavailable,
        E::InvalidTarget => SettingsError::InvalidProvider,
        E::EmptySecret => SettingsError::SecretProtection,
        E::TooLarge => SettingsError::SecretTooLong,
    }
}

pub struct SettingsHandle<A, R = JsonFileSettingsRepository, S = RetiredLegacySecretStore> {
    shared: Arc<Mutex<Option<SettingsService<R, S, Arc<Mutex<A>>>>>>,
    snapshot: Arc<RwLock<Option<Arc<SettingsReadSnapshot>>>>,
    secret_store: S,
    credential_vault: Option<Arc<dyn kira_app::credentials::CredentialVault>>,
    events: Option<Arc<dyn SettingsChangeSink>>,
    pending_events: Arc<PendingSettingsEvents>,
    writer_order: Arc<Mutex<()>>,
}

impl<A, R, S: Clone> Clone for SettingsHandle<A, R, S> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
            snapshot: Arc::clone(&self.snapshot),
            secret_store: self.secret_store.clone(),
            credential_vault: self.credential_vault.clone(),
            events: self.events.clone(),
            pending_events: Arc::clone(&self.pending_events),
            writer_order: Arc::clone(&self.writer_order),
        }
    }
}

impl<A, R, S> SettingsHandle<A, R, S>
where
    A: SettingsAuthorizer,
    R: SettingsRepository,
    S: SecretStore,
{
    /// Clone the immutable snapshot handle under a short read lock; all interpretation happens
    /// after the lock is released. Readers never wait for disk, vault, provider or event work.
    fn read_snapshot(&self) -> Result<Arc<SettingsReadSnapshot>, SettingsError> {
        let wait_started = Instant::now();
        let guard = self.snapshot.read().map_err(|_| SettingsError::LockPoisoned)?;
        let snapshot = guard.as_ref().cloned();
        drop(guard);
        record_settings_latency(
            "snapshot_lock_wait",
            wait_started.elapsed(),
            if snapshot.is_some() { "success" } else { "not_ready" },
            "reader",
        );
        snapshot.ok_or(SettingsError::NotReady)
    }

    fn with_snapshot<T>(
        &self,
        operation: &str,
        action: impl FnOnce(&SettingsReadSnapshot) -> Result<T, SettingsError>,
    ) -> Result<T, SettingsError> {
        let snapshot = self.read_snapshot()?;
        let started = Instant::now();
        let result = action(&snapshot);
        record_settings_latency(
            operation,
            started.elapsed(),
            if result.is_ok() { "success" } else { "error" },
            "snapshot",
        );
        result
    }

    /// Serialize mutations through the sole owner, then atomically publish a fresh immutable view.
    fn with_mutation<T>(
        &self,
        operation: impl FnOnce(
            &mut SettingsService<R, S, Arc<Mutex<A>>>,
        ) -> Result<T, SettingsError>,
    ) -> Result<T, SettingsError> {
        // Serialize commit + snapshot publication + event publication. Snapshot readers do not
        // acquire this mutex, so a slow event consumer cannot block Settings reads.
        let order_wait_started = Instant::now();
        let _writer_order = self.writer_order.lock().map_err(|_| SettingsError::LockPoisoned)?;
        record_settings_latency("writer_order_wait", order_wait_started.elapsed(), "success", "writer_order");
        let (result, changes) = {
            let lock_wait_started = Instant::now();
            let mut guard = self.shared.lock().map_err(|_| SettingsError::LockPoisoned)?;
            record_settings_latency("writer_lock_wait", lock_wait_started.elapsed(), "success", "writer");
            let service = guard.as_mut().ok_or(SettingsError::NotReady)?;
            let previous_generation = service.generation();
            let operation_started = Instant::now();
            let result = operation(service);
            let committed_during_error = service.generation() != previous_generation;
            if result.is_ok() || committed_during_error {
                let next = Arc::new(service.read_snapshot());
                let mut published = self.snapshot.write().unwrap_or_else(|poisoned| poisoned.into_inner());
                *published = Some(next);
            }
            record_settings_latency(
                "write_operation",
                operation_started.elapsed(),
                if result.is_ok() { "success" } else { "error" },
                "writer",
            );
            // A multi-step vault delete may durably publish a retirement tombstone and then
            // return a vault error. Publish that committed snapshot/event even on the error.
            // External event consumers still run after the Settings mutex is released.
            (result, self.pending_events.take())
        };

        if result.is_ok() || !changes.is_empty() {
            if let Some(events) = &self.events {
                for change in changes {
                    events.publish(change);
                }
            }
        }
        result
    }
}

/// Typed Host command facade over the single Settings owner. Each method runs one short
/// operation; no caller receives the mutable service, repository or vault adapter.
impl<A, R, S> SettingsHandle<A, R, S>
where
    A: SettingsAuthorizer,
    R: SettingsRepository,
    S: SecretStore,
{
    pub fn schema_version(&self) -> Result<u32, SettingsError> {
        self.with_snapshot("snapshot_schema_version", |snapshot| Ok(snapshot.schema_version()))
    }
    pub fn catalog(&self) -> Result<Vec<Value>, SettingsError> {
        self.with_snapshot("snapshot_catalog", |snapshot| Ok(snapshot.catalog()))
    }
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Value>, SettingsError> {
        self.with_snapshot("snapshot_search", |snapshot| snapshot.search(query, limit))
    }
    fn read_protected_secret_lease(
        &self,
        protected: &str,
    ) -> Result<Result<kira_app::credentials::SecretLease, SecretState>, SettingsError> {
        match self.secret_store.with_secret_material(protected, |material| material.into_lease()) {
            Ok(Ok(lease)) => Ok(Ok(lease)),
            Ok(Err(kira_app::credentials::SecretBufferError::Empty)) => {
                Ok(Err(SecretState::NotConfigured))
            }
            Ok(Err(kira_app::credentials::SecretBufferError::TooLarge)) => {
                Ok(Err(SecretState::Unreadable))
            }
            Err(SettingsError::SecretUnavailable | SettingsError::SecretProtection) => {
                Ok(Err(SecretState::Unreadable))
            }
            Err(error) => Err(error),
        }
    }

    fn read_credential_lease_from_snapshot(
        &self,
        snapshot: &SettingsReadSnapshot,
        key: &str,
    ) -> Result<Result<kira_app::credentials::SecretLease, SecretState>, SettingsError> {
        if !snapshot.is_sensitive(key) {
            return Err(SettingsError::SecretUnavailable);
        }
        if snapshot.credential_is_retiring(key)? {
            return Ok(Err(SecretState::NotConfigured));
        }
        let protected = snapshot.protected_secret(key)?;
        if let Some(vault) = self.credential_vault.as_ref() {
            let target = kira_app::credentials::CredentialTarget::for_settings_field(key)
                .map_err(|_| SettingsError::InvalidProvider)?;
            match vault.read(&target) {
                Ok(lease) => return Ok(Ok(lease)),
                Err(kira_app::credentials::CredentialVaultError::NotFound) => {
                    // An existing vault value always wins over stale migration metadata. This
                    // also recovers a crash after vault.store but before the journal commit.
                    if snapshot.credential_needs_reentry(key)? {
                        return Ok(Err(SecretState::NeedsReentry));
                    }
                    // SEC-014 retired DPAPI decryption. Keep the ciphertext untouched, but do not
                    // misreport it as a Credential Manager account/profile failure.
                    return match protected {
                        Some(protected) if protected.starts_with("dpapi:") => {
                            Ok(Err(SecretState::NeedsReentry))
                        }
                        Some(protected) => self.read_protected_secret_lease(&protected),
                        None => Ok(Err(SecretState::NotConfigured)),
                    };
                }
                Err(
                    kira_app::credentials::CredentialVaultError::AccessDenied
                    | kira_app::credentials::CredentialVaultError::Unavailable,
                ) => return Err(SettingsError::SecretVaultUnavailable),
                Err(
                    kira_app::credentials::CredentialVaultError::Unreadable
                    | kira_app::credentials::CredentialVaultError::TooLarge
                    | kira_app::credentials::CredentialVaultError::EmptySecret,
                ) => return Ok(Err(SecretState::Unreadable)),
                Err(kira_app::credentials::CredentialVaultError::InvalidTarget) => {
                    return Err(SettingsError::InvalidProvider);
                }
            }
        }

        match protected {
            Some(protected) => self.read_protected_secret_lease(&protected),
            None => Ok(Err(SecretState::NotConfigured)),
        }
    }

    fn get_from_snapshot(
        &self,
        snapshot: &SettingsReadSnapshot,
        key: &str,
        character_id: Option<&str>,
    ) -> Result<Value, SettingsError> {
        if snapshot.is_sensitive(key) {
            let configured = match self.read_credential_lease_from_snapshot(snapshot, key) {
                Ok(Ok(_lease)) => true,
                Ok(Err(_)) | Err(SettingsError::SecretVaultUnavailable) => false,
                Err(error) => return Err(error),
            };
            return Ok(serde_json::json!({ "configured": configured }));
        }
        snapshot.get(key, character_id)
    }

    pub fn get(&self, key: &str, character_id: Option<&str>) -> Result<Value, SettingsError> {
        self.with_snapshot("snapshot_get", |snapshot| self.get_from_snapshot(snapshot, key, character_id))
    }
    pub fn get_many(
        &self,
        keys: &[String],
        character_id: Option<&str>,
    ) -> Result<BTreeMap<String, Value>, SettingsError> {
        self.with_snapshot("snapshot_get_many", |snapshot| {
            let mut result = BTreeMap::new();
            for key in keys {
                result.insert(key.clone(), self.get_from_snapshot(snapshot, key, character_id)?);
            }
            Ok(result)
        })
    }
    pub fn set(
        &self,
        key: &str,
        value: Value,
        character_id: Option<&str>,
    ) -> Result<SettingsWriteResult, SettingsError> {
        self.with_mutation(|s| s.set(key, value, character_id))
    }
    pub fn set_many(
        &self,
        values: &BTreeMap<String, Value>,
        character_id: Option<&str>,
    ) -> Result<Vec<SettingsWriteResult>, SettingsError> {
        self.with_mutation(|s| s.set_many(values, character_id))
    }
    /// BUG-084: atomic read-modify-write inside one writer transaction. Appends `entry` to the
    /// string-list setting `key` unless already present; concurrent callers cannot lose each other.
    pub fn append_unique_string(
        &self,
        key: &str,
        entry: &str,
        character_id: Option<&str>,
    ) -> Result<Vec<SettingsWriteResult>, SettingsError> {
        self.with_mutation(|s| {
            let mut list: Vec<Value> =
                s.get(key, character_id).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
            if list.iter().any(|x| x.as_str() == Some(entry)) {
                return Ok(Vec::new());
            }
            list.push(Value::String(entry.to_owned()));
            s.set_many(&BTreeMap::from([(key.to_owned(), Value::Array(list))]), character_id)
        })
    }
    pub fn set_secret(
        &self,
        key: &str,
        value: &[u8],
        provider_id: Option<&str>,
    ) -> Result<SecretWriteResult, SettingsError> {
        if let Some(vault) = self.credential_vault.clone() {
            self.with_mutation(|service| {
                service.set_secret_with_vault(key, value, provider_id, vault.as_ref())
            })
        } else {
            self.with_mutation(|service| service.set_secret(key, value, provider_id))
        }
    }
    /// SEC-004: verified legacy-secret -> vault migration through the single writer; counts only.
    pub fn migrate_legacy_secrets(
        &self,
        vault: &dyn kira_app::credentials::CredentialVault,
    ) -> Result<kira_app::secret_migration::MigrationReport, SettingsError> {
        self.with_mutation(|s| s.migrate_legacy_secrets(vault))
    }
    pub fn secret_state(&self, key: &str) -> Result<SecretState, SettingsError> {
        if key == "google_api_key" {
            return self.read_google_key_leases().map(|keys| {
                if keys.is_empty() { SecretState::NotConfigured } else { SecretState::Readable }
            });
        }
        match self.read_secret_lease_for_provider(key)? {
            Ok(_lease) => Ok(SecretState::Readable),
            Err(state) => Ok(state),
        }
    }

    /// Reads one credential into a move-only request lease. Vault leases are
    /// move-only and zeroizing; legacy ciphertext is reported unreadable.
    pub fn read_google_key_leases(&self) -> Result<Vec<kira_app::credentials::SecretLease>, SettingsError> {
        let vault = self.credential_vault.as_ref().ok_or(SettingsError::SecretVaultUnavailable)?.clone();
        let _writer = self.writer_order.lock().map_err(|_| SettingsError::LockPoisoned)?;
        self.ensure_google_keyset_ready(vault.as_ref(), false)?;
        self.read_google_key_slots(vault.as_ref())
    }

    pub fn update_google_key_leases<T>(
        &self,
        update: impl FnOnce(&mut Vec<zeroize::Zeroizing<Vec<u8>>>) -> Result<T, SettingsError>,
    ) -> Result<T, SettingsError> {
        self.update_google_key_leases_inner(update, false)
    }

    /// Explicit Edit-key replacement may recover an unreadable legacy DPAPI value.
    pub fn replace_google_key_leases<T>(
        &self,
        update: impl FnOnce(&mut Vec<zeroize::Zeroizing<Vec<u8>>>) -> Result<T, SettingsError>,
    ) -> Result<T, SettingsError> {
        self.update_google_key_leases_inner(update, true)
    }

    fn update_google_key_leases_inner<T>(
        &self,
        update: impl FnOnce(&mut Vec<zeroize::Zeroizing<Vec<u8>>>) -> Result<T, SettingsError>,
        allow_unreadable_legacy: bool,
    ) -> Result<T, SettingsError> {
        self.with_mutation(|service| service.authorize_secret_write("provider_api_key", Some("google")))?;
        let vault = self.credential_vault.as_ref().ok_or(SettingsError::SecretVaultUnavailable)?.clone();
        let _writer = self.writer_order.lock().map_err(|_| SettingsError::LockPoisoned)?;
        self.ensure_google_keyset_ready(vault.as_ref(), allow_unreadable_legacy)?;
        let mut current = self.read_google_key_slots(vault.as_ref())?
            .into_iter().map(|lease| zeroize::Zeroizing::new(lease.as_bytes().to_vec())).collect::<Vec<_>>();
        let result = update(&mut current)?;
        if current.len() > 1024 { return Err(SettingsError::TooManyKeys); }
        for key in &current {
            if key.is_empty() { return Err(SettingsError::SecretProtection); }
            if key.len() > kira_app::credentials::MAX_CREDENTIAL_BYTES { return Err(SettingsError::SecretTooLong); }
            if std::str::from_utf8(key).is_err() { return Err(SettingsError::SecretProtection); }
        }
        let mut previous: Vec<Option<zeroize::Zeroizing<Vec<u8>>>> = Vec::new();
        for index in 1..=1024 {
            let target = kira_app::credentials::CredentialTarget::google_key_slot(index).map_err(|_| SettingsError::InvalidProvider)?;
            match vault.read(&target) {
                Ok(lease) if lease.as_bytes() == b"\0KIRA_GOOGLE_SLOT_DELETED_V1" => previous.push(None),
                Ok(lease) => previous.push(Some(zeroize::Zeroizing::new(lease.as_bytes().to_vec()))),
                Err(kira_app::credentials::CredentialVaultError::NotFound) => break,
                Err(error) => return Err(map_google_vault_error(error)),
            }
        }
        let last_previous = previous.iter().rposition(Option::is_some).unwrap_or(0);
        let write_count = current.len().max(last_previous);
        for index in 1..=write_count {
            let target = kira_app::credentials::CredentialTarget::google_key_slot(index).map_err(|_| SettingsError::InvalidProvider)?;
            let value: &[u8] = if index <= current.len() { current[index - 1].as_slice() } else { b"\0KIRA_GOOGLE_SLOT_DELETED_V1" };
            let write = kira_app::credentials::SecretBytes::new(value.to_vec())
                .map_err(|_| SettingsError::SecretTooLong)
                .and_then(|secret| vault.store(&target, secret).map_err(map_google_vault_error))
                .and_then(|_| vault.read(&target).map_err(map_google_vault_error))
                .and_then(|lease| if lease.as_bytes() == value { Ok(()) } else { Err(SettingsError::SecretProtection) });
            if let Err(error) = write {
                let mut rollback_failed = false;
                for rollback in (1..=index).rev() {
                    if let Ok(target) = kira_app::credentials::CredentialTarget::google_key_slot(rollback) {
                        match previous.get(rollback - 1).and_then(Option::as_ref) {
                            Some(old) => if let Ok(secret) = kira_app::credentials::SecretBytes::new(old.to_vec()) { if vault.store(&target, secret).is_err() { rollback_failed = true; } } else { rollback_failed = true; },
                            None => { if vault.remove(&target).is_err() { rollback_failed = true; } }
                        }
                    }
                }
                return Err(if rollback_failed { SettingsError::SecretProtection } else { error });
            }
        }
        for index in current.len() + 1..=last_previous {
            if let Ok(target) = kira_app::credentials::CredentialTarget::google_key_slot(index) { let _ = vault.remove(&target); }
        }
        Ok(result)
    }

    fn ensure_google_keyset_ready(&self, vault: &dyn kira_app::credentials::CredentialVault, allow_unreadable_legacy: bool) -> Result<(), SettingsError> {
        let marker = kira_app::credentials::CredentialTarget::google_keyset_marker();
        match vault.read(&marker) {
            Ok(lease) if lease.as_bytes() == b"KIRA_GOOGLE_KEYSET_V1" => return Ok(()),
            Ok(_) => return Err(SettingsError::SecretProtection),
            Err(kira_app::credentials::CredentialVaultError::NotFound) => {}
            Err(error) => return Err(map_google_vault_error(error)),
        }
        match self.read_secret_lease_for_provider("google_api_key")? {
            Ok(lease) => {
                let text = std::str::from_utf8(lease.as_bytes()).map_err(|_| SettingsError::SecretUnavailable)?;
                for (position, line) in text.lines().map(str::trim).filter(|line| !line.is_empty()).enumerate() {
                    let index = position + 1;
                    if index > 1024 { return Err(SettingsError::TooManyKeys); }
                    let target = kira_app::credentials::CredentialTarget::google_key_slot(index).map_err(|_| SettingsError::InvalidProvider)?;
                    let secret = kira_app::credentials::SecretBytes::new(line.as_bytes().to_vec()).map_err(|_| SettingsError::SecretTooLong)?;
                    vault.store(&target, secret).map_err(map_google_vault_error)?;
                    let verified = vault.read(&target).map_err(map_google_vault_error)?;
                    if verified.as_bytes() != line.as_bytes() { return Err(SettingsError::SecretProtection); }
                }
            }
            Err(SecretState::NotConfigured) => {}
            Err(SecretState::NeedsReentry | SecretState::Unreadable) if allow_unreadable_legacy => {}
            Err(_) => return Err(SettingsError::SecretUnavailable),
        }
        let secret = kira_app::credentials::SecretBytes::new(b"KIRA_GOOGLE_KEYSET_V1".to_vec()).map_err(|_| SettingsError::SecretProtection)?;
        vault.store(&marker, secret).map_err(map_google_vault_error)?;
        let verified = vault.read(&marker).map_err(map_google_vault_error)?;
        if verified.as_bytes() != b"KIRA_GOOGLE_KEYSET_V1" { return Err(SettingsError::SecretProtection); }
        let legacy = kira_app::credentials::CredentialTarget::builtin(kira_app::credentials::BuiltinCredentialKind::Google);
        let _ = vault.remove(&legacy);
        Ok(())
    }

    fn read_google_key_slots(&self, vault: &dyn kira_app::credentials::CredentialVault) -> Result<Vec<kira_app::credentials::SecretLease>, SettingsError> {
        let mut keys = Vec::new();
        for index in 1..=1024 {
            let target = kira_app::credentials::CredentialTarget::google_key_slot(index).map_err(|_| SettingsError::InvalidProvider)?;
            match vault.read(&target) {
                Ok(lease) if lease.as_bytes() == b"\0KIRA_GOOGLE_SLOT_DELETED_V1" => {}
                Ok(lease) => keys.push(lease),
                Err(kira_app::credentials::CredentialVaultError::NotFound) => break,
                Err(error) => return Err(map_google_vault_error(error)),
            }
        }
        Ok(keys)
    }

    pub fn read_secret_lease_for_provider(
        &self,
        key: &str,
    ) -> Result<Result<kira_app::credentials::SecretLease, SecretState>, SettingsError> {
        let snapshot = self.read_snapshot()?;
        self.read_credential_lease_from_snapshot(&snapshot, key)
    }

    pub fn register_provider(&self, provider_id: &str) -> Result<(), SettingsError> {
        self.with_mutation(|s| s.register_provider(provider_id))
    }
    pub fn retire_provider_credential(&self, provider_id: &str) -> Result<bool, SettingsError> {
        let vault = self
            .credential_vault
            .as_ref()
            .ok_or(SettingsError::SecretVaultUnavailable)?
            .clone();
        self.with_mutation(|service| service.retire_provider_credential(provider_id, vault.as_ref()))
    }

    pub fn finalize_provider_removal(&self, provider_id: &str) -> Result<bool, SettingsError> {
        let vault = self
            .credential_vault
            .as_ref()
            .ok_or(SettingsError::SecretVaultUnavailable)?
            .clone();
        self.with_mutation(|service| service.finalize_provider_removal(provider_id, vault.as_ref()))
    }

    /// SEC-020: startup removal of credentials whose provider metadata no longer exists; counts only.
    pub fn reconcile_orphan_credentials(&self) -> Result<kira_app::settings::OrphanCredentialReport, SettingsError> {
        let vault = self
            .credential_vault
            .as_ref()
            .ok_or(SettingsError::SecretVaultUnavailable)?
            .clone();
        self.with_mutation(|service| Ok(service.reconcile_orphan_credentials(vault.as_ref())))
    }

    pub fn registered_provider_ids(&self) -> Result<Vec<String>, SettingsError> {
        self.with_snapshot("snapshot_provider_ids", |snapshot| Ok(snapshot.registered_provider_ids()))
    }

    /// Convenience path for callers without an external route-registry transaction.
    /// The Host Provider registry uses the explicit two-phase methods above.
    pub fn remove_provider(&self, provider_id: &str) -> Result<bool, SettingsError> {
        if self.credential_vault.is_some() {
            let exists = self.retire_provider_credential(provider_id)?;
            if !exists {
                return Ok(false);
            }
            return self.finalize_provider_removal(provider_id);
        }
        self.with_mutation(|service| service.remove_provider(provider_id))
    }
    pub fn legacy_provider_routing_settings(&self) -> Result<(Value, Value), SettingsError> {
        self.with_snapshot("snapshot_legacy_routing", |snapshot| Ok(snapshot.legacy_provider_routing_settings()))
    }
    pub fn reset(
        &self,
        key: Option<&str>,
        group: Option<&str>,
        character_id: Option<&str>,
    ) -> Result<SettingsResetResult, SettingsError> {
        self.with_mutation(|s| s.reset(key, group, character_id))
    }
    pub fn export(&self) -> Result<Value, SettingsError> {
        self.with_snapshot("snapshot_export", |snapshot| Ok(snapshot.export()))
    }
    pub fn import(&self, document: &Value) -> Result<SettingsImportResult, SettingsError> {
        self.with_mutation(|s| s.import(document))
    }
}


impl<A, R, S> SettingsReader for SettingsHandle<A, R, S>
where
    A: SettingsAuthorizer + 'static,
    R: SettingsRepository + 'static,
    S: SecretStore + 'static,
{
    fn get_many(
        &self,
        keys: &[String],
        character_id: Option<&str>,
    ) -> Result<BTreeMap<String, Value>, SettingsError> {
        self.get_many(keys, character_id)
    }
}

impl<A> SettingsRuntimeService<A>
where
    A: SettingsAuthorizer,
{
    /// Production composition: JSON file repository plus the retired (fail-closed) legacy secret store.
    pub fn new(path: impl Into<PathBuf>, authorizer: A) -> Self {
        let path: PathBuf = path.into();
        Self::with_adapters(
            move || JsonFileSettingsRepository::new(path.clone()),
            RetiredLegacySecretStore,
            authorizer,
        )
    }
}

impl<A, R, S> SettingsRuntimeService<A, R, S>
where
    A: SettingsAuthorizer,
    R: SettingsRepository,
    S: SecretStore,
{
    /// Host injects the repository factory (called once per recovery attempt), secret store and
    /// authorizer; the Runtime service remains the only owner/writer.
    pub fn with_adapters(
        make_repository: impl Fn() -> R + Send + 'static,
        secret_store: S,
        authorizer: A,
    ) -> Self {
        Self {
            make_repository: Box::new(make_repository),
            secret_store,
            credential_vault: None,
            authorizer: Arc::new(Mutex::new(authorizer)),
            events: None,
            pending_events: Arc::new(PendingSettingsEvents::default()),
            writer_order: Arc::new(Mutex::new(())),
            shared: Arc::new(Mutex::new(None)),
            snapshot: Arc::new(RwLock::new(None)),
        }
    }

    pub fn handle(&self) -> SettingsHandle<A, R, S>
    where
        S: Clone,
    {
        SettingsHandle {
            shared: Arc::clone(&self.shared),
            snapshot: Arc::clone(&self.snapshot),
            secret_store: self.secret_store.clone(),
            credential_vault: self.credential_vault.clone(),
            events: self.events.clone(),
            pending_events: Arc::clone(&self.pending_events),
            writer_order: Arc::clone(&self.writer_order),
        }
    }

    /// Injects the one Host-owned OS credential vault used by normal Settings and Provider
    /// reads/writes. The legacy SecretStore remains read-only compatibility during migration.
    pub fn with_credential_vault(
        mut self,
        vault: Arc<dyn kira_app::credentials::CredentialVault>,
    ) -> Self {
        self.credential_vault = Some(vault);
        self
    }

    pub fn with_events(mut self, events: Arc<dyn SettingsChangeSink>) -> Self {
        self.events = Some(events);
        self
    }
}

impl<A, R, S> kira_app::Service for SettingsRuntimeService<A, R, S>
where
    A: SettingsAuthorizer + 'static,
    R: SettingsRepository + 'static,
    S: SecretStore + Clone + 'static,
{
    fn name(&self) -> &'static str { "settings" }

    fn recover(&mut self) -> Result<(), String> {
        // Serialize initial snapshot publication with mutations and shutdown.
        let _writer_order = self.writer_order.lock()
            .map_err(|_| "settings writer-order lock is poisoned".to_owned())?;
        if self.shared.lock().map_err(|_| "settings lock is poisoned".to_owned())?.is_some() {
            return Ok(());
        }
        let schema = SettingsSchema::current()
        .map_err(|error| error.to_string())?;
        let repository = (self.make_repository)();
        // Keep the injected authority owned by the Runtime service as well as the recovered
        // Settings service. A failed recovery is retryable because Runtime remains Built.
        let buffered_events: Option<Arc<dyn SettingsChangeSink>> = self
            .events
            .as_ref()
            .map(|_| {
                let sink: Arc<dyn SettingsChangeSink> = self.pending_events.clone();
                sink
            });
        let service = SettingsService::open(
            repository,
            self.secret_store.clone(),
            Arc::clone(&self.authorizer),
            schema,
            buffered_events,
        ).map_err(|error| error.to_string())?;
        let snapshot = Arc::new(service.read_snapshot());
        let mut guard = self.shared.lock().map_err(|_| "settings lock is poisoned".to_owned())?;
        *guard = Some(service);
        *self.snapshot.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(snapshot);
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.shared.lock().map_err(|_| "settings lock is poisoned".to_owned())?
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "settings recovery did not initialize its owner".to_owned())
    }

    fn stop(&mut self) {
        // Wait for any committed event batch to finish before invalidating reader snapshots.
        let _writer_order = self.writer_order.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Ok(mut guard) = self.shared.lock() {
            let _ = guard.take();
        }
        *self.snapshot.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        let _ = self.pending_events.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira_app::credentials::CredentialVault as _;

    #[test]
    fn immutable_backup_publication_is_complete_and_never_overwrites() {
        let directory = tempfile::tempdir().expect("backup directory");
        let settings_path = directory.path().join("settings.json");
        let backup_path = directory.path().join("settings.json.backup-0000000000000001");

        write_backup_synced(&backup_path, &settings_path, b"complete rollback copy")
            .expect("publish immutable rollback copy");
        assert_eq!(
            read_regular_file_bounded(&backup_path, 1024).expect("read rollback copy"),
            b"complete rollback copy"
        );
        assert!(
            !fs::read_dir(directory.path()).expect("list staging").flatten()
                .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp")),
            "the staging file must be removed after publication"
        );

        assert!(
            write_backup_synced(&backup_path, &settings_path, b"replacement")
                .is_err(),
            "a deterministic backup target must never be replaced"
        );
        assert_eq!(
            read_regular_file_bounded(&backup_path, 1024).expect("original remains"),
            b"complete rollback copy"
        );
    }

    #[test]
    fn backup_reader_rejects_oversized_and_non_regular_files() {
        let directory = tempfile::tempdir().expect("backup directory");
        let oversized = directory.path().join("oversized.backup");
        fs::write(&oversized, b"0123456789").expect("write oversized backup");
        assert_eq!(
            read_regular_file_bounded(&oversized, 8).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );

        let nested = directory.path().join("nested");
        fs::create_dir(&nested).expect("create nested directory");
        assert!(
            read_regular_file_bounded(&nested, 8).is_err(),
            "directories must not be accepted as backup documents"
        );
    }

    #[cfg(unix)]
    #[test]
    fn backup_reader_rejects_symlinked_files() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().expect("backup directory");
        let target = directory.path().join("target");
        let link = directory.path().join("backup-link");
        fs::write(&target, b"verified backup").expect("write target");
        symlink(&target, &link).expect("create backup symlink");
        assert!(read_regular_file_bounded(&link, 1024).is_err());
    }

    #[test]
    fn oversized_live_settings_file_fails_closed_without_rewrite() {
        let dir = std::env::temp_dir().join(format!("kira-settings-big-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::File::create(&path).unwrap().set_len(SETTINGS_FILE_MAX_BYTES + 1).unwrap();
        let repo = JsonFileSettingsRepository::new(&path);
        assert!(matches!(repo.read_bytes(), Err(SettingsError::Persistence)));
        assert_eq!(fs::metadata(&path).unwrap().len(), SETTINGS_FILE_MAX_BYTES + 1);
        let _ = fs::remove_dir_all(&dir);
    }

    struct AllowAll;

    impl SettingsAuthorizer for AllowAll {
        fn authorize(&self, _key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            Ok(())
        }
    }

    type Shared = Arc<Mutex<Option<SettingsSnapshot>>>;

    /// In-memory repository so Application policy is exercised with no filesystem adapter.
    struct MemRepo {
        state: Shared,
        commits: Arc<AtomicU64>,
    }

    impl SettingsRepository for MemRepo {
        fn load(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError> {
            Ok(self.state.lock().map_err(|_| SettingsError::LockPoisoned)?.clone())
        }
        fn commit(&mut self, expected_revision: u64, settings: &Value) -> Result<u64, SettingsError> {
            let mut guard = self.state.lock().map_err(|_| SettingsError::LockPoisoned)?;
            let current = guard.as_ref().map(|s| s.revision).unwrap_or(0);
            if current != expected_revision {
                return Err(SettingsError::ConcurrentUpdate);
            }
            let revision = current + 1;
            *guard = Some(SettingsSnapshot { settings: settings.clone(), revision });
            self.commits.fetch_add(1, Ordering::SeqCst);
            Ok(revision)
        }
        fn preserve_corrupt(&mut self) -> Result<(), SettingsError> {
            *self.state.lock().map_err(|_| SettingsError::LockPoisoned)? = None;
            Ok(())
        }
    }

    #[derive(Clone)]
    struct FakeVault;

    impl SecretStore for FakeVault {
        fn protect(&self, plaintext: &[u8]) -> Result<String, SettingsError> {
            Ok(format!("fake:{}", plaintext.iter().map(|b| format!("{b:02x}")).collect::<String>()))
        }
        fn is_configured(&self, protected: &str) -> bool {
            protected.starts_with("fake:") && protected.len() > 5
        }
        fn with_secret<T>(&self, protected: &str, consume: impl FnOnce(&[u8]) -> T) -> Result<T, SettingsError> {
            let hex = protected.strip_prefix("fake:").ok_or(SettingsError::SecretUnavailable)?;
            let bytes: Vec<u8> = (0..hex.len() / 2)
                .filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
                .collect();
            Ok(consume(&bytes))
        }
    }

    #[derive(Default)]
    struct FakeCredentialVault {
        values: Mutex<BTreeMap<String, Vec<u8>>>,
        fail_remove: std::sync::atomic::AtomicBool,
        fail_read: std::sync::atomic::AtomicBool,
    }

    impl kira_app::credentials::CredentialVault for FakeCredentialVault {
        fn store(
            &self,
            target: &kira_app::credentials::CredentialTarget,
            secret: kira_app::credentials::SecretBytes,
        ) -> Result<(), kira_app::credentials::CredentialVaultError> {
            self.values
                .lock()
                .map_err(|_| kira_app::credentials::CredentialVaultError::Unavailable)?
                .insert(target.as_str().to_owned(), secret.as_bytes().to_vec());
            Ok(())
        }

        fn read(
            &self,
            target: &kira_app::credentials::CredentialTarget,
        ) -> Result<kira_app::credentials::SecretLease, kira_app::credentials::CredentialVaultError> {
            if self.fail_read.load(Ordering::SeqCst) {
                return Err(kira_app::credentials::CredentialVaultError::Unavailable);
            }
            let bytes = self.values
                .lock()
                .map_err(|_| kira_app::credentials::CredentialVaultError::Unavailable)?
                .get(target.as_str())
                .cloned()
                .ok_or(kira_app::credentials::CredentialVaultError::NotFound)?;
            kira_app::credentials::SecretLease::new(bytes)
                .map_err(|_| kira_app::credentials::CredentialVaultError::Unreadable)
        }

        fn remove(
            &self,
            target: &kira_app::credentials::CredentialTarget,
        ) -> Result<(), kira_app::credentials::CredentialVaultError> {
            if self.fail_remove.load(Ordering::SeqCst) {
                return Err(kira_app::credentials::CredentialVaultError::Unavailable);
            }
            self.values
                .lock()
                .map_err(|_| kira_app::credentials::CredentialVaultError::Unavailable)?
                .remove(target.as_str());
            Ok(())
        }
    }

    #[test]
    fn credential_vault_is_primary_and_falls_back_to_dpapi_only_when_missing() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let legacy = FakeVault.protect(b"legacy-dpapi-value").expect("legacy protect");
        *state.lock().expect("settings state") = Some(SettingsSnapshot {
            settings: serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                "tavily_api_key": legacy
            }),
            revision: 1,
        });
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let credential_vault = Arc::new(FakeCredentialVault::default());
        let target = kira_app::credentials::CredentialTarget::for_settings_field("tavily_api_key")
            .expect("Tavily target");
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_credential_vault(credential_vault.clone());
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("start");

        let legacy_read = handle
            .read_secret_lease_for_provider("tavily_api_key")
            .expect("legacy compatibility read")
            .expect("legacy credential");
        assert_eq!(legacy_read.as_bytes(), b"legacy-dpapi-value");

        credential_vault
            .store(
                &target,
                kira_app::credentials::SecretBytes::new(b"vault-primary-value".to_vec())
                    .expect("bounded secret"),
            )
            .expect("seed primary vault");
        let primary_read = handle
            .read_secret_lease_for_provider("tavily_api_key")
            .expect("vault read")
            .expect("vault credential");
        assert_eq!(
            primary_read.as_bytes(),
            b"vault-primary-value",
            "an existing vault value must win over stale DPAPI ciphertext"
        );

        let status = handle.get("tavily_api_key", None).expect("credential status");
        assert_eq!(status, serde_json::json!({"configured": true}));
        runtime.shutdown();
    }

    #[test]
    fn unavailable_credential_vault_is_not_misreported_as_an_unreadable_key() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let legacy = FakeVault.protect(b"legacy-must-not-mask-vault-outage")
            .expect("legacy protect");
        *state.lock().expect("settings state") = Some(SettingsSnapshot {
            settings: serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                "tavily_api_key": legacy
            }),
            revision: 1,
        });
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let credential_vault = Arc::new(FakeCredentialVault::default());
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_credential_vault(credential_vault.clone());
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("start");
        credential_vault.fail_read.store(true, Ordering::SeqCst);

        assert!(matches!(
            handle.read_secret_lease_for_provider("tavily_api_key"),
            Err(SettingsError::SecretVaultUnavailable)
        ));
        assert_eq!(
            handle.secret_state("tavily_api_key"),
            Err(SettingsError::SecretVaultUnavailable)
        );
        runtime.shutdown();
    }

    #[test]
    fn failed_vault_delete_publishes_tombstone_and_cannot_resurrect_legacy_secret() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let legacy = FakeVault.protect(b"old-dpapi-value").expect("legacy protect");
        *state.lock().expect("settings state") = Some(SettingsSnapshot {
            settings: serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                "tavily_api_key": legacy
            }),
            revision: 1,
        });
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let credential_vault = Arc::new(FakeCredentialVault::default());
        let target = kira_app::credentials::CredentialTarget::for_settings_field("tavily_api_key")
            .expect("Tavily target");
        credential_vault
            .store(
                &target,
                kira_app::credentials::SecretBytes::new(b"current-vault-value".to_vec())
                    .expect("bounded secret"),
            )
            .expect("seed vault");
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_credential_vault(credential_vault.clone());
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("start");

        credential_vault.fail_remove.store(true, Ordering::SeqCst);
        assert_eq!(
            handle.set_secret("tavily_api_key", b"", None).err(),
            Some(SettingsError::SecretVaultUnavailable)
        );
        assert!(
            matches!(
                handle.read_secret_lease_for_provider("tavily_api_key"),
                Ok(Err(SecretState::NotConfigured))
            ),
            "durable tombstone must suppress both vault and DPAPI fallback"
        );
        assert_eq!(
            state.lock().expect("state")
                .as_ref().expect("settings document")
                .settings["tavily_api_key"],
            "fake:6f6c642d64706170692d76616c7565",
            "legacy rollback material remains until the vault delete succeeds"
        );

        credential_vault.fail_remove.store(false, Ordering::SeqCst);
        handle.set_secret("tavily_api_key", b"", None).expect("retry vault deletion");
        assert!(matches!(
            handle.read_secret_lease_for_provider("tavily_api_key"),
            Ok(Err(SecretState::NotConfigured))
        ));
        assert_eq!(
            credential_vault.read(&target).unwrap_err(),
            kira_app::credentials::CredentialVaultError::NotFound
        );
        assert_eq!(
            state.lock().expect("state")
                .as_ref().expect("settings document")
                .settings["tavily_api_key"],
            ""
        );
        runtime.shutdown();
    }

    #[test]
    fn provider_removal_retires_the_os_credential_before_deleting_metadata() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let credential_vault = Arc::new(FakeCredentialVault::default());
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_credential_vault(credential_vault.clone());
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("start");

        handle.register_provider("custom-provider").expect("register provider");
        let written = handle
            .set_secret("provider_api_key", b"provider-owned-secret", Some("custom-provider"))
            .expect("store provider credential");
        assert!(written.configured);
        let target = kira_app::credentials::CredentialTarget::for_settings_field(
            "providers.custom-provider.api_key",
        ).expect("custom Provider target");
        assert_eq!(
            credential_vault.read(&target).expect("vault credential").as_bytes(),
            b"provider-owned-secret"
        );

        assert!(handle.remove_provider("custom-provider").expect("remove provider"));
        assert_eq!(
            credential_vault.read(&target).unwrap_err(),
            kira_app::credentials::CredentialVaultError::NotFound,
            "provider deletion must not leave an orphan OS credential"
        );
        let persisted = state.lock().expect("state").clone().expect("settings state");
        assert!(
            persisted.settings.get("providers")
                .and_then(Value::as_object)
                .is_some_and(|providers| !providers.contains_key("custom-provider")),
            "provider metadata is removed only after credential retirement succeeds"
        );
        assert!(
            !handle.remove_provider("custom-provider").expect("idempotent removal"),
            "repeated deletion should keep its existing false/no-op result"
        );
        runtime.shutdown();
    }

    #[test]
    fn tavily_key_uses_the_same_vault_path_as_provider_keys() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let credential_vault = Arc::new(FakeCredentialVault::default());
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_credential_vault(credential_vault.clone());
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new().register(service).build().expect("runtime");
        runtime.start().expect("start");

        assert_eq!(handle.secret_state("tavily_api_key").unwrap(), SecretState::NotConfigured);
        assert!(handle.set_secret("tavily_api_key", b"canary-tavily", None).expect("store").configured);
        let target = kira_app::credentials::CredentialTarget::for_settings_field("tavily_api_key")
            .expect("Tavily target");
        assert_eq!(target.as_str(), "kira:tavily");
        assert_eq!(credential_vault.read(&target).expect("vault copy").as_bytes(), b"canary-tavily");
        assert_eq!(handle.secret_state("tavily_api_key").unwrap(), SecretState::Readable);
        let lease = handle.read_secret_lease_for_provider("tavily_api_key").unwrap().expect("lease");
        assert_eq!(lease.as_bytes(), b"canary-tavily");
        drop(lease);
        let persisted = state.lock().expect("state").clone().expect("settings state");
        assert!(!persisted.settings.to_string().contains("canary-tavily"));

        assert!(!handle.set_secret("tavily_api_key", b"", None).expect("clear").configured);
        assert!(!handle.set_secret("tavily_api_key", b"", None).expect("idempotent clear").configured);
        assert_eq!(
            credential_vault.read(&target).unwrap_err(),
            kira_app::credentials::CredentialVaultError::NotFound
        );
        assert_eq!(handle.secret_state("tavily_api_key").unwrap(), SecretState::NotConfigured);
        runtime.shutdown();
    }

    struct BlockingAuthorizer {
        entered: std::sync::mpsc::Sender<()>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl SettingsAuthorizer for BlockingAuthorizer {
        fn authorize(&self, _key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            let _ = self.entered.send(());
            self.release.lock().expect("release lock").recv().expect("release signal");
            Ok(())
        }
    }

    #[test]
    fn immutable_snapshot_reads_do_not_wait_for_a_blocked_writer() {
        use std::sync::mpsc;
        use std::time::Duration;

        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let service = SettingsRuntimeService::with_adapters(
            make,
            FakeVault,
            BlockingAuthorizer { entered: entered_tx, release: Mutex::new(release_rx) },
        );
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new().register(service).build().expect("runtime");
        runtime.start().expect("start");
        let before = handle.get("ui_font_scale", None).expect("initial snapshot");

        let writer_handle = handle.clone();
        let writer = std::thread::spawn(move || {
            writer_handle.set("ui_font_scale", serde_json::json!(110), None)
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).expect("writer reached authorization");

        let reader_handle = handle.clone();
        let (read_tx, read_rx) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let _ = read_tx.send(reader_handle.get("ui_font_scale", None));
        });
        let read_result = read_rx.recv_timeout(Duration::from_secs(2));

        release_tx.send(()).expect("release writer");
        writer.join().expect("writer thread").expect("writer commit");
        reader.join().expect("reader thread");
        assert_eq!(read_result.expect("snapshot read must not wait for writer").expect("read"), before);
        assert_eq!(handle.get("ui_font_scale", None).expect("published snapshot"), serde_json::json!(110));
        runtime.shutdown();
        assert_eq!(
            handle.get("ui_font_scale", None),
            Err(SettingsError::NotReady),
            "shutdown must invalidate the published snapshot"
        );
    }

    #[test]
    #[ignore = "Settings latency benchmark; run explicitly on target hardware"]
    fn settings_snapshot_read_write_latency_p50_p95_p99() {
        use std::time::Instant;

        fn report(name: &str, mut samples: Vec<f64>) {
            samples.sort_by(|left, right| left.total_cmp(right));
            let quantile = |q: f64| {
                let index = ((samples.len().saturating_sub(1)) as f64 * q).round() as usize;
                samples.get(index).copied().unwrap_or(0.0)
            };
            println!(
                "{name}: n={} p50={:.3}ms p95={:.3}ms p99={:.3}ms",
                samples.len(),
                quantile(0.50),
                quantile(0.95),
                quantile(0.99),
            );
        }

        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll);
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new().register(service).build().expect("runtime");
        runtime.start().expect("start");

        let worker_keys = [
            ("web_search", false),
            ("news_feed_enabled", false),
            ("image_search", true),
            ("web_fallback", false),
        ];
        let barrier = Arc::new(std::sync::Barrier::new(worker_keys.len() + 1));
        let writes = Arc::new(Mutex::new(Vec::with_capacity(worker_keys.len() * 256)));
        let mut writers = Vec::new();
        for (key, first_value) in worker_keys {
            let writer_handle = handle.clone();
            let writer_barrier = Arc::clone(&barrier);
            let writer_samples = Arc::clone(&writes);
            writers.push(std::thread::spawn(move || {
                writer_barrier.wait();
                for index in 0..256 {
                    let value = if index % 2 == 0 { first_value } else { !first_value };
                    let started = Instant::now();
                    writer_handle
                        .set(key, serde_json::json!(value), None)
                        .expect("concurrent settings write");
                    writer_samples
                        .lock()
                        .expect("write timing samples")
                        .push(started.elapsed().as_secs_f64() * 1_000.0);
                }
            }));
        }

        barrier.wait();
        let mut reads = Vec::with_capacity(2_048);
        for _ in 0..2_048 {
            let started = Instant::now();
            handle.get_many(
                &[
                    "web_search".to_owned(),
                    "news_feed_enabled".to_owned(),
                    "image_search".to_owned(),
                    "web_fallback".to_owned(),
                ],
                None,
            ).expect("snapshot read during concurrent writes");
            reads.push(started.elapsed().as_secs_f64() * 1_000.0);
        }
        for writer in writers {
            writer.join().expect("settings writer thread");
        }

        report("settings.snapshot_read_during_writes", reads);
        report(
            "settings.serialized_write_under_contention",
            writes.lock().expect("write timing samples").clone(),
        );
        runtime.shutdown();
    }

    #[test]
    fn concurrent_snapshot_readers_and_writers_preserve_all_commits() {
        use std::sync::Barrier;

        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll);
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new().register(service).build().expect("runtime");
        runtime.start().expect("start");

        let values = vec![
            ("ui_font_scale", serde_json::json!(110)),
            ("ui_reduce_motion", serde_json::json!(true)),
            ("ui_high_contrast", serde_json::json!(true)),
            ("ui_reduce_transparency", serde_json::json!(true)),
        ];
        let keys: Vec<String> = values.iter().map(|(key, _)| (*key).to_owned()).collect();
        let start = Arc::new(Barrier::new(values.len() + 2));

        let reader_handle = handle.clone();
        let reader_start = Arc::clone(&start);
        let reader_keys = keys.clone();
        let reader = std::thread::spawn(move || {
            reader_start.wait();
            for _ in 0..500 {
                let snapshot = reader_handle.get_many(&reader_keys, None).expect("snapshot read");
                assert_eq!(snapshot.len(), reader_keys.len());
            }
        });

        let writers: Vec<_> = values
            .into_iter()
            .map(|(key, value)| {
                let writer_handle = handle.clone();
                let writer_start = Arc::clone(&start);
                std::thread::spawn(move || {
                    writer_start.wait();
                    writer_handle.set(key, value, None).expect("serialized settings write");
                })
            })
            .collect();

        start.wait();
        for writer in writers {
            writer.join().expect("writer thread");
        }
        reader.join().expect("reader thread");

        assert_eq!(handle.get("ui_font_scale", None).expect("font scale"), serde_json::json!(110));
        assert_eq!(handle.get("ui_reduce_motion", None).expect("reduce motion"), serde_json::json!(true));
        assert_eq!(handle.get("ui_high_contrast", None).expect("high contrast"), serde_json::json!(true));
        assert_eq!(handle.get("ui_reduce_transparency", None).expect("reduce transparency"), serde_json::json!(true));
        runtime.shutdown();
    }

    struct SnapshotObservingSink {
        reader: Mutex<Option<Box<dyn Fn() -> Value + Send + Sync>>>,
        observed: Mutex<Vec<Value>>,
    }

    impl SettingsChangeSink for SnapshotObservingSink {
        fn publish(&self, _change: SettingsChanged) {
            let reader = self.reader.lock().expect("snapshot reader lock");
            if let Some(reader) = reader.as_ref() {
                self.observed.lock().expect("observed events lock").push(reader());
            }
        }
    }

    #[test]
    fn settings_event_observers_see_the_new_snapshot_revision() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let sink = Arc::new(SnapshotObservingSink {
            reader: Mutex::new(None),
            observed: Mutex::new(Vec::new()),
        });
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_events(sink.clone());
        let handle = service.handle();
        let observer_handle = handle.clone();
        *sink.reader.lock().expect("snapshot reader lock") = Some(Box::new(move || {
            observer_handle.get("ui_font_scale", None).expect("published snapshot")
        }));

        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("start");

        handle
            .set("ui_font_scale", serde_json::json!(110), None)
            .expect("settings commit");

        assert_eq!(
            *sink.observed.lock().expect("observed events lock"),
            vec![serde_json::json!(110)],
            "event consumers must never observe the previous snapshot"
        );
        runtime.shutdown();
    }

    struct BlockingSettingsEventSink {
        published: std::sync::mpsc::Sender<SettingsChanged>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl SettingsChangeSink for BlockingSettingsEventSink {
        fn publish(&self, change: SettingsChanged) {
            let _ = self.published.send(change);
            let _ = self
                .release
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .recv();
        }
    }

    #[test]
    fn snapshot_reads_are_not_blocked_by_a_slow_event_consumer() {
        use std::sync::mpsc;
        use std::time::Duration;

        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let (published_tx, published_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let sink = Arc::new(BlockingSettingsEventSink {
            published: published_tx,
            release: Mutex::new(release_rx),
        });
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_events(sink);
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("start");

        let writer_handle = handle.clone();
        let writer = std::thread::spawn(move || {
            writer_handle.set("ui_font_scale", serde_json::json!(110), None)
        });
        let event = published_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("committed event reaches the external sink");

        // The sink is deliberately held open. The committed snapshot must already be visible,
        // and readers must not wait for external event-consumer work to finish.
        let reader_handle = handle.clone();
        let (read_tx, read_rx) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let _ = read_tx.send(reader_handle.get("ui_font_scale", None));
        });
        let read_while_sink_blocked = read_rx.recv_timeout(Duration::from_secs(2));

        let _ = release_tx.send(());
        writer.join().expect("writer thread").expect("settings commit");
        reader.join().expect("reader thread");

        assert!(
            read_while_sink_blocked.is_ok(),
            "snapshot reads must complete while an external event consumer is blocked"
        );
        assert_eq!(
            read_while_sink_blocked.expect("reader completed before event release")
                .expect("snapshot read"),
            serde_json::json!(110),
            "event delivery must start only after the committed snapshot is published"
        );
        let visible_generation = handle
            .read_snapshot()
            .expect("published snapshot")
            .generation();
        assert_eq!(
            event.generation, visible_generation,
            "the event generation must identify the snapshot visible during publication"
        );
        runtime.shutdown();
    }

    #[derive(Default)]
    struct RevisionSink(Mutex<Vec<u64>>);

    impl SettingsChangeSink for RevisionSink {
        fn publish(&self, change: SettingsChanged) {
            self.0.lock().expect("revision events").push(change.generation);
        }
    }

    #[test]
    fn concurrent_settings_writers_preserve_all_keys_and_commit_event_order() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let sink = Arc::new(RevisionSink::default());
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_events(sink.clone());
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("start");

        let writes = [
            ("web_search", false),
            ("news_feed_enabled", false),
            ("image_search", true),
            ("web_fallback", false),
            ("speak_replies", false),
            ("desktop_vision_enabled", true),
            ("voice_local_fallback", false),
            ("stream_speech", false),
        ];
        let barrier = Arc::new(std::sync::Barrier::new(writes.len()));
        let mut writers = Vec::new();
        for (key, value) in writes {
            let writer_handle = handle.clone();
            let writer_barrier = Arc::clone(&barrier);
            writers.push(std::thread::spawn(move || {
                writer_barrier.wait();
                writer_handle.set(key, serde_json::json!(value), None)
            }));
        }
        for writer in writers {
            writer.join().expect("writer thread").expect("concurrent settings write");
        }

        for (key, value) in writes {
            assert_eq!(
                handle.get(key, None).expect("committed setting"),
                serde_json::json!(value),
                "an independent concurrent update must not be lost: {key}"
            );
        }
        assert_eq!(
            commits.load(Ordering::SeqCst),
            1 + writes.len() as u64,
            "one initial defaults commit plus one commit for each changed key"
        );
        let revisions = sink.0.lock().expect("revision events").clone();
        assert_eq!(revisions.len(), writes.len(), "each committed mutation publishes one event");
        assert!(
            revisions.windows(2).all(|pair| pair[0] < pair[1]),
            "commit event revisions must be strictly increasing: {revisions:?}"
        );
        runtime.shutdown();
    }

    #[test]
    fn concurrent_global_and_character_reads_writes_preserve_kira_ren_mika_isolation() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let sink = Arc::new(RevisionSink::default());
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_events(sink.clone());
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("start");

        let barrier = Arc::new(std::sync::Barrier::new(7));
        let writes = [
            ("character_notes", "Kira private note", Some("kira")),
            ("character_notes", "Ren private note", Some("ren")),
            ("character_notes", "Mika private note", Some("mika")),
            ("ui_lang", "fa", None),
        ];
        let readers = [
            ("kira", "Kira private note"),
            ("ren", "Ren private note"),
            ("mika", "Mika private note"),
        ];
        let mut workers = Vec::new();

        for (key, value, character_id) in writes {
            let writer = handle.clone();
            let start = Arc::clone(&barrier);
            workers.push(std::thread::spawn(move || {
                start.wait();
                writer
                    .set(key, serde_json::json!(value), character_id)
                    .expect("concurrent scoped write");
            }));
        }
        for (character_id, expected) in readers {
            let reader = handle.clone();
            let start = Arc::clone(&barrier);
            workers.push(std::thread::spawn(move || {
                start.wait();
                for _ in 0..64 {
                    let value = reader
                        .get("character_notes", Some(character_id))
                        .expect("character snapshot read");
                    let actual = value.as_str().expect("character note string");
                    assert!(
                        actual.is_empty() || actual == expected,
                        "{character_id} observed another character's value: {actual}"
                    );
                }
            }));
        }

        for worker in workers {
            worker.join().expect("concurrent settings worker");
        }
        for (character_id, expected) in readers {
            assert_eq!(
                handle.get("character_notes", Some(character_id)).expect("final character read"),
                serde_json::json!(expected)
            );
        }
        assert_eq!(handle.get("ui_lang", None).expect("global read"), serde_json::json!("fa"));
        assert_eq!(
            handle.get("ui_lang", Some("ren")).expect("global read in Ren scope"),
            serde_json::json!("fa")
        );
        let events = sink.0.lock().expect("revision events").clone();
        assert_eq!(events.len(), writes.len());
        assert!(
            events.windows(2).all(|pair| pair[0] < pair[1]),
            "global and per-character commit events must be ordered: {events:?}"
        );
        runtime.shutdown();
    }

    #[test]
    fn provider_secret_status_uses_the_bounded_request_lease_contract() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll);
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("start");

        let protected = format!("fake:{}", "61".repeat(kira_app::credentials::MAX_CREDENTIAL_BYTES + 1));
        assert!(matches!(
            handle.read_protected_secret_lease(&protected),
            Ok(Err(SecretState::Unreadable))
        ), "oversized legacy material must not be reported as a usable configured credential");
        runtime.shutdown();
    }

    #[test]
    fn host_injects_fake_repository_and_vault_with_one_runtime_owner() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let service = SettingsRuntimeService::with_adapters(make.clone(), FakeVault, AllowAll);
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new().register(service).build().expect("runtime");
        assert_eq!(handle.schema_version(), Err(SettingsError::NotReady));
        runtime.start().expect("start");
        assert_eq!(handle.schema_version(), Ok(CURRENT_SETTINGS_SCHEMA_VERSION));

        handle.set_secret("tavily_api_key", b"canary-key", None).expect("secret");
        assert_eq!(handle.secret_state("tavily_api_key"), Ok(SecretState::Readable));
        let request_lease = handle
            .read_secret_lease_for_provider("tavily_api_key")
            .expect("request lease")
            .expect("configured secret");
        assert_eq!(request_lease.as_bytes(), b"canary-key");
        assert!(commits.load(Ordering::SeqCst) >= 1);
        // the persisted document never contains the plaintext
        let persisted = state.lock().expect("state").clone().expect("document").settings.to_string();
        assert!(!persisted.contains("canary-key"));

        runtime.shutdown();
        assert_eq!(handle.get("tavily_api_key", None), Err(SettingsError::NotReady));

        // a fresh Runtime over the same repository restores the committed secret
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll);
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new().register(service).build().expect("runtime");
        runtime.start().expect("restart");
        assert_eq!(handle.secret_state("tavily_api_key"), Ok(SecretState::Readable));
        runtime.shutdown();
    }

    fn durable_dir(tag: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-{tag}-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).expect("settings directory");
        directory
    }

    fn open_file_service(
        path: &Path,
    ) -> Result<SettingsService<JsonFileSettingsRepository, FakeVault, AllowAll>, SettingsError> {
        SettingsService::open(
            JsonFileSettingsRepository::new(path),
            FakeVault,
            AllowAll,
            SettingsSchema::current().expect("schema"),
            None,
        )
    }

    fn names(directory: &Path, needle: &str) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(directory)
            .expect("read dir")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(needle))
            .collect();
        found.sort();
        found
    }

    fn set_mtime(path: &Path, seconds_ago: u64) {
        let file = fs::OpenOptions::new().write(true).open(path).expect("open for mtime");
        file.set_modified(SystemTime::now() - std::time::Duration::from_secs(seconds_ago))
            .expect("set mtime");
    }

    #[test]
    fn upgrade_matrix_migrates_every_supported_version_with_verified_backup_and_idempotence() {
        for version in 0..CURRENT_SETTINGS_SCHEMA_VERSION {
            let directory = durable_dir("matrix");
            let path = directory.join("settings.json");
            let original = serde_json::to_vec(&serde_json::json!({
                "settings_version": version,
                "custom_extension": {"keep": version}
            })).expect("fixture");
            fs::write(&path, &original).expect("write fixture");

            let service = open_file_service(&path).expect("migrate");
            assert_eq!(service.schema_version(), CURRENT_SETTINGS_SCHEMA_VERSION);
            drop(service);

            let migrated: Value = serde_json::from_slice(&fs::read(&path).expect("read")).expect("json");
            assert_eq!(migrated["settings_version"], CURRENT_SETTINGS_SCHEMA_VERSION);
            assert_eq!(migrated["custom_extension"]["keep"], version);
            // an immutable, byte-identical pre-migration copy exists
            let backups = names(&directory, ".pre-migration-");
            assert_eq!(backups.len(), 1, "v{version}: {backups:?}");
            assert!(backups[0].contains(&format!("-v{version}-")));
            assert_eq!(fs::read(directory.join(&backups[0])).expect("backup"), original);

            // idempotent: a second open changes nothing and makes no further pre-migration copy
            let before = fs::read(&path).expect("read");
            drop(open_file_service(&path).expect("reopen"));
            assert_eq!(fs::read(&path).expect("read"), before);
            assert_eq!(names(&directory, ".pre-migration-").len(), 1);
            fs::remove_dir_all(directory).expect("cleanup");
        }
    }

    #[test]
    fn rollback_restores_the_pre_migration_document_and_migrates_again_identically() {
        let directory = durable_dir("rollback");
        let path = directory.join("settings.json");
        fs::write(&path, br#"{"settings_version": 3, "custom_extension": {"keep": true}}"#).expect("fixture");
        drop(open_file_service(&path).expect("migrate"));
        let migrated = fs::read(&path).expect("migrated");
        let backups = names(&directory, ".pre-migration-");
        fs::copy(directory.join(&backups[0]), &path).expect("rollback copy");
        assert!(String::from_utf8_lossy(&fs::read(&path).expect("rolled back")).contains("\"settings_version\": 3"));
        drop(open_file_service(&path).expect("migrate again"));
        assert_eq!(fs::read(&path).expect("again"), migrated);
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn future_schema_fails_closed_and_leaves_the_document_untouched() {
        let directory = durable_dir("future");
        let path = directory.join("settings.json");
        let future = br#"{"settings_version": 99, "from_the_future": {"x": 1}}"#;
        fs::write(&path, future).expect("fixture");
        assert!(matches!(open_file_service(&path), Err(SettingsError::FutureSchema(99))));
        assert_eq!(fs::read(&path).expect("untouched"), future);
        assert!(names(&directory, ".backup-").is_empty() && names(&directory, ".corrupt-").is_empty());
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn interrupted_write_leaves_the_live_document_intact_and_orphan_temp_is_cleaned() {
        let directory = durable_dir("interrupted");
        let path = directory.join("settings.json");
        drop(open_file_service(&path).expect("create"));
        let good = fs::read(&path).expect("good");
        // a crash after the temp write but before the rename
        let orphan = directory.join(".settings.json.4242.7.tmp");
        fs::write(&orphan, b"{\"settings_version\": 12, \"trunc").expect("orphan");
        let service = open_file_service(&path).expect("open after crash");
        assert!(service.warnings().is_empty());
        drop(service);
        assert!(!orphan.exists());
        assert_eq!(fs::read(&path).expect("live"), good);
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn corrupt_document_is_preserved_and_the_newest_valid_backup_is_restored_with_a_notice() {
        let directory = durable_dir("restore");
        let path = directory.join("settings.json");
        let write_backup = |n: u32| {
            let bytes = serde_json::to_vec(&serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                "custom_extension": {"n": n}
            })).expect("fixture");
            let path = directory.join(format!("settings.json.backup-{:016x}", revision_of(&bytes)));
            fs::write(&path, &bytes).expect("write backup");
            path
        };
        let old = write_backup(1);
        let newer = write_backup(2);
        let corrupt_bytes = b"{not json";
        let corrupt_newest = directory.join(format!("settings.json.backup-{:016x}", revision_of(corrupt_bytes)));
        fs::write(&corrupt_newest, corrupt_bytes).expect("corrupt newest");
        set_mtime(&old, 300);
        set_mtime(&newer, 200);
        set_mtime(&corrupt_newest, 100);
        fs::write(&path, b"{ definitely corrupt").expect("corrupt live");

        let service = open_file_service(&path).expect("recover");
        assert!(service.warnings().iter().any(|w| w.contains("last verified backup was restored")), "{:?}", service.warnings());
        drop(service);
        let live: Value = serde_json::from_slice(&fs::read(&path).expect("live")).expect("valid json");
        assert_eq!(live["custom_extension"]["n"], 2, "corrupt newest backup is skipped");
        let preserved = names(&directory, ".corrupt-");
        assert_eq!(preserved.len(), 1);
        assert_eq!(fs::read(directory.join(&preserved[0])).expect("preserved"), b"{ definitely corrupt");
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn corrupt_document_with_only_corrupt_backups_preserves_everything_and_restores_defaults_visibly() {
        let directory = durable_dir("allcorrupt");
        let path = directory.join("settings.json");
        fs::write(directory.join("settings.json.backup-0000000000000001"), b"nope").expect("bad backup");
        fs::write(&path, b"[1,2").expect("corrupt live");
        let service = open_file_service(&path).expect("defaults");
        assert!(service.warnings().iter().any(|w| w.contains("defaults were restored")));
        drop(service);
        assert_eq!(names(&directory, ".corrupt-").len(), 1);
        assert_eq!(fs::read(directory.join("settings.json.backup-0000000000000001")).expect("kept"), b"nope");
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn migration_is_not_committed_when_the_pre_migration_copy_cannot_be_verified() {
        struct NoBackup(Arc<AtomicU64>);
        impl SettingsRepository for NoBackup {
            fn load(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError> {
                Ok(Some(SettingsSnapshot {
                    settings: serde_json::json!({"settings_version": 3}),
                    revision: 7,
                }))
            }
            fn commit(&mut self, _: u64, _: &Value) -> Result<u64, SettingsError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(8)
            }
            fn preserve_corrupt(&mut self) -> Result<(), SettingsError> { Ok(()) }
            fn preserve_pre_migration(&mut self, _: u32) -> Result<(), SettingsError> {
                Err(SettingsError::BackupVerification)
            }
        }
        let commits = Arc::new(AtomicU64::new(0));
        let result = SettingsService::open(
            NoBackup(commits.clone()),
            FakeVault,
            AllowAll,
            SettingsSchema::current().expect("schema"),
            None,
        );
        assert!(matches!(result, Err(SettingsError::BackupVerification)));
        assert_eq!(commits.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn json_repository_atomically_replaces_an_existing_document_and_keeps_backup() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-replace-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        let mut repository = JsonFileSettingsRepository::new(&path);
        let first = serde_json::json!({"settings_version": 11, "value": 1});
        let first_revision = repository.commit(0, &first).expect("initial commit");
        for index in 0..15 {
            let stale = path.with_file_name(format!("settings.json.backup-stale-{index:02}"));
            fs::write(stale, b"old backup").expect("seed stale backup");
        }
        let second = serde_json::json!({"settings_version": 11, "value": 2});
        repository.commit(first_revision, &second).expect("replacement commit");
        let retained = fs::read_dir(&directory)
            .expect("list settings backups")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("settings.json.backup-"))
            .count();
        assert!(retained <= SETTINGS_BACKUP_RETENTION, "retained {retained} backups");
        let loaded = repository.load().expect("load").expect("document");
        assert_eq!(loaded.settings, second);
        assert_eq!(loaded.revision, revision_of(&serde_json::to_vec_pretty(&second).expect("serialize")));
        let backup = path.with_file_name(format!(
            "settings.json.backup-{first_revision:016x}"
        ));
        assert_eq!(fs::read(&backup).expect("backup"), serde_json::to_vec_pretty(&first).expect("serialize"));
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn commit_rejects_oversized_document_before_creating_recovery_artifacts() {
        let directory = durable_dir("oversized-commit");
        let path = directory.join("settings.json");
        let mut repository = JsonFileSettingsRepository::new(&path);
        let initial = serde_json::json!({"settings_version": CURRENT_SETTINGS_SCHEMA_VERSION, "value": 1});
        let revision = repository.commit(0, &initial).expect("initial commit");
        let original = fs::read(&path).expect("original settings document");
        let oversized = serde_json::json!({
            "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
            "payload": "x".repeat(SETTINGS_FILE_MAX_BYTES as usize + 1),
        });

        assert_eq!(
            repository.commit(revision, &oversized),
            Err(SettingsError::Persistence),
            "a document that cannot be read back must never be committed"
        );
        assert_eq!(fs::read(&path).expect("live settings remain intact"), original);
        assert!(
            names(&directory, ".backup-").is_empty(),
            "oversized commit must not create a rolling backup"
        );
        assert!(
            names(&directory, ".migration.in-progress").is_empty(),
            "oversized commit must not create a migration marker"
        );
        assert!(
            !fs::read_dir(&directory).expect("list directory").flatten()
                .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp")),
            "oversized commit must not create a temporary file"
        );
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn backup_retention_enforces_count_bytes_and_age_but_keeps_latest_verified_copy() {
        let directory = durable_dir("backup-limits");
        let settings = directory.join("settings.json");
        let now = SystemTime::now();
        let write_backup = |index: usize, payload_len: usize| {
            let value = serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                "sequence": index,
                "payload": "x".repeat(payload_len),
            });
            let bytes = serde_json::to_vec(&value).unwrap();
            let path = directory.join(format!("settings.json.backup-{:016x}", revision_of(&bytes)));
            fs::write(&path, bytes).unwrap();
            path
        };
        let newest = write_backup(4, 32);
        let recent = write_backup(3, 32);
        let old = write_backup(2, 32);
        let invalid = directory.join("settings.json.backup-0000000000000005");
        fs::write(&invalid, b"{truncated").unwrap();
        set_mtime(&recent, 10);
        set_mtime(&old, 600);

        prune_settings_backups_with_limits(
            &settings,
            10,
            190,
            Duration::from_secs(120),
            now,
        );

        assert!(newest.exists(), "the newest verified restore point must remain");
        assert!(recent.exists(), "recent backup should fit under the size limit with the newest");
        assert!(!old.exists(), "expired backup should be pruned");
        assert!(!invalid.exists(), "unparseable backup is not a recovery point");
        let retained_bytes: u64 = fs::read_dir(&directory).unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("settings.json.backup-"))
            .map(|entry| entry.metadata().unwrap().len())
            .sum();
        assert!(retained_bytes <= 190, "retained {retained_bytes} bytes");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn backup_retention_enforces_count_limit_and_keeps_newest() {
        let directory = durable_dir("backup-count");
        let settings = directory.join("settings.json");
        let mut paths = Vec::new();
        for index in 0..12 {
            let bytes = serde_json::to_vec(&serde_json::json!({"settings_version": 12, "value": index})).unwrap();
            let path = directory.join(format!("settings.json.backup-{:016x}", revision_of(&bytes)));
            fs::write(&path, bytes).unwrap();
            set_mtime(&path, (12 - index) as u64);
            paths.push(path);
        }
        prune_settings_backups_with_limits(
            &settings,
            3,
            u64::MAX,
            Duration::from_secs(3600),
            SystemTime::now(),
        );
        assert_eq!(paths.iter().filter(|path| path.exists()).count(), 3);
        assert!(paths[11].exists(), "newest verified backup must remain");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn migration_marker_is_not_retired_by_downgraded_or_invalid_schema_versions() {
        let directory = durable_dir("migration-marker-version");
        let path = directory.join("settings.json");
        let mut repository = JsonFileSettingsRepository::new(&path);
        let old = serde_json::json!({"settings_version": 11, "value": "before"});
        let old_revision = repository.commit(0, &old).expect("write source version");
        let migrated = serde_json::json!({"settings_version": 12, "value": "after"});

        assert_eq!(
            repository.commit_with_hook(old_revision, &migrated, |_| Err(SettingsError::Persistence)),
            Err(SettingsError::Persistence)
        );
        let marker = migration_marker_path(&path);
        let rollback = path.with_file_name(format!(
            "settings.json.pre-migration-v11-{old_revision:016x}"
        ));
        assert!(marker.exists());
        assert!(rollback.exists());

        fs::write(&path, br#"{"settings_version": 10, "value": "downgraded"}"#)
            .expect("write downgraded document");
        assert_eq!(
            JsonFileSettingsRepository::new(&path).load().err(),
            Some(SettingsError::BackupVerification)
        );
        assert!(marker.exists(), "a downgrade is not proof of successful migration");

        fs::write(&path, br#"{"settings_version": "invalid", "value": "malformed"}"#)
            .expect("write invalid schema version");
        assert_eq!(
            JsonFileSettingsRepository::new(&path).load().err(),
            Some(SettingsError::BackupVerification)
        );
        assert!(marker.exists(), "an invalid schema version must not retire rollback state");

        fs::write(&path, br#"{"value": "missing-version"}"#)
            .expect("write document with missing schema version");
        assert_eq!(
            JsonFileSettingsRepository::new(&path).load().err(),
            Some(SettingsError::BackupVerification)
        );
        assert!(marker.exists(), "a missing non-zero source version must not retire rollback state");

        fs::write(&path, serde_json::to_vec(&migrated).expect("serialize migrated document"))
            .expect("write forward-migrated document");
        let loaded = JsonFileSettingsRepository::new(&path)
            .load()
            .expect("valid forward schema reconciles marker")
            .expect("live settings document");
        assert_eq!(loaded.settings, migrated);
        assert!(!marker.exists(), "only a valid forward version retires the marker");
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[cfg(unix)]
    #[test]
    fn dangling_migration_marker_symlink_still_suspends_backup_pruning() {
        use std::os::unix::fs::symlink;

        let directory = durable_dir("dangling-migration-marker");
        let settings = directory.join("settings.json");
        let older = serde_json::to_vec(&serde_json::json!({
            "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
            "sequence": 1
        })).expect("older backup");
        let newer = serde_json::to_vec(&serde_json::json!({
            "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
            "sequence": 2
        })).expect("newer backup");
        let older_path = directory.join(format!("settings.json.backup-{:016x}", revision_of(&older)));
        let newer_path = directory.join(format!("settings.json.backup-{:016x}", revision_of(&newer)));
        fs::write(&older_path, older).expect("write older backup");
        fs::write(&newer_path, newer).expect("write newer backup");
        set_mtime(&older_path, 120);
        set_mtime(&newer_path, 1);

        let marker = migration_marker_path(&settings);
        symlink(directory.join("missing-marker-target"), &marker)
            .expect("create dangling migration marker symlink");
        assert!(!marker.exists(), "fixture must be a dangling symlink");
        assert!(fs::symlink_metadata(&marker).is_ok());

        prune_settings_backups_with_limits(
            &settings,
            1,
            1,
            Duration::ZERO,
            SystemTime::now(),
        );

        assert!(older_path.exists(), "dangling marker must protect old rollback candidates");
        assert!(newer_path.exists(), "dangling marker must suspend pruning entirely");
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn interrupted_migration_keeps_verified_rollback_and_retries_before_pruning() {
        let directory = durable_dir("migration-marker");
        let path = directory.join("settings.json");
        let mut repository = JsonFileSettingsRepository::new(&path);
        let old = serde_json::json!({"settings_version": 11, "value": "before"});
        let old_revision = repository.commit(0, &old).expect("write source version");
        let migrated = serde_json::json!({"settings_version": 12, "value": "after"});

        let interrupted = repository.commit_with_hook(old_revision, &migrated, |temp| {
            assert!(temp.exists(), "temp document must be fully written before interruption");
            Err(SettingsError::Persistence)
        });
        assert_eq!(interrupted, Err(SettingsError::Persistence));
        let marker = migration_marker_path(&path);
        assert!(marker.exists(), "migration journal must survive interruption");
        let rollback = path.with_file_name(format!("settings.json.pre-migration-v11-{old_revision:016x}"));
        assert_eq!(fs::read(&rollback).unwrap(), serde_json::to_vec_pretty(&old).unwrap());
        let live: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(live, old, "atomic replacement has not happened");

        for index in 0..(SETTINGS_BACKUP_RETENTION + 3) {
            fs::write(
                directory.join(format!("settings.json.backup-seeded-{index:02}")),
                serde_json::json!({"settings_version": 12, "value": index}).to_string(),
            ).unwrap();
        }
        prune_settings_backups(&path);
        assert_eq!(
            names(&directory, ".backup-seeded-").len(),
            SETTINGS_BACKUP_RETENTION + 3,
            "active migration must suspend rolling-backup pruning"
        );

        let mut restarted = JsonFileSettingsRepository::new(&path);
        let loaded = restarted.load().expect("reload source document").unwrap();
        assert_eq!(loaded.settings, old);
        assert!(marker.exists(), "old schema means migration is still in progress");
        let new_revision = restarted.commit(loaded.revision, &migrated).expect("retry migration");
        assert_ne!(new_revision, loaded.revision);
        assert!(!marker.exists(), "marker is retired only after atomic replacement");
        assert!(rollback.exists(), "immutable rollback remains after migration");
        let committed: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(committed, migrated);

        // Simulate a crash after the atomic rename but before migration-marker deletion.
        let rollback_bytes = fs::read(&rollback).expect("rollback bytes");
        restarted.begin_migration(11, &rollback, &rollback_bytes).expect("recreate stale marker");
        assert!(marker.exists());
        let mut recovered = JsonFileSettingsRepository::new(&path);
        let recovered_snapshot = recovered.load().expect("reconcile committed migration").unwrap();
        assert_eq!(recovered_snapshot.settings, migrated);
        assert!(!marker.exists(), "a marker for an already-live schema is retired on startup");
        assert_eq!(names(&directory, ".pre-migration-").len(), 1,
            "migration retries must not create duplicate rollback copies");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn interrupted_commit_stress_preserves_valid_document_and_cleans_orphan_temps() {
        let directory = durable_dir("interrupted-stress");
        let path = directory.join("settings.json");
        let mut repository = JsonFileSettingsRepository::new(&path);
        let initial = serde_json::json!({"settings_version": 12, "value": 0});
        let mut revision = repository.commit(0, &initial).expect("initial commit");

        for index in 1..=128 {
            let before = repository.load().expect("load before interruption").unwrap();
            assert_eq!(before.revision, revision);
            let next = serde_json::json!({"settings_version": 12, "value": index});
            let interrupted = repository.commit_with_hook(before.revision, &next, |temp| {
                assert!(temp.exists());
                Err(SettingsError::Persistence)
            });
            assert_eq!(interrupted, Err(SettingsError::Persistence));

            let live: Value = serde_json::from_slice(&fs::read(&path).expect("live document")).unwrap();
            assert_eq!(live, before.settings, "interruption {index} must not partially replace live JSON");

            let mut restarted = JsonFileSettingsRepository::new(&path);
            let after_restart = restarted.load().expect("restart recovery").unwrap();
            assert_eq!(after_restart.settings, before.settings);
            assert!(
                !fs::read_dir(&directory).unwrap().filter_map(Result::ok)
                    .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp")),
                "orphan temp must be removed on restart"
            );

            revision = restarted.commit(after_restart.revision, &next).expect("retry after restart");
            let committed: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(committed, next, "retry {index} should atomically publish the new document");
            repository = restarted;
        }

        let rolling = fs::read_dir(&directory).unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("settings.json.backup-"))
            .count();
        assert!(rolling <= SETTINGS_BACKUP_RETENTION, "retained {rolling} backups");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn settings_runtime_service_can_retry_recovery_after_invalid_secret_is_repaired() {
        use kira_app::RuntimeBuilder;

        let directory = std::env::temp_dir().join(format!(
            "kira-settings-retry-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).expect("settings directory");
        let path = directory.join("settings.json");
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                "tavily_api_key": "plaintext-not-protectable"
            })).expect("invalid secret fixture"),
        ).expect("write invalid secret fixture");

        let service = SettingsRuntimeService::new(&path, AllowAll);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");

        assert!(matches!(
            runtime.start(),
            Err(kira_app::AppError::Recovery { service: "settings", .. })
        ));
        assert_eq!(runtime.phase(), kira_app::Phase::Built);

        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION
            })).expect("repaired settings fixture"),
        ).expect("repair settings fixture");

        runtime.start().expect("recovery retry should retain its authorizer");
        assert_eq!(runtime.phase(), kira_app::Phase::Ready);
        assert_eq!(
            handle.schema_version().expect("settings handle"),
            CURRENT_SETTINGS_SCHEMA_VERSION
        );
        runtime.shutdown();
        assert_eq!(
            handle.schema_version().err(),
            Some(SettingsError::NotReady)
        );
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn settings_runtime_service_recovers_before_reporting_ready_and_stops_cleanly() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-runtime-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        let settings = SettingsRuntimeService::new(&path, AllowAll);
        let handle = settings.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(settings)
            .build()
            .expect("runtime composition");
        assert_eq!(runtime.phase(), kira_app::Phase::Built);
        assert_eq!(
            handle.schema_version(),
            Err(SettingsError::NotReady)
        );
        runtime.start().expect("settings recovery and startup");
        assert_eq!(runtime.phase(), kira_app::Phase::Ready);
        assert_eq!(handle.schema_version(), Ok(CURRENT_SETTINGS_SCHEMA_VERSION));
        runtime.shutdown();
        assert_eq!(runtime.phase(), kira_app::Phase::Stopped);
        assert_eq!(
            handle.schema_version(),
            Err(SettingsError::NotReady)
        );
        assert!(path.exists());
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn legacy_google_provider_alias_requires_reentry_through_the_builtin_google_setting() {
        let directory = tempfile::tempdir().expect("settings directory");
        let path = directory.path().join("settings.json");
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                "google_api_key": "",
                "providers": {
                    "google": { "api_key": "dpapi:legacy-google-ciphertext" }
                }
            })).expect("serialize fixture"),
        ).expect("write legacy settings");

        let vault = Arc::new(crate::credential_vault::MemoryCredentialVault::default());
        let service = SettingsRuntimeService::new(&path, AllowAll)
            .with_credential_vault(vault.clone());
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("settings recovery");

        assert!(matches!(
            handle.read_secret_lease_for_provider("google_api_key"),
            Ok(Err(kira_app::settings::SecretState::NeedsReentry))
        ));
        assert!(matches!(
            handle.read_secret_lease_for_provider("providers.google.api_key"),
            Ok(Err(kira_app::settings::SecretState::NeedsReentry))
        ));
        let google_target = kira_app::credentials::CredentialTarget::for_settings_field("google_api_key")
            .expect("built-in Google target");
        assert_eq!(google_target.as_str(), "kira:provider:google");

        // Simulate a crash after the OS-vault write but before the journal commit.
        // A readable vault value must win over the stale needs_reentry marker.
        let recovered = kira_app::credentials::SecretBytes::new(b"recovered-google-key".to_vec())
            .expect("bounded Google secret");
        kira_app::credentials::CredentialVault::store(vault.as_ref(), &google_target, recovered)
            .expect("restore interrupted vault write");
        let lease = handle.read_secret_lease_for_provider("google_api_key")
            .expect("read recovered Google credential")
            .expect("vault value wins over stale re-entry marker");
        assert_eq!(lease.as_bytes(), b"recovered-google-key");

        assert!(
            !handle.registered_provider_ids().expect("custom provider ids").iter().any(|id| id == "google"),
            "the legacy Google settings alias must not become a custom RouteRegistry provider"
        );
        runtime.shutdown();
    }

    #[test]
    fn legacy_dpapi_without_vault_entry_requires_reentry_not_a_windows_user_change() {
        use std::sync::Arc;

        let directory = tempfile::tempdir().expect("settings directory");
        let path = directory.path().join("settings.json");
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                "tavily_api_key": "dpapi:legacy-ciphertext"
            })).expect("serialize fixture"),
        ).expect("write legacy settings");

        let vault = Arc::new(crate::credential_vault::MemoryCredentialVault::default());
        let service = SettingsRuntimeService::new(&path, AllowAll)
            .with_credential_vault(vault);
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");
        runtime.start().expect("settings recovery");

        assert!(matches!(
            handle.read_secret_lease_for_provider("tavily_api_key"),
            Ok(Err(kira_app::settings::SecretState::NeedsReentry))
        ));
        runtime.shutdown();
    }

    #[test]
    fn legacy_dpapi_ciphertext_is_preserved_unreadable_and_never_reencrypted() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-bad-secret-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        fs::create_dir_all(&directory).expect("directory");
        let original = br#"{"settings_version":11,"tavily_api_key":"dpapi:%%%bad"}"#;
        fs::write(&path, original).expect("fixture");
        let service = SettingsService::open(
            JsonFileSettingsRepository::new(&path),
            RetiredLegacySecretStore,
            AllowAll,
            SettingsSchema::current().expect("schema"),
            None,
        ).expect("retired DPAPI ciphertext must not block Settings");
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::Unreadable);
        let stored = fs::read_to_string(&path).expect("settings document");
        assert!(stored.contains("dpapi:%%%bad"), "legacy ciphertext must stay preserved for re-entry");
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn corrupt_settings_are_backed_up_before_defaults_replace_the_document() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-corrupt-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        fs::create_dir_all(&directory).expect("directory");
        let corrupt = b"{not-json";
        fs::write(&path, corrupt).expect("corrupt fixture");
        let service = SettingsService::open(
            JsonFileSettingsRepository::new(&path),
            RetiredLegacySecretStore,
            AllowAll,
            SettingsSchema::current().expect("schema"),
            None,
        ).expect("recover corrupt settings");
        assert_eq!(service.schema_version(), CURRENT_SETTINGS_SCHEMA_VERSION);
        assert!(path.exists(), "a clean defaults document is committed");
        let backups: Vec<_> = fs::read_dir(&directory).expect("list backups")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|candidate| candidate.file_name().and_then(|name| name.to_str())
                .is_some_and(|name| name.contains(".corrupt-")))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).expect("backup bytes"), corrupt);
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn premigration_backup_survives_rolling_retention_and_updates_stay_bounded() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-premigration-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        let mut repository = JsonFileSettingsRepository::new(&path);
        let old = serde_json::json!({"settings_version": 11, "value": 0});
        let mut revision = repository.commit(0, &old).expect("legacy document");
        let migrated = serde_json::json!({"settings_version": 12, "value": 0});
        let old_revision = revision;
        revision = repository.commit(revision, &migrated).expect("migration commit");
        for index in 1..=2_048 {
            let next = serde_json::json!({"settings_version": 12, "value": index});
            revision = repository.commit(revision, &next).expect("update commit");
        }
        let listing: Vec<String> = fs::read_dir(&directory)
            .expect("list")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        let rolling = listing.iter().filter(|name| name.starts_with("settings.json.backup-")).count();
        assert!(rolling <= SETTINGS_BACKUP_RETENTION, "retained {rolling} rolling backups");
        let premigration = path.with_file_name(format!(
            "settings.json.pre-migration-v11-{old_revision:016x}"
        ));
        assert_eq!(fs::read(premigration).expect("premigration backup"), serde_json::to_vec_pretty(&old).expect("serialize"));
        assert_eq!(names(&directory, ".pre-migration-").len(), 1,
            "a schema upgrade must write one canonical immutable rollback copy");
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn generation_survives_restart_and_never_goes_backwards() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-generation-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        let open = || {
            SettingsService::open(
                JsonFileSettingsRepository::new(&path),
                RetiredLegacySecretStore,
                AllowAll,
                SettingsSchema::current().expect("schema"),
                None,
            )
            .expect("open settings")
        };
        let mut service = open();
        let created = service.generation();
        let current = service.get("appearance.glow", None).expect("value");
        service.set("appearance.glow", serde_json::json!(current.as_i64().expect("integer") - 1), None).expect("change");
        service.set("appearance.glow", current, None).expect("change back");
        let committed = service.generation();
        assert_eq!(committed, created + 2);
        drop(service);

        let reopened = open();
        assert_eq!(reopened.generation(), committed, "the counter is persisted in the document");
        let document = fs::read_to_string(&path).expect("document");
        assert!(document.contains("settings_generation"));
        fs::remove_dir_all(directory).expect("cleanup");
    }
}
