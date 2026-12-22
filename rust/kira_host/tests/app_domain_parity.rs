use kira_app::brain::{BrainDecision, UserNameLookupUnavailable, UserNameReader};
use kira_app::brain_runtime::BrainRuntimeService;
use kira_app::memory_emotion::{LegacyEmotionFiles, MemoryEmotionServices};
use kira_app::session::{IdentityError, SessionContext, SessionManager};
use kira_app::settings::{SecretStore, SettingsAuthorizer, SettingsError, SettingsOperation, SettingsSchema, SettingsService};
use kira_host::settings_runtime::{JsonFileSettingsRepository};
use kira_app::RuntimeBuilder;
use kira_app::skills::{SharedSkillService, SkillSettings};
use kira_core::kernel::{ConversationId, ManualClock, RequestId, SessionId};
use kira_core::CharacterId;
use kira_emotional_engine::{CharacterProfile, EmotionCheckpointStore, SelfAwarenessRuntime};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "kira-domain-parity-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn install_skill(service: &SharedSkillService, root: &Path, id: &str, body: &str) {
    let source = root.join(format!("source-{id}"));
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("manifest.json"),
        json!({
            "id": id,
            "name": format!("Skill {id}"),
            "version": "1.0",
            "description": "KRP-028 parity fixture"
        })
        .to_string(),
    )
    .unwrap();
    fs::write(source.join("SKILL.md"), body).unwrap();
    service.install(&source).unwrap();
}

#[test]
fn shared_skills_keep_character_enablement_and_prompt_content_isolated() {
    let temp = TempDir::new();
    let service = SharedSkillService::new(temp.path().join("shared-library")).unwrap();

    install_skill(
        &service,
        temp.path(),
        "shared-guide",
        "SHARED-GUIDANCE-MARKER: use the common guide.",
    );
    install_skill(
        &service,
        temp.path(),
        "ren-only",
        "REN-ONLY-MARKER: use this only for Ren.",
    );
    install_skill(
        &service,
        temp.path(),
        "mika-only",
        "MIKA-ONLY-MARKER: use this only for Mika.",
    );

    let mut settings = SkillSettings::default();
    service
        .set_enabled(&mut settings, "shared-guide", true, None)
        .unwrap();
    service
        .set_enabled(&mut settings, "ren-only", true, Some("ren"))
        .unwrap();
    service
        .set_enabled(&mut settings, "mika-only", true, Some("mika"))
        .unwrap();
    service
        .set_enabled(&mut settings, "shared-guide", false, Some("mika"))
        .unwrap();

    assert_eq!(
        service.enabled_for(&settings, "kira"),
        vec!["shared-guide"]
    );
    assert_eq!(
        service.enabled_for(&settings, "ren"),
        vec!["ren-only", "shared-guide"]
    );
    assert_eq!(
        service.enabled_for(&settings, "mika"),
        vec!["mika-only"]
    );

    let kira_prompt = service.prompt_for(&settings, "kira");
    let ren_prompt = service.prompt_for(&settings, "ren");
    let mika_prompt = service.prompt_for(&settings, "mika");

    assert!(kira_prompt.contains("SHARED-GUIDANCE-MARKER"));
    assert!(!kira_prompt.contains("REN-ONLY-MARKER"));
    assert!(!kira_prompt.contains("MIKA-ONLY-MARKER"));

    assert!(ren_prompt.contains("SHARED-GUIDANCE-MARKER"));
    assert!(ren_prompt.contains("REN-ONLY-MARKER"));
    assert!(!ren_prompt.contains("MIKA-ONLY-MARKER"));

    assert!(!mika_prompt.contains("SHARED-GUIDANCE-MARKER"));
    assert!(!mika_prompt.contains("REN-ONLY-MARKER"));
    assert!(mika_prompt.contains("MIKA-ONLY-MARKER"));

    // The installed library is shared; character policy never duplicates the files.
    assert_eq!(service.list_installed().len(), 3);
}

