//! The settings file on disk: atomic writes, verified backups and pruning.
use super::*;

/// Atomic JSON repository that retains the historical settings.json root shape. Its owner is the
/// single Runtime service; callers must not construct parallel writers for the same path.
pub(super) fn version_of(value: &Value) -> Option<u64> {
    match value.get("settings_version")? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

pub(super) fn document_version(bytes: &[u8]) -> Option<u64> {
    serde_json::from_slice::<Value>(bytes).ok().as_ref().and_then(version_of)
}

/// The backup's revision suffix is a content fingerprint. A parseable JSON document whose
/// bytes no longer match its immutable filename is not a verified recovery point.
pub(super) fn backup_revision_from_path(path: &Path, settings_name: &str) -> Option<u64> {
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

pub(super) fn backup_bytes_are_verified(path: &Path, settings_name: &str, bytes: &[u8]) -> bool {
    backup_revision_from_path(path, settings_name) == Some(revision_of(bytes))
        && serde_json::from_slice::<Value>(bytes).ok().is_some_and(|value| value.is_object())
}

pub(super) fn migration_marker_path(settings_path: &Path) -> PathBuf {
    let name = settings_path.file_name().and_then(|value| value.to_str()).unwrap_or("settings.json");
    settings_path.with_file_name(format!(".{name}.migration.in-progress"))
}

/// Treat every directory entry at the marker path as active, including dangling symlinks.
/// A metadata error other than NotFound fails closed and suspends cleanup.
pub(super) fn migration_marker_blocks_pruning(settings_path: &Path) -> bool {
    match fs::symlink_metadata(migration_marker_path(settings_path)) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

/// Prunes only verified rolling backups. A migration marker suspends all cleanup; the
/// immutable pre-migration backup stays available until the schema-version boundary is crossed.
pub(super) fn prune_settings_backups(settings_path: &Path) {
    prune_settings_backups_with_limits(
        settings_path,
        SETTINGS_BACKUP_RETENTION,
        SETTINGS_BACKUP_MAX_BYTES,
        SETTINGS_BACKUP_MAX_AGE,
        SystemTime::now(),
    );
}

pub(super) fn prune_settings_backups_with_limits(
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
    pub(super) path: PathBuf,
}

impl JsonFileSettingsRepository {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub(super) fn read_bytes(&self) -> Result<Option<Vec<u8>>, SettingsError> {
        match read_settings_file_bounded(&self.path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(SettingsError::Persistence),
        }
    }

    /// An interrupted commit can only leave a never-renamed temp file; the live document is
    /// untouched by it. The single owner removes such leftovers when it loads.
    pub(super) fn remove_orphan_temp_files(&self) {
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

    pub(super) fn file_name(&self) -> String {
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("settings.json")
            .to_owned()
    }

    pub(super) fn corrupt_backup_path(&self) -> PathBuf {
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

    pub(super) fn pre_migration_backup_path(&self, from_version: u64, revision: u64) -> PathBuf {
        self.path.with_file_name(format!(
            "{}.pre-migration-v{from_version}-{revision:016x}",
            self.file_name()
        ))
    }

    pub(super) fn begin_migration(&self, from_version: u64, backup: &Path, backup_bytes: &[u8]) -> Result<(), SettingsError> {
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

    pub(super) fn reconcile_migration_marker(&self, settings: &Value) -> Result<(), SettingsError> {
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
    pub(super) fn commit_with_hook(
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
pub(super) fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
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
pub(super) fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

pub(super) fn sync_settings_directory(parent: &Path) -> Result<(), SettingsError> {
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

pub(super) fn write_new_synced(path: &Path, bytes: &[u8]) -> Result<(), SettingsError> {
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
pub(super) fn write_backup_synced(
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
pub(super) fn revision_of(bytes: &[u8]) -> u64 {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut prefix = [0u8; 8];
    prefix.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(prefix)
}
