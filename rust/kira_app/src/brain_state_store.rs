//! Durable, character-scoped Brain state repository (KRP-027).
//!
//! SharedLegacy mode targets the original Python state paths and is reserved
//! for post-cutover single-writer operation. Shadow mode imports those paths
//! read-only and persists to distinct Rust-owned files while Python remains
//! active. Both modes use versioned documents and optimistic revision checks.

use crate::brain_state::{BrainStateDocument, BrainStateError, BrainStateStatus};
use kira_core::CharacterId;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
#[cfg(unix)]
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

pub const MAX_BRAIN_STATE_BYTES: u64 = 1_048_576;
const BRAIN_LOCK_STRIPES: usize = 64;
const LEGACY_SOURCE_REVISION_KEY: &str = "_legacy_source_revision";
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BrainRepositoryError {
    UnsafePath,
    Oversized,
    CorruptDocument,
    State(BrainStateError),
    ConcurrentUpdate,
    Serialization,
    BackupVerification,
    AtomicReplace,
    Persistence,
}

impl std::fmt::Display for BrainRepositoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsafePath => f.write_str("Brain state path is not a regular app-data path"),
            Self::Oversized => f.write_str("Brain state document exceeds the size limit"),
            Self::CorruptDocument => f.write_str("Brain state document is corrupt"),
            Self::State(error) => write!(f, "{error}"),
            Self::ConcurrentUpdate => f.write_str("Brain state changed since it was loaded"),
            Self::Serialization => f.write_str("Brain state serialization failed"),
            Self::BackupVerification => f.write_str("Brain state backup verification failed"),
            Self::AtomicReplace => f.write_str("Brain state atomic replacement failed"),
            Self::Persistence => f.write_str("Brain state persistence failed"),
        }
    }
}

impl std::error::Error for BrainRepositoryError {}