struct NoNameMemory;

impl UserNameReader for NoNameMemory {
    fn current_user_name(
        &self,
        _character_id: &CharacterId,
    ) -> Result<Option<String>, UserNameLookupUnavailable> {
        Ok(None)
    }
}

#[test]
fn session_authority_keeps_character_conversation_and_request_ownership_isolated() {
    let mut sessions = SessionManager::new();
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mika_id = CharacterId::new("mika").unwrap();
    sessions.register_character(kira_id.clone());
    sessions.register_character(ren_id.clone());
    sessions.register_character(mika_id.clone());

    let kira = sessions
        .open(&kira_id, SessionId::new("kira-session").unwrap())
        .unwrap();
    let ren = sessions
        .open(&ren_id, SessionId::new("ren-session").unwrap())
        .unwrap();
    let mika = sessions
        .open(&mika_id, SessionId::new("mika-session").unwrap())
        .unwrap();

    let conversation = ConversationId::new("kira-conversation").unwrap();
    let kira = sessions.bind_conversation(&kira, conversation.clone()).unwrap();
    assert!(sessions.owns_conversation(&kira, &conversation).is_ok());
    assert_eq!(
        sessions.owns_conversation(&ren, &conversation),
        Err(IdentityError::NotFound)
    );
    assert_eq!(
        sessions.owns_conversation(&mika, &conversation),
        Err(IdentityError::NotFound)
    );

    let spoofed = SessionContext {
        character: ren_id,
        session: kira.session.clone(),
        conversation: Some(conversation.clone()),
    };
    assert_eq!(sessions.authorize(&spoofed), Err(IdentityError::NotFound));
    assert_eq!(
        sessions.open(&kira_id, SessionId::new("kira-second").unwrap()),
        Err(IdentityError::CharacterBusy)
    );

    let request = RequestId::new("kira-request").unwrap();
    sessions.track_request(&kira, request.clone()).unwrap();
    assert_eq!(sessions.request_owner(&request), Some(&kira));
    sessions.focus(&mika.session).unwrap();
    assert_eq!(sessions.focused(), Some(&mika.session));
    // Presentation focus does not change the authenticated owner of the request.
    assert_eq!(sessions.request_owner(&request), Some(&kira));
}

#[test]
fn brain_runtime_review_reset_and_restart_are_character_scoped() {
    let temp = TempDir::new();
    let kira = CharacterId::new("kira").unwrap();
    let ren = CharacterId::new("ren").unwrap();
    let mika = CharacterId::new("mika").unwrap();
    let decision = BrainDecision::default();

    {
        let service = BrainRuntimeService::new(temp.path());
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        for character in [&kira, &ren, &mika] {
            let finding = handle
                .review_completed_turn(
                    character.clone(),
                    &decision,
                    "I created it.",
                    &[],
                    Some("task"),
                    false,
                    &NoNameMemory,
                    10_000.0,
                )
                .unwrap();
            assert!(finding.is_some());
            assert_eq!(
                handle.status(character.clone(), 10_001.0, &[]).unwrap().turn,
                1
            );
        }

        handle.reset(ren.clone(), 10_002.0).unwrap();
        assert_eq!(handle.status(kira.clone(), 10_003.0, &[]).unwrap().turn, 1);
        assert_eq!(handle.status(ren.clone(), 10_003.0, &[]).unwrap().turn, 0);
        assert_eq!(handle.status(mika.clone(), 10_003.0, &[]).unwrap().turn, 1);
        runtime.shutdown();
    }

    // A new Runtime instance proves that persisted per-character state survives restart.
    let service = BrainRuntimeService::new(temp.path());
    let handle = service.handle();
    let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
    runtime.start().unwrap();
    assert_eq!(handle.status(kira, 10_004.0, &[]).unwrap().turn, 1);
    assert_eq!(handle.status(ren, 10_004.0, &[]).unwrap().turn, 0);
    assert_eq!(handle.status(mika, 10_004.0, &[]).unwrap().turn, 1);
    runtime.shutdown();
}

