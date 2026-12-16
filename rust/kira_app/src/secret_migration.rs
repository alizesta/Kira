//! Crash-safe legacy-secret migration protocol (SEC-017).
//!
//! The OS vault and the Settings JSON document are two stores with no shared transaction, so the
//! protocol orders the steps such that a process may die (or any boundary may fail) between any two
//! of them and a retry converges without losing the only recoverable copy of a credential:
//!
//! 1. decrypt the legacy field (Host-only `LegacySecretReader`),
//! 2. `store` into the typed vault target (replace semantics, so retries never duplicate),
//! 3. read back and compare in constant time,
//! 4. atomically commit the journal entry `verified` (legacy field still present),
//! 5. only when policy allows, atomically commit "legacy field cleared + entry `migrated`".
//!
//! The journal lives inside the settings document (`secret_migration`), so state and legacy
//! retirement are committed together. Undecryptable entries are preserved and journaled
//! `needs_reentry`. Nothing here logs, returns or formats secret bytes.

use crate::credentials::{
    BuiltinCredentialKind, CredentialTarget, CredentialVault, SecretBytes,
};
use crate::settings::{SecretStore, SettingsError};
use serde_json::{json, Map, Value};

pub const JOURNAL_KEY: &str = "secret_migration";
pub const JOURNAL_VERSION: u64 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegacyReadError {
    /// Corrupt, wrong user/machine, or unsupported format: the ciphertext can never be read here.
    Undecryptable,
    /// Transient: the legacy facility could not be reached. Retry later.
    Unavailable,
}

/// Host-only decryption of the legacy (DPAPI) ciphertext. Never implemented in the Application.
pub trait LegacySecretReader: Send + Sync {
    fn decrypt(&self, ciphertext: &str) -> Result<SecretBytes, LegacyReadError>;
}

/// The single settings writer, as seen by the migration. `commit` must atomically replace the
/// whole document or leave it unchanged.
pub trait MigrationDocument {
    fn document(&self) -> &Value;
    fn commit(&mut self, next: Value) -> Result<(), SettingsError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MigrationPolicy {
    /// When false (the compatibility default until owner-machine acceptance) the legacy field is
    /// kept after a verified copy exists; when true it is retired atomically with the journal.
    pub retire_legacy: bool,
}

impl Default for MigrationPolicy {
    fn default() -> Self {
        Self { retire_legacy: false }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MigrationReport {
    pub migrated: usize,
    pub verified_legacy_kept: usize,
    /// A valid existing Vault entry is authoritative, but its stale legacy ciphertext cannot
    /// be decrypted on this Windows identity; retirement remains owner-policy gated.
    pub vault_authoritative_legacy_unreadable: usize,
    pub needs_reentry: usize,
    pub already_migrated: usize,
    pub not_configured: usize,
    /// Entries left untouched because a boundary failed; a retry will resume them.
    pub failed: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MigrationError {
    /// The settings commit failed; legacy data is unchanged and the run stopped.
    Commit,
    /// The journal in the document is malformed; nothing was changed.
    CorruptJournal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EntryState {
    Verified,
    Migrated,
    NeedsReentry,
    Retiring,
}

impl EntryState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Migrated => "migrated",
            Self::NeedsReentry => "needs_reentry",
            Self::Retiring => "retiring",
        }
    }
    fn parse(value: &str) -> Option<Self> {
        match value {
            "verified" => Some(Self::Verified),
            "migrated" => Some(Self::Migrated),
            "needs_reentry" => Some(Self::NeedsReentry),
            "retiring" => Some(Self::Retiring),
            _ => None,
        }
    }
}

/// Stable journal identity for one supported Settings credential field.
pub(crate) fn credential_journal_id(field: &str) -> Option<String> {
    if field == "tavily_api_key" {
        return Some("tavily".to_owned());
    }
    let provider_id = field
        .strip_prefix("providers.")
        .and_then(|value| value.strip_suffix(".api_key"))?;
    CredentialTarget::provider(provider_id).ok()?;
    Some(format!("provider:{provider_id}"))
}

pub(crate) fn credential_entry_state(
    document: &Value,
    field: &str,
) -> Result<Option<EntryState>, MigrationError> {
    let Some(id) = credential_journal_id(field) else {
        return Ok(None);
    };
    journal_state(document, &id)
}

pub(crate) fn with_credential_entry_state(
    document: &Value,
    field: &str,
    target: &CredentialTarget,
    state: EntryState,
) -> Result<Value, MigrationError> {
    let id = credential_journal_id(field).ok_or(MigrationError::CorruptJournal)?;
    Ok(with_journal(document, &id, target, state))
}

pub(crate) fn clear_legacy_credential(document: &mut Value, field: &str) -> bool {
    set_legacy_field(document, field, "")
}

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Adapts the legacy `SecretStore` (DPAPI in Host) as the migration's read-only decryptor.
pub struct SecretStoreLegacyReader<'a, S: SecretStore>(pub &'a S);

impl<S: SecretStore> LegacySecretReader for SecretStoreLegacyReader<'_, S> {
    fn decrypt(&self, ciphertext: &str) -> Result<SecretBytes, LegacyReadError> {
        self.0
            .with_secret_material(ciphertext, |material| material.into_secret_bytes())
            .map_err(|error| match error {
                SettingsError::SecretVaultUnavailable | SettingsError::LockPoisoned => {
                    LegacyReadError::Unavailable
                }
                _ => LegacyReadError::Undecryptable,
            })?
            .map_err(|_| LegacyReadError::Undecryptable)
    }
}