impl From<BrainStateError> for BrainRepositoryError {
    fn from(value: BrainStateError) -> Self {
        Self::State(value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrainStateSnapshot {
    pub state: BrainStateDocument,
    /// FNV-1a over the exact committed bytes; a concurrency token, not a security digest.
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BrainStorageMode {
    SharedLegacy,
    Shadow,
}

pub struct BrainStateRepository {
    root: PathBuf,
    mode: BrainStorageMode,
    // Hashed character stripes allow independent characters to read/write concurrently.
    // Collisions are bounded (64 stripes) without retaining an unbounded lock registry.
    gates: Vec<Mutex<()>>,
}

impl BrainStateRepository {
    /// Canonical legacy path. Use only after the Python writer has stopped.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::with_mode(root, BrainStorageMode::SharedLegacy)
    }

    /// Staged repository used while Python still owns the canonical state files.
    /// Imports legacy bytes read-only and writes only the separate Rust shadow file.
    pub fn new_shadow(root: impl Into<PathBuf>) -> Self {
        Self::with_mode(root, BrainStorageMode::Shadow)
    }

    fn with_mode(root: impl Into<PathBuf>, mode: BrainStorageMode) -> Self {
        Self {
            root: root.into(),
            mode,
            gates: (0..BRAIN_LOCK_STRIPES).map(|_| Mutex::new(())).collect(),
        }
    }

    fn lock_index(&self, character_id: &CharacterId) -> usize {
        let hash = character_id.as_str().bytes().fold(0xcbf29ce484222325_u64, |state, byte| {
            (state ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
        (hash as usize) % self.gates.len()
    }

    fn lock_for(&self, character_id: &CharacterId) -> Result<MutexGuard<'_, ()>, BrainRepositoryError> {
        self.gates[self.lock_index(character_id)]
            .lock()
            .map_err(|_| BrainRepositoryError::Persistence)
    }

    /// Kira retains the historical root file. Other characters retain the
    /// legacy SHA-256-derived directory convention under brain/<24 hex chars>/.
    pub fn path_for(&self, character_id: &CharacterId) -> PathBuf {
        if character_id.as_str().eq_ignore_ascii_case("kira") {
            return self.root.join("kira_brain_state.json");
        }
        let digest = Sha256::digest(character_id.as_str().to_ascii_lowercase().as_bytes());
        let directory = digest[..12].iter().fold(String::with_capacity(24), |mut value, byte| {
            value.push_str(&format!("{byte:02x}"));
            value
        });
        self.root.join("brain").join(directory).join("kira_brain_state.json")
    }

    /// Effective Rust write path. Shadow mode never aliases the canonical
    /// Python-owned Brain state file.
    pub fn storage_path_for(&self, character_id: &CharacterId) -> PathBuf {
        let legacy = self.path_for(character_id);
        match self.mode {
            BrainStorageMode::SharedLegacy => legacy,
            BrainStorageMode::Shadow => legacy.with_file_name("kira_brain_state.rust-v1.json"),
        }
    }

    pub fn load(
        &self,
        character_id: CharacterId,
        now: f64,
    ) -> Result<BrainStateSnapshot, BrainRepositoryError> {
        let character_id = canonical_character_id(&character_id)?;
        let _guard = self.lock_for(&character_id)?;
        let path = self.storage_path_for(&character_id);
        if !self.ensure_parent_directories(&path, false)? {
            return Ok(BrainStateSnapshot {
                state: BrainStateDocument::empty(character_id),
                revision: 0,
            });
        }

        let (bytes, revision, imported_legacy) = match self.read_current_file(&path)? {
            Some(bytes) => {
                let revision = revision_of(&bytes);
                (Some(bytes), revision, false)
            }
            None if self.mode == BrainStorageMode::Shadow => {
                // First open imports the canonical Python-owned file read-only.
                // Its source revision is recorded so the first Rust commit can
                // detect a Python update that raced with this import.
                (self.read_current_file(&self.path_for(&character_id))?, 0, true)
            }
            None => (None, 0, false),
        };

        let mut state = if let Some(bytes) = bytes {
            let value: Value =
                serde_json::from_slice(&bytes).map_err(|_| BrainRepositoryError::CorruptDocument)?;
            let mut state = BrainStateDocument::from_value(&value, character_id, now)?;
            if imported_legacy {
                state.extra_fields.insert(
                    LEGACY_SOURCE_REVISION_KEY.into(),
                    Value::from(revision_of(&bytes)),
                );
            }
            state
        } else {
            let mut state = BrainStateDocument::empty(character_id);
            if imported_legacy {
                state.extra_fields.insert(
                    LEGACY_SOURCE_REVISION_KEY.into(),
                    Value::from(0_u64),
                );
            }
            state
        };
        if self.mode == BrainStorageMode::Shadow && !imported_legacy {
            // The key is internal to staged migration and must not linger in a
            // SharedLegacy document created through a future mode transition.
            state.extra_fields.remove(LEGACY_SOURCE_REVISION_KEY);
        }
        Ok(BrainStateSnapshot { state, revision })
    }


    /// Persist the legacy reset semantics with optimistic revision protection.
    /// Only turn/hint/signature fields are reset; reflection budget and writer
    /// metadata survive. A concurrent update is refused rather than overwritten.
    pub fn reset(
        &self,
        character_id: CharacterId,
        now: f64,
    ) -> Result<BrainStateSnapshot, BrainRepositoryError> {
        let mut snapshot = self.load(character_id, now)?;
        snapshot.state.reset_prompt_review();
        let revision = self.commit(&snapshot.state, snapshot.revision)?;
        Ok(BrainStateSnapshot {
            state: snapshot.state,
            revision,
        })
    }

    pub fn status(
        &self,
        character_id: CharacterId,
        now: f64,
        background_running: &[String],
    ) -> Result<BrainStateStatus, BrainRepositoryError> {
        let snapshot = self.load(character_id, now)?;
        Ok(snapshot.state.status(now, background_running))
    }

    /// Commit only if the exact file revision loaded by the caller is still current.
    /// Existing bytes are backed up and verified before the atomic replacement.
    pub fn commit(
        &self,
        state: &BrainStateDocument,
        expected_revision: u64,
    ) -> Result<u64, BrainRepositoryError> {
        if state.schema_version != crate::brain_state::BRAIN_STATE_SCHEMA_VERSION {
            return Err(BrainRepositoryError::CorruptDocument);
        }
        let canonical = canonical_character_id(&state.character_id)?;
        if canonical != state.character_id {
            return Err(BrainRepositoryError::State(BrainStateError::InvalidCharacterScope));
        }
        let _guard = self.lock_for(&canonical)?;
        let path = self.storage_path_for(&state.character_id);
        if !self.ensure_parent_directories(&path, true)? {
            return Err(BrainRepositoryError::Persistence);
        }

        let current_bytes = self.read_current_file(&path)?;
        let current_revision = current_bytes.as_deref().map(revision_of).unwrap_or(0);
        if current_revision != expected_revision {
            return Err(BrainRepositoryError::ConcurrentUpdate);
        }
        if self.mode == BrainStorageMode::Shadow && current_bytes.is_none() {
            let current_legacy_revision = self
                .read_current_file(&self.path_for(&state.character_id))?
                .as_deref()
                .map(revision_of)
                .unwrap_or(0);
            let expected_legacy_revision = state
                .extra_fields
                .get(LEGACY_SOURCE_REVISION_KEY)
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if current_legacy_revision != expected_legacy_revision {
                return Err(BrainRepositoryError::ConcurrentUpdate);
            }
        }

        if let Some(bytes) = current_bytes.as_deref() {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or(BrainRepositoryError::UnsafePath)?;
            let backup = path.with_file_name(format!(
                "{file_name}.backup-{current_revision:016x}"
            ));
            match fs::symlink_metadata(&backup) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() || !metadata.is_file() {
                        return Err(BrainRepositoryError::UnsafePath);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    write_new_synced(&backup, bytes)?;
                }
                Err(_) => return Err(BrainRepositoryError::Persistence),
            }
            let verified = fs::read(&backup).map_err(|_| BrainRepositoryError::Persistence)?;
            if verified != bytes {
                return Err(BrainRepositoryError::BackupVerification);
            }
        }

        let serialized =
            serde_json::to_vec_pretty(state).map_err(|_| BrainRepositoryError::Serialization)?;
        if serialized.len() as u64 > MAX_BRAIN_STATE_BYTES {
            return Err(BrainRepositoryError::Oversized);
        }
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_file_name(format!(
            ".kira_brain_state.{}.{}.tmp",
            std::process::id(),
            sequence
        ));
        write_new_synced(&temp, &serialized)?;
        if replace_file_atomically(&temp, &path).is_err() {
            let _ = fs::remove_file(&temp);
            return Err(BrainRepositoryError::AtomicReplace);
        }
        #[cfg(unix)]
        if let Some(parent) = path.parent() {
            if let Ok(directory) = File::open(parent) {
                directory.sync_all().map_err(|_| BrainRepositoryError::Persistence)?;
            }
        }
        Ok(revision_of(&serialized))
    }

    fn ensure_parent_directories(
        &self,
        file_path: &Path,
        create: bool,
    ) -> Result<bool, BrainRepositoryError> {
        if !directory_exists_or_create(&self.root, create)? {
            return Ok(false);
        }
        let parent = file_path.parent().ok_or(BrainRepositoryError::UnsafePath)?;
        let relative = parent
            .strip_prefix(&self.root)
            .map_err(|_| BrainRepositoryError::UnsafePath)?;
        let mut current = self.root.clone();
        for component in relative.components() {
            current.push(component.as_os_str());
            if !directory_exists_or_create(&current, create)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn read_current_file(
        &self,
        path: &Path,
    ) -> Result<Option<Vec<u8>>, BrainRepositoryError> {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(BrainRepositoryError::Persistence),
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(BrainRepositoryError::UnsafePath);
        }
        if metadata.len() > MAX_BRAIN_STATE_BYTES {
            return Err(BrainRepositoryError::Oversized);
        }
        let bytes = fs::read(path).map_err(|_| BrainRepositoryError::Persistence)?;
        if bytes.len() as u64 > MAX_BRAIN_STATE_BYTES {
            return Err(BrainRepositoryError::Oversized);
        }
        Ok(Some(bytes))
    }
}


fn canonical_character_id(character_id: &CharacterId) -> Result<CharacterId, BrainRepositoryError> {
    CharacterId::new(character_id.as_str().to_ascii_lowercase())
        .map_err(|_| BrainRepositoryError::State(BrainStateError::InvalidCharacterScope))
}

fn directory_exists_or_create(
    path: &Path,
    create: bool,
) -> Result<bool, BrainRepositoryError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(BrainRepositoryError::UnsafePath);
            }
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if !create {
                return Ok(false);
            }
            fs::create_dir_all(path).map_err(|_| BrainRepositoryError::Persistence)?;
            let metadata = fs::symlink_metadata(path).map_err(|_| BrainRepositoryError::Persistence)?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(BrainRepositoryError::UnsafePath);
            }
            Ok(true)
        }
        Err(_) => Err(BrainRepositoryError::Persistence),
    }
}