#[test]
fn emotion_state_is_character_scoped_and_survives_runtime_restart() {
    let temp = TempDir::new();
    let clock = ManualClock::new(30_000);
    let profile = |id: &str, display_name: &str| CharacterProfile {
        id: CharacterId::new(id).unwrap(),
        display_name: display_name.to_owned(),
        identity_version: 1,
        baseline_traits: kira_emotional_engine::learning::DEFAULT_BASELINE
            .iter()
            .map(|(name, value)| ((*name).to_owned(), *value))
            .collect(),
    };
    let profiles = vec![
        profile("kira", "Kira"),
        profile("ren", "Ren"),
        profile("mika", "Mika"),
    ];

    let emotion_directory = temp.path().join("emotion");
    let checkpoint_store = Arc::new(
        kira_host::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
            emotion_directory.clone(),
        ),
    );
    let services = MemoryEmotionServices::new(
        checkpoint_store,
        emotion_directory.clone(),
        temp.path().join("memory"),
        profiles.clone(),
        Arc::new(clock.clone()),
    )
    .unwrap();
    let emotion = services.emotion.clone();
    let mut runtime = RuntimeBuilder::new()
        .register(services.emotion_service)
        .register(services.memory_service)
        .build()
        .unwrap();
    runtime.start().unwrap();

    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mika_id = CharacterId::new("mika").unwrap();
    let kira_baseline = emotion.view(&kira_id).unwrap();
    let ren_baseline = emotion.view(&ren_id).unwrap();
    let mika_baseline = emotion.view(&mika_id).unwrap();

    let signals = emotion
        .observe_user_message(&kira_id, "thank you for your help", "kira-only-feedback")
        .unwrap();
    assert!(!signals.is_empty());

    let kira_before = emotion.view(&kira_id).unwrap();
    let ren_before = emotion.view(&ren_id).unwrap();
    let mika_before = emotion.view(&mika_id).unwrap();
    assert_eq!(kira_before.display_name, "Kira");
    assert_eq!(ren_before.display_name, "Ren");
    assert_eq!(mika_before.display_name, "Mika");
    let closeness = |view: &kira_emotional_engine::SelfAwarenessView| {
        let state: serde_json::Value =
            serde_json::from_str(&view.emotional_state_json).unwrap();
        state["relationship"]["closeness"].as_f64().unwrap()
    };
    assert!(closeness(&kira_before) > closeness(&kira_baseline));
    assert_eq!(closeness(&ren_before), closeness(&ren_baseline));
    assert_eq!(closeness(&mika_before), closeness(&mika_baseline));
    let kira_closeness = closeness(&kira_before);
    let ren_closeness = closeness(&ren_before);
    let mika_closeness = closeness(&mika_before);

    runtime.shutdown();

    let restored_checkpoint_store = Arc::new(
        kira_host::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
            emotion_directory.clone(),
        ),
    );
    let restored = MemoryEmotionServices::new(
        restored_checkpoint_store,
        emotion_directory,
        temp.path().join("memory"),
        profiles,
        Arc::new(clock),
    )
    .unwrap();
    let restored_emotion = restored.emotion.clone();
    let mut restored_runtime = RuntimeBuilder::new()
        .register(restored.emotion_service)
        .register(restored.memory_service)
        .build()
        .unwrap();
    restored_runtime.start().unwrap();

    let kira_after = restored_emotion.view(&kira_id).unwrap();
    let ren_after = restored_emotion.view(&ren_id).unwrap();
    let mika_after = restored_emotion.view(&mika_id).unwrap();
    assert_eq!(closeness(&kira_after), kira_closeness);
    assert_eq!(closeness(&ren_after), ren_closeness);
    assert_eq!(closeness(&mika_after), mika_closeness);
    assert!(closeness(&kira_after) > closeness(&ren_after));
    restored_runtime.shutdown();
}