struct Source {
    /// Journal id. Deliberately not the settings path: names ending in `_api_key` are treated as
    /// secrets by the settings document rules and would be re-protected.
    id: String,
    path: String,
    target: CredentialTarget,
}

fn sources(document: &Value) -> Vec<Source> {
    let mut found = vec![Source {
        id: "tavily".into(),
        path: "tavily_api_key".into(),
        target: CredentialTarget::builtin(BuiltinCredentialKind::Tavily),
    }];
    if let Some(providers) = document.get("providers").and_then(Value::as_object) {
        for id in providers.keys() {
            // Invalid provider ids have no canonical target: they are left untouched.
            if let Ok(target) = CredentialTarget::provider(id) {
                found.push(Source {
                    id: format!("provider:{id}"),
                    path: format!("providers.{id}.api_key"),
                    target,
                });
            }
        }
    }
    found
}

fn legacy_field<'a>(document: &'a Value, path: &str) -> Option<&'a str> {
    let mut node = document;
    for part in path.split('.') {
        node = node.get(part)?;
    }
    node.as_str()
}

fn set_legacy_field(document: &mut Value, path: &str, value: &str) -> bool {
    let mut node = document;
    for part in path.split('.') {
        match node.get_mut(part) {
            Some(next) => node = next,
            None => return false,
        }
    }
    *node = Value::String(value.to_owned());
    true
}

fn journal_state(document: &Value, path: &str) -> Result<Option<EntryState>, MigrationError> {
    let Some(journal) = document.get(JOURNAL_KEY) else { return Ok(None) };
    let entries = journal
        .get("entries")
        .and_then(Value::as_object)
        .filter(|_| journal.get("v").and_then(Value::as_u64) == Some(JOURNAL_VERSION))
        .ok_or(MigrationError::CorruptJournal)?;
    match entries.get(path) {
        None => Ok(None),
        Some(entry) => entry
            .get("state")
            .and_then(Value::as_str)
            .and_then(EntryState::parse)
            .map(Some)
            .ok_or(MigrationError::CorruptJournal),
    }
}