fn write_new_synced(path: &Path, bytes: &[u8]) -> Result<(), BrainRepositoryError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| BrainRepositoryError::Persistence)?;
    file.write_all(bytes).map_err(|_| BrainRepositoryError::Persistence)?;
    file.sync_all().map_err(|_| BrainRepositoryError::Persistence)?;
    Ok(())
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

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn MoveFileExW(existing_name: *const u16, new_name: *const u16, flags: u32) -> i32;
}

fn revision_of(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    struct TempDirectory(PathBuf);

    impl TempDirectory {
        fn new() -> Self {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "kira-brain-state-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn character(id: &str) -> CharacterId {
        CharacterId::new(id).unwrap()
    }

    fn legacy_state() -> Vec<u8> {
        br#"{"turn":3,"hint":{"text":"remember this","created":900.0,"turn":3,"sig":"note"},"sigs":[["note",3]],"reflect":{"last":800.0,"hour":[]},"writer":{"last_run":700.0,"next_try":0}}"#.to_vec()
    }

    #[test]
    fn built_in_characters_use_independent_brain_lock_stripes() {
        let directory = TempDirectory::new();
        let repository = BrainStateRepository::new(&directory.0);
        let kira = repository.lock_index(&character("kira"));
        let ren = repository.lock_index(&character("ren"));
        let mika = repository.lock_index(&character("mika"));
        assert_ne!(kira, ren);
        assert_ne!(kira, mika);
        assert_ne!(ren, mika);
    }

    #[test]
    fn loads_legacy_kira_file_and_migrates_it_with_verified_backup() {
        let temp = TempDirectory::new();
        let repository = BrainStateRepository::new(&temp.0);
        let path = repository.path_for(&character("kira"));
        fs::write(&path, legacy_state()).unwrap();

        let loaded = repository.load(character("kira"), 1_000.0).unwrap();
        assert_eq!(loaded.state.turn, 3);
        assert_eq!(loaded.revision, revision_of(&legacy_state()));

        let mut updated = loaded.state;
        updated.turn = 4;
        let revision = repository.commit(&updated, loaded.revision).unwrap();
        let saved = fs::read(&path).unwrap();
        assert_eq!(revision, revision_of(&saved));
        let backup = path.with_file_name(format!(
            "kira_brain_state.json.backup-{:016x}",
            loaded.revision
        ));
        assert_eq!(fs::read(backup).unwrap(), legacy_state());

        let reloaded = repository.load(character("kira"), 1_001.0).unwrap();
        assert_eq!(reloaded.state.schema_version, 1);
        assert_eq!(reloaded.state.character_id.as_str(), "kira");
        assert_eq!(reloaded.state.turn, 4);
        assert_eq!(reloaded.state.extra_fields["writer"]["last_run"], 700.0);
    }


    #[test]
    fn reset_persists_only_prompt_state_and_retains_other_owners_data() {
        let temp = TempDirectory::new();
        let repository = BrainStateRepository::new(&temp.0);
        let path = repository.path_for(&character("kira"));
        fs::write(
            &path,
            br#"{"turn":5,"hint":{"text":"pending","created":900.0,"turn":5,"sig":"s"},"sigs":[["s",5]],"reflect":{"last":800.0,"hour":[790.0]},"writer":{"last_run":700.0,"next_try":0}}"#,
        ).unwrap();
        let reset = repository.reset(character("kira"), 1_000.0).unwrap();
        assert_eq!(reset.state.turn, 0);
        assert!(reset.state.hint.is_none());
        assert!(reset.state.signatures.is_empty());
        assert_eq!(reset.state.reflection.last, 800.0);
        assert_eq!(reset.state.extra_fields["writer"]["last_run"], 700.0);
        let loaded = repository.load(character("kira"), 1_001.0).unwrap();
        assert_eq!(loaded.state.turn, 0);
        assert_eq!(loaded.state.extra_fields["writer"]["last_run"], 700.0);
    }

    #[test]
    fn status_uses_character_scoped_state_and_external_background_names() {
        let temp = TempDirectory::new();
        let repository = BrainStateRepository::new(&temp.0);
        let mut loaded = repository.load(character("ren"), 1_000.0).unwrap();
        loaded.state.store_hint("hint", "remember", 1_000.0);
        repository.commit(&loaded.state, loaded.revision).unwrap();
        let status = repository.status(
            character("ren"),
            1_001.0,
            &["writer:ren".into(), "reflect".into()],
        ).unwrap();
        assert!(status.hint_pending);
        assert_eq!(status.background_running, ["reflect", "writer:ren"]);
        assert!(!repository.status(character("mika"), 1_001.0, &[]).unwrap().hint_pending);
    }

    #[test]
    fn non_kira_state_uses_the_legacy_character_hash_directory() {
        let temp = TempDirectory::new();
        let repository = BrainStateRepository::new(&temp.0);
        let ren_path = repository.path_for(&character("ren"));
        let mika_path = repository.path_for(&character("mika"));
        assert_ne!(ren_path, mika_path);
        assert_eq!(ren_path.parent().unwrap().parent().unwrap().file_name().unwrap(), "brain");
        let snapshot = repository.load(character("ren"), 1_000.0).unwrap();
        assert_eq!(snapshot.state.character_id.as_str(), "ren");
        assert_eq!(snapshot.revision, 0);
    }


    #[test]
    fn legacy_character_names_are_canonicalized_before_path_and_state_use() {
        let temp = TempDirectory::new();
        let repository = BrainStateRepository::new(&temp.0);
        let upper = character("REN");
        let snapshot = repository.load(upper, 1_000.0).unwrap();
        assert_eq!(snapshot.state.character_id.as_str(), "ren");
        assert_eq!(
            repository.path_for(&character("REN")),
            repository.path_for(&character("ren"))
        );
    }




    #[test]
    fn shadow_first_commit_rejects_a_legacy_source_changed_after_import() {
        let temp = TempDirectory::new();
        let shadow = BrainStateRepository::new_shadow(&temp.0);
        let legacy_path = shadow.path_for(&character("kira"));
        let original = legacy_state();
        fs::write(&legacy_path, &original).unwrap();

        let snapshot = shadow.load(character("kira"), 1_000.0).unwrap();
        assert_eq!(snapshot.state.turn, 3);
        assert_eq!(snapshot.revision, 0);

        fs::write(&legacy_path, br#"{"turn":9}"#).unwrap();
        let mut changed = snapshot.state;
        changed.turn = 4;
        assert_eq!(
            shadow.commit(&changed, snapshot.revision),
            Err(BrainRepositoryError::ConcurrentUpdate)
        );
        assert!(!shadow.storage_path_for(&character("kira")).exists());

        let refreshed = shadow.load(character("kira"), 1_001.0).unwrap();
        assert_eq!(refreshed.state.turn, 9);
        shadow.commit(&refreshed.state, refreshed.revision).unwrap();
        assert!(shadow.storage_path_for(&character("kira")).is_file());
    }

    #[cfg(unix)]
    #[test]
    fn shadow_mode_rejects_symlinked_legacy_import_source() {
        use std::os::unix::fs::symlink;
        let temp = TempDirectory::new();
        let shadow = BrainStateRepository::new_shadow(&temp.0);
        let canonical = shadow.path_for(&character("kira"));
        let outside = temp.0.join("outside.json");
        fs::write(&outside, legacy_state()).unwrap();
        symlink(&outside, &canonical).unwrap();

        assert_eq!(
            shadow.load(character("kira"), 1_000.0),
            Err(BrainRepositoryError::UnsafePath)
        );
    }

    #[test]
    fn shadow_mode_imports_legacy_read_only_and_writes_separate_file() {
        let temp = TempDirectory::new();
        let shared = BrainStateRepository::new(&temp.0);
        let shadow = BrainStateRepository::new_shadow(&temp.0);
        let legacy_path = shared.path_for(&character("kira"));
        let legacy_bytes = legacy_state();
        fs::write(&legacy_path, &legacy_bytes).unwrap();

        let loaded = shadow.load(character("kira"), 1_000.0).unwrap();
        assert_eq!(loaded.state.turn, 3);
        assert_eq!(loaded.revision, 0);

        let mut next = loaded.state;
        next.turn = 4;
        let revision = shadow.commit(&next, loaded.revision).unwrap();
        let shadow_path = shadow.storage_path_for(&character("kira"));

        assert_ne!(shadow_path, legacy_path);
        assert_eq!(fs::read(&legacy_path).unwrap(), legacy_bytes);
        assert!(shadow_path.is_file());
        assert_eq!(revision, revision_of(&fs::read(&shadow_path).unwrap()));

        // Once a shadow exists, a later legacy write is not silently merged over it.
        fs::write(&legacy_path, br#"{"turn":99}"#).unwrap();
        let reloaded = shadow.load(character("kira"), 1_001.0).unwrap();
        assert_eq!(reloaded.state.turn, 4);
    }

    #[test]
    fn stale_revision_is_rejected_without_overwriting_new_state() {
        let temp = TempDirectory::new();
        let repository = BrainStateRepository::new(&temp.0);
        let first = repository.load(character("kira"), 1_000.0).unwrap();
        let mut state = first.state;
        state.turn = 1;
        let committed = repository.commit(&state, first.revision).unwrap();

        state.turn = 2;
        assert_eq!(
            repository.commit(&state, first.revision),
            Err(BrainRepositoryError::ConcurrentUpdate)
        );
        let after = repository.load(character("kira"), 1_001.0).unwrap();
        assert_eq!(after.revision, committed);
        assert_eq!(after.state.turn, 1);
    }

    #[test]
    fn symlinked_state_file_is_rejected() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let temp = TempDirectory::new();
            let repository = BrainStateRepository::new(&temp.0);
            let path = repository.path_for(&character("kira"));
            let target = temp.0.join("outside.json");
            fs::write(&target, legacy_state()).unwrap();
            symlink(&target, &path).unwrap();
            assert_eq!(
                repository.load(character("kira"), 1_000.0),
                Err(BrainRepositoryError::UnsafePath)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_character_directory_is_rejected() {
        use std::os::unix::fs::symlink;
        let temp = TempDirectory::new();
        let outside = temp.0.join("outside");
        fs::create_dir(&outside).unwrap();
        symlink(&outside, temp.0.join("brain")).unwrap();
        let repository = BrainStateRepository::new(&temp.0);
        assert_eq!(
            repository.load(character("ren"), 1_000.0),
            Err(BrainRepositoryError::UnsafePath)
        );
    }

    #[test]
    fn oversized_and_corrupt_documents_are_not_silently_reset() {
        let temp = TempDirectory::new();
        let repository = BrainStateRepository::new(&temp.0);
        let path = repository.path_for(&character("kira"));
        fs::write(&path, vec![b' '; (MAX_BRAIN_STATE_BYTES + 1) as usize]).unwrap();
        assert_eq!(
            repository.load(character("kira"), 1_000.0),
            Err(BrainRepositoryError::Oversized)
        );

        fs::write(&path, b"{broken").unwrap();
        assert_eq!(
            repository.load(character("kira"), 1_000.0),
            Err(BrainRepositoryError::CorruptDocument)
        );
        assert_eq!(fs::read(&path).unwrap(), b"{broken");
    }
}
