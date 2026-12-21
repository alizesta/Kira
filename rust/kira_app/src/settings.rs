//! Settings schema, contracts, service and migration modules (BUG-032).
//! Concrete JSON-file and DPAPI adapters live in `kira_host::settings_runtime`.
use crate::credentials::{SecretBufferError, SecretBytes, SecretLease};
use kira_core::boundary::IntoEnvelope;
use kira_core::CharacterId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

mod contracts;
mod migration;
mod schema;
mod secret;
mod service;
mod validation;

pub use contracts::*;
use migration::*;
pub use schema::*;
use secret::*;
pub use service::*;
pub use validation::OrphanCredentialReport;
use validation::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::CredentialVault as _;
    use base64::Engine as _;
    use std::sync::atomic::Ordering;

    #[derive(Default)]
    struct MemoryRepository {
        settings: Option<Value>,
        revision: u64,
        fail_commits: Option<Arc<std::sync::atomic::AtomicBool>>,
    }

    impl SettingsRepository for MemoryRepository {
        fn load(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError> {
            Ok(self.settings.clone().map(|settings| SettingsSnapshot {
                settings,
                revision: self.revision,
            }))
        }

        fn commit(
            &mut self,
            expected_revision: u64,
            settings: &Value,
        ) -> Result<u64, SettingsError> {
            if expected_revision != self.revision {
                return Err(SettingsError::ConcurrentUpdate);
            }
            if self
                .fail_commits
                .as_ref()
                .is_some_and(|fail| fail.load(Ordering::SeqCst))
            {
                return Err(SettingsError::Persistence);
            }
            self.revision = self.revision.wrapping_add(1).max(1);
            self.settings = Some(settings.clone());
            Ok(self.revision)
        }

        fn preserve_corrupt(&mut self) -> Result<(), SettingsError> {
            self.settings = None;
            self.revision = 0;
            Ok(())
        }
    }

    struct TestSecrets;
    impl SecretStore for TestSecrets {
        fn protect(&self, plaintext: &[u8]) -> Result<String, SettingsError> {
            Ok(format!(
                "test:{}",
                base64::engine::general_purpose::STANDARD.encode(plaintext)
            ))
        }
        fn is_configured(&self, protected: &str) -> bool {
            self.with_secret(protected, |bytes| !bytes.is_empty())
                .unwrap_or(false)
        }
        fn with_secret<T>(
            &self,
            protected: &str,
            consume: impl FnOnce(&[u8]) -> T,
        ) -> Result<T, SettingsError> {
            let encoded = protected
                .strip_prefix("test:")
                .ok_or(SettingsError::SecretUnavailable)?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| SettingsError::SecretUnavailable)?;
            Ok(consume(&bytes))
        }
    }

    #[test]
    fn configured_secret_requires_successful_nonempty_decryption() {
        let store = TestSecrets;
        let protected = store.protect(b"secret-value").unwrap();
        assert!(store.is_configured(&protected));
        assert!(!store.is_configured("test:%%%"));
        assert!(!store.is_configured("test:"));
        assert!(!store.is_configured("plaintext-secret"));
    }

    struct AllowAll;
    impl SettingsAuthorizer for AllowAll {
        fn authorize(
            &self,
            _key: &str,
            _operation: SettingsOperation,
        ) -> Result<(), SettingsError> {
            Ok(())
        }
    }

    fn stored_secret_matches<R, A>(
        service: &SettingsService<R, TestSecrets, A>,
        key: &str,
        expected: &[u8],
    ) -> bool
    where
        R: SettingsRepository,
        A: SettingsAuthorizer,
    {
        let Some(stored) = read_path(&service.settings, key).and_then(Value::as_str) else {
            return false;
        };
        TestSecrets
            .with_secret(stored, |bytes| bytes == expected)
            .expect("test-only secret comparison")
    }

    struct DenyAll;
    impl SettingsAuthorizer for DenyAll {
        fn authorize(
            &self,
            _key: &str,
            _operation: SettingsOperation,
        ) -> Result<(), SettingsError> {
            Err(SettingsError::Unauthorized)
        }
    }

    #[derive(Default)]
    struct ChangeLog(std::sync::Mutex<Vec<SettingsChanged>>);
    impl SettingsChangeSink for ChangeLog {
        fn publish(&self, change: SettingsChanged) {
            if let Ok(mut events) = self.0.lock() {
                events.push(change);
            }
        }
    }

    fn spec(
        key: &str,
        value_type: SettingValueType,
        default: Value,
        scope: SettingScope,
        group: &str,
        sensitive: bool,
    ) -> SettingSpec {
        SettingSpec {
            key: key.into(),
            value_type,
            default,
            scope,
            minimum: None,
            maximum: None,
            choices: Vec::new(),
            label_key: format!("settings.{}.label", key.replace('.', "_")),
            help_key: format!("settings.{}.help", key.replace('.', "_")),
            group: group.into(),
            requires: Vec::new(),
            apply_mode: ApplyMode::Live,
            sensitive,
        }
    }

    struct DenyNamedKey(&'static str);
    impl SettingsAuthorizer for DenyNamedKey {
        fn authorize(&self, key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            if key == self.0 {
                Err(SettingsError::Unauthorized)
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn secret_canary_never_appears_in_settings_reads_exports_events_or_errors() {
        const CANARY: &[u8] = b"kira-secret-canary-7f3c2a";
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(events));
        service
            .set_secret("tavily_api_key", CANARY, None)
            .expect("store canary");

        let read = service
            .get("tavily_api_key", None)
            .expect("read presence only");
        assert_eq!(read, serde_json::json!({"configured": true}));
        let export = service.export();
        let events = log.0.lock().expect("event log").clone();
        let surfaces = [
            read.to_string(),
            export.to_string(),
            format!("{events:?}"),
            serde_json::to_string(&service.catalog()).expect("serialize settings catalog"),
        ];
        for surface in surfaces {
            assert!(!surface.contains(std::str::from_utf8(CANARY).unwrap()));
        }

        let mut denied = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            DenyAll,
            schema(),
            None,
        )
        .expect("denied service");
        let error = denied
            .set_secret("tavily_api_key", CANARY, None)
            .unwrap_err();
        assert_eq!(error, SettingsError::Unauthorized);
        assert!(!format!("{error:?}").contains(std::str::from_utf8(CANARY).unwrap()));
    }

    #[test]
    fn secret_state_distinguishes_not_configured_readable_and_unreadable() {
        let mut service = open_service(MemoryRepository::default(), None);
        assert_eq!(
            service.secret_state("tavily_api_key"),
            SecretState::NotConfigured
        );
        service
            .set_secret("tavily_api_key", b"canary-state-credential", None)
            .expect("store");
        assert_eq!(
            service.secret_state("tavily_api_key"),
            SecretState::Readable
        );
        // a ciphertext written under another Windows user is present but not decryptable here
        service.settings["tavily_api_key"] = Value::String("dpapi:AAAA".into());
        assert_eq!(
            service.secret_state("tavily_api_key"),
            SecretState::Unreadable
        );

        // A legacy ciphertext may decrypt but exceed the bounded request-lease contract.
        let oversized = vec![b'x'; crate::credentials::MAX_CREDENTIAL_BYTES + 1];
        let protected_oversized = TestSecrets
            .protect(&oversized)
            .expect("protect oversized legacy value");
        service.settings["tavily_api_key"] = Value::String(protected_oversized);
        assert_eq!(
            service.secret_state("tavily_api_key"),
            SecretState::Unreadable
        );
        assert_eq!(
            service
                .get("tavily_api_key", None)
                .expect("bounded secret status"),
            serde_json::json!({"configured": false})
        );

        service
            .set_secret("tavily_api_key", b"", None)
            .expect("clear");
        assert_eq!(
            service.secret_state("tavily_api_key"),
            SecretState::NotConfigured
        );
        assert_eq!(
            service.secret_state("no.such.key"),
            SecretState::NotConfigured
        );
    }

    #[derive(Default)]
    struct MapVault(
        std::sync::Mutex<BTreeMap<String, Vec<u8>>>,
        std::sync::atomic::AtomicBool,
    );
    impl crate::credentials::CredentialVault for MapVault {
        fn store(
            &self,
            target: &crate::credentials::CredentialTarget,
            secret: crate::credentials::SecretBytes,
        ) -> Result<(), crate::credentials::CredentialVaultError> {
            self.0
                .lock()
                .expect("vault")
                .insert(target.as_str().into(), secret.as_bytes().to_vec());
            Ok(())
        }
        fn read(
            &self,
            target: &crate::credentials::CredentialTarget,
        ) -> Result<crate::credentials::SecretLease, crate::credentials::CredentialVaultError>
        {
            let bytes = self
                .0
                .lock()
                .expect("vault")
                .get(target.as_str())
                .cloned()
                .ok_or(crate::credentials::CredentialVaultError::NotFound)?;
            crate::credentials::SecretLease::new(bytes)
                .map_err(|_| crate::credentials::CredentialVaultError::Unreadable)
        }
        fn remove(
            &self,
            target: &crate::credentials::CredentialTarget,
        ) -> Result<(), crate::credentials::CredentialVaultError> {
            if self.1.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(crate::credentials::CredentialVaultError::Unavailable);
            }
            self.0.lock().expect("vault").remove(target.as_str());
            Ok(())
        }
    }

    const FAST_BACKUP_COST: crate::secret_backup::KdfCost = crate::secret_backup::KdfCost {
        memory_kib: 19_456,
        passes: 2,
        lanes: 1,
    };
    const BACKUP_PASSPHRASE: &[u8] = b"a long backup passphrase";

    struct FailingStoreVault {
        inner: MapVault,
        failing_target: &'static str,
    }
    impl crate::credentials::CredentialVault for FailingStoreVault {
        fn store(
            &self,
            target: &crate::credentials::CredentialTarget,
            secret: crate::credentials::SecretBytes,
        ) -> Result<(), crate::credentials::CredentialVaultError> {
            if target.as_str() == self.failing_target {
                return Err(crate::credentials::CredentialVaultError::Unavailable);
            }
            self.inner.store(target, secret)
        }
        fn read(
            &self,
            target: &crate::credentials::CredentialTarget,
        ) -> Result<crate::credentials::SecretLease, crate::credentials::CredentialVaultError>
        {
            self.inner.read(target)
        }
        fn remove(
            &self,
            target: &crate::credentials::CredentialTarget,
        ) -> Result<(), crate::credentials::CredentialVaultError> {
            self.inner.remove(target)
        }
    }

    fn vault_bytes(vault: &MapVault, target: &str) -> Option<Vec<u8>> {
        vault.0.lock().expect("vault").get(target).cloned()
    }

    fn backup_source() -> (
        SettingsService<MemoryRepository, TestSecrets, AllowAll>,
        MapVault,
        Vec<u8>,
    ) {
        let mut source = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        source.register_provider("custom-live").unwrap();
        source
            .set_secret_with_vault(
                "provider_api_key",
                b"canary-provider-key",
                Some("custom-live"),
                &vault,
            )
            .unwrap();
        source
            .set_secret_with_vault(
                "tavily_api_key",
                "canary-tavily-\u{00e9}".as_bytes(),
                None,
                &vault,
            )
            .unwrap();
        let backup = source
            .export_secret_backup_with_cost(BACKUP_PASSPHRASE, &vault, FAST_BACKUP_COST)
            .expect("export");
        (source, vault, backup)
    }

    #[test]
    fn secret_backup_round_trips_into_a_fresh_vault_and_leaks_nothing() {
        let (_source, _vault, backup) = backup_source();
        let text = String::from_utf8(backup.clone()).unwrap();
        assert!(!text.contains("canary") && !text.contains("custom-live"));

        let mut target = open_service(MemoryRepository::default(), None);
        target.register_provider("custom-live").unwrap();
        let vault = MapVault::default();
        let before = target.revision();
        assert_eq!(
            target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &vault),
            Ok(2)
        );
        assert!(target.revision() > before);
        assert_eq!(
            vault_bytes(&vault, "kira:provider:custom-live").unwrap(),
            b"canary-provider-key"
        );
        assert_eq!(
            vault_bytes(&vault, "kira:tavily").unwrap(),
            "canary-tavily-\u{00e9}".as_bytes()
        );
        let document = serde_json::to_string(&target.settings).unwrap();
        assert!(
            !document.contains("canary"),
            "no plaintext in the Settings document"
        );
        assert!(
            !document.contains("backup passphrase"),
            "passphrase is never persisted"
        );
    }

    #[test]
    fn secret_backup_rejects_wrong_passphrase_and_tampering_without_touching_state() {
        let (_source, _vault, backup) = backup_source();
        let mut target = open_service(MemoryRepository::default(), None);
        target.register_provider("custom-live").unwrap();
        let vault = MapVault::default();
        let revision = target.revision();
        assert_eq!(
            target.import_secret_backup(&backup, b"wrong passphrase here", &vault),
            Err(SettingsError::BackupInvalid)
        );
        assert_eq!(
            target.import_secret_backup(&backup, b"short", &vault),
            Err(SettingsError::BackupPassphrase)
        );
        let mut tampered = backup.clone();
        let position = tampered.len() / 2;
        tampered[position] = if tampered[position] == b'A' {
            b'B'
        } else {
            b'A'
        };
        assert!(target
            .import_secret_backup(&tampered, BACKUP_PASSPHRASE, &vault)
            .is_err());
        assert!(vault.0.lock().unwrap().is_empty());
        assert_eq!(target.revision(), revision);
    }

    #[test]
    fn secret_backup_with_an_unknown_identity_commits_nothing() {
        let (_source, _vault, backup) = backup_source();
        let mut target = open_service(MemoryRepository::default(), None); // custom-live not registered
        let vault = MapVault::default();
        let revision = target.revision();
        assert_eq!(
            target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &vault),
            Err(SettingsError::BackupInvalid)
        );
        assert!(
            vault.0.lock().unwrap().is_empty(),
            "valid entries are not partially applied"
        );
        assert_eq!(target.revision(), revision);
    }

    #[test]
    fn secret_backup_vault_failure_rolls_back_every_entry() {
        let (_source, _vault, backup) = backup_source();
        let mut target = open_service(MemoryRepository::default(), None);
        target.register_provider("custom-live").unwrap();
        let vault = FailingStoreVault {
            inner: MapVault::default(),
            failing_target: "kira:provider:custom-live",
        };
        vault
            .inner
            .0
            .lock()
            .unwrap()
            .insert("kira:tavily".into(), b"pre-existing".to_vec());
        let revision = target.revision();
        let error = target
            .import_secret_backup(&backup, BACKUP_PASSPHRASE, &vault)
            .unwrap_err();
        assert_eq!(error, SettingsError::SecretVaultUnavailable);
        let state = vault.inner.0.lock().unwrap();
        assert_eq!(state.len(), 1, "new provider entry removed again");
        assert_eq!(
            state.get("kira:tavily").map(Vec::as_slice),
            Some(&b"pre-existing"[..])
        );
        assert_eq!(target.revision(), revision);
    }

    #[test]
    fn secret_backup_export_requires_something_to_export() {
        let service = open_service(MemoryRepository::default(), None);
        assert_eq!(
            service.export_secret_backup_with_cost(
                BACKUP_PASSPHRASE,
                &MapVault::default(),
                FAST_BACKUP_COST
            ),
            Err(SettingsError::BackupNothingToExport)
        );
    }

    #[test]
    fn secret_backup_errors_never_echo_secret_material() {
        for error in [
            SettingsError::BackupInvalid,
            SettingsError::BackupPassphrase,
            SettingsError::BackupNothingToExport,
        ] {
            let rendered = format!("{error} {error:?}");
            assert!(!rendered.contains("canary"));
            assert_eq!(IntoEnvelope::code(&error), "settings.invalid");
        }
    }

    #[test]
    fn builtin_google_credential_uses_the_vault_without_custom_provider_metadata() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        let result = service
            .set_secret_with_vault(
                "provider_api_key",
                b"google-canary-key",
                Some("google"),
                &vault,
            )
            .expect("store built-in Google credential");

        assert_eq!(result.key, "google_api_key");
        assert!(result.configured);
        assert!(
            read_path(&service.settings, "providers.google").is_none(),
            "the built-in provider must not be registered as a custom provider"
        );
        assert_eq!(service.settings["google_api_key"], "");
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "google_api_key")
                .expect("Google credential journal"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        let target = crate::credentials::CredentialTarget::for_settings_field("google_api_key")
            .expect("Google vault target");
        assert_eq!(
            vault
                .read(&target)
                .expect("Google credential read-back")
                .as_bytes(),
            b"google-canary-key"
        );
        assert!(!service.settings.to_string().contains("google-canary-key"));
        assert!(
            service.orphaned_provider_credentials().is_empty(),
            "the built-in Google credential is not an orphan without custom-provider metadata"
        );

        service
            .set_secret_with_vault("provider_api_key", b"", Some("google"), &vault)
            .expect("retire built-in Google credential");
        assert_eq!(
            vault.read(&target).unwrap_err(),
            crate::credentials::CredentialVaultError::NotFound
        );
        assert!(
            service.orphaned_provider_credentials().is_empty(),
            "the built-in Google target must never be classified as a custom-provider orphan"
        );
    }

    #[test]
    fn clearing_legacy_google_credential_retires_both_fields_and_never_requeues_it() {
        let mut service = open_service(MemoryRepository::default(), None);
        service.settings["providers"]["google"] = serde_json::json!({
            "api_key": "dpapi:legacy-google-key"
        });
        let vault = MapVault::default();

        let migration = service
            .migrate_legacy_secrets(&vault)
            .expect("mark legacy Google key");
        assert_eq!(migration.needs_reentry, 1);
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "google_api_key")
                .expect("Google journal"),
            Some(crate::secret_migration::EntryState::NeedsReentry)
        );

        let cleared = service
            .set_secret_with_vault("provider_api_key", b"", Some("google"), &vault)
            .expect("clear legacy Google key");
        assert!(!cleared.configured);
        assert_eq!(service.settings["google_api_key"], "");
        assert_eq!(service.settings["providers"]["google"]["api_key"], "");
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "google_api_key")
                .expect("completed Google journal"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        let target = crate::credentials::CredentialTarget::for_settings_field("google_api_key")
            .expect("Google target");
        assert_eq!(
            vault.read(&target).unwrap_err(),
            crate::credentials::CredentialVaultError::NotFound
        );

        let second_migration = service
            .migrate_legacy_secrets(&vault)
            .expect("idempotent migration");
        assert_eq!(second_migration.needs_reentry, 0);
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "google_api_key")
                .expect("Google journal remains complete"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
    }

    #[test]
    fn secret_backup_round_trips_google_slots_and_replaces_the_previous_keyset() {
        let source = open_service(MemoryRepository::default(), None);
        let source_vault = MapVault::default();
        let marker = crate::credentials::CredentialTarget::google_keyset_marker();
        let first = crate::credentials::CredentialTarget::google_key_slot(1).unwrap();
        let second = crate::credentials::CredentialTarget::google_key_slot(2).unwrap();
        source_vault
            .0
            .lock()
            .unwrap()
            .insert(marker.as_str().into(), b"KIRA_GOOGLE_KEYSET_V1".to_vec());
        source_vault
            .0
            .lock()
            .unwrap()
            .insert(first.as_str().into(), b"google-key-one".to_vec());
        // A leading # is the persisted disabled-key state and must survive export/import.
        source_vault
            .0
            .lock()
            .unwrap()
            .insert(second.as_str().into(), b"#google-key-two".to_vec());

        let backup = source
            .export_secret_backup_with_cost(BACKUP_PASSPHRASE, &source_vault, FAST_BACKUP_COST)
            .expect("export Google keyset");
        let opened = crate::secret_backup::open(&backup, BACKUP_PASSPHRASE)
            .expect("inspect encrypted entries");
        assert_eq!(
            opened
                .iter()
                .map(|entry| entry.field.as_str())
                .collect::<Vec<_>>(),
            vec!["google_api_key.slot.0001", "google_api_key.slot.0002"]
        );
        assert_eq!(opened[1].secret.as_slice(), b"#google-key-two");
        let encoded = String::from_utf8(backup.clone()).unwrap();
        assert!(!encoded.contains("google-key-one") && !encoded.contains("google-key-two"));
        assert!(!encoded.contains("google_api_key.slot"));

        let mut target = open_service(MemoryRepository::default(), None);
        let target_vault = MapVault::default();
        let old_marker = crate::credentials::CredentialTarget::google_keyset_marker();
        let old_first = crate::credentials::CredentialTarget::google_key_slot(1).unwrap();
        let old_second = crate::credentials::CredentialTarget::google_key_slot(2).unwrap();
        let stale_third = crate::credentials::CredentialTarget::google_key_slot(3).unwrap();
        let legacy = crate::credentials::CredentialTarget::builtin(
            crate::credentials::BuiltinCredentialKind::Google,
        );
        {
            let mut values = target_vault.0.lock().unwrap();
            values.insert(
                old_marker.as_str().into(),
                b"KIRA_GOOGLE_KEYSET_V1".to_vec(),
            );
            values.insert(old_first.as_str().into(), b"old-first".to_vec());
            values.insert(old_second.as_str().into(), b"old-second".to_vec());
            values.insert(stale_third.as_str().into(), b"stale-third".to_vec());
            values.insert(legacy.as_str().into(), b"stale-legacy".to_vec());
        }
        assert_eq!(
            target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &target_vault),
            Ok(2)
        );
        assert_eq!(
            vault_bytes(&target_vault, old_first.as_str()),
            Some(b"google-key-one".to_vec())
        );
        assert_eq!(
            vault_bytes(&target_vault, old_second.as_str()),
            Some(b"#google-key-two".to_vec())
        );
        assert_eq!(vault_bytes(&target_vault, stale_third.as_str()), None);
        assert_eq!(vault_bytes(&target_vault, legacy.as_str()), None);
        assert_eq!(
            vault_bytes(&target_vault, old_marker.as_str()),
            Some(b"KIRA_GOOGLE_KEYSET_V1".to_vec())
        );
        assert_eq!(
            crate::secret_migration::credential_entry_state(&target.settings, "google_api_key")
                .unwrap(),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        assert!(!target.settings.to_string().contains("google-key-one"));
        assert!(!target.settings.to_string().contains("google-key-two"));
    }

    #[test]
    fn secret_backup_imports_legacy_google_field_as_a_slot_keyset() {
        let legacy = crate::secret_backup::BackupEntry {
            field: "providers.google.api_key".into(),
            secret: zeroize::Zeroizing::new(b"legacy-google-one\n#legacy-google-two".to_vec()),
        };
        let backup = crate::secret_backup::seal(&[legacy], BACKUP_PASSPHRASE, FAST_BACKUP_COST)
            .expect("seal legacy version-1 Google entry");
        let mut target = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();

        assert_eq!(
            target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &vault),
            Ok(2)
        );
        let first = crate::credentials::CredentialTarget::google_key_slot(1).unwrap();
        let second = crate::credentials::CredentialTarget::google_key_slot(2).unwrap();
        let marker = crate::credentials::CredentialTarget::google_keyset_marker();
        assert_eq!(
            vault_bytes(&vault, first.as_str()),
            Some(b"legacy-google-one".to_vec())
        );
        assert_eq!(
            vault_bytes(&vault, second.as_str()),
            Some(b"#legacy-google-two".to_vec())
        );
        assert_eq!(
            vault_bytes(&vault, marker.as_str()),
            Some(b"KIRA_GOOGLE_KEYSET_V1".to_vec())
        );
        assert!(read_path(&target.settings, "providers.google").is_none());
    }

    #[test]
    fn secret_backup_google_slot_failure_rolls_back_the_entire_keyset() {
        let source = open_service(MemoryRepository::default(), None);
        let source_vault = MapVault::default();
        let marker = crate::credentials::CredentialTarget::google_keyset_marker();
        let first = crate::credentials::CredentialTarget::google_key_slot(1).unwrap();
        let second = crate::credentials::CredentialTarget::google_key_slot(2).unwrap();
        {
            let mut values = source_vault.0.lock().unwrap();
            values.insert(marker.as_str().into(), b"KIRA_GOOGLE_KEYSET_V1".to_vec());
            values.insert(first.as_str().into(), b"replacement-one".to_vec());
            values.insert(second.as_str().into(), b"replacement-two".to_vec());
        }
        let backup = source
            .export_secret_backup_with_cost(BACKUP_PASSPHRASE, &source_vault, FAST_BACKUP_COST)
            .expect("export replacement Google keys");

        let mut target = open_service(MemoryRepository::default(), None);
        let old_vault = MapVault::default();
        {
            let mut values = old_vault.0.lock().unwrap();
            values.insert(first.as_str().into(), b"previous-one".to_vec());
            values.insert(second.as_str().into(), b"previous-two".to_vec());
        }
        let failing = FailingStoreVault {
            inner: old_vault,
            failing_target: "kira:provider:google:keyset:v1",
        };
        let revision = target.revision();
        assert_eq!(
            target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &failing),
            Err(SettingsError::SecretVaultUnavailable)
        );
        assert_eq!(
            vault_bytes(&failing.inner, first.as_str()),
            Some(b"previous-one".to_vec())
        );
        assert_eq!(
            vault_bytes(&failing.inner, second.as_str()),
            Some(b"previous-two".to_vec())
        );
        assert_eq!(vault_bytes(&failing.inner, marker.as_str()), None);
        assert_eq!(target.revision(), revision);
    }

    #[test]
    fn vault_secret_writes_do_not_persist_new_ciphertext() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        let result = service
            .set_secret_with_vault("tavily_api_key", b"vault-owned-canary", None, &vault)
            .expect("write credential to OS vault");

        assert!(result.configured);
        assert_eq!(service.settings["tavily_api_key"], "");
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "tavily_api_key")
                .expect("journal state"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        let target = crate::credentials::CredentialTarget::for_settings_field("tavily_api_key")
            .expect("Tavily target");
        assert_eq!(
            vault.read(&target).expect("vault read").as_bytes(),
            b"vault-owned-canary"
        );
        assert!(
            !service.settings.to_string().contains("vault-owned-canary"),
            "new credential material must never enter settings.json"
        );
    }

    #[test]
    fn vault_secret_clear_uses_a_durable_retirement_tombstone() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        service
            .set_secret_with_vault("tavily_api_key", b"delete-me", None, &vault)
            .expect("store initial credential");

        vault.1.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service
                .set_secret_with_vault("tavily_api_key", b"", None, &vault)
                .err(),
            Some(SettingsError::SecretVaultUnavailable)
        );
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "tavily_api_key")
                .expect("retirement journal"),
            Some(crate::secret_migration::EntryState::Retiring)
        );
        assert_eq!(service.settings["tavily_api_key"], "");

        // Startup migration retries the idempotent delete and completes the tombstone.
        vault.1.store(false, std::sync::atomic::Ordering::SeqCst);
        let report = service
            .migrate_legacy_secrets(&vault)
            .expect("resume retirement");
        assert_eq!(report.migrated, 1);
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "tavily_api_key")
                .expect("completed journal"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        let target = crate::credentials::CredentialTarget::for_settings_field("tavily_api_key")
            .expect("Tavily target");
        assert_eq!(
            vault.read(&target).unwrap_err(),
            crate::credentials::CredentialVaultError::NotFound
        );
    }

    #[test]
    fn migrate_legacy_secrets_never_decrypts_and_preserves_legacy_for_reentry() {
        let fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(fail.clone()),
            ..MemoryRepository::default()
        };
        let mut service = open_service(repository, None);
        service.settings["tavily_api_key"] = Value::String("dpapi:AAAA".into());
        let vault = MapVault::default();

        fail.store(true, std::sync::atomic::Ordering::SeqCst);
        let before = service.settings.clone();
        assert_eq!(
            service.migrate_legacy_secrets(&vault).err(),
            Some(SettingsError::Persistence)
        );
        assert_eq!(
            service.settings, before,
            "failed commit leaves the document and legacy field intact"
        );

        fail.store(false, std::sync::atomic::Ordering::SeqCst);
        let report = service.migrate_legacy_secrets(&vault).expect("run");
        assert_eq!(report.needs_reentry, 1);
        assert_eq!(
            service.settings["tavily_api_key"], "dpapi:AAAA",
            "legacy data is never deleted"
        );
        assert_eq!(
            service.settings[crate::secret_migration::JOURNAL_KEY]["entries"]["tavily"]["state"],
            "needs_reentry"
        );
        assert!(vault.0.lock().expect("vault").is_empty());
        let repository = std::mem::take(&mut service.repository);
        let reopened = open_service(repository, None);
        assert_eq!(
            reopened.settings["tavily_api_key"], "dpapi:AAAA",
            "ciphertext survives reopen"
        );
    }

    #[test]
    fn set_many_rejects_a_late_authorization_without_partial_mutation_or_events() {
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            DenyNamedKey("temperature"),
            schema(),
            Some(events),
        )
        .expect("settings service should open");
        let revision = service.revision();
        let before_glow = service.get("enabled", None).expect("enabled");
        let mut values = BTreeMap::new();
        values.insert("enabled".to_owned(), serde_json::json!(false));
        values.insert("temperature".to_owned(), serde_json::json!(0.5));

        assert_eq!(
            service.set_many(&values, None).err(),
            Some(SettingsError::Unauthorized)
        );
        assert_eq!(service.revision(), revision);
        assert_eq!(
            service.get("enabled", None).expect("enabled unchanged"),
            before_glow
        );
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn set_many_persists_once_and_publishes_each_changed_key_at_one_revision() {
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(events));
        let mut values = BTreeMap::new();
        values.insert("enabled".to_owned(), serde_json::json!(false));
        values.insert("temperature".to_owned(), serde_json::json!(0.5));

        let revision_before = service.revision();
        let results = service.set_many(&values, None).expect("batch write");
        let committed_revision = revision_before + 1;
        assert_eq!(service.revision(), committed_revision);
        assert_eq!(results.len(), 2);
        assert!(results
            .iter()
            .all(|result| result.revision == committed_revision));
        let published = log.0.lock().expect("event log");
        assert_eq!(published.len(), 2);
        assert!(published
            .iter()
            .all(|event| event.generation == service.generation()));
    }

    #[test]
    fn set_many_persistence_failure_keeps_every_value_revision_and_event_unchanged() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(Arc::clone(&fail_commits)),
            ..MemoryRepository::default()
        };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        let revision = service.revision();
        let enabled_before = service.get("enabled", None).expect("enabled");
        let temperature_before = service.get("temperature", None).expect("temperature");
        let mut values = BTreeMap::new();
        values.insert("enabled".to_owned(), serde_json::json!(false));
        values.insert("temperature".to_owned(), serde_json::json!(0.5));

        fail_commits.store(true, Ordering::SeqCst);
        assert_eq!(
            service.set_many(&values, None).err(),
            Some(SettingsError::Persistence)
        );
        assert_eq!(
            service.get("enabled", None).expect("enabled unchanged"),
            enabled_before
        );
        assert_eq!(
            service
                .get("temperature", None)
                .expect("temperature unchanged"),
            temperature_before
        );
        assert_eq!(service.revision(), revision);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn sensitive_name_detection_checks_every_dotted_path_segment() {
        for key in [
            "credentials.provider.endpoint",
            "profile.private_key.metadata",
            "providers.custom.api_key",
            "auth.access_token.value",
        ] {
            assert!(
                is_sensitive_setting_name(key),
                "expected sensitive path: {key}"
            );
        }
        assert!(!is_sensitive_setting_name("providers.custom.endpoint"));
    }

    #[test]
    fn schema_rejects_version_and_default_projection_drift() {
        let base = schema();

        let mut mismatched_default = base.defaults.clone();
        mismatched_default["enabled"] = Value::Bool(false);
        assert_eq!(
            SettingsSchema::new(base.version, mismatched_default, base.specs.clone()).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut mismatched_version = base.defaults.clone();
        mismatched_version["settings_version"] = Value::from(base.version + 1);
        assert_eq!(
            SettingsSchema::new(base.version, mismatched_version, base.specs.clone()).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut malformed_character_root = base.defaults.clone();
        malformed_character_root["character_notes"] = Value::String("shared".into());
        assert_eq!(
            SettingsSchema::new(base.version, malformed_character_root, base.specs.clone()).err(),
            Some(SettingsError::InvalidSchema)
        );
    }

    #[test]
    fn schema_rejects_sensitive_settings_outside_global_empty_string_contract() {
        let base = schema();

        let mut character_secret_specs = base.specs.clone();
        character_secret_specs
            .iter_mut()
            .find(|spec| spec.key == "character_notes")
            .expect("character setting spec")
            .sensitive = true;
        assert_eq!(
            SettingsSchema::new(base.version, base.defaults.clone(), character_secret_specs,).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut non_string_defaults = base.defaults.clone();
        non_string_defaults["tavily_api_key"] = Value::Bool(false);
        let mut non_string_secret_specs = base.specs.clone();
        let secret = non_string_secret_specs
            .iter_mut()
            .find(|spec| spec.key == "tavily_api_key")
            .expect("secret setting spec");
        secret.value_type = SettingValueType::Boolean;
        secret.default = Value::Bool(false);
        assert_eq!(
            SettingsSchema::new(base.version, non_string_defaults, non_string_secret_specs).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut non_empty_defaults = base.defaults.clone();
        non_empty_defaults["tavily_api_key"] = Value::String("embedded-secret".into());
        let mut non_empty_secret_specs = base.specs.clone();
        non_empty_secret_specs
            .iter_mut()
            .find(|spec| spec.key == "tavily_api_key")
            .expect("secret setting spec")
            .default = Value::String("embedded-secret".into());
        assert_eq!(
            SettingsSchema::new(base.version, non_empty_defaults, non_empty_secret_specs).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut unmarked_secret_specs = base.specs.clone();
        unmarked_secret_specs
            .iter_mut()
            .find(|spec| spec.key == "tavily_api_key")
            .expect("secret setting spec")
            .sensitive = false;
        assert_eq!(
            SettingsSchema::new(base.version, base.defaults.clone(), unmarked_secret_specs).err(),
            Some(SettingsError::InvalidSchema)
        );
    }

    #[test]
    fn generated_schema_projection_matches_v13_sensitive_and_default_contracts() {
        let generated = include_str!("../settings_schema_v13.json");
        let schema = SettingsSchema::from_json(generated).expect("generated v13 schema");

        assert_eq!(schema.version(), CURRENT_SETTINGS_SCHEMA_VERSION);
        assert_eq!(
            read_path(&schema.defaults, "network_policy").and_then(Value::as_str),
            Some("cloud_permitted")
        );
        for key in [
            "tavily_api_key",
            "google_api_key",
            "providers.groq.api_key",
            "providers.cloudflare.api_key",
            "providers.mistral.api_key",
            "providers.openrouter.api_key",
        ] {
            let spec = schema
                .resolve(key)
                .unwrap_or_else(|| panic!("generated schema is missing {key}"));
            assert!(spec.sensitive, "generated schema must mark {key} sensitive");
            assert_eq!(
                spec.default,
                Value::String(String::new()),
                "secret default for {key} must be empty"
            );
        }
    }

    #[test]
    fn desktop_pointer_tolerance_is_a_live_bounded_global_setting() {
        let schema = SettingsSchema::current().expect("current settings schema");
        let spec = schema
            .resolve("desktop_pointer_tolerance_px")
            .expect("desktop takeover tolerance");
        assert_eq!(spec.value_type, SettingValueType::Integer);
        assert_eq!(spec.default, Value::from(8));
        assert_eq!(spec.scope, SettingScope::Global);
        assert_eq!(spec.minimum, Some(2.0));
        assert_eq!(spec.maximum, Some(32.0));
        assert_eq!(spec.apply_mode, ApplyMode::Live);
        assert!(spec.validate(&Value::from(2)).is_ok());
        assert!(spec.validate(&Value::from(32)).is_ok());
        assert!(spec.validate(&Value::from(1)).is_err());
        assert!(spec.validate(&Value::from(33)).is_err());
    }

    #[test]
    fn v12_settings_gain_the_default_takeover_tolerance_during_migration() {
        let schema = SettingsSchema::current().expect("current settings schema");
        let mut settings = serde_json::json!({
            "settings_version": 12,
            "desktop_vision_enabled": true,
            "custom_extension": {"preserve": true}
        });
        migrate_settings(&mut settings, 12, &schema, &mut Vec::new()).expect("v12 migration");
        merge_defaults(&mut settings, &schema.defaults);
        // migration always ends at the current version, not at the next one after 12
        assert_eq!(settings["settings_version"], CURRENT_SETTINGS_SCHEMA_VERSION);
        assert_eq!(settings["desktop_pointer_tolerance_px"], 8);
        assert_eq!(settings["desktop_vision_enabled"], true);
        assert_eq!(settings["custom_extension"]["preserve"], true);
    }

    #[test]
    fn v11_voice_profiles_merge_into_character_voice_without_losing_fields() {
        let mut settings = serde_json::json!({
            "settings_version": 11,
            "character_voice": {"ren": {"voice_id": "keep", "engine": "piper"}},
            "character_tts_profiles": {
                "ren": {"voice_id": "legacy", "rate": 5},
                "mika": {"voice_id": "mika-voice"}
            }
        });
        let schema =
            SettingsSchema::from_json(include_str!("../settings_schema_v13.json")).unwrap();
        let mut warnings = Vec::new();
        migrate_settings(&mut settings, 11, &schema, &mut warnings).unwrap();
        assert!(settings.get("character_tts_profiles").is_none());
        assert_eq!(settings["character_voice"]["ren"]["voice_id"], "keep");
        assert_eq!(settings["character_voice"]["ren"]["rate"], 5);
        assert_eq!(
            settings["character_voice"]["mika"]["voice_id"],
            "mika-voice"
        );
    }

    fn schema() -> SettingsSchema {
        let defaults = serde_json::json!({
            "settings_version": 13,
            "enabled": true,
            "temperature": 0.7,
            "character_notes": {},
            "tavily_api_key": "",
            "google_api_key": "",
            "providers": {
                "custom-demo": {"api_key": ""},
                "runtime-custom": {"endpoint": "https://provider.example"}
            },
            "network_policy": "local_only",
            "role_provider_allowlist": {"surface": ["ollama"]},
            "news_health_region": {"city": "", "country": "", "confirmed": false, "source": "", "confirmed_at": ""},
            "ui_high_contrast": false,
            "ui_reduce_transparency": false,
            "ui_reduce_motion": false,
            "ui_font_scale": 100,
            "ui_engine": "legacy"
        });
        let mut temperature = spec(
            "temperature",
            SettingValueType::Number,
            Value::from(0.7),
            SettingScope::Global,
            "assistant",
            false,
        );
        temperature.minimum = Some(0.0);
        temperature.maximum = Some(2.0);
        let mut font = spec(
            "ui_font_scale",
            SettingValueType::Integer,
            Value::from(100),
            SettingScope::Global,
            "appearance",
            false,
        );
        font.choices = vec![100.into(), 110.into(), 125.into(), 150.into()];
        SettingsSchema::new(
            13,
            defaults,
            vec![
                spec(
                    "enabled",
                    SettingValueType::Boolean,
                    true.into(),
                    SettingScope::Global,
                    "preferences",
                    false,
                ),
                temperature,
                spec(
                    "character_notes",
                    SettingValueType::String,
                    "".into(),
                    SettingScope::Character,
                    "characters",
                    false,
                ),
                spec(
                    "tavily_api_key",
                    SettingValueType::String,
                    "".into(),
                    SettingScope::Global,
                    "connections",
                    true,
                ),
                spec(
                    "google_api_key",
                    SettingValueType::String,
                    "".into(),
                    SettingScope::Global,
                    "connections",
                    true,
                ),
                spec(
                    "providers.custom-demo.api_key",
                    SettingValueType::String,
                    "".into(),
                    SettingScope::Global,
                    "connections",
                    true,
                ),
                spec(
                    "network_policy",
                    SettingValueType::String,
                    "local_only".into(),
                    SettingScope::Global,
                    "connections",
                    false,
                ),
                font,
            ],
        )
        .expect("valid test settings schema")
    }

    fn open_service(
        repository: MemoryRepository,
        events: Option<Arc<dyn SettingsChangeSink>>,
    ) -> SettingsService<MemoryRepository, TestSecrets, AllowAll> {
        SettingsService::open(repository, TestSecrets, AllowAll, schema(), events)
            .expect("test service should open")
    }

    #[test]
    fn legacy_provider_routing_snapshot_preserves_routes_without_exposing_credentials() {
        let service = open_service(
            MemoryRepository {
                settings: Some(serde_json::json!({
                    "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                    "providers": {
                        "custom-google": {
                            "base_url": "https://generativelanguage.googleapis.com/v1beta/openai",
                            "enabled": true,
                            "api_key": "test:bXVzdC1ub3QtbGVhaw==",
                            "private_metadata": "must-not-leak"
                        }
                    },
                    "routes": [{
                        "id": "custom-google-flash",
                        "provider": "custom-google",
                        "model": "gemini-flash-lite-latest",
                        "enabled": true,
                        "timeout": 18,
                        "cooldown": 45,
                        "api_key": "test:bXVzdC1ub3QtbGVhaw=="
                    }]
                })),
                revision: 1,
                ..MemoryRepository::default()
            },
            None,
        );
        let (providers, routes) = service.legacy_provider_routing_settings();
        assert_eq!(
            providers["custom-google"]["base_url"],
            "https://generativelanguage.googleapis.com/v1beta/openai"
        );
        assert_eq!(providers["custom-google"]["enabled"], true);
        assert!(providers["custom-google"].get("api_key").is_none());
        assert!(providers["custom-google"].get("private_metadata").is_none());
        assert_eq!(routes[0]["id"], "custom-google-flash");
        assert!(routes[0].get("api_key").is_none());
    }

    #[test]
    fn character_scope_rejects_whitespace_padded_ids_without_aliasing() {
        let mut service = open_service(MemoryRepository::default(), None);
        service
            .set(
                "character_notes",
                Value::String("Ren private note".into()),
                Some("ren"),
            )
            .expect("write exact Ren scope");

        assert_eq!(
            service.get("character_notes", Some(" ren ")).err(),
            Some(SettingsError::InvalidCharacter)
        );
        assert_eq!(
            service
                .set(
                    "character_notes",
                    Value::String("misrouted".into()),
                    Some("ren ")
                )
                .err(),
            Some(SettingsError::InvalidCharacter)
        );
        assert_eq!(
            service
                .reset(Some("character_notes"), None, Some(" ren"))
                .err(),
            Some(SettingsError::InvalidCharacter)
        );
        assert_eq!(
            service
                .get("character_notes", Some("ren"))
                .expect("Ren scope unchanged"),
            Value::String("Ren private note".into())
        );
    }

    #[test]
    fn typed_writes_enforce_types_ranges_and_explicit_character_scope() {
        let mut service = open_service(MemoryRepository::default(), None);
        assert!(matches!(
            service.set("enabled", Value::String("yes".into()), None),
            Err(SettingsError::InvalidValue { .. })
        ));
        assert!(matches!(
            service.set("temperature", Value::from(2.1), None),
            Err(SettingsError::InvalidValue { .. })
        ));
        assert_eq!(
            service
                .set("character_notes", Value::String("Kira only".into()), None)
                .err(),
            Some(SettingsError::InvalidCharacter)
        );
        service
            .set(
                "character_notes",
                Value::String("Kira only".into()),
                Some("kira"),
            )
            .expect("character-scoped write");
        assert_eq!(
            service.get("character_notes", Some("kira")).expect("read"),
            Value::String("Kira only".into())
        );
        assert_eq!(
            service
                .get("character_notes", Some("ren"))
                .expect("isolated read"),
            Value::String(String::new())
        );
    }

    #[test]
    fn legacy_plaintext_secrets_are_vaulted_during_open_and_empty_value_clears_them() {
        let repository = MemoryRepository {
            settings: Some(serde_json::json!({
                "settings_version": 11,
                "tavily_api_key": "legacy-secret"
            })),
            revision: 1,
            ..MemoryRepository::default()
        };
        let mut service = SettingsService::open(repository, TestSecrets, AllowAll, schema(), None)
            .expect("legacy settings should migrate");
        assert!(stored_secret_matches(
            &service,
            "tavily_api_key",
            b"legacy-secret"
        ));
        service
            .set_secret("tavily_api_key", b"", None)
            .expect("clear secret");
        assert_eq!(
            service.get("tavily_api_key", None).expect("secret status"),
            serde_json::json!({"configured": false})
        );
    }

    #[test]
    fn secrets_are_written_only_through_the_vault_and_exports_are_redacted() {
        let mut service = open_service(MemoryRepository::default(), None);
        assert_eq!(
            service
                .set("tavily_api_key", Value::String("plain".into()), None)
                .err(),
            Some(SettingsError::SecretRequiresDedicatedOperation)
        );
        service
            .set_secret("tavily_api_key", b"do-not-export", None)
            .expect("secret write");
        assert_eq!(
            service.get("tavily_api_key", None).expect("status"),
            serde_json::json!({"configured": true})
        );
        let exported = service.export().to_string();
        assert!(!exported.contains("do-not-export"));
        assert!(!exported.contains("test:"));
        assert!(!exported.contains("tavily_api_key"));
    }

    #[test]
    fn custom_provider_secret_requires_registered_provider_and_valid_identity() {
        let mut service = open_service(MemoryRepository::default(), None);
        assert_eq!(
            service
                .set_secret("provider_api_key", b"x", Some("../provider"))
                .err(),
            Some(SettingsError::InvalidProvider)
        );
        service
            .set_secret("provider_api_key", b"x", Some("custom-demo"))
            .expect("registered custom provider secret");
        assert_eq!(
            service
                .get("providers.custom-demo.api_key", None)
                .expect("status"),
            serde_json::json!({"configured": true})
        );
    }

    #[test]
    fn removing_custom_provider_retires_its_secret_and_is_idempotent() {
        let mut service = open_service(MemoryRepository::default(), None);
        service.register_provider("runtime-custom").unwrap();
        service
            .set_secret("provider_api_key", b"runtime-token", Some("runtime-custom"))
            .unwrap();
        assert!(stored_secret_matches(
            &service,
            "providers.runtime-custom.api_key",
            b"runtime-token"
        ));
        assert!(service.remove_provider("runtime-custom").unwrap());
        assert!(!service.remove_provider("runtime-custom").unwrap());
        assert_eq!(
            service.secret_state("providers.runtime-custom.api_key"),
            SecretState::NotConfigured
        );
        assert_eq!(
            service.remove_provider("../runtime-custom"),
            Err(SettingsError::InvalidProvider)
        );
    }

    #[test]
    fn runtime_registered_custom_provider_secret_is_available_without_static_schema_spec() {
        let mut service = open_service(MemoryRepository::default(), None);
        let key = "providers.runtime-custom.api_key";
        assert!(service.schema.resolve(key).is_none());

        service
            .set_secret("provider_api_key", b"runtime-token", Some("runtime-custom"))
            .expect("registered runtime provider secret");

        let secret_matches = stored_secret_matches(&service, key, b"runtime-token");
        assert!(secret_matches);
    }

    #[test]
    fn catalogue_never_returns_secret_defaults_and_search_is_bounded() {
        let schema = schema();
        let secret = schema
            .catalog()
            .into_iter()
            .find(|spec| spec.get("key").and_then(Value::as_str) == Some("tavily_api_key"))
            .expect("secret metadata");
        assert_eq!(secret.get("default"), Some(&Value::String(String::new())));
        assert!(schema.search("connection", 10).is_ok());
        assert_eq!(
            schema.search("", 0).err(),
            Some(SettingsError::InvalidSearchLimit)
        );
        let oversized_query = "پ".repeat((MAX_SEARCH_QUERY_BYTES / 2) + 1);
        assert_eq!(
            oversized_query.len(),
            MAX_SEARCH_QUERY_BYTES + 2,
            "the regression must exceed the byte limit, not merely the character count"
        );
        assert_eq!(
            schema.search(&oversized_query, 10).err(),
            Some(SettingsError::InvalidSearchQuery)
        );
    }

    #[test]
    fn every_legacy_schema_version_migrates_to_v13_without_losing_unknown_data() {
        for version in 0..CURRENT_SETTINGS_SCHEMA_VERSION {
            let mut settings = serde_json::json!({
                "settings_version": version,
                "custom_extension": {"preserve": true}
            });
            let mut warnings = Vec::new();
            migrate_settings(&mut settings, version, &schema(), &mut warnings)
                .expect("supported migration");
            assert_eq!(
                settings["settings_version"],
                CURRENT_SETTINGS_SCHEMA_VERSION
            );
            assert_eq!(settings["custom_extension"]["preserve"], true);
        }
        let mut future = serde_json::json!({"settings_version": 14});
        assert_eq!(
            migrate_settings(&mut future, 14, &schema(), &mut Vec::new()),
            Err(SettingsError::FutureSchema(14))
        );
    }

    #[test]
    fn migration_preserves_unknown_keys_and_applies_the_original_v7_policy_rule() {
        let schema = schema();
        let mut old = serde_json::json!({
            "settings_version": 6,
            "network_policy": "local_only",
            "role_provider_allowlist": {"surface": ["ollama"]},
            "custom_extension": {"kept": true},
            "route_notes": {"temporary": true}
        });
        let mut warnings = Vec::new();
        migrate_settings(&mut old, 6, &schema, &mut warnings).expect("migration");
        assert_eq!(old["network_policy"], "cloud_permitted");
        assert_eq!(old["custom_extension"]["kept"], true);
        assert_eq!(old["settings_version"], 13);
        assert!(old.get("route_notes").is_none());
    }

    #[test]
    fn customized_network_policy_does_not_get_overwritten_by_v7_migration() {
        let schema = schema();
        let mut old = serde_json::json!({
            "settings_version": 7,
            "network_policy": "local_only",
            "role_provider_allowlist": {"surface": ["ollama", "google"]}
        });
        let mut warnings = Vec::new();
        migrate_settings(&mut old, 7, &schema, &mut warnings).expect("migration");
        assert_eq!(old["network_policy"], "local_only");
        assert_eq!(old["role_provider_allowlist"]["surface"][1], "google");
    }

    #[test]
    fn corrupt_known_values_are_repaired_without_deleting_unknown_values() {
        let service = open_service(
            MemoryRepository {
                settings: Some(serde_json::json!({
                    "settings_version": 11,
                    "enabled": "invalid",
                    "custom_key": "preserve"
                })),
                revision: 1,
                ..MemoryRepository::default()
            },
            None,
        );
        assert_eq!(
            service.get("enabled", None).expect("default"),
            Value::Bool(true)
        );
        assert_eq!(service.export()["settings"]["custom_key"], "preserve");
        assert!(!service.warnings().is_empty());
    }

    #[test]
    fn malformed_object_parent_is_replaced_without_deleting_sibling_settings() {
        let schema = schema();
        let expected_providers = schema.defaults["providers"].clone();
        let service = open_service(
            MemoryRepository {
                settings: Some(serde_json::json!({
                    "settings_version": 11,
                    "providers": "malformed",
                    "custom_key": "preserve"
                })),
                revision: 1,
                ..MemoryRepository::default()
            },
            None,
        );

        assert_eq!(service.settings["providers"], expected_providers);
        assert_eq!(service.settings["custom_key"], "preserve");
        assert!(service.revision() > 1);
    }

    #[test]
    fn settings_event_sink_publishes_through_the_shared_runtime_event_hub() {
        let hub = Arc::new(crate::events::EventHub::new(4));
        let subscription = hub.subscribe();
        let sink: Arc<dyn SettingsChangeSink> = Arc::new(SettingsEventSink::new(Arc::clone(&hub)));
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        service
            .set("enabled", Value::Bool(false), None)
            .expect("commit");
        assert_eq!(
            subscription.drain(),
            [crate::events::Delivery::Event {
                seq: 1,
                event: SettingsChanged {
                    key: "enabled".into(),
                    character_id: None,
                    apply_mode: ApplyMode::Live,
                    generation: service.generation(),
                },
            }]
        );
    }

    #[test]
    fn settings_change_event_is_published_only_after_the_commit() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        service
            .set("enabled", Value::Bool(false), None)
            .expect("commit");
        let events = log.0.lock().expect("event lock");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].key, "enabled");
        assert_eq!(events[0].generation, service.generation());
    }

    #[test]
    fn reset_is_one_atomic_operation_and_never_resets_secrets() {
        let mut service = open_service(MemoryRepository::default(), None);
        service
            .set("enabled", Value::Bool(false), None)
            .expect("unrelated setting");
        service
            .set(
                "network_policy",
                Value::String("cloud_permitted".into()),
                None,
            )
            .expect("connection setting");
        service
            .set_secret("tavily_api_key", b"keep", None)
            .expect("secret");
        let revision_before_reset = service.revision();

        let result = service
            .reset(None, Some("connections"), None)
            .expect("reset");
        assert!(result.reset.contains(&"network_policy".to_owned()));
        assert!(!result.reset.contains(&"tavily_api_key".to_owned()));
        assert_eq!(result.revision, revision_before_reset + 1);
        assert_eq!(
            service.get("network_policy", None).expect("reset value"),
            Value::String("local_only".into())
        );
        assert_eq!(
            service.get("enabled", None).expect("unrelated setting"),
            Value::Bool(false)
        );
        assert_eq!(
            service.get("tavily_api_key", None).expect("secret status"),
            serde_json::json!({"configured": true})
        );
    }

    struct DenyAllSettingsAuthorizer;

    impl SettingsAuthorizer for DenyAllSettingsAuthorizer {
        fn authorize(
            &self,
            _key: &str,
            _operation: SettingsOperation,
        ) -> Result<(), SettingsError> {
            Err(SettingsError::Unauthorized)
        }
    }

    struct CountingDenySettingsAuthorizer(Arc<Mutex<usize>>);

    impl SettingsAuthorizer for CountingDenySettingsAuthorizer {
        fn authorize(
            &self,
            _key: &str,
            _operation: SettingsOperation,
        ) -> Result<(), SettingsError> {
            *self.0.lock().map_err(|_| SettingsError::LockPoisoned)? += 1;
            Err(SettingsError::Unauthorized)
        }
    }

    #[test]
    fn invalid_setting_write_is_rejected_before_authorization_is_consumed() {
        let calls = Arc::new(Mutex::new(0));
        let mut service = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            CountingDenySettingsAuthorizer(calls.clone()),
            schema(),
            None,
        )
        .expect("test service should open");

        assert!(service.set("temperature", Value::from(9.0), None).is_err());
        assert_eq!(*calls.lock().expect("authorization count"), 0);

        assert!(matches!(
            service.set("network_policy", Value::String("local_only".into()), None,),
            Err(SettingsError::Unauthorized)
        ));
        assert_eq!(*calls.lock().expect("authorization count"), 1);
    }

    #[test]
    fn resetting_an_already_default_protected_setting_does_not_consume_authorization() {
        let mut service = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            DenyAllSettingsAuthorizer,
            schema(),
            None,
        )
        .expect("test service should open");
        let revision = service.revision();

        let result = service
            .reset(Some("network_policy"), None, None)
            .expect("a no-op reset must not require a protected-setting grant");

        assert!(result.reset.is_empty());
        assert_eq!(service.revision(), revision);
        assert_eq!(
            service
                .get("network_policy", None)
                .expect("unchanged policy"),
            Value::String("local_only".into())
        );
    }

    #[test]
    fn setting_an_identical_value_is_a_noop() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        let current = service.get("enabled", None).expect("current value");
        let revision = service.revision();

        let result = service
            .set("enabled", current.clone(), None)
            .expect("identical set");

        assert_eq!(result.value, current);
        assert_eq!(result.revision, revision);
        assert_eq!(service.revision(), revision);
        assert!(log.0.lock().expect("event log").is_empty());

        let changed = Value::Bool(!current.as_bool().expect("boolean setting"));
        service.set("enabled", changed, None).expect("real change");
        assert_ne!(service.revision(), revision);
        assert_eq!(log.0.lock().expect("event log").len(), 1);
    }

    #[test]
    fn resetting_an_already_default_global_setting_is_a_noop() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        let revision = service.revision();

        let result = service
            .reset(Some("enabled"), None, None)
            .expect("reset already-default setting");

        assert!(result.reset.is_empty());
        assert_eq!(service.revision(), revision);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn resetting_missing_character_override_is_a_noop_for_other_characters() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        service
            .set(
                "character_notes",
                Value::String("Ren private note".into()),
                Some("ren"),
            )
            .expect("write Ren-scoped note");
        let revision = service.revision();
        let event_count = log.0.lock().expect("event log").len();

        let result = service
            .reset(Some("character_notes"), None, Some("kira"))
            .expect("reset Kira's absent override");

        assert!(result.reset.is_empty());
        assert_eq!(
            service
                .get("character_notes", Some("ren"))
                .expect("Ren note"),
            Value::String("Ren private note".into())
        );
        assert_eq!(
            service
                .get("character_notes", Some("kira"))
                .expect("Kira default"),
            Value::String(String::new())
        );
        assert_eq!(service.revision(), revision);
        assert_eq!(log.0.lock().expect("event log").len(), event_count);
    }

    #[test]
    fn failed_group_reset_keeps_all_settings_and_events_unchanged() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(Arc::clone(&fail_commits)),
            ..MemoryRepository::default()
        };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        service
            .set(
                "network_policy",
                Value::String("cloud_permitted".into()),
                None,
            )
            .expect("custom connection setting");
        service
            .set_secret("tavily_api_key", b"keep", None)
            .expect("configured secret");
        let revision_before = service.revision();
        let event_count_before = log.0.lock().expect("event log").len();

        fail_commits.store(true, Ordering::SeqCst);
        assert_eq!(
            service.reset(None, Some("connections"), None).err(),
            Some(SettingsError::Persistence)
        );

        assert_eq!(
            service
                .get("network_policy", None)
                .expect("unchanged setting"),
            Value::String("cloud_permitted".into())
        );
        assert_eq!(
            service
                .get("tavily_api_key", None)
                .expect("unchanged secret status"),
            serde_json::json!({"configured": true})
        );
        assert_eq!(service.revision(), revision_before);
        assert_eq!(log.0.lock().expect("event log").len(), event_count_before);
    }

    #[test]
    fn importing_the_current_export_is_idempotent() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        let revision = service.revision();
        let exported = service.export();

        let result = service.import(&exported).expect("import current export");

        assert!(result.imported_keys.is_empty());
        assert_eq!(result.revision, revision);
        assert_eq!(service.revision(), revision);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn failed_import_keeps_all_values_revision_and_events_unchanged() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(Arc::clone(&fail_commits)),
            ..MemoryRepository::default()
        };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        let mut document = service.export();
        document["settings"]["enabled"] = Value::Bool(false);
        document["settings"]["network_policy"] = Value::String("cloud_permitted".into());
        let revision_before = service.revision();
        let event_count_before = log.0.lock().expect("event log").len();

        fail_commits.store(true, Ordering::SeqCst);
        assert_eq!(
            service.import(&document).err(),
            Some(SettingsError::Persistence)
        );

        assert_eq!(
            service.get("enabled", None).expect("unchanged preference"),
            Value::Bool(true)
        );
        assert_eq!(
            service
                .get("network_policy", None)
                .expect("unchanged connection setting"),
            Value::String("local_only".into())
        );
        assert_eq!(service.revision(), revision_before);
        assert_eq!(log.0.lock().expect("event log").len(), event_count_before);
    }

    #[test]
    fn stale_repository_revision_is_rejected() {
        let mut repo = MemoryRepository::default();
        repo.commit(0, &serde_json::json!({"settings_version": 11}))
            .expect("first commit");
        assert_eq!(
            repo.commit(0, &serde_json::json!({"settings_version": 11}))
                .err(),
            Some(SettingsError::ConcurrentUpdate)
        );
    }

    #[test]
    fn denied_mutation_keeps_settings_revision_and_events_unchanged() {
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            DenyAll,
            schema(),
            Some(events),
        )
        .expect("settings service should open");
        let revision_before = service.revision();
        let event_count_before = log.0.lock().expect("event log").len();

        assert_eq!(
            service.set("enabled", Value::Bool(false), None).err(),
            Some(SettingsError::Unauthorized)
        );

        assert_eq!(
            service.get("enabled", None).expect("unchanged setting"),
            Value::Bool(true)
        );
        assert_eq!(
            service
                .set_secret("tavily_api_key", b"must-not-be-stored", None)
                .err(),
            Some(SettingsError::Unauthorized)
        );
        assert_eq!(
            service
                .get("tavily_api_key", None)
                .expect("unchanged secret status"),
            serde_json::json!({"configured": false})
        );
        assert_eq!(service.revision(), revision_before);
        assert_eq!(log.0.lock().expect("event log").len(), event_count_before);
    }

    #[test]
    fn failed_persistence_keeps_memory_revision_and_events_unchanged() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(Arc::clone(&fail_commits)),
            ..MemoryRepository::default()
        };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        let revision_before = service.revision();

        fail_commits.store(true, Ordering::SeqCst);
        assert_eq!(
            service.set("enabled", Value::Bool(false), None).err(),
            Some(SettingsError::Persistence)
        );
        assert_eq!(
            service.get("enabled", None).expect("original setting"),
            Value::Bool(true)
        );
        assert_eq!(
            service
                .set_secret("tavily_api_key", b"secret-must-not-commit", None)
                .err(),
            Some(SettingsError::Persistence)
        );
        assert_eq!(
            service
                .get("tavily_api_key", None)
                .expect("secret remains unconfigured"),
            serde_json::json!({"configured": false})
        );
        assert_eq!(service.revision(), revision_before);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn generation_counts_commits_ignores_noops_and_is_reserved_metadata() {
        let mut service = open_service(MemoryRepository::default(), None);
        let start = service.generation();
        let current = service.get("enabled", None).expect("value");
        service
            .set("enabled", current.clone(), None)
            .expect("identical");
        assert_eq!(service.generation(), start, "a no-op is not a commit");
        service
            .set(
                "enabled",
                Value::Bool(!current.as_bool().expect("bool")),
                None,
            )
            .expect("change");
        assert_eq!(service.generation(), start + 1);
        assert!(
            service.get("settings_generation", None).is_err(),
            "reserved metadata is not a setting"
        );
        assert!(!service.export().to_string().contains("settings_generation"));
    }

    #[test]
    fn import_cannot_reset_or_lower_the_generation() {
        let mut service = open_service(MemoryRepository::default(), None);
        let current = service.get("enabled", None).expect("value");
        service
            .set(
                "enabled",
                Value::Bool(!current.as_bool().expect("bool")),
                None,
            )
            .expect("first");
        service
            .set("enabled", current.clone(), None)
            .expect("second");
        let before = service.generation();
        let mut document = service.export();
        document["settings"]["enabled"] = Value::Bool(!current.as_bool().expect("bool"));
        document["settings"]["settings_generation"] = Value::from(0);
        service.import(&document).expect("import");
        assert_eq!(
            service.generation(),
            before + 1,
            "an import is one commit and never lowers the counter"
        );
    }

    #[test]
    fn failed_commit_keeps_the_generation_and_publishes_nothing() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(Arc::clone(&fail_commits)),
            ..MemoryRepository::default()
        };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        let generation = service.generation();
        let current = service.get("enabled", None).expect("value");
        fail_commits.store(true, Ordering::SeqCst);
        assert!(service
            .set(
                "enabled",
                Value::Bool(!current.as_bool().expect("bool")),
                None
            )
            .is_err());
        assert_eq!(service.generation(), generation);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn import_restores_existing_secrets_and_discards_credentials_from_file() {
        let mut service = open_service(MemoryRepository::default(), None);
        service
            .set_secret("tavily_api_key", b"keep-this-secret", None)
            .expect("secret");
        service
            .set_secret(
                "provider_api_key",
                b"keep-provider-secret",
                Some("custom-demo"),
            )
            .expect("provider secret");
        let mut document = service.export();
        document["settings"]["enabled"] = Value::Bool(false);
        document["settings"]["tavily_api_key"] = Value::String("attacker-secret".into());
        document["settings"]["providers"] = Value::String("malformed".into());
        let result = service.import(&document).expect("safe import");
        assert!(result.imported_keys.contains(&"enabled".to_owned()));
        assert_eq!(
            service.get("enabled", None).expect("setting"),
            Value::Bool(false)
        );
        assert!(stored_secret_matches(
            &service,
            "tavily_api_key",
            b"keep-this-secret"
        ));
        assert!(stored_secret_matches(
            &service,
            "providers.custom-demo.api_key",
            b"keep-provider-secret"
        ));
        assert!(!service.export().to_string().contains("attacker-secret"));
    }

    #[test]
    fn export_hides_and_import_cannot_replace_the_credential_migration_journal() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        service
            .set_secret_with_vault("tavily_api_key", b"vault-owned-secret", None, &vault)
            .expect("store Vault credential");
        let current_journal = service.settings[crate::secret_migration::JOURNAL_KEY].clone();

        let mut document = service.export();
        assert!(
            document["settings"]
                .get(crate::secret_migration::JOURNAL_KEY)
                .is_none(),
            "migration journal is internal runtime metadata"
        );
        document["settings"]["enabled"] = Value::Bool(false);
        document["settings"][crate::secret_migration::JOURNAL_KEY] = serde_json::json!({
            "version": 1,
            "entries": {
                "tavily": {
                    "target": "kira:tavily",
                    "state": "retiring"
                }
            }
        });

        service.import(&document).expect("safe import");
        assert_eq!(
            service.settings[crate::secret_migration::JOURNAL_KEY],
            current_journal,
            "untrusted import must not forge, remove or downgrade a credential tombstone"
        );
        assert_eq!(
            vault
                .read(
                    &crate::credentials::CredentialTarget::for_settings_field("tavily_api_key")
                        .expect("Tavily target")
                )
                .expect("Vault remains configured")
                .as_bytes(),
            b"vault-owned-secret"
        );
    }

    #[test]
    fn import_restores_array_secrets_by_stable_id_after_reordering() {
        let mut service = open_service(MemoryRepository::default(), None);
        let alpha_secret = TestSecrets
            .protect(b"alpha-secret")
            .expect("protect Alpha secret");
        let beta_secret = TestSecrets
            .protect(b"beta-secret")
            .expect("protect Beta secret");
        service.settings["connected_services"] = serde_json::json!([
            {"id": "alpha", "endpoint": "https://alpha.example", "api_key": alpha_secret},
            {"id": "beta", "endpoint": "https://beta.example", "api_key": beta_secret}
        ]);

        let mut document = service.export();
        let services = document["settings"]["connected_services"]
            .as_array_mut()
            .expect("exported service array");
        services.reverse();
        services[0]["api_key"] = Value::String("attacker-controlled-secret".into());

        service.import(&document).expect("reordered import");

        let services = service.settings["connected_services"]
            .as_array()
            .expect("imported service array");
        assert_eq!(services[0]["id"], "beta");
        assert_eq!(services[0]["api_key"], beta_secret);
        assert_eq!(services[1]["id"], "alpha");
        assert_eq!(services[1]["api_key"], alpha_secret);
        assert!(!service
            .settings
            .to_string()
            .contains("attacker-controlled-secret"));
    }

    #[test]
    fn import_rejects_reordered_secret_arrays_without_stable_identity() {
        let mut service = open_service(MemoryRepository::default(), None);
        let alpha_secret = TestSecrets
            .protect(b"alpha-secret")
            .expect("protect Alpha secret");
        let beta_secret = TestSecrets
            .protect(b"beta-secret")
            .expect("protect Beta secret");
        service.settings["opaque_services"] = serde_json::json!([
            {"endpoint": "https://alpha.example", "api_key": alpha_secret},
            {"endpoint": "https://beta.example", "api_key": beta_secret}
        ]);
        let before = service.settings.clone();

        let mut document = service.export();
        document["settings"]["opaque_services"]
            .as_array_mut()
            .expect("exported opaque service array")
            .reverse();

        assert_eq!(
            service.import(&document).err(),
            Some(SettingsError::InvalidImport)
        );
        assert_eq!(service.settings, before);
    }

    #[test]
    fn nested_legacy_credentials_are_protected_recursively() {
        let mut settings = serde_json::json!({
            "credentials": {
                "provider": {
                    "endpoint": "https://private-provider.example",
                    "password": "nested-password"
                },
                "tokens": ["first-token", "second-token"]
            }
        });

        assert!(
            protect_legacy_secrets(&mut settings, &schema(), &TestSecrets)
                .expect("nested legacy credentials should migrate")
        );

        for path in [
            "credentials.provider.endpoint",
            "credentials.provider.password",
        ] {
            let stored = read_path(&settings, path)
                .and_then(Value::as_str)
                .expect("protected nested string");
            assert!(stored.starts_with("test:"));
        }
        let stored_password = read_path(&settings, "credentials.provider.password")
            .and_then(Value::as_str)
            .expect("password");
        assert_eq!(
            TestSecrets
                .with_secret(stored_password, |bytes| bytes.to_vec())
                .expect("unprotect nested password"),
            b"nested-password"
        );
        assert!(!settings.to_string().contains("nested-password"));
        for index in 0..2 {
            let stored = settings["credentials"]["tokens"][index]
                .as_str()
                .expect("protected token");
            assert!(stored.starts_with("test:"));
        }
    }

    #[test]
    fn import_rejects_duplicate_ids_in_secret_arrays() {
        let mut service = open_service(MemoryRepository::default(), None);
        let alpha_secret = TestSecrets
            .protect(b"alpha-secret")
            .expect("protect Alpha secret");
        let beta_secret = TestSecrets
            .protect(b"beta-secret")
            .expect("protect Beta secret");
        service.settings["opaque_services"] = serde_json::json!([
            {"id": "alpha", "endpoint": "https://alpha.example", "api_key": alpha_secret},
            {"id": "beta", "endpoint": "https://beta.example", "api_key": beta_secret}
        ]);
        let before = service.settings.clone();

        let mut document = service.export();
        let services = document["settings"]["opaque_services"]
            .as_array_mut()
            .expect("exported services");
        services[1]["id"] = Value::String("alpha".into());

        assert_eq!(
            service.import(&document).err(),
            Some(SettingsError::InvalidImport)
        );
        assert_eq!(service.settings, before);
    }

    #[test]
    fn import_rejects_partially_identified_secret_arrays() {
        let mut service = open_service(MemoryRepository::default(), None);
        let alpha_secret = TestSecrets
            .protect(b"alpha-secret")
            .expect("protect Alpha secret");
        let beta_secret = TestSecrets
            .protect(b"beta-secret")
            .expect("protect Beta secret");
        service.settings["opaque_services"] = serde_json::json!([
            {"id": "alpha", "endpoint": "https://alpha.example", "api_key": alpha_secret},
            {"id": "beta", "endpoint": "https://beta.example", "api_key": beta_secret}
        ]);
        let before = service.settings.clone();

        let mut document = service.export();
        let services = document["settings"]["opaque_services"]
            .as_array_mut()
            .expect("exported services");
        services[1]
            .as_object_mut()
            .expect("second service")
            .remove("id");

        assert_eq!(
            service.import(&document).err(),
            Some(SettingsError::InvalidImport)
        );
        assert_eq!(service.settings, before);
    }

    #[test]
    fn runtime_only_and_nested_secret_fields_are_removed_from_exports() {
        let schema = schema();
        let mut document = serde_json::json!({
            "settings_version": 11,
            "api_registry": {"provider": "private"},
            "providers": {"custom-demo": {"api_key": "dpapi:abc", "model": "m"}},
            "character_initiative_history": {"kira": [1, 2]},
            "safe": true
        });
        redact_export(&mut document, "", &schema);
        assert!(document.get("api_registry").is_none());
        assert!(document.get("character_initiative_history").is_none());
        assert!(document["providers"]["custom-demo"]
            .get("api_key")
            .is_none());
        assert_eq!(document["providers"]["custom-demo"]["model"], "m");
        assert_eq!(document["safe"], true);
    }

    // ---- SEC-020: credential lifecycle failure matrix, retry, orphans ----

    fn provider_journal_state(
        service: &SettingsService<MemoryRepository, TestSecrets, AllowAll>,
        provider_id: &str,
    ) -> Option<crate::secret_migration::EntryState> {
        crate::secret_migration::credential_entry_state(
            &service.settings,
            &format!("providers.{provider_id}.api_key"),
        )
        .expect("journal")
    }

    fn provider_target(id: &str) -> crate::credentials::CredentialTarget {
        crate::credentials::CredentialTarget::provider(id).expect("provider target")
    }

    #[test]
    fn provider_removal_failure_matrix_keeps_metadata_and_converges_on_retry() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut service = open_service(
            MemoryRepository {
                fail_commits: Some(fail_commits.clone()),
                ..MemoryRepository::default()
            },
            None,
        );
        let vault = MapVault::default();
        service.register_provider("custom-demo").unwrap();
        service
            .set_secret_with_vault(
                "provider_api_key",
                b"canary-provider",
                Some("custom-demo"),
                &vault,
            )
            .unwrap();
        let metadata = |service: &SettingsService<MemoryRepository, TestSecrets, AllowAll>| {
            read_path(&service.settings, "providers.custom-demo").is_some_and(Value::is_object)
        };

        // 1. Tombstone commit fails: nothing changed, credential still in the vault.
        fail_commits.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service
                .retire_provider_credential("custom-demo", &vault)
                .err(),
            Some(SettingsError::Persistence)
        );
        fail_commits.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(metadata(&service));
        assert!(vault.read(&provider_target("custom-demo")).is_ok());

        // 2. Vault delete fails after the durable tombstone: metadata retained, finalize refuses.
        vault.1.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service
                .retire_provider_credential("custom-demo", &vault)
                .err(),
            Some(SettingsError::SecretVaultUnavailable)
        );
        assert!(metadata(&service));
        assert_eq!(
            provider_journal_state(&service, "custom-demo"),
            Some(crate::secret_migration::EntryState::Retiring)
        );
        assert!(service
            .finalize_provider_removal("custom-demo", &vault)
            .is_err());
        assert!(metadata(&service));

        // 3. Retry after the vault recovers: idempotent retire, then finalize commit failure.
        vault.1.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(service
            .retire_provider_credential("custom-demo", &vault)
            .unwrap());
        assert!(service
            .retire_provider_credential("custom-demo", &vault)
            .unwrap());
        assert!(vault.read(&provider_target("custom-demo")).is_err());
        fail_commits.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service
                .finalize_provider_removal("custom-demo", &vault)
                .err(),
            Some(SettingsError::Persistence)
        );
        fail_commits.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(metadata(&service));

        // 4. Final retry converges; the journal entry leaves with the metadata; repeats are no-ops.
        assert!(service
            .finalize_provider_removal("custom-demo", &vault)
            .unwrap());
        assert!(!metadata(&service));
        assert_eq!(provider_journal_state(&service, "custom-demo"), None);
        assert!(!service
            .finalize_provider_removal("custom-demo", &vault)
            .unwrap());
        assert!(!service
            .retire_provider_credential("custom-demo", &vault)
            .unwrap());
        assert!(service.orphaned_provider_credentials().is_empty());
        assert!(!service.settings.to_string().contains("canary-provider"));
    }

    #[test]
    fn failed_vault_write_leaves_the_previous_credential_and_settings_untouched() {
        struct DeadVault;
        impl crate::credentials::CredentialVault for DeadVault {
            fn store(
                &self,
                _: &crate::credentials::CredentialTarget,
                _: crate::credentials::SecretBytes,
            ) -> Result<(), crate::credentials::CredentialVaultError> {
                Err(crate::credentials::CredentialVaultError::Unavailable)
            }
            fn read(
                &self,
                _: &crate::credentials::CredentialTarget,
            ) -> Result<crate::credentials::SecretLease, crate::credentials::CredentialVaultError>
            {
                Err(crate::credentials::CredentialVaultError::Unavailable)
            }
            fn remove(
                &self,
                _: &crate::credentials::CredentialTarget,
            ) -> Result<(), crate::credentials::CredentialVaultError> {
                Err(crate::credentials::CredentialVaultError::Unavailable)
            }
        }
        let mut service = open_service(MemoryRepository::default(), None);
        let before = service.settings.clone();
        let generation = service.generation;
        assert_eq!(
            service
                .set_secret_with_vault("tavily_api_key", b"canary-new", None, &DeadVault)
                .err(),
            Some(SettingsError::SecretVaultUnavailable)
        );
        assert_eq!(service.settings, before);
        assert_eq!(service.generation, generation);
    }

    #[test]
    fn tavily_clear_is_idempotent_and_retryable_through_the_same_call() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        service
            .set_secret_with_vault("tavily_api_key", b"canary-tavily", None, &vault)
            .unwrap();
        vault.1.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(service
            .set_secret_with_vault("tavily_api_key", b"", None, &vault)
            .is_err());
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "tavily_api_key")
                .unwrap(),
            Some(crate::secret_migration::EntryState::Retiring)
        );
        vault.1.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(
            !service
                .set_secret_with_vault("tavily_api_key", b"", None, &vault)
                .unwrap()
                .configured
        );
        assert!(
            !service
                .set_secret_with_vault("tavily_api_key", b"", None, &vault)
                .unwrap()
                .configured
        );
        let target =
            crate::credentials::CredentialTarget::for_settings_field("tavily_api_key").unwrap();
        assert_eq!(
            vault.read(&target).unwrap_err(),
            crate::credentials::CredentialVaultError::NotFound
        );
        assert!(!service.settings.to_string().contains("canary-tavily"));
    }

    #[test]
    fn orphaned_provider_credentials_are_detected_and_removed_with_retry() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        service.register_provider("custom-live").unwrap();
        service
            .set_secret_with_vault("provider_api_key", b"keep-me", Some("custom-live"), &vault)
            .unwrap();
        service
            .set_secret_with_vault("tavily_api_key", b"keep-tavily", None, &vault)
            .unwrap();
        // A provider whose metadata vanished (restored/edited document) but whose vault entry stayed.
        service.register_provider("ghost").unwrap();
        service
            .set_secret_with_vault("provider_api_key", b"leftover", Some("ghost"), &vault)
            .unwrap();
        let mut next = service.settings.clone();
        remove_path(&mut next, "providers.ghost").unwrap();
        service.persist(next).unwrap();

        assert_eq!(
            service.orphaned_provider_credentials(),
            vec!["ghost".to_owned()]
        );
        vault.1.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service.reconcile_orphan_credentials(&vault),
            OrphanCredentialReport {
                removed: 0,
                failed: 1
            }
        );
        assert_eq!(
            service.orphaned_provider_credentials(),
            vec!["ghost".to_owned()]
        );
        vault.1.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service.reconcile_orphan_credentials(&vault),
            OrphanCredentialReport {
                removed: 1,
                failed: 0
            }
        );
        assert!(vault.read(&provider_target("ghost")).is_err());
        assert!(vault.read(&provider_target("custom-live")).is_ok());
        let tavily =
            crate::credentials::CredentialTarget::for_settings_field("tavily_api_key").unwrap();
        assert!(vault.read(&tavily).is_ok());
        assert!(service.orphaned_provider_credentials().is_empty());
        assert_eq!(
            service.reconcile_orphan_credentials(&vault),
            OrphanCredentialReport::default()
        );
    }
}

