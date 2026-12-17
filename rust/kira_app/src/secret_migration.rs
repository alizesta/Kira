//! Crash-safe legacy-secret migration protocol (SEC-017).
//!
//! The OS vault and the Settings JSON document are two stores with no shared transaction, so the
//! protocol orders the steps such that a process may die (or any boundary may fail) between any two
//! of them and a retry converges without losing the only recoverable copy of a credential:
//!
//! The Windows DPAPI compatibility reader was retired by SEC-014 (owner confirmed 2026-12-16):
//! legacy `dpapi:` ciphertext is never decrypted again. A legacy field that has no Credential
//! Manager value is preserved untouched and journaled `needs_reentry` so the user re-enters it.
//! A readable Credential Manager value is authoritative and never replaced by legacy data.
//!
//! The journal lives inside the settings document (`secret_migration`) so state changes commit
//! atomically with the field they describe. Nothing here deletes user data, and nothing here logs,
//! returns or formats secret bytes.

use crate::credentials::{
    BuiltinCredentialKind, CredentialTarget, CredentialVault,
};
use crate::settings::SettingsError;
use serde_json::{json, Map, Value};

pub const JOURNAL_KEY: &str = "secret_migration";
pub const JOURNAL_VERSION: u64 = 1;

/// The single settings writer, as seen by the migration. `commit` must atomically replace the
/// whole document or leave it unchanged.
pub trait MigrationDocument {
    fn document(&self) -> &Value;
    fn commit(&mut self, next: Value) -> Result<(), SettingsError>;
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MigrationReport {
    /// Interrupted credential removals completed on this run.
    pub migrated: usize,
    /// A valid existing Vault entry is authoritative; stale legacy ciphertext is kept untouched.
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
    if field == "google_api_key" {
        return Some("provider:google".to_owned());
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
    let state = journal_state(document, &id)?;
    // The built-in Google field may still have its ciphertext only under the old provider
    // alias, before `run_migration` has journaled it. Any journal entry takes precedence.
    if state.is_none()
        && field == "google_api_key"
        && legacy_field(document, "providers.google.api_key")
            .is_some_and(|value| value.starts_with("dpapi:"))
    {
        return Ok(Some(EntryState::NeedsReentry));
    }
    Ok(state)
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

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

struct Source {
    /// Journal id. Deliberately not the settings path: names ending in `_api_key` are treated as
    /// secrets by the settings document rules and would be re-protected.
    id: String,
    path: String,
    target: CredentialTarget,
}

fn sources(document: &Value) -> Vec<Source> {
    let mut found = vec![
        Source {
            id: "tavily".into(),
            path: "tavily_api_key".into(),
            target: CredentialTarget::builtin(BuiltinCredentialKind::Tavily),
        },
        Source {
            id: "provider:google".into(),
            // Older builds stored Google alongside custom providers. Prefer that legacy field
            // while it still contains a value; otherwise the dedicated built-in field owns it.
            path: if legacy_field(document, "providers.google.api_key")
                .is_some_and(|value| !value.is_empty())
            {
                "providers.google.api_key".into()
            } else {
                "google_api_key".into()
            },
            target: CredentialTarget::builtin(BuiltinCredentialKind::Google),
        },
    ];
    if let Some(providers) = document.get("providers").and_then(Value::as_object) {
        for id in providers.keys() {
            // Google is a built-in credential with its own canonical Settings field.
            // Never let the custom-provider migration duplicate or retire that target.
            if id.as_str() == "google" {
                continue;
            }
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

/// Runs (or resumes) the migration. Idempotent. Legacy ciphertext is never decrypted: an entry
/// without a Vault value is preserved and journaled `needs_reentry`; per-entry boundary failures
/// are counted in `failed`; a settings commit failure stops the run.
pub fn run_migration(
    store: &mut dyn MigrationDocument,
    vault: &dyn CredentialVault,
) -> Result<MigrationReport, MigrationError> {
    let mut report = MigrationReport::default();
    for source in sources(store.document()) {
        let state = journal_state(store.document(), &source.id)?;

        // A persisted retirement marker is a delete tombstone. Resume deletion first, otherwise
        // a crash could resurrect the credential on the next startup.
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

        if !legacy_field(store.document(), &source.path).is_some_and(|value| !value.is_empty()) {
            if state == Some(EntryState::Migrated) {
                report.already_migrated += 1;
            } else {
                report.not_configured += 1;
            }
            continue;
        }

        match vault.read(&source.target) {
            Ok(_lease) => {
                report.vault_authoritative_legacy_unreadable += 1;
            }
            Err(crate::credentials::CredentialVaultError::NotFound) => {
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
            }
            Err(_) => report.failed += 1,
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::{CredentialVaultError, SecretBytes, SecretLease};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::collections::HashMap;
    use std::sync::Mutex;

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

    fn doc(faults: &Faults) -> Doc {
        Doc { faults: faults.clone(), value: document(), commits: 0 }
    }

    #[test]
    fn unjournaled_legacy_google_alias_needs_reentry_and_any_journal_entry_wins() {
        let document = json!({
            "google_api_key": "",
            "providers": { "google": { "api_key": "dpapi:LEGACY-GOOGLE" } }
        });
        assert_eq!(
            credential_entry_state(&document, "google_api_key").expect("no journal yet"),
            Some(EntryState::NeedsReentry)
        );
        let target = CredentialTarget::builtin(BuiltinCredentialKind::Google);
        let journaled = with_journal(&document, "provider:google", &target, EntryState::Migrated);
        assert_eq!(
            credential_entry_state(&journaled, "google_api_key").expect("journal"),
            Some(EntryState::Migrated)
        );
        let empty = json!({ "providers": { "google": { "api_key": "" } } });
        assert_eq!(credential_entry_state(&empty, "google_api_key").expect("empty alias"), None);
    }

    #[test]
    fn legacy_google_dpapi_is_preserved_and_marked_for_reentry_using_builtin_target() {
        let faults = Faults::default();
        let mut document = json!({
            "google_api_key": "",
            "providers": {
                "google": { "api_key": "dpapi:LEGACY-GOOGLE" }
            }
        });
        let mut store = Doc { faults: faults.clone(), value: document.clone(), commits: 0 };
        let vault = vault(&faults);
        let report = run_migration(&mut store, &vault).expect("migrate legacy Google entry");

        assert_eq!(report.needs_reentry, 1);
        assert_eq!(legacy_field(&store.value, "providers.google.api_key"), Some("dpapi:LEGACY-GOOGLE"));
        assert_eq!(legacy_field(&store.value, "google_api_key"), Some(""));
        assert_eq!(
            credential_entry_state(&store.value, "google_api_key").expect("Google journal"),
            Some(EntryState::NeedsReentry)
        );
        assert!(vault.values.lock().expect("vault").is_empty(),
            "legacy DPAPI material is never decrypted or copied into the OS vault");
        document = store.value.clone();
        assert_eq!(credential_entry_state(&document, "providers.google.api_key").expect("legacy alias journal"),
            Some(EntryState::NeedsReentry));
    }

    #[test]
    fn builtin_google_retirement_tombstone_resumes_without_custom_provider_metadata() {
        let faults = Faults::default();
        let target = CredentialTarget::builtin(BuiltinCredentialKind::Google);
        let mut value = json!({ "google_api_key": "" });
        value = with_journal(&value, "provider:google", &target, EntryState::Retiring);
        let mut store = Doc { faults: faults.clone(), value, commits: 0 };
        let vault = vault(&faults);
        vault.values.lock().expect("vault").insert(target.as_str().to_owned(), b"retire-google".to_vec());

        let report = run_migration(&mut store, &vault).expect("resume Google retirement");
        assert_eq!(report.migrated, 1);
        assert_eq!(
            credential_entry_state(&store.value, "google_api_key").expect("Google journal"),
            Some(EntryState::Migrated)
        );
        assert_eq!(legacy_field(&store.value, "google_api_key"), Some(""));
        assert_eq!(vault.read(&target).unwrap_err(), CredentialVaultError::NotFound);
    }

    #[test]
    fn legacy_ciphertext_without_vault_value_is_preserved_and_marked_for_reentry_once() {
        let faults = Faults::default();
        let (mut d, v) = (doc(&faults), vault(&faults));
        let report = run_migration(&mut d, &v).unwrap();
        assert_eq!(report.needs_reentry, 2);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some("dpapi:AAAA"));
        assert_eq!(legacy_field(&d.value, "providers.acme.api_key"), Some("dpapi:BBBB"));
        assert_eq!(d.value[JOURNAL_KEY]["entries"]["tavily"]["state"], "needs_reentry");
        assert!(v.values.lock().unwrap().is_empty(), "legacy ciphertext is never decrypted");
        let commits = d.commits;
        run_migration(&mut d, &v).unwrap();
        assert_eq!(d.commits, commits, "second run is a no-op");
    }

    #[test]
    fn existing_vault_credential_is_authoritative_and_legacy_is_preserved() {
        let faults = Faults::default();
        let (mut d, v) = (doc(&faults), vault(&faults));
        let target = CredentialTarget::builtin(BuiltinCredentialKind::Tavily);
        v.values.lock().unwrap().insert(target.as_str().to_owned(), b"new-user-entered-value".to_vec());
        let report = run_migration(&mut d, &v).unwrap();
        assert_eq!(report.vault_authoritative_legacy_unreadable, 1);
        assert_eq!(report.needs_reentry, 1);
        assert_eq!(
            v.values.lock().unwrap().get(target.as_str()).map(Vec::as_slice),
            Some(&b"new-user-entered-value"[..])
        );
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some("dpapi:AAAA"));
    }

    #[test]
    fn retiring_tombstone_resumes_delete() {
        let faults = Faults::default();
        let (mut d, v) = (doc(&faults), vault(&faults));
        let target = CredentialTarget::builtin(BuiltinCredentialKind::Tavily);
        v.values.lock().unwrap().insert(target.as_str().to_owned(), b"vault-value-to-delete".to_vec());
        let pending = with_journal(&d.value, "tavily", &target, EntryState::Retiring);
        d.commit(pending).expect("persist delete tombstone");

        let report = run_migration(&mut d, &v).unwrap();
        assert_eq!(report.migrated, 1);
        assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some(""));
        assert_eq!(d.value[JOURNAL_KEY]["entries"]["tavily"]["state"], "migrated");
        assert_eq!(v.read(&target).unwrap_err(), CredentialVaultError::NotFound);
    }

    #[test]
    fn fault_at_every_boundary_never_loses_data_and_retry_converges() {
        let clean = Faults::default();
        let (mut d, v) = (doc(&clean), vault(&clean));
        run_migration(&mut d, &v).unwrap();
        let total = clean.calls.load(Ordering::SeqCst);
        assert!(total >= 4);
        for fail_at in 0..total {
            let faults = Faults::default();
            faults.fail(fail_at);
            let (mut d, v) = (doc(&faults), vault(&faults));
            let first = run_migration(&mut d, &v);
            assert!(first.is_err() || first.is_ok_and(|r| r.failed > 0));
            assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some("dpapi:AAAA"), "fail_at={fail_at}");
            assert_eq!(legacy_field(&d.value, "providers.acme.api_key"), Some("dpapi:BBBB"), "fail_at={fail_at}");
            faults.clear();
            let second = run_migration(&mut d, &v).unwrap();
            assert_eq!(second.failed, 0, "fail_at={fail_at}");
            assert_eq!(second.needs_reentry, 2);
            assert_eq!(legacy_field(&d.value, "tavily_api_key"), Some("dpapi:AAAA"));
            let commits = d.commits;
            run_migration(&mut d, &v).unwrap();
            assert_eq!(d.commits, commits);
        }
    }

    #[test]
    fn corrupt_journal_changes_nothing_and_unconfigured_is_skipped() {
        let faults = Faults::default();
        let v = vault(&faults);
        let mut d = doc(&faults);
        d.value[JOURNAL_KEY] = json!({"v": 99});
        assert_eq!(run_migration(&mut d, &v), Err(MigrationError::CorruptJournal));
        let mut empty = Doc { faults: faults.clone(), value: json!({"tavily_api_key": ""}), commits: 0 };
        let report = run_migration(&mut empty, &v).unwrap();
        assert_eq!(report.not_configured, 1);
        assert_eq!(empty.commits, 0);
    }

    #[test]
    fn invalid_provider_ids_are_left_untouched() {
        let faults = Faults::default();
        let v = vault(&faults);
        let mut d = Doc {
            faults: faults.clone(),
            value: json!({"providers": {"bad id": {"api_key": "dpapi:CCCC"}}}),
            commits: 0,
        };
        let report = run_migration(&mut d, &v).unwrap();
        assert_eq!(report.needs_reentry, 0);
        assert_eq!(d.commits, 0);
    }
}
