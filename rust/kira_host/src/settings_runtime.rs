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

/// Reads happen many times per turn; recording each one would bury every other telemetry event.
fn record_slow_settings_read(operation: &str, duration: Duration, ok: bool, lock: &str) {
    if !ok || duration >= Duration::from_millis(5) {
        record_settings_latency(operation, duration, if ok { "success" } else { "error" }, lock);
    }
}

mod repository;
#[allow(unused_imports)]
pub use repository::*;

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
        record_slow_settings_read("snapshot_lock_wait", wait_started.elapsed(), snapshot.is_some(), "reader");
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
        record_slow_settings_read(operation, started.elapsed(), result.is_ok(), "snapshot");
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

    /// Applies one protected setting after a one-shot grant issued by a trusted, owner-confirmed
    /// Host command. Grant and write share the same writer transaction, so another mutation
    /// cannot consume the grant between authorization and persistence.
    pub fn set_with_owner_confirmation(
        &self,
        key: &str,
        value: Value,
        character_id: Option<&str>,
    ) -> Result<SettingsWriteResult, SettingsError> {
        self.with_mutation(|service| {
            service.grant_once(key)?;
            service.set(key, value, character_id)
        })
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

    /// Atomic append variant for protected lists changed by an explicit owner action.
    pub fn append_unique_string_with_owner_confirmation(
        &self,
        key: &str,
        entry: &str,
        character_id: Option<&str>,
    ) -> Result<Vec<SettingsWriteResult>, SettingsError> {
        self.with_mutation(|service| {
            let current = service.get(key, character_id)?;
            let mut list = current.as_array().cloned().unwrap_or_default();
            if list.iter().any(|value| value.as_str() == Some(entry)) {
                return Ok(Vec::new());
            }
            service.grant_once(key)?;
            list.push(Value::String(entry.to_owned()));
            service.set_many(
                &BTreeMap::from([(key.to_owned(), Value::Array(list))]),
                character_id,
            )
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
        // A count, not an index: with the index the highest old key survived a shrink.
        let last_previous = previous.iter().rposition(Option::is_some).map_or(0, |index| index + 1);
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
        // Highest first so a failed removal never hides a later slot behind a gap; the extra
        // slots clear keys orphaned by the old off-by-one.
        for index in (current.len() + 1..=(write_count + 8).min(1024)).rev() {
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
mod tests;
