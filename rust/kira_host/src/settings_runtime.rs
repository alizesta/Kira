//! Host-owned Settings adapters (SEC-016): atomic JSON file repository, Windows DPAPI secret
//! store and the Runtime composition of the single Settings owner. `kira_app` keeps only the
//! domain service, the repository/secret-store ports and the read port.

use base64::Engine as _;
use kira_app::settings::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(1);
const SETTINGS_BACKUP_RETENTION: usize = 10;

/// Atomic JSON repository that retains the historical settings.json root shape. Its owner is the
/// single Runtime service; callers must not construct parallel writers for the same path.
fn prune_settings_backups(parent: &Path, prefix: &str) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    let mut backups = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(prefix) || !entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .unwrap_or(UNIX_EPOCH);
        backups.push((modified, path));
    }
    backups.sort_by(|left, right| right.0.cmp(&left.0));
    for (_, stale) in backups.into_iter().skip(SETTINGS_BACKUP_RETENTION) {
        // Retention is best-effort after the atomic settings commit. A cleanup
        // failure must not report a failed write after the new settings are live.
        let _ = fs::remove_file(stale);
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
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(SettingsError::Persistence),
        }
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
}

impl SettingsRepository for JsonFileSettingsRepository {
    fn load(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError> {
        let Some(bytes) = self.read_bytes()? else {
            return Ok(None);
        };
        let settings: Value =
            serde_json::from_slice(&bytes).map_err(|_| SettingsError::CorruptDocument)?;
        if !settings.is_object() {
            return Err(SettingsError::CorruptDocument);
        }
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
        if !settings.is_object() {
            return Err(SettingsError::CorruptDocument);
        }
        let current_bytes = self.read_bytes()?;
        let current_revision = current_bytes.as_deref().map(revision_of).unwrap_or(0);
        if current_revision != expected_revision {
            return Err(SettingsError::ConcurrentUpdate);
        }

        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|_| SettingsError::Persistence)?;

        if let Some(bytes) = current_bytes.as_deref() {
            let backup = self.path.with_file_name(format!(
                "{}.backup-{current_revision:016x}",
                self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings.json")
            ));
            if !backup.exists() {
                write_new_synced(&backup, bytes)?;
            }
            let verified = fs::read(&backup).map_err(|_| SettingsError::Persistence)?;
            if verified != bytes {
                return Err(SettingsError::BackupVerification);
            }
        }

        let serialized =
            serde_json::to_vec_pretty(settings).map_err(|_| SettingsError::Serialization)?;
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = self.path.with_file_name(format!(
            ".{}.{}.{}.tmp",
            self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings"),
            std::process::id(),
            sequence
        ));
        write_new_synced(&temp, &serialized)?;
        if replace_file_atomically(&temp, &self.path).is_err() {
            let _ = fs::remove_file(&temp);
            return Err(SettingsError::AtomicReplace);
        }
        #[cfg(unix)]
        if let Ok(directory) = fs::File::open(parent) {
            directory.sync_all().map_err(|_| SettingsError::Persistence)?;
        }
        let backup_prefix = format!(
            "{}.backup-",
            self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings.json")
        );
        prune_settings_backups(parent, &backup_prefix);
        Ok(revision_of(&serialized))
    }

