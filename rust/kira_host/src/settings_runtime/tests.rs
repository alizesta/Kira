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
    fn removing_google_keys_leaves_no_old_key_behind() {
        let state: Shared = Arc::new(Mutex::new(None));
        let commits = Arc::new(AtomicU64::new(0));
        let make = {
            let (state, commits) = (state.clone(), commits.clone());
            move || MemRepo { state: state.clone(), commits: commits.clone() }
        };
        let vault = Arc::new(FakeCredentialVault::default());
        let service = SettingsRuntimeService::with_adapters(make, FakeVault, AllowAll)
            .with_credential_vault(vault.clone());
        let handle = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new().register(service).build().expect("runtime");
        runtime.start().expect("start");
        let set = |names: &[&str]| {
            handle
                .update_google_key_leases(|keys| {
                    *keys = names.iter().map(|n| zeroize::Zeroizing::new(n.as_bytes().to_vec())).collect();
                    Ok(())
                })
                .expect("save keys");
        };
        set(&["one", "two", "three"]);
        set(&["one"]);
        let stored: Vec<Vec<u8>> = vault.values.lock().unwrap().values().cloned().collect();
        assert!(!stored.iter().any(|v| v == b"two" || v == b"three"));
        runtime.shutdown();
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
            ("character_notes", "AOne private note", Some("kira")),
            ("character_notes", "Ren private note", Some("ren")),
            ("character_notes", "Mika private note", Some("mika")),
            ("ui_lang", "fa", None),
        ];
        let readers = [
            ("kira", "AOne private note"),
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