fn with_journal(
    document: &Value,
    path: &str,
    target: &CredentialTarget,
    state: EntryState,
) -> Value {
    let mut next = document.clone();
    if let Some(root) = next.as_object_mut() {
        let journal = root
            .entry(JOURNAL_KEY)
            .or_insert_with(|| json!({ "v": JOURNAL_VERSION, "entries": {} }));
        if let Some(entries) = journal.get_mut("entries").and_then(Value::as_object_mut) {
            let mut entry = Map::new();
            entry.insert("state".into(), Value::String(state.as_str().into()));
            entry.insert("target".into(), Value::String(target.as_str().into()));
            entries.insert(path.to_owned(), Value::Object(entry));
        }
    }
    next
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Runs (or resumes) the migration. Idempotent: a finished entry is a no-op, an interrupted one
/// resumes at the first unfinished boundary. Per-entry boundary failures are counted in
/// `failed` and leave that entry's legacy data intact; a settings commit failure stops the run.
pub fn run_migration(
    store: &mut dyn MigrationDocument,
    reader: &dyn LegacySecretReader,
    vault: &dyn CredentialVault,
    policy: MigrationPolicy,
) -> Result<MigrationReport, MigrationError> {
    let mut report = MigrationReport::default();
    for source in sources(store.document()) {
        let state = journal_state(store.document(), &source.id)?;

        // A persisted retirement marker is a delete tombstone. Resume deletion before looking
        // at the legacy ciphertext, otherwise a crash could resurrect it on the next startup.
        if state == Some(EntryState::Retiring) {
            if vault.remove(&source.target).is_err() {
                report.failed += 1;
                continue;
            }
            let mut next = with_journal(
                store.document(),
                &source.id,
                &source.target,
                EntryState::Migrated,
            );
            if !set_legacy_field(&mut next, &source.path, "") {
                report.failed += 1;
                continue;
            }
            store.commit(next).map_err(|_| MigrationError::Commit)?;
            report.migrated += 1;
            continue;
        }

        let ciphertext = match legacy_field(store.document(), &source.path) {
            Some(value) if !value.is_empty() => value.to_owned(),
            _ => {
                if state == Some(EntryState::Migrated) {
                    report.already_migrated += 1;
                } else {
                    report.not_configured += 1;
                }
                continue;
            }
        };

        // A pre-existing Credential Manager value is authoritative. Never overwrite a
        // newer user-entered vault value with stale DPAPI ciphertext after an interrupted write.
        let existing_vault = match vault.read(&source.target) {
            Ok(lease) => Some(lease),
            Err(crate::credentials::CredentialVaultError::NotFound) => None,
            Err(_) => {
                report.failed += 1;
                continue;
            }
        };

        let plaintext = match reader.decrypt(&ciphertext) {
            Ok(bytes) => bytes,
            Err(LegacyReadError::Unavailable) => {
                report.failed += 1;
                continue;
            }
            Err(LegacyReadError::Undecryptable) => {
                // A readable vault entry remains usable even when the stale compatibility
                // ciphertext cannot be decrypted under this Windows identity. Keep it until
                // explicit owner acceptance; then retire it without ever replacing the Vault value.
                if existing_vault.is_some() {
                    if policy.retire_legacy {
                        let mut next = with_journal(
                            store.document(),
                            &source.id,
                            &source.target,
                            EntryState::Migrated,
                        );
                        if !set_legacy_field(&mut next, &source.path, "") {
                            report.failed += 1;
                            continue;
                        }
                        store.commit(next).map_err(|_| MigrationError::Commit)?;
                        report.migrated += 1;
                    } else {
                        report.vault_authoritative_legacy_unreadable += 1;
                    }
                    continue;
                }
                if state != Some(EntryState::NeedsReentry) {
                    let next = with_journal(
                        store.document(),
                        &source.id,
                        &source.target,
                        EntryState::NeedsReentry,
                    );
                    store.commit(next).map_err(|_| MigrationError::Commit)?;
                }
                report.needs_reentry += 1;
                continue;
            }
        };
        let expected = zeroize::Zeroizing::new(plaintext.as_bytes().to_vec());
        if let Some(existing) = existing_vault.as_ref() {
            if !constant_time_eq(existing.as_bytes(), &expected) {
                // Preserve both values for explicit recovery. The legacy value must not
                // silently replace the credential already owned by Credential Manager.
                report.failed += 1;
                continue;
            }
        } else if vault.store(&source.target, plaintext).is_err() {
            report.failed += 1;
            continue;
        }

        let verified = match vault.read(&source.target) {
            Ok(lease) => constant_time_eq(lease.as_bytes(), &expected),
            Err(_) => false,
        };
        if !verified {
            report.failed += 1;
            continue;
        }
        if state != Some(EntryState::Verified) {
            let next = with_journal(
                store.document(),
                &source.id,
                &source.target,
                EntryState::Verified,
            );
            store.commit(next).map_err(|_| MigrationError::Commit)?;
        }
        if !policy.retire_legacy {
            report.verified_legacy_kept += 1;
            continue;
        }
        let mut next = with_journal(
            store.document(),
            &source.id,
            &source.target,
            EntryState::Migrated,
        );
        if !set_legacy_field(&mut next, &source.path, "") {
            report.failed += 1;
            continue;
        }
        store.commit(next).map_err(|_| MigrationError::Commit)?;
        report.migrated += 1;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::{CredentialVaultError, SecretLease};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::collections::HashMap;
    use std::sync::Mutex;

    const CANARY: &[u8] = b"sk-canary-legacy-secret";

    /// Shared boundary counter: the n-th boundary call (0-based) fails when `fail_at == n`.
    #[derive(Clone, Default)]
    struct Faults {
        calls: Arc<AtomicUsize>,
        fail_at: Arc<AtomicUsize>,
    }

    impl Faults {
        fn hit(&self) -> bool {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            self.fail_at.load(Ordering::SeqCst) == n + 1
        }
        fn fail(&self, n: usize) {
            self.fail_at.store(n + 1, Ordering::SeqCst);
        }
        fn clear(&self) {
            self.fail_at.store(0, Ordering::SeqCst);
        }
    }

    struct Reader {
        faults: Faults,
        outcome: Result<Vec<u8>, LegacyReadError>,
    }
    impl LegacySecretReader for Reader {
        fn decrypt(&self, _: &str) -> Result<SecretBytes, LegacyReadError> {
            if self.faults.hit() {
                return Err(LegacyReadError::Unavailable);
            }
            match &self.outcome {
                Ok(bytes) => SecretBytes::new(bytes.clone()).map_err(|_| LegacyReadError::Undecryptable),
                Err(error) => Err(*error),
            }
        }
    }

    struct Vault {
        faults: Faults,
        values: Mutex<HashMap<String, Vec<u8>>>,
        corrupt_read: bool,
    }
    impl CredentialVault for Vault {
        fn store(&self, target: &CredentialTarget, secret: SecretBytes) -> Result<(), CredentialVaultError> {
            if self.faults.hit() {
                return Err(CredentialVaultError::Unavailable);
            }
            self.values.lock().unwrap().insert(target.as_str().into(), secret.as_bytes().to_vec());
            Ok(())
        }
        fn read(&self, target: &CredentialTarget) -> Result<SecretLease, CredentialVaultError> {
            if self.faults.hit() {
                return Err(CredentialVaultError::Unavailable);
            }
            let mut bytes = self
                .values
                .lock()
                .unwrap()
                .get(target.as_str())
                .cloned()
                .ok_or(CredentialVaultError::NotFound)?;
            if self.corrupt_read {
                bytes.push(b'!');
            }
            SecretLease::new(bytes).map_err(|_| CredentialVaultError::Unreadable)
        }
        fn remove(&self, target: &CredentialTarget) -> Result<(), CredentialVaultError> {
            self.values.lock().unwrap().remove(target.as_str());
            Ok(())
        }
    }

    struct Doc {
        faults: Faults,
        value: Value,
        commits: usize,
    }
    impl MigrationDocument for Doc {
        fn document(&self) -> &Value {
            &self.value
        }
        fn commit(&mut self, next: Value) -> Result<(), SettingsError> {
            if self.faults.hit() {
                return Err(SettingsError::Persistence);
            }
            self.value = next;
            self.commits += 1;
            Ok(())
        }
    }

    fn document() -> Value {
        json!({
            "tavily_api_key": "dpapi:AAAA",
            "providers": { "acme": { "api_key": "dpapi:BBBB", "model": "m" } }
        })
    }

    fn vault(faults: &Faults) -> Vault {
        Vault { faults: faults.clone(), values: Mutex::new(HashMap::new()), corrupt_read: false }
    }

    fn reader(faults: &Faults) -> Reader {
        Reader { faults: faults.clone(), outcome: Ok(CANARY.to_vec()) }
    }

    fn doc(faults: &Faults) -> Doc {
        Doc { faults: faults.clone(), value: document(), commits: 0 }
    }

    const RETIRE: MigrationPolicy = MigrationPolicy { retire_legacy: true };

    /// Invariant at every instant: a credential is never lost. Either the legacy field still
    /// holds it, or the vault holds a byte-identical copy.
    fn assert_no_loss(doc: &Doc, vault: &Vault) {
        for (path, target) in [
            ("tavily_api_key", "kira:tavily"),
            ("providers.acme.api_key", "kira:provider:acme"),
        ] {
            let legacy_present = legacy_field(&doc.value, path).is_some_and(|v| !v.is_empty());
            let in_vault = vault.values.lock().unwrap().get(target).map(|v| v.as_slice() == CANARY).unwrap_or(false);
            assert!(legacy_present || in_vault, "credential lost at {path}");
        }
    }

    #[test]
    fn existing_vault_credential_is_never_overwritten_by_stale_legacy_value() {
        let faults = Faults::default();
        let (mut d, v, r) = (doc(&faults), vault(&faults), reader(&faults));
        let target = CredentialTarget::builtin(BuiltinCredentialKind::Tavily);
        v.values
            .lock()
            .unwrap()
            .insert(target.as_str().to_owned(), b"new-user-entered-value".to_vec());

        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(report.failed, 1, "conflicting legacy value remains for explicit recovery");
        assert_eq!(
            v.values.lock().unwrap().get(target.as_str()).map(Vec::as_slice),
            Some(&b"new-user-entered-value"[..]),
            "startup migration must not replace the current Credential Manager value"
        );
        assert_eq!(
            legacy_field(&d.value, "tavily_api_key"),
            Some("dpapi:AAAA"),
            "conflicting legacy data must remain intact"
        );
        assert_eq!(legacy_field(&d.value, "providers.acme.api_key"), Some(""));
    }

    #[test]
    fn retiring_tombstone_resumes_delete_before_legacy_decryption() {
        let faults = Faults::default();
        let (mut d, v, r) = (doc(&faults), vault(&faults), reader(&faults));
        let target = CredentialTarget::builtin(BuiltinCredentialKind::Tavily);
        v.values
            .lock()
            .unwrap()
            .insert(target.as_str().to_owned(), b"vault-value-to-delete".to_vec());
        let pending = with_journal(&d.value, "tavily", &target, EntryState::Retiring);
        d.commit(pending).expect("persist delete tombstone");

        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(report.failed, 0);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some(""));
        assert_eq!(d.value[JOURNAL_KEY]["entries"]["tavily"]["state"], "migrated");
        assert_eq!(
            v.read(&target).unwrap_err(),
            CredentialVaultError::NotFound,
            "restart must finish the pending OS-vault deletion"
        );
    }

    #[test]
    fn happy_path_migrates_and_retires_legacy_atomically() {
        let faults = Faults::default();
        let (mut d, v, r) = (doc(&faults), vault(&faults), reader(&faults));
        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(report.migrated, 2);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some(""));
        assert_eq!(legacy_field(&d.value, "providers.acme.api_key"), Some(""));
        assert_eq!(d.value["providers"]["acme"]["model"], "m");
        assert_eq!(v.values.lock().unwrap().get("kira:provider:acme").unwrap().as_slice(), CANARY);
        assert!(!d.value.to_string().contains("sk-canary"));
    }

    #[test]
    fn compatibility_policy_keeps_legacy_after_verified_copy() {
        let faults = Faults::default();
        let (mut d, v, r) = (doc(&faults), vault(&faults), reader(&faults));
        let report = run_migration(&mut d, &r, &v, MigrationPolicy::default()).unwrap();
        assert_eq!(report.verified_legacy_kept, 2);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some("dpapi:AAAA"));
        assert_eq!(d.value[JOURNAL_KEY]["entries"]["tavily"]["state"], "verified");
        // Flipping the flag later retires without re-asking the user.
        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(report.migrated, 2);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some(""));
    }

    #[test]
    fn fault_at_every_boundary_never_loses_data_and_retry_converges() {
        // Count boundaries of a clean run first.
        let clean = Faults::default();
        let (mut d, v, r) = (doc(&clean), vault(&clean), reader(&clean));
        run_migration(&mut d, &r, &v, RETIRE).unwrap();
        let total = clean.calls.load(Ordering::SeqCst);
        assert!(total >= 10);

        for fail_at in 0..total {
            let faults = Faults::default();
            faults.fail(fail_at);
            let (mut d, v, r) = (doc(&faults), vault(&faults), reader(&faults));
            let first = run_migration(&mut d, &r, &v, RETIRE);
            // Failed commit aborts, other boundaries are counted; both preserve data.
            assert!(first.is_err() || first.is_ok_and(|r| r.failed > 0));
            assert_no_loss(&d, &v);
            // "Process restart": faults cleared, same persisted state.
            faults.clear();
            let second = run_migration(&mut d, &r, &v, RETIRE).unwrap();
            assert_eq!(second.failed, 0, "fail_at={fail_at}");
            assert_no_loss(&d, &v);
            assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some(""), "fail_at={fail_at}");
            assert_eq!(legacy_field(&d.value, "providers.acme.api_key"), Some(""), "fail_at={fail_at}");
            // Duplicate retry is a no-op with no extra commits and no duplicate ownership.
            let commits = d.commits;
            let third = run_migration(&mut d, &r, &v, RETIRE).unwrap();
            assert_eq!(third.already_migrated, 2);
            assert_eq!(third.migrated, 0);
            assert_eq!(d.commits, commits);
            assert_eq!(v.values.lock().unwrap().len(), 2);
        }
    }

    #[test]
    fn read_back_mismatch_keeps_legacy_and_commits_nothing() {
        let faults = Faults::default();
        let (mut d, mut v, r) = (doc(&faults), vault(&faults), reader(&faults));
        v.corrupt_read = true;
        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(report.failed, 2);
        assert_eq!(report.migrated, 0);
        assert_eq!(d.commits, 0);
        assert_eq!(d.value, document());
    }

    #[test]
    fn vault_failure_keeps_legacy() {
        let faults = Faults::default();
        faults.fail(1); // first vault.store (call 0 is decrypt)
        let (mut d, v, r) = (doc(&faults), vault(&faults), reader(&faults));
        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(report.failed, 1);
        assert_eq!(report.migrated, 1);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some("dpapi:AAAA"));
    }

    #[test]
    fn settings_commit_failure_stops_run_and_preserves_legacy() {
        let faults = Faults::default();
        faults.fail(4); // decrypt, store, read, journal commit(3)... 4 = retire commit
        let (mut d, v, r) = (doc(&faults), vault(&faults), reader(&faults));
        let result = run_migration(&mut d, &r, &v, RETIRE);
        assert_eq!(result, Err(MigrationError::Commit));
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some("dpapi:AAAA"));
        assert_no_loss(&d, &v);
    }

    #[test]
    fn undecryptable_entries_are_preserved_and_marked_for_reentry_once() {
        let faults = Faults::default();
        let (mut d, v) = (doc(&faults), vault(&faults));
        let r = Reader { faults: faults.clone(), outcome: Err(LegacyReadError::Undecryptable) };
        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(report.needs_reentry, 2);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some("dpapi:AAAA"));
        assert_eq!(d.value[JOURNAL_KEY]["entries"]["tavily"]["state"], "needs_reentry");
        assert!(v.values.lock().unwrap().is_empty());
        let commits = d.commits;
        run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(d.commits, commits);
    }

    #[test]
    fn unreadable_legacy_is_retained_or_retired_only_with_owner_policy_when_vault_is_valid() {
        let faults = Faults::default();
        let (mut d, v) = (doc(&faults), vault(&faults));
        let target = CredentialTarget::builtin(BuiltinCredentialKind::Tavily);
        v.values.lock().unwrap().insert(target.as_str().into(), b"vault-is-authoritative".to_vec());
        let r = Reader { faults: faults.clone(), outcome: Err(LegacyReadError::Undecryptable) };

        let conservative = run_migration(&mut d, &r, &v, MigrationPolicy::default()).unwrap();
        assert_eq!(conservative.vault_authoritative_legacy_unreadable, 1);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some("dpapi:AAAA"));
        assert_eq!(
            v.values.lock().unwrap().get(target.as_str()).map(Vec::as_slice),
            Some(&b"vault-is-authoritative"[..])
        );

        let accepted = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(accepted.migrated, 1);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some(""));
        assert_eq!(d.value[JOURNAL_KEY]["entries"]["tavily"]["state"], "migrated");
        assert_eq!(
            v.values.lock().unwrap().get(target.as_str()).map(Vec::as_slice),
            Some(&b"vault-is-authoritative"[..]),
            "retiring unreadable legacy ciphertext must not mutate the primary vault value"
        );
    }

    #[test]
    fn transient_legacy_unavailability_is_retried_not_marked_unreadable() {
        let faults = Faults::default();
        let (mut d, v) = (doc(&faults), vault(&faults));
        let r = Reader { faults: faults.clone(), outcome: Err(LegacyReadError::Unavailable) };
        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(report.failed, 2);
        assert!(d.value.get(JOURNAL_KEY).is_none());
    }

    #[test]
    fn corrupt_journal_changes_nothing_and_unconfigured_is_skipped() {
        let faults = Faults::default();
        let (v, r) = (vault(&faults), reader(&faults));
        let mut d = doc(&faults);
        d.value[JOURNAL_KEY] = json!({"v": 99});
        assert_eq!(run_migration(&mut d, &r, &v, RETIRE), Err(MigrationError::CorruptJournal));
        let mut empty = Doc { faults: faults.clone(), value: json!({"tavily_api_key": ""}), commits: 0 };
        let report = run_migration(&mut empty, &r, &v, RETIRE).unwrap();
        assert_eq!(report.not_configured, 1);
        assert_eq!(empty.commits, 0);
    }

    #[test]
    fn invalid_provider_ids_are_left_untouched() {
        let faults = Faults::default();
        let (v, r) = (vault(&faults), reader(&faults));
        let mut d = Doc {
            faults: faults.clone(),
            value: json!({"providers": {"bad id": {"api_key": "dpapi:CCCC"}}}),
            commits: 0,
        };
        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert_eq!(report.migrated, 0);
        assert_eq!(d.commits, 0);
    }

    #[test]
    fn reports_and_errors_never_contain_secret_bytes() {
        let faults = Faults::default();
        let (mut d, v, r) = (doc(&faults), vault(&faults), reader(&faults));
        let report = run_migration(&mut d, &r, &v, RETIRE).unwrap();
        assert!(!format!("{report:?}{:?}", MigrationError::Commit).contains("canary"));
        assert!(!d.value.to_string().contains("canary"));
    }
}