#[test]
fn legacy_emotion_sidecar_migrates_to_host_sqlite_and_survives_restart() {
    let temp = TempDir::new();
    let emotion_directory = temp.path().join("emotion");
    let memory_directory = temp.path().join("memory");
    let sidecar_directory = temp.path().join("legacy-sidecars");
    fs::create_dir_all(&sidecar_directory).unwrap();

    let profile = |id: &str, display_name: &str| CharacterProfile {
        id: CharacterId::new(id).unwrap(),
        display_name: display_name.to_owned(),
        identity_version: 1,
        baseline_traits: kira_emotional_engine::learning::DEFAULT_BASELINE
            .iter()
            .map(|(name, value)| ((*name).to_owned(), *value))
            .collect(),
    };
    let profiles = vec![
        profile("kira", "Kira"),
        profile("ren", "Ren"),
        profile("mika", "Mika"),
    ];
    let kira_id = CharacterId::new("kira").unwrap();

    let mut legacy_runtime = SelfAwarenessRuntime::new();
    legacy_runtime.register(profiles[0].clone(), 100.0).unwrap();
    assert!(legacy_runtime
        .observe_memory_event(
            &kira_id,
            "interaction",
            "Legacy memory survives the one-time migration",
            12.0,
            101.0,
            Some("down"),
            "legacy-memory-event",
        )
        .unwrap());
    let aggregate = legacy_runtime
        .aggregate_snapshot_json(&kira_id, 101.0)
        .unwrap();
    let sidecar_path = sidecar_directory.join("kira.emotion.json");
    fs::write(&sidecar_path, aggregate).unwrap();

    let mut legacy_sources = HashMap::new();
    legacy_sources.insert(
        kira_id.clone(),
        LegacyEmotionFiles::new(
            temp.path().join("missing-runtime.json"),
            temp.path().join("missing-mood.json"),
            sidecar_directory.clone(),
        ),
    );
    for id in ["ren", "mika"] {
        legacy_sources.insert(
            CharacterId::new(id).unwrap(),
            LegacyEmotionFiles::new(
                temp.path().join(format!("{id}-runtime.json")),
                temp.path().join(format!("{id}-mood.json")),
                sidecar_directory.clone(),
            ),
        );
    }

    let checkpoint_store = Arc::new(
        kira_host::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
            emotion_directory.clone(),
        ),
    );
    let services = MemoryEmotionServices::new_with_legacy_files(
        checkpoint_store.clone(),
        emotion_directory.clone(),
        memory_directory.clone(),
        profiles.clone(),
        legacy_sources,
        Arc::new(ManualClock::new(200)),
    )
    .unwrap();
    let emotion = services.emotion.clone();
    let mut runtime = RuntimeBuilder::new()
        .register(services.emotion_service)
        .register(services.memory_service)
        .build()
        .unwrap();
    runtime.start().unwrap();

    assert_eq!(emotion.view(&kira_id).unwrap().memory_count, 1);
    assert!(checkpoint_store.has_database(&kira_id));
    assert!(sidecar_path.is_file());

    runtime.shutdown();

    let restored_checkpoint_store = Arc::new(
        kira_host::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
            emotion_directory.clone(),
        ),
    );
    let restored = MemoryEmotionServices::new(
        restored_checkpoint_store,
        emotion_directory,
        memory_directory,
        profiles,
        Arc::new(ManualClock::new(300)),
    )
    .unwrap();
    let restored_emotion = restored.emotion.clone();
    let mut restored_runtime = RuntimeBuilder::new()
        .register(restored.emotion_service)
        .register(restored.memory_service)
        .build()
        .unwrap();
    restored_runtime.start().unwrap();

    let restored_view = restored_emotion.view(&kira_id).unwrap();
    assert_eq!(restored_view.memory_count, 1);
    assert!(sidecar_path.is_file());
    restored_runtime.shutdown();
}

struct TestSecretStore;