#[cfg(test)]
mod secret_normalization_tests {
    use super::{normalize_secret, SecretMaterial, SettingsError, MAX_SECRET_LEN};

    #[test]
    fn strips_bom_and_permitted_surrounding_ascii_whitespace() {
        assert_eq!(
            normalize_secret(b"\xef\xbb\xbf \tmy-secret \r\n").unwrap(),
            b"my-secret"
        );
    }

    #[test]
    fn rejects_invalid_utf8_and_embedded_control_characters() {
        assert!(matches!(
            normalize_secret(b"\xff"),
            Err(SettingsError::InvalidValue {
                reason: "encoding",
                ..
            })
        ));
        assert!(matches!(
            normalize_secret(b"secret\nvalue"),
            Err(SettingsError::InvalidValue {
                reason: "control_character",
                ..
            })
        ));
    }

    #[test]
    fn enforces_the_vault_limit_in_utf8_bytes() {
        let at_limit = "é".repeat(MAX_SECRET_LEN / 2);
        assert_eq!(
            normalize_secret(at_limit.as_bytes()).unwrap().len(),
            MAX_SECRET_LEN
        );

        let over_limit = format!("{at_limit}é");
        assert_eq!(
            normalize_secret(over_limit.as_bytes()),
            Err(SettingsError::SecretTooLong)
        );
    }