    fn preserve_corrupt(&mut self) -> Result<(), SettingsError> {
        let Some(bytes) = self.read_bytes()? else {
            return Ok(());
        };
        let backup = self.corrupt_backup_path();
        write_new_synced(&backup, &bytes)?;
        let verified = fs::read(&backup).map_err(|_| SettingsError::Persistence)?;
        if verified != bytes {
            return Err(SettingsError::BackupVerification);
        }
        fs::remove_file(&self.path).map_err(|_| SettingsError::Persistence)?;
        Ok(())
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

fn revision_of(bytes: &[u8]) -> u64 {
    // A compact concurrency token, not a security digest. File integrity is checked separately.
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Windows DPAPI adapter compatible with the existing dpapi:<base64> settings representation.
/// Other platforms fail closed; an insecure plaintext fallback is never used.
#[derive(Clone, Copy, Debug, Default)]
pub struct DpapiSecretStore;

impl SecretStore for DpapiSecretStore {
    fn protect(&self, plaintext: &[u8]) -> Result<String, SettingsError> {
        if plaintext.len() > MAX_SECRET_LEN {
            return Err(SettingsError::SecretTooLong);
        }
        #[cfg(windows)]
        {
            let encrypted = dpapi_protect(plaintext)?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(encrypted);
            Ok(format!("dpapi:{encoded}"))
        }
        #[cfg(not(windows))]
        {
            let _ = plaintext;
            Err(SettingsError::SecretVaultUnavailable)
        }
    }

    fn is_configured(&self, protected: &str) -> bool {
        // Structural validity is insufficient: DPAPI ciphertext may be corrupt
        // or bound to another Windows user. Probe actual readability and wipe
        // the decrypted SecretMaterial immediately after the check.
        self.with_secret(protected, |bytes| !bytes.is_empty())
            .unwrap_or(false)
    }

    fn with_secret<T>(
        &self,
        protected: &str,
        consume: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, SettingsError> {
        let encoded = protected
            .strip_prefix("dpapi:")
            .filter(|value| !value.is_empty() && value.len() <= 8192)
            .ok_or(SettingsError::SecretUnavailable)?;
        let encrypted = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| SettingsError::SecretUnavailable)?;
        #[cfg(windows)]
        {
            let material = SecretMaterial::new(dpapi_unprotect(&encrypted)?);
            Ok(consume(material.expose_to_provider()))
        }
        #[cfg(not(windows))]
        {
            let _ = (encrypted, consume);
            Err(SettingsError::SecretVaultUnavailable)
        }
    }
}

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn MoveFileExW(existing_name: *const u16, new_name: *const u16, flags: u32) -> i32;
}

#[cfg(windows)]
#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[cfg(windows)]
#[link(name = "Crypt32")]
extern "system" {
    fn CryptProtectData(
        data_in: *const DataBlob,
        description: *const u16,
        optional_entropy: *const DataBlob,
        reserved: *mut std::ffi::c_void,
        prompt: *mut std::ffi::c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        data_in: *const DataBlob,
        description: *mut *mut u16,
        optional_entropy: *const DataBlob,
        reserved: *mut std::ffi::c_void,
        prompt: *mut std::ffi::c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
}

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn LocalFree(memory: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

#[cfg(windows)]
fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, SettingsError> {
    let length = u32::try_from(plaintext.len()).map_err(|_| SettingsError::SecretTooLong)?;
    let input = DataBlob {
        cb_data: length,
        pb_data: plaintext.as_ptr() as *mut u8,
    };
    let description: Vec<u16> = "Kira setting secret\0".encode_utf16().collect();
    let mut output = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let succeeded = unsafe {
        CryptProtectData(
            &input,
            description.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            1,
            &mut output,
        )
    };
    if succeeded == 0 || output.pb_data.is_null() {
        return Err(SettingsError::SecretProtection);
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) }.to_vec();
    unsafe { LocalFree(output.pb_data.cast()) };
    Ok(bytes)
}

#[cfg(windows)]
fn dpapi_unprotect(encrypted: &[u8]) -> Result<Vec<u8>, SettingsError> {
    let length = u32::try_from(encrypted.len()).map_err(|_| SettingsError::SecretUnavailable)?;
    let input = DataBlob {
        cb_data: length,
        pb_data: encrypted.as_ptr() as *mut u8,
    };
    let mut output = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let succeeded = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            1,
            &mut output,
        )
    };
    if succeeded == 0 || output.pb_data.is_null() {
        return Err(SettingsError::SecretUnavailable);
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) }.to_vec();
    unsafe {
        let plaintext = std::slice::from_raw_parts_mut(output.pb_data, output.cb_data as usize);
        for byte in plaintext {
            std::ptr::write_volatile(byte, 0);
        }
        LocalFree(output.pb_data.cast());
    }
    Ok(bytes)
}

/// Registers the single Settings owner with the application Runtime. The authorizer is
/// injected by the capability layer; this adapter deliberately has no permissive default.
pub struct SettingsRuntimeService<A> {
    path: PathBuf,
    authorizer: Arc<Mutex<A>>,
    events: Option<Arc<dyn SettingsChangeSink>>,
    shared: Arc<Mutex<Option<SettingsService<JsonFileSettingsRepository, DpapiSecretStore, Arc<Mutex<A>>>>>>,
}

pub struct SettingsHandle<A> {
    shared: Arc<Mutex<Option<SettingsService<JsonFileSettingsRepository, DpapiSecretStore, Arc<Mutex<A>>>>>>,
}

impl<A> Clone for SettingsHandle<A> {
    fn clone(&self) -> Self {
        Self { shared: Arc::clone(&self.shared) }
    }
}