impl SecretStore for TestSecretStore {
    fn protect(&self, plaintext: &[u8]) -> Result<String, SettingsError> {
        let encoded = plaintext
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        Ok(format!("test-protected:{encoded}"))
    }

    fn is_configured(&self, protected: &str) -> bool {
        protected.starts_with("test-protected:")
    }

    fn with_secret<T>(
        &self,
        protected: &str,
        consume: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, SettingsError> {
        let encoded = protected
            .strip_prefix("test-protected:")
            .ok_or(SettingsError::SecretProtection)?;
        if encoded.len() % 2 != 0 {
            return Err(SettingsError::SecretProtection);
        }
        let mut bytes = Vec::with_capacity(encoded.len() / 2);
        for pair in encoded.as_bytes().chunks_exact(2) {
            let pair = std::str::from_utf8(pair).map_err(|_| SettingsError::SecretProtection)?;
            bytes.push(
                u8::from_str_radix(pair, 16).map_err(|_| SettingsError::SecretProtection)?,
            );
        }
        Ok(consume(&bytes))
    }
}

struct AllowSettingsMutations;

impl SettingsAuthorizer for AllowSettingsMutations {
    fn authorize(&self, _key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
        Ok(())
    }
}

fn open_test_settings(path: &Path) -> SettingsService<
    JsonFileSettingsRepository,
    TestSecretStore,
    AllowSettingsMutations,
> {
    let schema = SettingsSchema::current().unwrap();
    SettingsService::open(
        JsonFileSettingsRepository::new(path),
        TestSecretStore,
        AllowSettingsMutations,
        schema,
        None,
    )
    .unwrap()
}

#[test]
fn settings_character_scopes_import_export_and_secret_redaction_survive_restart() {
    let temp = TempDir::new();
    let path = temp.path().join("settings.json");
    let mut settings = open_test_settings(&path);

    settings
        .set("character_notes", json!("Kira private notes"), Some("kira"))
        .unwrap();
    settings
        .set("character_notes", json!("Ren private notes"), Some("ren"))
        .unwrap();
    settings
        .set_secret("provider_api_key", b"do-not-export-this-secret", Some("openrouter"))
        .unwrap();

    assert_eq!(
        settings.get("character_notes", Some("kira")).unwrap(),
        json!("Kira private notes")
    );
    assert_eq!(
        settings.get("character_notes", Some("ren")).unwrap(),
        json!("Ren private notes")
    );
    assert_eq!(
        settings.get("character_notes", Some("mika")).unwrap(),
        json!("")
    );
    assert_eq!(
        settings.get("providers.openrouter.api_key", None).unwrap(),
        json!({"configured": true})
    );

    let exported = settings.export();
    let export_text = exported.to_string();
    assert!(export_text.contains("Kira private notes"));
    assert!(export_text.contains("Ren private notes"));
    assert!(!export_text.contains("do-not-export-this-secret"));

    // Re-importing an identical export is a no-op diff; secrets must still stay configured.
    let imported = settings.import(&exported).unwrap();
    assert!(imported.imported_keys.is_empty());
    let mut fresh = open_test_settings(&temp.path().join("fresh-settings.json"));
    let fresh_import = fresh.import(&exported).unwrap();
    assert!(!fresh_import.imported_keys.is_empty());
    assert_eq!(
        settings.get("providers.openrouter.api_key", None).unwrap(),
        json!({"configured": true}),
        "import must retain the already configured secret"
    );
    drop(settings);

    let reopened = open_test_settings(&path);
    assert_eq!(
        reopened.get("character_notes", Some("kira")).unwrap(),
        json!("Kira private notes")
    );
    assert_eq!(
        reopened.get("character_notes", Some("ren")).unwrap(),
        json!("Ren private notes")
    );
    assert_eq!(
        reopened.get("character_notes", Some("mika")).unwrap(),
        json!("")
    );
    assert_eq!(
        reopened.get("providers.openrouter.api_key", None).unwrap(),
        json!({"configured": true})
    );
}