    #[test]
    fn secret_material_transfers_the_same_allocation_into_migration_bytes() {
        let material = SecretMaterial::new(b"migration-secret".to_vec());
        let allocation = material.bytes.as_ptr();
        let secret = material
            .into_secret_bytes()
            .expect("bounded migration bytes");
        assert_eq!(secret.as_bytes(), b"migration-secret");
        assert_eq!(
            secret.as_bytes().as_ptr(),
            allocation,
            "migration staging must not allocate or copy plaintext"
        );
    }

    #[test]
    fn secret_material_transfers_the_same_allocation_into_a_request_lease() {
        let material = SecretMaterial::new(b"request-scoped-secret".to_vec());
        let allocation = material.bytes.as_ptr();
        let lease = material.into_lease().expect("bounded request lease");
        assert_eq!(lease.as_bytes(), b"request-scoped-secret");
        assert_eq!(
            lease.as_bytes().as_ptr(),
            allocation,
            "moving into a request lease must not allocate or copy plaintext"
        );
    }

    #[test]
    fn secret_material_debug_is_redacted_and_clear_zeroizes() {
        let mut material = SecretMaterial::new(b"canary-secret".to_vec());
        assert!(!format!("{material:?}").contains("canary"));
        material.clear();
        // zeroize wipes the whole allocation and truncates the Vec: no readable bytes remain
        assert!(material.expose_to_provider().is_empty());
    }