impl<A> SettingsHandle<A>
where
    A: SettingsAuthorizer,
{
    /// Runs one operation against the sole Settings owner. The handle is unavailable until
    /// Runtime recovery completes and becomes unavailable again after Runtime shutdown.
    pub fn with<T>(
        &self,
        operation: impl FnOnce(
            &mut SettingsService<JsonFileSettingsRepository, DpapiSecretStore, Arc<Mutex<A>>>,
        ) -> Result<T, SettingsError>,
    ) -> Result<T, SettingsError> {
        let mut guard = self.shared.lock().map_err(|_| SettingsError::LockPoisoned)?;
        let service = guard.as_mut().ok_or(SettingsError::NotReady)?;
        operation(service)
    }
}


impl<A> SettingsReader for SettingsHandle<A>
where
    A: SettingsAuthorizer + 'static,
{
    fn get_many(
        &self,
        keys: &[String],
        character_id: Option<&str>,
    ) -> Result<BTreeMap<String, Value>, SettingsError> {
        self.with(|settings| settings.get_many(keys, character_id))
    }
}

impl<A> SettingsRuntimeService<A>
where
    A: SettingsAuthorizer,
{
    pub fn new(path: impl Into<PathBuf>, authorizer: A) -> Self {
        Self {
            path: path.into(),
            authorizer: Arc::new(Mutex::new(authorizer)),
            events: None,
            shared: Arc::new(Mutex::new(None)),
        }
    }

    pub fn handle(&self) -> SettingsHandle<A> {
        SettingsHandle { shared: Arc::clone(&self.shared) }
    }

    pub fn with_events(mut self, events: Arc<dyn SettingsChangeSink>) -> Self {
        self.events = Some(events);
        self
    }
}

impl<A> kira_app::Service for SettingsRuntimeService<A>
where
    A: SettingsAuthorizer + 'static,
{
    fn name(&self) -> &'static str { "settings" }

    fn recover(&mut self) -> Result<(), String> {
        if self.shared.lock().map_err(|_| "settings lock is poisoned".to_owned())?.is_some() {
            return Ok(());
        }
        let schema = SettingsSchema::current()
        .map_err(|error| error.to_string())?;
        let repository = JsonFileSettingsRepository::new(self.path.clone());
        // Keep the injected authority owned by the Runtime service as well as the recovered
        // Settings service. A failed recovery is retryable because Runtime remains Built.
        let service = SettingsService::open(
            repository,
            DpapiSecretStore,
            Arc::clone(&self.authorizer),
            schema,
            self.events.clone(),
        ).map_err(|error| error.to_string())?;
        let mut guard = self.shared.lock().map_err(|_| "settings lock is poisoned".to_owned())?;
        *guard = Some(service);
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.shared.lock().map_err(|_| "settings lock is poisoned".to_owned())?
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "settings recovery did not initialize its owner".to_owned())
    }

    fn stop(&mut self) {
        if let Ok(mut guard) = self.shared.lock() {
            let _ = guard.take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct AllowAll;

    impl SettingsAuthorizer for AllowAll {
        fn authorize(&self, _key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            Ok(())
        }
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
                "tavily_api_key": "dpapi:%%%not-valid%%%"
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
            handle.with(|settings| Ok(settings.schema_version())).expect("settings handle"),
            CURRENT_SETTINGS_SCHEMA_VERSION
        );
        runtime.shutdown();
        assert_eq!(
            handle.with(|_| Ok(())).err(),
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
            handle.with(|service| Ok(service.schema_version())),
            Err(SettingsError::NotReady)
        );
        runtime.start().expect("settings recovery and startup");
        assert_eq!(runtime.phase(), kira_app::Phase::Ready);
        assert_eq!(handle.with(|service| Ok(service.schema_version())), Ok(12));
        runtime.shutdown();
        assert_eq!(runtime.phase(), kira_app::Phase::Stopped);
        assert_eq!(
            handle.with(|service| Ok(service.schema_version())),
            Err(SettingsError::NotReady)
        );
        assert!(path.exists());
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn malformed_dpapi_ciphertext_is_preserved_and_never_reencrypted_as_plaintext() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-bad-secret-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        fs::create_dir_all(&directory).expect("directory");
        let original = br#"{"settings_version":11,"tavily_api_key":"dpapi:%%%bad"}"#;
        fs::write(&path, original).expect("fixture");
        assert_eq!(
            SettingsService::open(
                JsonFileSettingsRepository::new(&path),
                DpapiSecretStore,
                AllowAll,
                SettingsSchema::current().expect("schema"),
                None,
            ).err(),
            Some(SettingsError::SecretUnavailable)
        );
        assert_eq!(fs::read(&path).expect("preserved settings"), original);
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
            DpapiSecretStore,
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

}
