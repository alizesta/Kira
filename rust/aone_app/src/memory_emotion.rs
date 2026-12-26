//! Single-Runtime application adapters for the existing Rust-owned Memory and Emotion domains.
//!
//! The domain engines and their on-disk schemas remain separate. This module owns only
//! composition, lifecycle, explicit character scope and the handoff of committed observations.
//! Emotion, Memory, Observation, Backfill and Recovery details live in submodules (BUG-033).

#[cfg(test)]
use crate::memory_embedding::{MemoryEmbeddingContract, MemoryEmbeddingPort};
use crate::{
    crash_evidence::CrashEvidenceHandle,
    memory_embedding::{EmbeddingPurpose, MemoryEmbeddingBinding},
    RuntimeBuilder, Service,
};
use aone_core::{
    boundary::IntoEnvelope,
    kernel::{Clock, Deadline},
    CharacterId,
};
use aone_emotional_engine::{
    legacy_import, persistence as emotion_legacy_store, restore_stored_envelope, CharacterProfile,
    EmotionCheckpointStore, EmotionEvent, EmotionEventPayload, EmotionalEngine, EmotionalMemory,
    EventProvenance, FeedbackCategory, SelfAwarenessRuntime, SelfAwarenessView, UserSignal,
    UserTurn,
};
use kira_memory_engine::{
    ingest::{self, ModelIngestReport, ModelSource, ObservationFlags, ObservationReport},
    lifecycle::{self, HistoryMessage, MemoryItem, MemoryStats, SweepReport},
    prompt::{self, OlderMessage},
    retrieve::DEFAULT_TERM_DF_CAP,
    FactId, FactRecord, MemoryError, MemoryStore,
};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fmt,
    ops::Deref,
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Arc, Condvar, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Debug)]
pub enum MemoryEmotionError {
    InvalidConfiguration,
    InvalidInput,
    WorkerQueueFull,
    WorkerTimedOut,
    DuplicateCharacter,
    UnsupportedCharacter,
    UnknownCharacter,
    NotReady,
    AlreadyReady,
    LockPoisoned,
    Emotion(String),
    Memory(String),
    Persistence(String),
}

impl fmt::Display for MemoryEmotionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfiguration => f.write_str("character domain configuration is invalid"),
            Self::InvalidInput => f.write_str("character domain operation arguments are invalid"),
            Self::WorkerQueueFull => f.write_str("the bounded Memory work queue is full"),
            Self::WorkerTimedOut => {
                f.write_str("the Memory worker did not finish before its deadline")
            }
            Self::DuplicateCharacter => {
                f.write_str("character domain was registered more than once")
            }
            Self::UnsupportedCharacter => {
                f.write_str("the character is not supported by the current Memory store")
            }
            Self::UnknownCharacter => f.write_str("the character is not registered"),
            Self::NotReady => f.write_str("character domains are not ready"),
            Self::AlreadyReady => f.write_str("character domains have already been started"),
            Self::LockPoisoned => f.write_str("a character domain lock is unavailable"),
            Self::Emotion(_) => f.write_str("the Emotion domain operation failed"),
            Self::Memory(_) => f.write_str("the Memory domain operation failed"),
            Self::Persistence(_) => f.write_str("character domain recovery or persistence failed"),
        }
    }
}

impl std::error::Error for MemoryEmotionError {}

impl IntoEnvelope for MemoryEmotionError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidConfiguration | Self::DuplicateCharacter | Self::UnsupportedCharacter => {
                "character.configuration"
            }
            Self::InvalidInput => "request.invalid",
            Self::WorkerQueueFull => "memory.queue_full",
            Self::WorkerTimedOut => "memory.timeout",
            Self::UnknownCharacter => "character.not_found",
            Self::NotReady | Self::AlreadyReady => "character.not_ready",
            Self::LockPoisoned => "character.lock",
            Self::Emotion(_) => "emotion.operation",
            Self::Memory(_) => "memory.operation",
            Self::Persistence(_) => "character.persistence",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidConfiguration | Self::DuplicateCharacter | Self::UnsupportedCharacter => {
                "Character domain configuration is invalid."
            }
            Self::InvalidInput => "The character operation arguments are invalid.",
            Self::WorkerQueueFull => "Memory is busy; the operation was not queued.",
            Self::WorkerTimedOut => "Memory is busy; retry the operation.",
            Self::UnknownCharacter => "The requested character is unavailable.",
            Self::NotReady | Self::AlreadyReady => "Character domains are not ready.",
            Self::LockPoisoned => "A character domain is temporarily unavailable.",
            Self::Emotion(_) => "The Emotion operation could not be completed.",
            Self::Memory(_) => "The Memory operation could not be completed.",
            Self::Persistence(_) => "Character data could not be safely recovered or saved.",
        }
    }
}

impl From<MemoryError> for MemoryEmotionError {
    fn from(value: MemoryError) -> Self {
        Self::Memory(value.to_string())
    }
}

mod backfill;
mod emotion;
mod memory;
mod observation;
mod recovery;

pub use backfill::{BackfillMessage, BackfillReport};
use emotion::*;
pub use emotion::{EmotionHandle, EmotionService, LegacyEmotionFiles};
pub use memory::{MemoryHandle, MemoryService};
use observation::*;
#[cfg(test)]
use recovery::record_memory_worker_join;

pub struct MemoryEmotionServices {
    pub emotion_service: EmotionService,
    pub memory_service: MemoryService,
    pub emotion: EmotionHandle,
    pub memory: MemoryHandle,
}

