//! File-system adapters for the character-profile ports (BUG-029). `aone_app` owns the profile
//! domain, schema and ports; JSON-file persistence, atomic replace and Win32 FFI live here.

use aone_app::character_profiles::{
    revision_of, validate_profile_id, CharacterProfile, CharacterProfileRepository,
    ProfileDataCleaner, ProfileError, ProfileRegistrySnapshot, DEFAULT_CHARACTER_ID,
    PROFILE_SCHEMA_VERSION,
};
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static PROFILE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

pub struct JsonFileCharacterProfileRepository {
    path: PathBuf,
}

impl JsonFileCharacterProfileRepository {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn read_bytes(&self) -> Result<Option<Vec<u8>>, ProfileError> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(ProfileError::Persistence),
        }
    }

    fn corrupt_backup_path(&self) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let sequence = PROFILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let name = self
            .path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("profiles.json");
        self.path.with_file_name(format!(
            "{name}.corrupt-{stamp}-{}-{sequence}",
            std::process::id()
        ))
    }
}

impl CharacterProfileRepository for JsonFileCharacterProfileRepository {
    fn load(&mut self) -> Result<Option<ProfileRegistrySnapshot>, ProfileError> {
        let Some(bytes) = self.read_bytes()? else {
            return Ok(None);
        };
        let document: Value =
            serde_json::from_slice(&bytes).map_err(|_| ProfileError::CorruptRegistry)?;
        let object = document.as_object().ok_or(ProfileError::CorruptRegistry)?;
        let schema = match object.get("schema") {
            Some(value) => value.as_u64().ok_or(ProfileError::CorruptRegistry)?,
            None => 1,
        };
        if schema == 0 {
            return Err(ProfileError::CorruptRegistry);
        }
        if schema > u64::from(PROFILE_SCHEMA_VERSION) {
            return Err(ProfileError::FutureSchema);
        }
        let active_id = object
            .get("active_id")
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_CHARACTER_ID)
            .to_owned();
        let profiles = match object.get("profiles") {
            Some(Value::Array(values)) => values.clone(),
            Some(Value::Object(values)) => values
                .iter()
                .map(|(id, value)| {
                    let mut profile = value.clone();
                    if let Some(profile) = profile.as_object_mut() {
                        profile
                            .entry("id".to_owned())
                            .or_insert_with(|| Value::String(id.clone()));
                    }
                    profile
                })
                .collect(),
            None => Vec::new(),
            _ => return Err(ProfileError::CorruptRegistry),
        };
        Ok(Some(ProfileRegistrySnapshot {
            profiles,
            active_id,
            revision: revision_of(&bytes),
        }))
    }

    fn commit(
        &mut self,
        expected_revision: u64,
        profiles: &[CharacterProfile],
        active_id: &str,
    ) -> Result<u64, ProfileError> {
        let current_bytes = self.read_bytes()?;
        let current_revision = current_bytes.as_deref().map(revision_of).unwrap_or(0);
        if current_revision != expected_revision {
            return Err(ProfileError::ConcurrentUpdate);
        }

        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|_| ProfileError::Persistence)?;

        if let Some(bytes) = current_bytes.as_deref() {
            let backup = self.path.with_file_name(format!(
                "{}.backup-{current_revision:016x}",
                self.path
                    .file_name()
                    .and_then(|value| value.to_str())
                    .unwrap_or("profiles.json")
            ));
            if !backup.exists() {
                write_new_synced(&backup, bytes)?;
            }
            if fs::read(&backup).map_err(|_| ProfileError::Persistence)? != bytes {
                return Err(ProfileError::BackupVerification);
            }
        }

        let document = serde_json::json!({
            "schema": PROFILE_SCHEMA_VERSION,
            "active_id": active_id,
            "profiles": profiles,
        });
        let serialized =
            serde_json::to_vec_pretty(&document).map_err(|_| ProfileError::Serialization)?;
        let sequence = PROFILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = self.path.with_file_name(format!(
            ".{}.{}.{}.tmp",
            self.path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("profiles"),
            std::process::id(),
            sequence
        ));
        write_new_synced(&temp, &serialized)?;
        if replace_file_atomically(&temp, &self.path).is_err() {
            let _ = fs::remove_file(&temp);
            return Err(ProfileError::AtomicReplace);
        }
        #[cfg(unix)]
        if let Ok(directory) = fs::File::open(parent) {
            directory
                .sync_all()
                .map_err(|_| ProfileError::Persistence)?;
        }
        Ok(revision_of(&serialized))
    }

    fn preserve_corrupt(&mut self) -> Result<(), ProfileError> {
        let Some(bytes) = self.read_bytes()? else {
            return Ok(());
        };
        let backup = self.corrupt_backup_path();
        write_new_synced(&backup, &bytes)?;
        if fs::read(&backup).map_err(|_| ProfileError::Persistence)? != bytes {
            return Err(ProfileError::BackupVerification);
        }
        fs::remove_file(&self.path).map_err(|_| ProfileError::Persistence)?;
        Ok(())
    }
}

pub struct FileSystemProfileDataCleaner {
    characters_dir: PathBuf,
}

impl FileSystemProfileDataCleaner {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            characters_dir: data_dir.into().join("characters"),
        }
    }
}

impl ProfileDataCleaner for FileSystemProfileDataCleaner {
    fn remove_profile_data(&self, profile_id: &str) -> Result<(), ProfileError> {
        validate_profile_id(profile_id)?;
        let directory = self.characters_dir.join(profile_id);
        match fs::remove_dir_all(directory) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(ProfileError::CleanupPending),
        }
    }
}

fn write_new_synced(path: &Path, bytes: &[u8]) -> Result<(), ProfileError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| ProfileError::Persistence)?;
    file.write_all(bytes)
        .map_err(|_| ProfileError::Persistence)?;
    file.sync_all().map_err(|_| ProfileError::Persistence)?;
    Ok(())
}

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn MoveFileExW(existing_name: *const u16, new_name: *const u16, flags: u32) -> i32;
}

#[cfg(windows)]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination_wide: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn default_aone() -> CharacterProfile {
        CharacterProfile {
            id: "kira".into(),
            name: "AOne".into(),
            description: "Built-in AOne profile".into(),
            built_in: true,
            extra: BTreeMap::new(),
            ..CharacterProfile::default()
        }
    }

    #[test]
    fn filesystem_repository_replaces_existing_file_and_preserves_backup() {
        let directory = std::env::temp_dir().join(format!(
            "aone-profiles-repo-{}-{}",
            std::process::id(),
            PROFILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("profiles.json");
        let mut repository = JsonFileCharacterProfileRepository::new(&path);
        let first = [default_aone()];
        let first_revision = repository.commit(0, &first, "kira").expect("first commit");
        let second = [CharacterProfile {
            name: "AOne Updated".into(),
            ..default_aone()
        }];
        repository
            .commit(first_revision, &second, "kira")
            .expect("replace");
        let loaded = repository.load().expect("load").expect("snapshot");
        assert_eq!(loaded.profiles[0]["name"], "AOne Updated");
        let backup = path.with_file_name(format!("profiles.json.backup-{first_revision:016x}"));
        assert!(backup.exists());
        fs::remove_dir_all(directory).expect("cleanup");
    }
}