    #[test]
    fn validation_errors_never_echo_secret_bytes() {
        let control =
            normalize_secret("canary\u{7}-secret".as_bytes()).expect_err("control character");
        let long = normalize_secret("canary".repeat(500).as_bytes()).expect_err("too long");
        for error in [control, long] {
            let shown = format!("{error} {error:?}");
            assert!(!shown.contains("canary"), "{shown}");
        }
    }

    #[test]
    fn multibyte_secret_is_limited_by_bytes_not_characters() {
        let two_byte = "é".repeat(1280); // 1280 chars, exactly 2560 bytes
        assert!(normalize_secret(two_byte.as_bytes()).is_ok());
        let over = "é".repeat(1281); // 1281 chars, 2562 bytes
        assert_eq!(
            normalize_secret(over.as_bytes()).err(),
            Some(SettingsError::SecretTooLong)
        );
    }
}

/// Largest accepted live `settings.json`; larger files fail closed instead of being read (BUG-093).
pub const SETTINGS_FILE_MAX_BYTES: u64 = 8 * 1024 * 1024;

/// Bounded read shared by every `settings.json` reader. `InvalidData` means "too large".
pub fn read_settings_file_bounded(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > SETTINGS_FILE_MAX_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "settings file too large",
        ));
    }
    let mut bytes = Vec::new();
    file.take(SETTINGS_FILE_MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > SETTINGS_FILE_MAX_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "settings file too large",
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod bounded_read_tests {
    use super::*;

    #[test]
    fn bounded_read_rejects_oversized_files_and_keeps_them() {
        let dir = std::env::temp_dir().join(format!("kira-bounded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("settings.json");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(SETTINGS_FILE_MAX_BYTES + 1).unwrap();
        let err = read_settings_file_bounded(&big).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(
            std::fs::metadata(&big).unwrap().len(),
            SETTINGS_FILE_MAX_BYTES + 1
        );
        let ok = dir.join("ok.json");
        std::fs::write(&ok, b"{}").unwrap();
        assert_eq!(read_settings_file_bounded(&ok).unwrap(), b"{}");
        assert_eq!(
            read_settings_file_bounded(&dir.join("none.json"))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::NotFound
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