impl MemoryEmotionServices {
    /// Resolve Emotion's baseline traits from the already-recovered Character Profiles owner.
    /// Runtime dependency ordering guarantees the profile handle is ready before Emotion recovery.
    pub fn with_emotion_profile_provider<F>(mut self, provider: F) -> Self
    where
        F: Fn(&[CharacterProfile]) -> Result<Vec<CharacterProfile>, String> + Send + Sync + 'static,
    {
        self.emotion_service.profile_provider = Some(Arc::new(provider));
        self
    }

    /// Attach the Runtime-owned Crash Evidence queue to the native Memory worker.
    /// Memory then declares its lifecycle dependency so its worker joins before evidence shutdown.
    pub fn with_crash_evidence(mut self, handle: CrashEvidenceHandle) -> Self {
        self.memory_service.crash_evidence = Some(handle);
        self
    }

    /// Build the two domain services that share one injected clock and explicit profile set.
    /// Register these service instances into exactly one application Runtime.
    /// Fresh-install constructor. Existing installations must supply explicit legacy file
    /// paths through `new_with_legacy_files`; this constructor is not a migration shortcut.
    pub fn new(
        checkpoint_store: Arc<dyn EmotionCheckpointStore>,
        emotion_directory: impl Into<PathBuf>,
        memory_data_directory: impl Into<PathBuf>,
        profiles: Vec<CharacterProfile>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, MemoryEmotionError> {
        Self::new_with_legacy_files(
            checkpoint_store,
            emotion_directory,
            memory_data_directory,
            profiles,
            HashMap::new(),
            clock,
        )
    }

    /// Construct the services with explicit previous-runtime input paths for each managed
    /// character. Callers must pass the same paths used by the former RustEmotionRuntime owner.
    pub fn new_with_legacy_files(
        checkpoint_store: Arc<dyn EmotionCheckpointStore>,
        emotion_directory: impl Into<PathBuf>,
        memory_data_directory: impl Into<PathBuf>,
        profiles: Vec<CharacterProfile>,
        legacy_files: HashMap<CharacterId, LegacyEmotionFiles>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, MemoryEmotionError> {
        Self::new_with_legacy_files_and_embedding(
            checkpoint_store,
            emotion_directory,
            memory_data_directory,
            profiles,
            legacy_files,
            None,
            clock,
        )
    }

    /// Construct both Rust owners with an optional, externally-configured embedding port.
    /// The binding contains only a model/index contract and provider interface; Settings and
    /// credentials stay in their own application owner.
    pub fn new_with_legacy_files_and_embedding(
        checkpoint_store: Arc<dyn EmotionCheckpointStore>,
        emotion_directory: impl Into<PathBuf>,
        memory_data_directory: impl Into<PathBuf>,
        profiles: Vec<CharacterProfile>,
        legacy_files: HashMap<CharacterId, LegacyEmotionFiles>,
        embedding: Option<MemoryEmbeddingBinding>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, MemoryEmotionError> {
        let bindings = match embedding {
            Some(binding) => profiles
                .iter()
                .map(|profile| (profile.id.clone(), binding.clone()))
                .collect(),
            None => HashMap::new(),
        };
        Self::new_with_legacy_files_and_embeddings(
            checkpoint_store,
            emotion_directory,
            memory_data_directory,
            profiles,
            legacy_files,
            bindings,
            clock,
        )
    }

    /// Build Memory with independent embedding settings/providers per registered character.
    /// The Settings owner is responsible for producing the validated bindings.
    pub fn new_with_legacy_files_and_embeddings(
        checkpoint_store: Arc<dyn EmotionCheckpointStore>,
        emotion_directory: impl Into<PathBuf>,
        memory_data_directory: impl Into<PathBuf>,
        profiles: Vec<CharacterProfile>,
        legacy_files: HashMap<CharacterId, LegacyEmotionFiles>,
        embeddings: HashMap<CharacterId, MemoryEmbeddingBinding>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, MemoryEmotionError> {
        if profiles.is_empty() {
            return Err(MemoryEmotionError::InvalidConfiguration);
        }
        let mut seen = HashSet::new();
        for profile in &profiles {
            profile
                .validate()
                .map_err(|_| MemoryEmotionError::InvalidConfiguration)?;
            if !matches!(profile.id.as_str(), "kira" | "ren" | "mika") {
                return Err(MemoryEmotionError::UnsupportedCharacter);
            }
            if !seen.insert(profile.id.clone()) {
                return Err(MemoryEmotionError::DuplicateCharacter);
            }
        }
        // An explicitly configured migration is all-or-nothing: every managed character
        // must have its previous runtime state, mood file and sidecar directory accounted for.
        // An empty map is reserved for verified fresh installs via `new`.
        if !legacy_files.is_empty()
            && (legacy_files.len() != seen.len()
                || seen.iter().any(|id| !legacy_files.contains_key(id)))
        {
            return Err(MemoryEmotionError::InvalidConfiguration);
        }
        if legacy_files.keys().any(|id| !seen.contains(id))
            || embeddings.keys().any(|id| !seen.contains(id))
        {
            return Err(MemoryEmotionError::InvalidConfiguration);
        }
        for files in legacy_files.values() {
            if files.runtime_state_path.as_os_str().is_empty()
                || files.legacy_mood_path.as_os_str().is_empty()
                || files.sidecar_directory.as_os_str().is_empty()
            {
                return Err(MemoryEmotionError::InvalidConfiguration);
            }
        }

        let emotion_service = EmotionService::new(
            emotion_directory.into(),
            checkpoint_store,
            profiles.clone(),
            legacy_files,
            clock.clone(),
        );
        let memory_service =
            MemoryService::new(memory_data_directory.into(), profiles, clock, embeddings);
        let emotion = emotion_service.handle();
        let memory = memory_service.handle();
        Ok(Self {
            emotion_service,
            memory_service,
            emotion,
            memory,
        })
    }

    /// Add both owners to the single application composition root. The returned handles are
    /// clones of the exact state registered in Runtime, not second engine instances.
    pub fn register_into(
        self,
        builder: RuntimeBuilder,
    ) -> (RuntimeBuilder, EmotionHandle, MemoryHandle) {
        let emotion = self.emotion;
        let memory = self.memory;
        let builder = builder
            .register(self.emotion_service)
            .register(self.memory_service);
        (builder, emotion, memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aone_core::kernel::ManualClock;
    use std::{
        collections::BTreeMap,
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn test_root(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        std::env::temp_dir().join(format!(
            "aone-app-domain-{name}-{}-{stamp}",
            std::process::id()
        ))
    }

    fn canonical_traits() -> BTreeMap<String, f64> {
        aone_emotional_engine::learning::DEFAULT_BASELINE
            .iter()
            .map(|(name, value)| ((*name).to_owned(), *value))
            .collect()
    }

    fn profiles() -> Vec<CharacterProfile> {
        ["kira", "ren", "mika"]
            .into_iter()
            .map(|name| CharacterProfile {
                id: CharacterId::new(name).unwrap(),
                display_name: name.to_owned(),
                identity_version: 1,
                baseline_traits: canonical_traits(),
            })
            .collect()
    }

    #[derive(Default)]
    struct TestEmotionCheckpointStore(Mutex<HashMap<CharacterId, (f64, String)>>);

    impl EmotionCheckpointStore for TestEmotionCheckpointStore {
        fn has_database(&self, character_id: &CharacterId) -> bool {
            self.0
                .lock()
                .map(|records| records.contains_key(character_id))
                .unwrap_or(false)
        }

        fn load_checkpoint(
            &self,
            character_id: &CharacterId,
        ) -> Result<Option<(f64, String)>, String> {
            self.0
                .lock()
                .map(|records| records.get(character_id).cloned())
                .map_err(|_| "test checkpoint lock poisoned".to_owned())
        }

        fn save_checkpoint(
            &self,
            character_id: &CharacterId,
            captured_at: f64,
            aggregate_json: &str,
        ) -> Result<(), String> {
            let mut records = self
                .0
                .lock()
                .map_err(|_| "test checkpoint lock poisoned".to_owned())?;
            if records
                .get(character_id)
                .is_some_and(|(previous, _)| *previous > captured_at)
            {
                return Err("refusing to overwrite a newer test checkpoint".to_owned());
            }
            records.insert(
                character_id.clone(),
                (captured_at, aggregate_json.to_owned()),
            );
            Ok(())
        }
    }

    fn test_checkpoint_store() -> Arc<dyn EmotionCheckpointStore> {
        Arc::new(TestEmotionCheckpointStore::default())
    }

    fn flags() -> ObservationFlags {
        ObservationFlags {
            local_date: "2026-12-08".to_owned(),
            local_hour: 12,
            assistant_style_ok: true,
        }
    }

    #[test]
    fn emotion_view_is_read_only_and_does_not_require_store_writes() {
        let root = test_root("emotion-view-read-only");
        fs::create_dir_all(&root).unwrap();
        let held = root.with_extension("held");
        let mut service = EmotionService::new(
            root.clone(),
            test_checkpoint_store(),
            profiles(),
            HashMap::new(),
            Arc::new(ManualClock::new(1_800_000_000)),
        );
        service.recover().unwrap();
        service.start().unwrap();

        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();

        // Make the configured store path unwritable without disturbing the live runtime.
        // A status projection must still succeed because it is a read-only in-memory snapshot.
        fs::rename(&root, &held).unwrap();
        fs::write(&root, b"not a directory").unwrap();
        assert!(handle.view(&kira).is_ok());

        fs::remove_file(&root).unwrap();
        fs::rename(&held, &root).unwrap();
        service.stop();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tool_evidence_and_user_confirmation_reach_the_checkpointed_self_model() {
        let root = test_root("self-model-evidence");
        fs::create_dir_all(&root).unwrap();
        let mut service = EmotionService::new(
            root.clone(),
            test_checkpoint_store(),
            profiles(),
            HashMap::new(),
            Arc::new(ManualClock::new(1_800_000_000)),
        );
        service.recover().unwrap();
        service.start().unwrap();
        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();

        let tools = r#"[{"status":"ok","tool":"desktop_snapshot","capability":"desktop_snapshot","confidence":0.9}]"#;
        let result = handle.observe_tool_evidence(&kira, tools, None).unwrap();
        assert!(result.contains("evidence"));
        // Invalid evidence is rejected whole and leaves the runtime usable.
        assert!(handle
            .observe_tool_evidence(&kira, "not json", None)
            .is_err());
        assert!(handle.view(&kira).is_ok());

        let confirmed = handle
            .record_user_confirmed_capability(&ren, "desktop_snapshot", "user:1", 0.9, None, false)
            .unwrap();
        assert!(confirmed.contains("\"verified\":true"));
        assert!(handle
            .record_user_confirmed_capability(&ren, "desktop_snapshot", " ", 0.9, None, false)
            .is_err());

        service.stop();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reflection_hint_needs_evidence_and_a_live_request() {
        let root = test_root("self-model-hint");
        fs::create_dir_all(&root).unwrap();
        let mut service = EmotionService::new(
            root.clone(),
            test_checkpoint_store(),
            profiles(),
            HashMap::new(),
            Arc::new(ManualClock::new(1_800_000_000)),
        );
        service.recover().unwrap();
        service.start().unwrap();
        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();
        let live = crate::cancel::CancelToken::new();

        assert!(!handle
            .publish_reflection_hint(&kira, "check dates", &live)
            .unwrap());
        let tools =
            r#"[{"status":"ok","tool":"calendar","capability":"calendar","confidence":0.9}]"#;
        handle.observe_tool_evidence(&kira, tools, None).unwrap();
        assert!(handle
            .view(&kira)
            .unwrap()
            .inferred_capabilities
            .contains(&"calendar".to_owned()));

        let cancelled = crate::cancel::CancelToken::new();
        let child = cancelled.child();
        cancelled.cancel();
        assert!(!handle
            .publish_reflection_hint(&kira, "check dates", &child)
            .unwrap());
        assert!(handle.view(&kira).unwrap().active_reflection.is_none());

        assert!(handle
            .publish_reflection_hint(&kira, "check dates", &live)
            .unwrap());
        assert_eq!(
            handle.view(&kira).unwrap().active_reflection.unwrap().text,
            "check dates"
        );
        // Cooldown: a second review right away does not replace the hint.
        assert!(!handle
            .publish_reflection_hint(&kira, "another", &live)
            .unwrap());
        assert_eq!(
            handle.view(&kira).unwrap().active_reflection.unwrap().text,
            "check dates"
        );

        service.stop();
        assert!(handle
            .publish_reflection_hint(&kira, "late", &live)
            .is_err());
        fs::remove_dir_all(root).unwrap();
    }

    // SELF-11: derived ids are deterministic, so a replayed turn must be a no-op.
    #[test]
    fn replaying_a_turn_with_the_same_event_id_does_not_duplicate_derived_events() {
        let root = test_root("emotion-event-replay");
        fs::create_dir_all(&root).unwrap();
        let mut service = EmotionService::new(
            root.clone(),
            test_checkpoint_store(),
            profiles(),
            HashMap::new(),
            Arc::new(ManualClock::new(1_800_000_000)),
        );
        service.recover().unwrap();
        service.start().unwrap();
        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();
        let text = "thank you so much, that was perfect and really helpful";

        assert!(!handle
            .observe_user_message(&kira, text, "turn-1")
            .unwrap()
            .is_empty());
        let memories = handle.memories_json(&kira).unwrap();
        let state = handle.view(&kira).unwrap();
        handle.observe_user_message(&kira, text, "turn-1").unwrap();
        assert_eq!(handle.memories_json(&kira).unwrap(), memories);
        assert_eq!(handle.view(&kira).unwrap(), state);

        service.stop();
        fs::remove_dir_all(root).unwrap();
    }

    struct ConstantEmbedding;

    impl MemoryEmbeddingPort for ConstantEmbedding {
        fn embed(
            &self,
            texts: &[String],
            _purpose: EmbeddingPurpose,
            deadline: &aone_core::kernel::Deadline,
            clock: &dyn aone_core::kernel::MonotonicClock,
        ) -> Result<Option<Vec<Vec<f32>>>, String> {
            if deadline.expired(clock) {
                return Ok(None);
            }
            Ok(Some(texts.iter().map(|_| vec![0.1, 0.3, 0.7]).collect()))
        }
    }

    struct MemoryExitEvidenceCollector {
        records: std::sync::Mutex<Vec<crate::crash_evidence::CrashEvidence>>,
    }

    impl crate::crash_evidence::CrashEvidenceSink for MemoryExitEvidenceCollector {
        fn record(&self, evidence: &crate::crash_evidence::CrashEvidence) -> Result<(), ()> {
            self.records.lock().map_err(|_| ())?.push(evidence.clone());
            Ok(())
        }
    }

    #[test]
    fn disconnected_memory_worker_join_records_typed_exit_before_runtime_shutdown() {
        use crate::{
            crash_evidence::{CrashEvidenceKind, CrashEvidenceRuntimeService, PanicPayloadKind},
            RuntimeBuilder,
        };

        let sink = Arc::new(MemoryExitEvidenceCollector {
            records: std::sync::Mutex::new(Vec::new()),
        });
        let crash_service = CrashEvidenceRuntimeService::new_without_panic_hook(4, sink.clone());
        let crash_handle = crash_service.handle();
        let mut runtime = RuntimeBuilder::new()
            .register(crash_service)
            .build()
            .expect("Runtime");
        runtime.start().expect("Runtime start");

        let root = test_root("memory-worker-exit");
        let services = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .expect("Memory and Emotion services")
        .with_crash_evidence(crash_handle.clone());
        assert_eq!(
            services.memory_service.depends_on(),
            &["crash_evidence"][..]
        );

        let simulated_panic: std::thread::Result<()> = Err(Box::new("private memory worker panic"));
        assert!(record_memory_worker_join(
            simulated_panic,
            Some(&crash_handle)
        ));

        runtime.shutdown();
        let records = sink.records.lock().expect("memory worker evidence");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].kind, CrashEvidenceKind::NativeWorkerExit);
        assert_eq!(records[0].worker_name.as_deref(), Some("memory_worker"));
        assert_eq!(records[0].payload_kind, PanicPayloadKind::None);
        assert_eq!(records[0].exit_code, Some(1));
    }

    struct CharacterProfilesReady;

    impl Service for CharacterProfilesReady {
        fn name(&self) -> &'static str {
            "character_profiles"
        }
        fn start(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn stop(&mut self) {}
    }

    #[test]
    fn emotion_profile_provider_runs_after_profile_service_and_preserves_character_baselines() {
        let root = test_root("emotion-profile-provider");
        let mut resolved = profiles();
        resolved[0]
            .baseline_traits
            .insert("warmth".to_owned(), 0.76);
        let provider_profiles = resolved.clone();
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap()
        .with_emotion_profile_provider(move |defaults| {
            assert_eq!(defaults.len(), provider_profiles.len());
            Ok(provider_profiles.clone())
        });
        let (builder, emotion, _) =
            domains.register_into(RuntimeBuilder::new().register(CharacterProfilesReady));
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        assert_eq!(
            emotion.baseline_traits(&kira).unwrap().get("warmth"),
            Some(&0.76)
        );
        runtime.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn emotion_operations_keep_signals_feedback_memories_and_snapshot_character_scoped() {
        let root = test_root("emotion-operations");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, emotion, _) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        let signal = "praise".to_owned();
        let accepted = emotion
            .process_model_signals(&kira, std::slice::from_ref(&signal), "model-event-1")
            .unwrap();
        assert_eq!(accepted, vec![UserSignal::Praise]);
        assert!(emotion
            .process_model_signals(&kira, std::slice::from_ref(&signal), "model-event-2")
            .unwrap()
            .is_empty());
        assert!(emotion
            .observe_feedback(
                &kira,
                FeedbackCategory::LikedSupport,
                0.9,
                "feedback-event-1",
            )
            .unwrap());
        assert!(emotion
            .observe_memory_event(
                &kira,
                "interaction",
                "The user values supportive conversations",
                12.0,
                Some("down"),
                "emotion-memory-1",
            )
            .unwrap());

        let memories = emotion.memories(&kira, 16).unwrap();
        assert_eq!(memories.len(), 1);
        assert!(emotion.memories(&ren, 16).unwrap().is_empty());

        let snapshot = emotion.snapshot_json(&kira).unwrap();
        emotion.restore_snapshot_json(&kira, &snapshot).unwrap();
        assert_eq!(emotion.view(&kira).unwrap().character_id, kira);
        assert_eq!(emotion.view(&ren).unwrap().character_id, ren);

        runtime.shutdown();
        assert!(emotion.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn emotion_runtime_locks_are_character_local() {
        let root = test_root("emotion-character-locks");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, emotion, _) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        let aone_first = emotion.runtime_for(&kira).unwrap();
        let aone_again = emotion.runtime_for(&kira).unwrap();
        let ren_lease = emotion.runtime_for(&ren).unwrap();

        assert!(Arc::ptr_eq(&aone_first.runtime, &aone_again.runtime));
        assert!(!Arc::ptr_eq(&aone_first.runtime, &ren_lease.runtime));
        let aone_guard = aone_first.runtime.lock().unwrap();
        assert!(ren_lease.runtime.try_lock().is_ok());
        drop(aone_guard);
        drop(aone_first);
        drop(aone_again);
        drop(ren_lease);

        runtime.shutdown();
        assert!(emotion.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn one_runtime_recovers_and_stops_both_character_domain_owners() {
        let root = test_root("lifecycle");
        let emotion_dir = root.join("emotion");
        let memory_dir = root.join("memory");
        let clock = Arc::new(ManualClock::new(1_800_000_000));
        let checkpoint_store = test_checkpoint_store();
        let domains = MemoryEmotionServices::new(
            checkpoint_store.clone(),
            emotion_dir.clone(),
            memory_dir.clone(),
            profiles(),
            clock.clone(),
        )
        .unwrap();
        let (builder, emotion, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        assert_eq!(runtime.start_order(), vec!["emotion", "memory"]);
        runtime.start().unwrap();
        assert!(emotion.is_ready().unwrap());
        assert!(memory.is_ready().unwrap());

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        emotion
            .observe_user_message(&kira, "I really appreciate your help", "turn-1:user")
            .unwrap();
        emotion
            .observe_user_message(&ren, "I am excited about this", "turn-2:user")
            .unwrap();

        let first = memory
            .observe_committed_message(
                &kira,
                "1001",
                "user",
                "I usually work at 8 AM and I enjoy playing guitar",
                &flags(),
            )
            .unwrap();
        let duplicate = memory
            .observe_committed_message(
                &kira,
                "1001",
                "user",
                "I usually work at 8 AM and I enjoy playing guitar",
                &flags(),
            )
            .unwrap();
        assert!(first.is_some());
        assert!(duplicate.is_none());
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);
        assert_eq!(memory.stats(&ren).unwrap().habits_messages, 0);

        runtime.shutdown();
        assert!(!emotion.is_ready().unwrap());
        assert!(!memory.is_ready().unwrap());
        assert!(emotion.last_error().unwrap().is_none());
        assert!(memory.last_error().unwrap().is_none());

        // Reopening reconstructs the same character-scoped owners from the existing stores.
        let domains = MemoryEmotionServices::new(
            checkpoint_store,
            &emotion_dir,
            &memory_dir,
            profiles(),
            clock,
        )
        .unwrap();
        let (builder, emotion, memory) = domains.register_into(RuntimeBuilder::new());
        let mut recovered = builder.build().unwrap();
        recovered.start().unwrap();
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);
        assert_eq!(memory.stats(&ren).unwrap().habits_messages, 0);
        let aone_view = emotion.view(&kira).unwrap();
        let ren_view = emotion.view(&ren).unwrap();
        assert_eq!(aone_view.character_id, kira);
        assert_eq!(ren_view.character_id, ren);
        recovered.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_embedding_provider_indexes_and_query_failure_falls_back_to_lexical() {
        let root = test_root("memory-embedding");
        let monotonic = Arc::new(ManualClock::new(1_800_000_000));
        let binding = MemoryEmbeddingBinding::new(
            MemoryEmbeddingContract::new("test/fixed-embedding", 1, 16, 1024).unwrap(),
            Arc::new(ConstantEmbedding),
            monotonic.clone(),
        );
        let wall = Arc::new(ManualClock::new(1_800_000_000));
        let domains = MemoryEmotionServices::new_with_legacy_files_and_embedding(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            HashMap::new(),
            Some(binding),
            wall,
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        memory
            .add_note(&kira, "My preferred instrument is a classical guitar", None)
            .unwrap();
        let deadline = Deadline::after(monotonic.as_ref(), std::time::Duration::from_secs(2));
        let index_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while memory.vector_count(&kira).unwrap() == 0 {
            assert!(
                std::time::Instant::now() < index_deadline,
                "MemoryService vector worker did not persist the pending embedding"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let hybrid = memory
            .retrieve_with_embedding(&kira, "preferred instrument guitar", 8, &deadline)
            .unwrap();
        assert!(!hybrid.is_empty());
        assert_eq!(memory.vector_count(&kira).unwrap(), 1);

        monotonic.advance(std::time::Duration::from_secs(3));
        let expired = Deadline::after(monotonic.as_ref(), std::time::Duration::ZERO);
        let lexical = memory
            .retrieve_with_embedding(&kira, "preferred instrument guitar", 8, &expired)
            .unwrap();
        assert!(!lexical.is_empty());

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_backfill_uses_monotonic_watermark_and_idempotent_message_transactions() {
        let root = test_root("memory-backfill");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let rows = vec![
            BackfillMessage {
                message_id: "1".to_owned(),
                role: "user".to_owned(),
                content: "I usually work at 8 AM and I enjoy playing guitar".to_owned(),
                timestamp: 1_799_999_900,
                flags: flags(),
            },
            BackfillMessage {
                message_id: "2".to_owned(),
                role: "assistant".to_owned(),
                content: "That sounds like a good routine.".to_owned(),
                timestamp: 1_799_999_950,
                flags: flags(),
            },
        ];
        let first = memory.backfill_history_batch(&kira, &rows, 500).unwrap();
        assert_eq!(first.processed, 2);
        assert_eq!(first.newly_observed, 2);
        assert_eq!(first.duplicates, 0);
        assert_eq!(first.last_message_id.as_deref(), Some("2"));
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);

        let replay = memory.backfill_history_batch(&kira, &rows, 500).unwrap();
        assert_eq!(replay.processed, 2);
        assert_eq!(replay.newly_observed, 0);
        assert_eq!(replay.duplicates, 2);
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);

        assert!(memory
            .backfill_history_batch(
                &kira,
                &[
                    BackfillMessage {
                        message_id: "4".to_owned(),
                        role: "user".to_owned(),
                        content: "More history".to_owned(),
                        timestamp: 1_799_999_960,
                        flags: flags(),
                    },
                    BackfillMessage {
                        message_id: "3".to_owned(),
                        role: "user".to_owned(),
                        content: "Out of order".to_owned(),
                        timestamp: 1_799_999_970,
                        flags: flags(),
                    },
                ],
                500,
            )
            .is_err());

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_writer_cursor_and_model_fact_batches_are_character_scoped_and_idempotent() {
        let root = test_root("memory-writer");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        assert_eq!(memory.writer_cursor(&kira).unwrap(), 0);
        memory.set_writer_cursor(&kira, 42).unwrap();
        assert_eq!(memory.writer_cursor(&kira).unwrap(), 42);
        assert_eq!(memory.writer_cursor(&ren).unwrap(), 0);

        let rejected = memory
            .ingest_model_facts(&kira, "batch-1", "{invalid json", &[])
            .unwrap()
            .unwrap();
        assert_eq!(rejected.rejected.len(), 1);
        assert!(memory
            .ingest_model_facts(&kira, "batch-1", "{invalid json", &[])
            .unwrap()
            .is_none());

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_worker_diagnostics_are_bounded() {
        let queue = MemoryWorkerQueue::default();
        queue.record_diagnostic("x".repeat(2_000));
        let diagnostics = queue.take_diagnostics();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].chars().count(), 512);
    }

    #[test]
    fn memory_observation_queue_flushes_in_order_and_replays_idempotently() {
        let root = test_root("memory-observation-queue");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        memory
            .enqueue_observation(
                &kira,
                "501",
                "user",
                "I usually work at 8 AM and I enjoy playing guitar",
                1_799_999_900,
                &flags(),
            )
            .unwrap();
        memory
            .enqueue_observation(
                &kira,
                "501",
                "user",
                "I usually work at 8 AM and I enjoy playing guitar",
                1_799_999_900,
                &flags(),
            )
            .unwrap();
        assert!(memory.flush_observations().unwrap().is_empty());
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);
        assert!(memory
            .list_items(&kira, false, 32)
            .unwrap()
            .iter()
            .any(|item| item.text.contains("guitar") && item.ts == 1_799_999_900));

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_queue_enforces_job_and_byte_budgets_and_can_abandon_pending_work() {
        let queue = MemoryWorkerQueue::default();
        for index in 0..MEMORY_WORK_QUEUE_CAPACITY {
            queue
                .push(MemoryWorkItem::Observe(MemoryObservation {
                    character_id: CharacterId::new("kira").unwrap(),
                    message_id: index.to_string(),
                    role: "user".to_owned(),
                    content: "x".to_owned(),
                    timestamp: 100,
                    flags: flags(),
                }))
                .unwrap();
        }
        assert!(matches!(
            queue.push(MemoryWorkItem::Observe(MemoryObservation {
                character_id: CharacterId::new("kira").unwrap(),
                message_id: "overflow".to_owned(),
                role: "user".to_owned(),
                content: "x".to_owned(),
                timestamp: 100,
                flags: flags(),
            })),
            Err(MemoryEmotionError::WorkerQueueFull)
        ));
        let (jobs, bytes) = queue.abandon_pending();
        assert_eq!(jobs, MEMORY_WORK_QUEUE_CAPACITY);
        assert!(bytes > 0);
        assert!(queue.next_job().is_none());
    }

    #[test]
    fn memory_queue_enforces_aggregate_byte_budget_for_history_pages() {
        let queue = MemoryWorkerQueue::default();
        let row_content = "x".repeat(MEMORY_MAX_OBSERVATION_BYTES);
        let rows = (1..=MEMORY_BACKFILL_BATCH_LIMIT)
            .map(|index| BackfillMessage {
                message_id: index.to_string(),
                role: "user".to_owned(),
                content: row_content.clone(),
                timestamp: 100,
                flags: flags(),
            })
            .collect::<Vec<_>>();
        let (reply_one, _receiver_one) = mpsc::sync_channel(1);
        let first = MemoryWorkItem::Backfill {
            character_id: CharacterId::new("kira").unwrap(),
            rows: rows.clone(),
            limit: MEMORY_BACKFILL_BATCH_LIMIT,
            reply: reply_one,
        };
        let first_bytes = first.estimated_bytes();
        assert!(first_bytes < MEMORY_WORK_QUEUE_BYTE_BUDGET);
        queue.push(first).unwrap();

        let (reply_two, _receiver_two) = mpsc::sync_channel(1);
        let second = MemoryWorkItem::Backfill {
            character_id: CharacterId::new("kira").unwrap(),
            rows,
            limit: MEMORY_BACKFILL_BATCH_LIMIT,
            reply: reply_two,
        };
        assert!(matches!(
            queue.push(second),
            Err(MemoryEmotionError::WorkerQueueFull)
        ));
        let (jobs, bytes) = queue.abandon_pending();
        assert_eq!(jobs, 1);
        assert_eq!(bytes, first_bytes);
    }

    #[test]
    fn memory_vector_queue_coalesces_character_requests_and_stops_cleanly() {
        let queue = MemoryWorkerQueue::default();
        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        queue.request_vector_index(kira.clone()).unwrap();
        queue.request_vector_index(kira.clone()).unwrap();
        queue.request_vector_index(ren.clone()).unwrap();
        assert_eq!(
            queue.state.lock().unwrap().pending_vector_characters.len(),
            2
        );
        queue.stop();
        assert!(queue.next_job().is_none());

        let root = test_root("memory-vector-queue");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();
        memory.request_vector_index(&kira).unwrap();
        memory.request_vector_index(&ren).unwrap();
        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        assert!(memory.request_vector_index(&kira).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_shutdown_drains_existing_store_leases_before_checkpoint() {
        let root = test_root("memory-drain");
        let mut service = MemoryService::new(
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
            HashMap::new(),
        );
        service.recover().unwrap();
        service.start().unwrap();

        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();
        let lease = handle.store_for(&kira).unwrap();
        let shutdown = std::thread::spawn(move || service.stop());

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let state = handle.state.lock().unwrap();
            if state.phase == DomainPhase::Stopped {
                assert_eq!(state.active_calls, 1);
                drop(state);
                break;
            }
            drop(state);
            assert!(
                std::time::Instant::now() < deadline,
                "Memory shutdown did not close admission"
            );
            std::thread::yield_now();
        }

        assert!(!shutdown.is_finished());
        drop(lease);
        shutdown.join().unwrap();
        assert!(handle.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_owner_preserves_scoped_crud_forget_and_history_watermark_operations() {
        let root = test_root("memory-use-cases");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        let note = memory
            .add_note(&kira, "My preferred instrument is an acoustic guitar", None)
            .unwrap();
        let aone_items = memory.list_items(&kira, false, 32).unwrap();
        assert!(aone_items.iter().any(|item| item.id == note.id.to_string()));
        assert!(memory.list_items(&ren, false, 32).unwrap().is_empty());

        assert!(memory
            .update_item(
                &kira,
                &note.id.to_string(),
                "My preferred instrument is a classical guitar"
            )
            .unwrap());
        assert!(memory
            .list_items(&kira, false, 32)
            .unwrap()
            .iter()
            .any(|item| item.id == note.id.to_string() && item.text.contains("classical guitar")));
        assert!(memory.delete_item(&kira, &note.id.to_string()).unwrap());
        assert!(!memory.delete_item(&kira, &note.id.to_string()).unwrap());

        memory.forget_conversation(&kira).unwrap();
        memory.forget_all(&kira, "500").unwrap();
        assert_eq!(memory.stats(&kira).unwrap().history_watermark, "500");
        assert_eq!(memory.stats(&kira).unwrap().active_facts, 0);
        assert_ne!(memory.stats(&ren).unwrap().history_watermark, "500");

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn runtime_never_reports_ready_when_emotion_recovery_finds_unimported_legacy_data() {
        let root = test_root("legacy");
        fs::create_dir_all(root.join("emotion")).unwrap();
        fs::write(
            root.join("emotion").join("kira.emotion.json"),
            r#"{"schema_version":5,"character_id":"kira","captured_at":100}"#,
        )
        .unwrap();

        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(200)),
        )
        .unwrap();
        let (builder, emotion, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        assert!(runtime.start().is_err());
        assert!(!emotion.is_ready().unwrap());
        assert!(!memory.is_ready().unwrap());
        runtime.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn legacy_python_runtime_files_are_imported_once_and_retained() {
        let root = test_root("legacy-runtime-import");
        let emotion_dir = root.join("emotion");
        let memory_dir = root.join("memory");
        let old_dir = root.join("old-python-state");
        let sidecar_dir = root.join("old-sidecars");
        fs::create_dir_all(&old_dir).unwrap();
        let runtime_state = old_dir.join("kira-runtime.json");
        let legacy_mood = old_dir.join("kira-mood.json");
        fs::write(&runtime_state, "{}").unwrap();
        fs::write(&legacy_mood, "{}").unwrap();

        let mut sources = HashMap::new();
        sources.insert(
            CharacterId::new("kira").unwrap(),
            LegacyEmotionFiles::new(&runtime_state, &legacy_mood, &sidecar_dir),
        );
        for name in ["ren", "mika"] {
            sources.insert(
                CharacterId::new(name).unwrap(),
                LegacyEmotionFiles::new(
                    old_dir.join(format!("{name}-runtime.json")),
                    old_dir.join(format!("{name}-mood.json")),
                    sidecar_dir.clone(),
                ),
            );
        }
        let clock = Arc::new(ManualClock::new(1_800_000_100));
        let checkpoint_store = test_checkpoint_store();
        let domains = MemoryEmotionServices::new_with_legacy_files(
            checkpoint_store.clone(),
            emotion_dir.clone(),
            memory_dir,
            profiles(),
            sources,
            clock.clone(),
        )
        .unwrap();
        let (builder, emotion, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        assert_eq!(emotion.view(&kira).unwrap().character_id, kira);
        assert!(checkpoint_store.has_database(&kira));
        assert!(runtime_state.is_file());
        assert!(legacy_mood.is_file());

        runtime.shutdown();
        assert!(emotion.last_error().unwrap().is_none());
        assert!(memory.last_error().unwrap().is_none());

        // The second open must use the new SQLite checkpoint, not re-import the retained source.
        let domains = MemoryEmotionServices::new(
            checkpoint_store,
            emotion_dir,
            root.join("memory"),
            profiles(),
            clock,
        )
        .unwrap();
        let (builder, emotion, _) = domains.register_into(RuntimeBuilder::new());
        let mut reopened = builder.build().unwrap();
        reopened.start().unwrap();
        assert_eq!(emotion.view(&kira).unwrap().character_id, kira);
        reopened.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn verified_legacy_emotion_sidecar_is_migrated_to_sqlite_before_ready() {
        let root = test_root("legacy-sidecar-import");
        let emotion_dir = root.join("emotion");
        let memory_dir = root.join("memory");
        let sidecar_dir = root.join("old-sidecars");
        fs::create_dir_all(&sidecar_dir).unwrap();

        let aone_profile = CharacterProfile {
            id: CharacterId::new("kira").unwrap(),
            display_name: "AOne".to_owned(),
            identity_version: 1,
            baseline_traits: canonical_traits(),
        };
        let mut old_runtime = SelfAwarenessRuntime::new();
        old_runtime.register(aone_profile.clone(), 100.0).unwrap();
        assert!(old_runtime
            .observe_memory_event(
                &aone_profile.id,
                "interaction",
                "Legacy memory survives the one-time migration",
                12.0,
                101.0,
                Some("down"),
                "legacy-memory-event",
            )
            .unwrap());
        let aggregate = old_runtime
            .aggregate_snapshot_json(&aone_profile.id, 101.0)
            .unwrap();
        let sidecar_path = sidecar_dir.join("kira.emotion.json");
        fs::write(&sidecar_path, aggregate).unwrap();

        let mut sources = HashMap::new();
        sources.insert(
            aone_profile.id.clone(),
            LegacyEmotionFiles::new(
                root.join("missing-runtime.json"),
                root.join("missing-mood.json"),
                &sidecar_dir,
            ),
        );
        for name in ["ren", "mika"] {
            sources.insert(
                CharacterId::new(name).unwrap(),
                LegacyEmotionFiles::new(
                    root.join(format!("{name}-runtime.json")),
                    root.join(format!("{name}-mood.json")),
                    sidecar_dir.clone(),
                ),
            );
        }
        let checkpoint_store = test_checkpoint_store();
        let domains = MemoryEmotionServices::new_with_legacy_files(
            checkpoint_store.clone(),
            emotion_dir.clone(),
            memory_dir,
            profiles(),
            sources,
            Arc::new(ManualClock::new(200)),
        )
        .unwrap();
        let (builder, emotion, _) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let view = emotion.view(&aone_profile.id).unwrap();
        assert_eq!(view.character_id, aone_profile.id);
        assert_eq!(view.memory_count, 1);
        assert!(checkpoint_store.has_database(&aone_profile.id));
        assert!(sidecar_path.is_file());

        runtime.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn configuration_rejects_duplicate_and_unmanaged_custom_characters() {
        let mut values = profiles();
        values.push(values[0].clone());
        assert!(matches!(
            MemoryEmotionServices::new(
                test_checkpoint_store(),
                test_root("duplicates"),
                test_root("duplicates-memory"),
                values,
                Arc::new(ManualClock::new(100)),
            ),
            Err(MemoryEmotionError::DuplicateCharacter)
        ));

        let custom = vec![CharacterProfile {
            id: CharacterId::new("custom_profile_123").unwrap(),
            display_name: "Custom".to_owned(),
            identity_version: 1,
            baseline_traits: canonical_traits(),
        }];
        assert!(matches!(
            MemoryEmotionServices::new(
                test_checkpoint_store(),
                test_root("custom"),
                test_root("custom-memory"),
                custom,
                Arc::new(ManualClock::new(100)),
            ),
            Err(MemoryEmotionError::UnsupportedCharacter)
        ));
    }
}
