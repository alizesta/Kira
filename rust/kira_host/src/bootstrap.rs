//! Composition root for the desktop host: wires every Rust service and exposes exactly two
//! seams to the shell — `handle(raw_json)` and `drain_events()`.
use crate::chat::{BrainChatConfig, ChatService, HostEvent, Planner, ProfilePrompt, SharedPrompt};
use crate::capture::CaptureWorkerService;
use kira_app::brain::BrainSettings;
use kira_app::brain_runtime::BrainRuntimeService;
use crate::settings::{HostSettingsAuthorizer, HostSettingsChangeSink};
use crate::sqlite_store::SqliteChatStore;
use crate::providers::ProviderSwitch;
use crate::identity::RequestRegistryCanceller;
use kira_app::cancel::RequestRegistry;
use kira_app::character_profile_bootstrap::{
    canonical_traits, default_kira, default_mika, default_ren, deleted_character_ids,
    existing_profile_ids, legacy_profile_metadata_seeds, legacy_profile_seeds,
    requested_active_character,
};
use crate::character_profile_store::{FileSystemProfileDataCleaner, JsonFileCharacterProfileRepository};
use kira_app::character_profiles::CharacterProfileRuntimeService;
use kira_app::crash_evidence::{
    CrashEvidence, CrashEvidenceError, CrashEvidenceHandle, CrashEvidenceRuntimeService,
    CrashEvidenceSink,
};
use crate::crash_evidence_file::{JsonlCrashEvidenceFileSink};
use kira_app::device_inventory::DeviceInventoryService;
use kira_app::diagnostics::{
    DiagnosticsHandle, DiagnosticsRuntimeService, HealthStatus, ProbeResult, Severity,
};
use kira_app::events::{Delivery, EventHub, Subscription};
use kira_app::memory_emotion::{LegacyEmotionFiles, MemoryEmotionServices};
use kira_app::session::SessionRuntimeService;
use kira_app::research::ResearchStore;
use crate::research_store::SqliteResearchRepository;
use kira_app::settings::{SettingsChangeSink};
use crate::settings_runtime::{SettingsRuntimeService};
use crate::startup_health::{StartupHealthHandle, StartupHealthRuntimeService};
use kira_app::voice::VoiceRuntimeService;
use kira_app::{Runtime, RuntimeBuilder};
use kira_chat::gateway::{GatewayConfig, ModelGateway};
use kira_chat::route::{select, Kind, PolicySettings, Query, Route};
use kira_chat::state::ProviderRuntimeState;
use kira_core::kernel::{SystemClock, SystemMonotonic};
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{event_envelope, Scope};
use kira_ipc::redact::redact;
use kira_ipc::schema::Registry;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

fn profile_extra_projection(
    profile: &kira_app::character_profiles::CharacterProfile,
    keys: &[&str],
    limit: usize,
) -> String {
    keys.iter()
        .find_map(|key| profile.extra.get(*key))
        .and_then(|value| serde_json::to_string(value).ok())
        .map(|value| value.chars().take(limit).collect::<String>())
        .unwrap_or_default()
}

/// Deterministic empty inventory used by headless Host tests; never touches OS audio/COM.
struct HeadlessDeviceEnumerator;

impl kira_app::device_inventory::DeviceEnumerator for HeadlessDeviceEnumerator {
    fn enumerate(&self) -> Result<Vec<kira_voice_runtime::DeviceDescriptor>, ()> {
        Ok(Vec::new())
    }
}

struct HostCrashEvidenceStderrSink;

impl CrashEvidenceSink for HostCrashEvidenceStderrSink {
    fn record(&self, evidence: &CrashEvidence) -> Result<(), ()> {
        let mut line = serde_json::to_vec(evidence).map_err(|_| ())?;
        line.push(b'\n');
        let stderr = std::io::stderr();
        let mut output = stderr.lock();
        output
            .write_all(&line)
            .and_then(|_| output.flush())
            .map_err(|_| ())
    }
}

#[derive(Clone, Debug)]
pub struct HostConfig {
    pub data_dir: PathBuf,
    pub ollama_url: String,
    pub ollama_model: String,
    pub gemini_url: String,
    pub gemini_model: String,
    /// Test/CLI override; normally the `network_policy` setting decides (fail-closed parser).
    pub network_policy: Option<String>,
    pub max_pending: usize,
    /// Never download news feeds (tests); posts can still be written from stored evidence.
    pub news_offline: bool,
    /// Test override for the microphone-test audio backend (fake devices); `None` uses CPAL.
    pub mic_test_factory: Option<crate::mic_test::MicFactoryHandle>,
    /// Test/headless override for the OS credential vault; `None` uses the platform vault.
    pub credential_vault: Option<crate::credential_vault::VaultHandle>,
    /// Disable real CPAL endpoint enumeration in deterministic headless/test hosts.
    pub device_inventory_enabled: bool,
}

impl HostConfig {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            ollama_url: "http://127.0.0.1:11434".into(),
            ollama_model: "qwen2.5:3b".into(),
            gemini_url: "https://generativelanguage.googleapis.com".into(),
            gemini_model: "gemini-flash-lite-latest".into(),
            network_policy: None,
            max_pending: 4,
            news_offline: false,
            mic_test_factory: None,
            credential_vault: None,
            device_inventory_enabled: true,
        }
    }
}

pub struct Host {
    dispatcher: Dispatcher,
    hub: Arc<EventHub<HostEvent>>,
    events: Subscription<HostEvent>,
    crash_evidence: CrashEvidenceHandle,
    diagnostics: DiagnosticsHandle,
    startup_health: StartupHealthHandle,
    console: Arc<crate::device::ConsoleLog>,
    diagnostics_files: Arc<crate::chat_tools::DiagnosticsFileAccess>,
    kode: Arc<crate::kode::KodeService>,
    voice_tasks: crate::model_install::VoiceTaskRegistry,
    event_lag_markers: std::sync::atomic::AtomicU64,
    vision_live: crate::vision_live::VisionLiveController,
    chat: Arc<ChatService>,
    research: Option<Arc<ResearchStore>>,
    credential_vault: Arc<dyn kira_app::credentials::CredentialVault>,
    startup_timings: StartupTimings,
}

/// Duration in milliseconds of each startup phase, in execution order (OPT-076).
type StartupTimings = Vec<(&'static str, f64)>;

/// Record the time since `mark` under `phase` and restart the clock.
fn lap(timings: &mut StartupTimings, mark: &mut std::time::Instant, phase: &'static str) {
    timings.push((phase, mark.elapsed().as_secs_f64() * 1_000.0));
    *mark = std::time::Instant::now();
}

/// Telemetry drops events until a sink is installed, so phase timings are sent afterwards.
fn record_startup_timings(timings: &StartupTimings) {
    for (phase, duration_ms) in timings {
        kira_app::telemetry_runtime::record(kira_core::telemetry::RuntimeEvent {
            component: "host".to_owned(),
            operation: "startup_phase".to_owned(),
            status: "success".to_owned(),
            duration_ms: Some(*duration_ms),
            trace_id: None,
            details: vec![("phase".to_owned(), (*phase).to_owned())],
        });
    }
}

// ---- Startup phases (OPT-077) ----------------------------------------------------------------
// `Host::start_with_crash_evidence_sink` calls these private phases in a fixed, load-bearing order.
// Bodies were moved verbatim from the former single function; do not reorder phases. Settings
// recovery and legacy-secret migration (SEC-003/SEC-014) must run before provider reconciliation.
type VaultArc = Arc<dyn kira_app::credentials::CredentialVault>;
type ProfileService = CharacterProfileRuntimeService<JsonFileCharacterProfileRepository, FileSystemProfileDataCleaner>;
type ProfileHandle = kira_app::character_profiles::CharacterProfileHandle<JsonFileCharacterProfileRepository, FileSystemProfileDataCleaner>;
type SessionService = SessionRuntimeService<JsonFileCharacterProfileRepository, FileSystemProfileDataCleaner>;
type SettingsService = SettingsRuntimeService<HostSettingsAuthorizer>;
type SettingsHandleArc = crate::settings_runtime::SettingsHandle<HostSettingsAuthorizer>;
type ToolFactories = Vec<Arc<dyn crate::chat_tools::ToolFactory>>;

struct SafetyServices {
    hub: Arc<EventHub<HostEvent>>,
    registry: Arc<RequestRegistry>,
    startup_health_service: StartupHealthRuntimeService,
    startup_health: StartupHealthHandle,
    crash_service: CrashEvidenceRuntimeService,
    crash_evidence: CrashEvidenceHandle,
}

struct ProfileServices {
    pservice: ProfileService,
    profiles: ProfileHandle,
    sservice: SessionService,
    sessions: kira_app::session::SessionHandle,
    diagnostics_service: DiagnosticsRuntimeService,
    diagnostics: DiagnosticsHandle,
}

struct MediaServices {
    voice_service: VoiceRuntimeService,
    voice: kira_app::voice::VoiceHandle,
    live_tools: Arc<crate::voice_live::DeferredLiveTools>,
    device_inventory_service: DeviceInventoryService,
    device_inventory: kira_app::device_inventory::DeviceInventoryHandle,
    capture_service: CaptureWorkerService,
    capture: crate::capture::CaptureHandle,
    vision_live: crate::vision_live::VisionLiveController,
    brain_service: BrainRuntimeService,
    brain_handle: kira_app::brain_runtime::BrainHandle,
}

struct ToolSetup {
    console: Arc<crate::device::ConsoleLog>,
    diagnostics_files: Arc<crate::chat_tools::DiagnosticsFileAccess>,
    tool_factories: ToolFactories,
    desktop_kill: kira_desktop::controller::KillSwitch,
}

/// Phase 1 (persistence): data directory and the Host-owned OS credential vault.
fn open_credential_vault(cfg: &HostConfig) -> Result<VaultArc, String> {
    std::fs::create_dir_all(&cfg.data_dir).map_err(|e| e.to_string())?;
    // SEC-003: one Host-owned OS vault adapter is exposed to the migration service (SEC-017).
    // Non-Windows builds fail closed through the same adapter; there is no plaintext fallback.
    let credential_vault: Arc<dyn kira_app::credentials::CredentialVault> =
        match cfg.credential_vault.as_ref() {
            Some(handle) => Arc::clone(&handle.0),
            None => Arc::new(crate::credential_vault::WindowsCredentialVault),
        };
    Ok(credential_vault)
}

/// Phase 2 (persistence): optional Research store; failure disables only Research.
fn open_research_store(cfg: &HostConfig) -> Option<Arc<ResearchStore>> {
    // Research persistence is Host-owned; failure disables only the optional Research store.
    let research = SqliteResearchRepository::open(cfg.data_dir.join("research.sqlite3"))
        .ok()
        .map(|repository| Arc::new(ResearchStore::new(
            Arc::new(repository),
            Arc::new(SystemClock),
            Arc::new(SystemMonotonic::new()),
        )));
    research
}

/// Phase 3 (construction): event hub, request registry, startup health and crash evidence.
fn create_safety_services(sink: Arc<dyn CrashEvidenceSink>) -> SafetyServices {
    // Settings recovery publishes into the same event authority consumed by the shell.
    let hub = Arc::new(EventHub::new(2048));
    let registry = Arc::new(RequestRegistry::new(32));
    let startup_health_service = StartupHealthRuntimeService::new();
    let startup_health = startup_health_service.handle();
    let crash_service = CrashEvidenceRuntimeService::new_without_panic_hook(128, sink);
    let crash_evidence = crash_service.handle();
    SafetyServices { hub, registry, startup_health_service, startup_health, crash_service, crash_evidence }
}

/// Phase 4 (construction): character profiles, sessions and diagnostics with the profile probe.
fn create_profile_session_diagnostics(
    cfg: &HostConfig,
    registry: Arc<RequestRegistry>,
    crash_evidence: CrashEvidenceHandle,
) -> Result<ProfileServices, String> {
    let deleted_ids = deleted_character_ids(&cfg.data_dir);
    let profiles_path = cfg.data_dir.join("characters").join("profiles.json");
    let mut seed_profiles = Vec::new();
    if !deleted_ids.contains("ren") {
        seed_profiles.push(default_ren());
    }
    if !deleted_ids.contains("mika") {
        seed_profiles.push(default_mika());
    }
    if profiles_path.exists() {
        let existing_ids = existing_profile_ids(&profiles_path);
        legacy_profile_metadata_seeds(
            &cfg.data_dir,
            &deleted_ids,
            &existing_ids,
            &mut seed_profiles,
        );
    } else {
        legacy_profile_seeds(&cfg.data_dir, &deleted_ids, &mut seed_profiles);
    }
    let pservice = CharacterProfileRuntimeService::new_with_seed_profiles(
        JsonFileCharacterProfileRepository::new(profiles_path),
        FileSystemProfileDataCleaner::new(&cfg.data_dir),
        default_kira(),
        seed_profiles,
        requested_active_character(&cfg.data_dir),
    );
    let profiles = pservice.handle();
    let sservice =
        SessionRuntimeService::new(profiles.clone(), Arc::new(RequestRegistryCanceller(registry.clone())));
    let sessions = sservice.handle();
    let diagnostics_service =
        DiagnosticsRuntimeService::with_crash_evidence(crash_evidence.clone());
    let diagnostics = diagnostics_service.handle();
    let health_profiles = profiles.clone();
    diagnostics
        .register_probe(
            "character_profiles",
            std::time::Duration::from_secs(1),
            true,
            move || match health_profiles.with(|store| Ok(store.active_id().to_owned())) {
                Ok(_) => ProbeResult::healthy(),
                Err(_) => ProbeResult {
                    status: HealthStatus::Unknown,
                    reason_code: "PROFILE_UNAVAILABLE".to_owned(),
                    confidence_milli: 0,
                    severity: Some(Severity::High),
                },
            },
        )
        .map_err(|error| {
            format!("could not register character profile health probe: {error}")
        })?;
    Ok(ProfileServices { pservice, profiles, sservice, sessions, diagnostics_service, diagnostics })
}

/// Phase 5 (construction): Settings service with the vault and the event sink.
fn create_settings_service(
    cfg: &HostConfig,
    hub: Arc<EventHub<HostEvent>>,
    credential_vault: VaultArc,
) -> (SettingsService, SettingsHandleArc) {
    let settings_events: Arc<dyn SettingsChangeSink> =
        Arc::new(HostSettingsChangeSink(hub.clone()));
    let setsvc = SettingsRuntimeService::new(
        cfg.data_dir.join("settings.json"),
        HostSettingsAuthorizer::default(),
    )
    .with_credential_vault(Arc::clone(&credential_vault))
    .with_events(settings_events);
    let settings_handle = setsvc.handle();
    (setsvc, settings_handle)
}

/// Phase 6 (construction): voice, device inventory, capture, vision-live and brain services.
fn create_media_services(
    cfg: &HostConfig,
    settings_handle: SettingsHandleArc,
    crash_evidence: CrashEvidenceHandle,
) -> MediaServices {
    // Voice service lifecycle is part of the one Rust Runtime. It does not claim
    // audio devices during startup; a session opens only after an explicit request.
    let voice_tts_factory = crate::voice_tts::factory(
        cfg.data_dir.clone(),
        settings_handle.clone(),
    );
    let live_tools = Arc::new(crate::voice_live::DeferredLiveTools::default());
    let voice_service = VoiceRuntimeService::new()
        .with_settings(settings_handle.clone())
        .with_tts_engine_factory_with_exit_observer(voice_tts_factory)
        .with_live_transport_factory(Arc::new(
            crate::voice_live::HostGeminiLiveToolFactory::new(live_tools.clone()),
        ))
        .with_crash_evidence(crash_evidence.clone());
    let voice = voice_service.handle();
    let device_inventory_service = if cfg.device_inventory_enabled {
        DeviceInventoryService::new().with_crash_evidence(crash_evidence.clone())
    } else {
        DeviceInventoryService::with_enumerator(
            Arc::new(HeadlessDeviceEnumerator),
            std::time::Duration::from_secs(30),
        ).with_crash_evidence(crash_evidence.clone())
    };
    let device_inventory = device_inventory_service.handle();
    let capture_service =
        CaptureWorkerService::new().with_crash_evidence(crash_evidence.clone());
    let capture = capture_service.handle();
    let vision_live = crate::vision_live::VisionLiveController::new(
        capture.clone(),
        voice.clone(),
    );
    let brain_service = BrainRuntimeService::new(cfg.data_dir.clone());
    let brain_handle = brain_service.handle();
    MediaServices { voice_service, voice, live_tools, device_inventory_service, device_inventory, capture_service, capture, vision_live, brain_service, brain_handle }
}

/// Phase 7 (persistence): Memory and Emotion domain services with legacy sidecar files.
fn create_memory_emotion_domain(
    cfg: &HostConfig,
    profiles: ProfileHandle,
    crash_evidence: CrashEvidenceHandle,
) -> Result<MemoryEmotionServices, String> {
    // Memory's store allowlist is fixed (kira/ren/mika); profiles are not loaded before start.
    let supported: Vec<kira_emotional_engine::CharacterProfile> = ["kira", "ren", "mika"]
        .into_iter()
        .filter_map(|id| {
            Some(kira_emotional_engine::CharacterProfile {
                id: kira_core::CharacterId::new(id).ok()?,
                display_name: id.to_owned(),
                identity_version: 1,
                baseline_traits: canonical_traits(),
            })
        })
        .collect();
    // Match the exact locations used by the previous production RustEmotionRuntime
    // and MemoryEngine adapters. Passing no legacy files is only valid for a verified
    // fresh install; this host may be opening an existing user's data directory.
    let sidecar_directory = cfg.data_dir.join("rust_feedback_shadow");
    let legacy_files = [
        (
            "kira",
            cfg.data_dir.join("kira_emotional_state.json"),
            cfg.data_dir.join("kira_mood.json"),
        ),
        (
            "ren",
            cfg.data_dir
                .join("characters")
                .join("ren")
                .join("emotional_state.json"),
            cfg.data_dir
                .join("characters")
                .join("ren")
                .join("legacy_mood.json"),
        ),
        (
            "mika",
            cfg.data_dir
                .join("characters")
                .join("mika")
                .join("emotional_state.json"),
            cfg.data_dir
                .join("characters")
                .join("mika")
                .join("legacy_mood.json"),
        ),
    ]
    .into_iter()
    .map(|(id, runtime_state_path, legacy_mood_path)| {
        let character_id = kira_core::CharacterId::new(id)
            .map_err(|error| format!("invalid built-in character id: {error}"))?;
        Ok((
            character_id,
            LegacyEmotionFiles::new(
                runtime_state_path,
                legacy_mood_path,
                sidecar_directory.clone(),
            ),
        ))
    })
    .collect::<Result<HashMap<_, _>, String>>()?;
    let emotion_profiles = profiles.clone();
    let emotion_directory = cfg.data_dir.join("emotion_runtime");
    let checkpoint_store = Arc::new(
        crate::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
            emotion_directory.clone(),
        ),
    );
    let domain = MemoryEmotionServices::new_with_legacy_files(
        checkpoint_store,
        emotion_directory,
        cfg.data_dir.clone(),
        supported,
        legacy_files,
        Arc::new(SystemClock),
    )
    .map_err(|e| format!("{e:?}"))?
    .with_emotion_profile_provider(move |defaults| {
        defaults
            .iter()
            .map(|base| {
                let saved = emotion_profiles
                    .with(|store| Ok(store.get(base.id.as_str())))
                    .map_err(|error| {
                        format!("character profile owner is unavailable for Emotion recovery: {error}")
                    })?;
                Ok(match saved {
                    Some(profile) => kira_emotional_engine::CharacterProfile {
                        id: base.id.clone(),
                        display_name: profile.name,
                        identity_version: base.identity_version,
                        baseline_traits: if profile.traits.is_empty() {
                            canonical_traits()
                        } else {
                            profile.traits
                        },
                    },
                    None => base.clone(),
                })
            })
            .collect()
    })
    .with_crash_evidence(crash_evidence.clone());
    Ok(domain)
}

/// Phase 8 (wiring): register every runtime service in the fixed order, build and start the Runtime.
#[allow(clippy::too_many_arguments)]
fn build_and_start_runtime(
    domain: MemoryEmotionServices,
    startup_health_service: StartupHealthRuntimeService,
    crash_service: CrashEvidenceRuntimeService,
    pservice: ProfileService,
    diagnostics_service: DiagnosticsRuntimeService,
    sservice: SessionService,
    setsvc: SettingsService,
    voice_service: VoiceRuntimeService,
    device_inventory_service: DeviceInventoryService,
    capture_service: CaptureWorkerService,
    brain_service: BrainRuntimeService,
) -> Result<(Runtime, kira_app::memory_emotion::EmotionHandle, kira_app::memory_emotion::MemoryHandle), String> {
    let (builder, emotion, memory) = domain.register_into(
        RuntimeBuilder::new()
            .register(startup_health_service)
            .register(crash_service)
            .register(pservice)
            .register(diagnostics_service)
            .register(sservice)
            .register(setsvc)
            .register(voice_service)
            .register(device_inventory_service)
            .register(capture_service)
            .register(brain_service),
    );
    let mut runtime = builder.build().map_err(|e| format!("{e:?}"))?;
    runtime.start().map_err(|e| format!("{e:?}"))?;

    Ok((runtime, emotion, memory))
}

/// Phase 9 (recovery): Settings recovery, then the legacy-credential journal (SEC-003/SEC-014).
fn recover_settings_secrets(settings_handle: SettingsHandleArc, credential_vault: VaultArc) {
    // SEC-003 / SEC-014: Settings must be recovered before the legacy-credential journal runs.
    // Legacy ciphertext is preserved and marked for re-entry, never decrypted; failures
    // remain non-fatal and never log secret material.
    let _ = settings_handle.migrate_legacy_secrets(credential_vault.as_ref());
    // Migrate the old combined Google credential once during startup, not on every request.
    let _ = settings_handle.read_google_key_leases();

}

/// Phase 10 (persistence): chat transcript database.
fn open_chat_store(cfg: &HostConfig) -> Result<Arc<SqliteChatStore>, String> {
    // Legacy transcript DB wins if both names exist; never silently merge or delete either file.
    let chat_path = SqliteChatStore::preferred_path(&cfg.data_dir);
    if SqliteChatStore::has_dual_database_conflict(&cfg.data_dir) {
        eprintln!("Kira: both chat databases exist; using kira_memory.sqlite3 and leaving chat.db untouched.");
    }
    let store = Arc::new(SqliteChatStore::open(&chat_path)?);
    Ok(store)
}

/// Phase 11 (persistence): provider route table, registry, reconciliation and orphan cleanup.
fn load_provider_routing(
    cfg: &HostConfig,
    settings_handle: SettingsHandleArc,
) -> (Arc<Vec<Route>>, Arc<crate::providers::RouteRegistry>) {
    // The ONLY chat route offered to the planner: Google. Local (Ollama) routes are not
    // offered, and user-added provider routes are not offered either (see the planner below).
    let table = Arc::new(vec![
        Route {
                minimal_thinking: false,
            id: "gemini".into(),
            provider: "google".into(),
            model: cfg.gemini_model.clone(),
            kind: Kind::Cloud,
            is_google: true,
            supports_vision: true,
            vision_enabled: true,
        },
    ]);
    // Legacy provider metadata is intentionally not exposed through generic settings.get,
    // because these root objects are outside the public schema. Read a redacted projection
    // from the Settings owner so custom routes and their protected credentials stay aligned.
    let (legacy_provider_settings, legacy_route_settings) = settings_handle
        .legacy_provider_routing_settings()
        .unwrap_or((Value::Null, Value::Null));
    let route_registry = Arc::new(crate::providers::RouteRegistry::open_with_legacy(
        table.as_ref().clone(),
        cfg.data_dir.join("providers_user.json"),
        &legacy_provider_settings,
        &legacy_route_settings,
    ));
    // Reconcile cross-store Provider metadata only after Settings recovery and migration.
    // Corrupt registries fail closed; transient Vault/persistence errors remain retryable.
    let _provider_reconciliation =
        crate::providers::reconcile_provider_settings(&route_registry, &settings_handle);
    // SEC-020: drop credentials/journal entries that no provider metadata owns any more.
    let _ = settings_handle.reconcile_orphan_credentials();
    (table, route_registry)
}

/// Phase 12 (wiring): model gateway and per-turn route planner.
fn build_gateway_and_planner(
    cfg: &HostConfig,
    settings_handle: SettingsHandleArc,
    table: Arc<Vec<Route>>,
    route_registry: Arc<crate::providers::RouteRegistry>,
) -> (Arc<ModelGateway>, Arc<Planner>) {
    let google_key_settings = settings_handle.clone();
    let google_keys: crate::providers::GoogleKeysLookup = Arc::new(move || {
        use kira_providers::credential::CredentialAvailability;
        match google_key_settings.read_google_key_leases() {
            Ok(keys) if keys.is_empty() => Err(CredentialAvailability::NotConfigured),
            Ok(keys) => Ok(keys),
            Err(kira_app::settings::SettingsError::SecretUnavailable) => Err(CredentialAvailability::UnreadableForThisUser),
            Err(_) => Err(CredentialAvailability::VaultUnavailable),
        }
    });
    let secret_settings = settings_handle.clone();
    let secret: crate::providers::SecretLookup = Arc::new(move |id| {
        use kira_app::settings::SecretState;
        use kira_providers::credential::CredentialAvailability;
        let key = format!("providers.{id}.api_key");
        match secret_settings.read_secret_lease_for_provider(&key) {
            Err(_) => Err(CredentialAvailability::VaultUnavailable),
            Ok(Err(SecretState::NotConfigured)) => Err(CredentialAvailability::NotConfigured),
            Ok(Err(SecretState::NeedsReentry)) => Err(CredentialAvailability::NeedsReentry),
            Ok(Err(SecretState::Unreadable)) => Err(CredentialAvailability::UnreadableForThisUser),
            Ok(Ok(lease)) => Ok(lease),
            Ok(Err(SecretState::Readable)) => Err(CredentialAvailability::VaultUnavailable),
        }
    });
    let route_limits_registry = route_registry.clone();
    let gateway = Arc::new(
        ModelGateway::new(
            Arc::new(ProviderSwitch::new(&cfg.ollama_url, &cfg.gemini_url, route_registry.clone(), secret, google_keys)),
            Arc::new(ProviderRuntimeState::new()),
            Arc::new(SystemMonotonic::default()),
            GatewayConfig::default(),
        )
        .with_route_limits(Arc::new(move |route_id| route_limits_registry.route_limits(route_id))),
    );
    let table_for_planner = table.clone();
    let catalog_dir = cfg.data_dir.clone();
    let (override_policy, sh) = (cfg.network_policy.clone(), settings_handle.clone());
    let planner: Arc<Planner> = Arc::new(move |_character| {
        // read per turn so a changed setting applies to the next request; unknown = local_only
        let stored = sh
            .get("network_policy", None)
            .ok()
            .and_then(|v| v.as_str().map(String::from));
        let mut settings = PolicySettings {
            network_policy: override_policy.clone().or(stored).unwrap_or_default(),
            minimal_thinking: sh
                .get("minimal_thinking", None)
                .ok()
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
            ..PolicySettings::default()
        };
        // Per-role values are tri-state: "inherit" preserves the global setting,
        // while "on"/"off" explicitly override it for that role.
        for role in ["surface", "deep", "reflection", "memory"] {
            let key = format!("role_minimal_thinking.{role}");
            let override_value = sh
                .get(&key, None)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned));
            match override_value.as_deref() {
                Some("on") => {
                    settings.role_minimal_thinking.insert(role.to_owned(), true);
                }
                Some("off") => {
                    settings.role_minimal_thinking.insert(role.to_owned(), false);
                }
                _ => {}
            }
        }
        // Only the built-in Google route. User-added provider routes are deliberately not
        // merged here, so no other provider can be selected until this is changed in code.
        let routes = table_for_planner.as_ref().clone();
        let allowed = vec!["google".to_owned()];
        settings
            .role_provider_allowlist
            .insert("surface".into(), allowed);
        let pick = |key: &str| {
            sh.get(key, None)
                .ok()
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default()
        };
        // a manual choice wins over the default; neither is a permission (policy still filters)
        let manual = pick("manual_route_id");
        let manual_pinned = !manual.is_empty();
        let failover = sh.get("failover_enabled", None).ok().and_then(|v| v.as_bool());
        apply_route_preferences(&mut settings, &manual, failover);
        let preferred = if manual.is_empty() {
            pick("default_route_id")
        } else {
            manual
        };
        let (routed, _) = select(
            &routes,
            &settings,
            Query {
                role: "surface",
                preferred_route_id: &preferred,
                ..Default::default()
            },
        );
        if manual_pinned {
            routed
        } else {
            let saved = sh.get("routing_weights", None).ok();
            let weight = |key: &str, fallback: f64| {
                saved.as_ref().and_then(|v| v[key].as_f64()).unwrap_or(fallback)
            };
            let custom = kira_chat::strategy::Weights {
                reliability: weight("reliability", 50.0),
                speed: weight("speed", 25.0),
                intelligence: weight("intelligence", 25.0),
            };
            let ordered = kira_chat::strategy::order(routed, &pick("routing_strategy"), custom);
            if failover == Some(false) {
                ordered
            } else {
                // one configured route has nowhere to go on a 503 or quota error
                kira_chat::route::with_fallback_models(
                    ordered,
                    &crate::model_commands::chat_fallback_models(&catalog_dir),
                )
            }
        }
    });
    (gateway, planner)
}

/// Phase 13 (persistence): Presence, shared prompt and News (including its scheduler).
fn create_presence_prompt_news(
    cfg: &HostConfig,
    gateway: Arc<ModelGateway>,
    planner: Arc<Planner>,
    profiles: ProfileHandle,
) -> Result<(Arc<crate::presence::PresenceService>, Arc<SharedPrompt>, Arc<kira_news::service::NewsService>), String> {
    let presence = crate::presence::PresenceService::open(
        &cfg.data_dir,
        gateway.clone(),
        planner.clone(),
    );
    let prompt: Arc<SharedPrompt> = Arc::new(ProfilePrompt::new(profiles.clone()));
    let news = crate::news::open_service(
        &cfg.data_dir,
        gateway.clone(),
        planner.clone(),
        if cfg.news_offline {
            kira_news::fetch::Guard::offline()
        } else {
            kira_news::fetch::Guard::strict()
        },
    )?;
    // News authorship reads only the canonical profile owner. The projection is
    // character-scoped and passed as untrusted style context, never as news evidence.
    let news_profiles = profiles.clone();
    news.set_profile_style_provider(Arc::new(move |character| {
        let profile = news_profiles
            .with(|store| Ok(store.get(character)))
            .map_err(|_| "character profile store unavailable".to_owned())?
            .ok_or_else(|| "character profile not found".to_owned())?;
        let traits = profile
            .traits
            .iter()
            .take(16)
            .map(|(name, value)| format!("{name}: {:.2}", value.clamp(0.0, 1.0)))
            .collect::<Vec<_>>()
            .join(", ");
        Ok(format!(
            "Name: {}\nDescription: {}\nEditorial notes: {}\nCharacter prompt: {}\nPersonality traits: {}\nEditorial preferences: {}\nPreferred vocabulary: {}\nTone boundaries: {}\nSubject exclusions: {}",
            profile.name.chars().take(100).collect::<String>(),
            profile.description.chars().take(500).collect::<String>(),
            profile.notes.chars().take(500).collect::<String>(),
            profile.system_prompt.chars().take(700).collect::<String>(),
            traits,
            profile_extra_projection(&profile, &["editorial_preferences", "editorialPreferences", "news_editorial_preferences"], 400),
            profile_extra_projection(&profile, &["preferred_vocabulary", "vocabulary"], 300),
            profile_extra_projection(&profile, &["tone_boundaries", "toneBoundaries"], 300),
            profile_extra_projection(&profile, &["subject_exclusions", "excluded_topics", "subjectExclusions"], 400),
        ))
    }))?;
    if !cfg.news_offline {
        // legacy default: refresh each character every 6 hours
        news.spawn_scheduler(6.0 * 3600.0, std::time::Duration::from_secs(60));
    }
    Ok((presence, prompt, news))
}

/// Phase 14 (persistence): Kode service.
fn open_kode(
    cfg: &HostConfig,
    gateway: Arc<ModelGateway>,
    planner: Arc<Planner>,
    crash_evidence: CrashEvidenceHandle,
) -> Result<Arc<crate::kode::KodeService>, String> {
    let kode_service = crate::kode::KodeService::open(
        &cfg.data_dir,
        gateway.clone(),
        planner.clone(),
    )?
    .with_crash_evidence(crash_evidence.clone());
    let kode = Arc::new(kode_service);
    Ok(kode)
}

/// Phase 15 (wiring): Gemini Live sessions get the same bounded memory block as text chat (OPT-085).
fn install_live_memory_provider(memory: kira_app::memory_emotion::MemoryHandle) {
    {
        // OPT-085: Gemini Live sessions get the same bounded memory block as text chat.
        let live_memory = memory.clone();
        crate::device::set_live_memory_provider(Arc::new(move |character: &str| {
            kira_core::CharacterId::new(character)
                .ok()
                .and_then(|id| live_memory.build_context(&id, &[], false, None, 4_000).ok())
                .unwrap_or_default()
        }));
    }
}

/// Phase 16 (persistence): project store.
fn open_projects(cfg: &HostConfig) -> Result<Arc<crate::project::ProjectStore>, String> {
    crate::project::ProjectStore::open(&cfg.data_dir)
}

/// Phase 17 (wiring): chat service with Memory, crash evidence and Kode approvals attached.
#[allow(clippy::too_many_arguments)]
fn create_chat_service(
    sessions: kira_app::session::SessionHandle,
    registry: Arc<RequestRegistry>,
    hub: Arc<EventHub<HostEvent>>,
    store: Arc<SqliteChatStore>,
    memory: kira_app::memory_emotion::MemoryHandle,
    prompt: Arc<SharedPrompt>,
    gateway: Arc<ModelGateway>,
    planner: Arc<Planner>,
    max_pending: usize,
    crash_evidence: CrashEvidenceHandle,
    kode: Arc<crate::kode::KodeService>,
) -> Result<Arc<ChatService>, String> {
    let chat = ChatService::new(
        sessions.clone(),
        registry.clone(),
        hub.clone(),
        Arc::new(crate::memory_observer::ObservingStore::new(store.clone(), memory.clone())),
        prompt,
        gateway,
        planner,
        max_pending,
    );
    chat.attach_memory(memory.clone())?;
    chat.attach_crash_evidence(crash_evidence.clone());
    kode.attach_chat_approvals(chat.approvals());
    Ok(chat)
}

/// Phase 18 (wiring): Chat tool factories (Kode, diagnostics, screenshot, desktop).
fn create_tool_setup(
    kode: Arc<crate::kode::KodeService>,
    projects: Arc<crate::project::ProjectStore>,
    diagnostics: DiagnosticsHandle,
    emotion: kira_app::memory_emotion::EmotionHandle,
    settings_handle: SettingsHandleArc,
    capture: crate::capture::CaptureHandle,
    voice: kira_app::voice::VoiceHandle,
    vision_live: crate::vision_live::VisionLiveController,
    data_dir: &std::path::Path,
) -> ToolSetup {
    let console = Arc::new(crate::device::ConsoleLog::default());
    let diagnostics_files = Arc::new(crate::chat_tools::DiagnosticsFileAccess::default());
    let mut tool_factories: Vec<Arc<dyn crate::chat_tools::ToolFactory>> = Vec::new();
    tool_factories.push(Arc::new(crate::chat_tools::KodeAgentTools::new(
        kode.clone(),
        projects.clone(),
    )));
    tool_factories.push(Arc::new(crate::chat_tools::RuntimeDiagnosticsTools::new(
        console.clone(),
        diagnostics.clone(),
        diagnostics_files.clone(),
    ).with_emotion(emotion.clone())));
    let status_settings = settings_handle.clone();
    let eye_mode_enabled: crate::vision_runtime::EyeModeEnabledReader = Arc::new(move || {
        let value = status_settings
            .get("desktop_vision_enabled", None)
            .map_err(|_| "eye_mode_settings_unavailable".to_owned())?;
        value.as_bool().ok_or_else(|| "eye_mode_setting_invalid".to_owned())
    });
    tool_factories.push(Arc::new(crate::vision_runtime::VisionRuntimeGuidance::new(
        voice,
        vision_live,
        capture.clone(),
        eye_mode_enabled,
    )));
    {
        let shot_settings = settings_handle.clone();
        let shot_capture = capture.clone();
        let last_shot = data_dir.join("last_screenshot.png");
        let screenshot_library = data_dir.join("library").join("screenshots");
        // Archive successful one-shot captures in the persistent local Library.
        tool_factories.push(Arc::new(crate::screenshot_tool::ScreenshotTools::new(Arc::new(move |window_only: bool| {
            let get = |key: &str| {
                shot_settings.get(key, None).map_err(|_| "settings unavailable".to_owned())
            };
            let allowlist = crate::device::parse_vision_rules(get("desktop_vision_allowlist")?);
            let blocklist = crate::device::parse_vision_rules(get("desktop_vision_blocklist")?);
            let profile = get("eye_mode_profile")
                .ok()
                .and_then(|v| v.as_str().map(|s| s.trim().to_owned()))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "economic".to_owned());
            let monitor_id = get("desktop_vision_monitor_id")?
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned();
            // Capture the current monitor without minimizing Kira or changing foreground focus.
            let monitor_id = if window_only {
                format!("{}{monitor_id}", crate::capture::WINDOW_ONLY_PREFIX)
            } else {
                monitor_id
            };
            shot_capture
                .capture_frame("kira", profile, monitor_id, allowlist, blocklist, 10, std::time::Duration::ZERO)
                .and_then(|frame| {
                    let window = frame.window.ok_or(crate::capture::CaptureError::PrivacyDenied)?;
                    let transform = frame.transform.ok_or(crate::capture::CaptureError::PrivacyDenied)?;
                    if window.hwnd == 0 || window.pid == 0 || frame.observation_id.is_empty() {
                        return Err(crate::capture::CaptureError::PrivacyDenied);
                    }
                    // Library retrieval reads this archive; last_screenshot.png remains a compatibility copy.
                    let safe_frame_id: String = frame.observation_id.chars()
                        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
                        .take(64)
                        .collect();
                    let archive_name = format!("screenshot-{}-{}.png", frame.captured_at_ms,
                        if safe_frame_id.is_empty() { "capture" } else { &safe_frame_id });
                    std::fs::create_dir_all(&screenshot_library)
                        .map_err(|_| crate::capture::CaptureError::CaptureFailed)?;
                    let archive_path = screenshot_library.join(archive_name);
                    let mut archive = std::fs::OpenOptions::new().write(true).create_new(true)
                        .open(&archive_path)
                        .map_err(|_| crate::capture::CaptureError::CaptureFailed)?;
                    archive.write_all(&frame.image).and_then(|_| archive.sync_all())
                        .map_err(|_| crate::capture::CaptureError::CaptureFailed)?;
                    let _ = std::fs::write(&last_shot, &frame.image);
                    Ok((frame.image, frame.width, frame.height, crate::screenshot_tool::ScreenshotObservation {
                        frame_id: frame.observation_id,
                        hwnd: window.hwnd,
                        pid: window.pid,
                        monitor_id: frame.monitor_id,
                        captured_at_ms: frame.captured_at_ms,
                        transform,
                    }))
                })
                .map_err(|e| e.safe_message().to_owned())
        }))));
    }
    let desktop_kill = kira_desktop::controller::KillSwitch::default();
    {
        let look_settings = settings_handle.clone();
        let look_capture = capture.clone();
        let screen: crate::computer_agent::ScreenSource = Arc::new(move || {
            let get = |key: &str| {
                look_settings.get(key, None).map_err(|_| "settings unavailable".to_owned())
            };
            let allowlist = crate::device::parse_vision_rules(get("desktop_vision_allowlist")?);
            let blocklist = crate::device::parse_vision_rules(get("desktop_vision_blocklist")?);
            let monitor_id = get("desktop_vision_monitor_id")?.as_str().unwrap_or_default().trim().to_owned();
            // The "fast" profile is the sharpest (960x540); the loop paces itself.
            let frame = look_capture
                .capture_frame("kira-task", "fast", monitor_id, allowlist, blocklist, 120, std::time::Duration::ZERO)
                .map_err(|e| e.safe_message().to_owned())?;
            let transform = frame.transform.ok_or_else(|| "screen position unknown".to_owned())?;
            Ok((frame.image, transform.screen_rect()))
        });
        let key_settings = settings_handle.clone();
        let keys: crate::computer_agent::KeySource = Arc::new(move || {
            key_settings
                .read_google_key_leases()
                .unwrap_or_default()
                .iter()
                .filter_map(|lease| lease.as_str().ok().map(|text| text.trim().to_owned()))
                .filter(|key| !key.is_empty() && !key.starts_with('#'))
                .collect()
        });
        let backend_kill = desktop_kill.clone();
        let backend: crate::computer_agent::BackendSource =
            Arc::new(move || crate::desktop::screen_backend(&backend_kill));
        tool_factories.push(Arc::new(crate::computer_agent::ComputerAgentTools::new(
            screen,
            keys,
            backend,
            desktop_kill.clone(),
        )));
    }
    let desktop_settings = settings_handle.clone();
    let desktop_pointer_tolerance: kira_desktop::backend::PointerToleranceProvider =
        Arc::new(move || {
            desktop_settings
                .get("desktop_pointer_tolerance_px", None)
                .ok()
                .and_then(|value| value.as_i64())
                .map(kira_desktop::backend::clamp_pointer_tolerance_px)
                .unwrap_or(kira_desktop::backend::DEFAULT_POINTER_TOLERANCE_PX)
        });
    tool_factories.push(Arc::new(crate::desktop::DesktopTools::new_with_tolerance_provider(
        crate::desktop::platform_backend_with_tolerance_provider(
            &desktop_kill,
            Arc::clone(&desktop_pointer_tolerance),
        ),
        desktop_kill.clone(),
        desktop_pointer_tolerance,
    )));
    ToolSetup { console, diagnostics_files, tool_factories, desktop_kill }
}

/// Phase 19 (wiring): attachment file, Brain, Emotion and the voice turn clock on the chat service.
fn attach_chat_runtime(
    chat: Arc<ChatService>,
    cfg: &HostConfig,
    settings_handle: SettingsHandleArc,
    brain_handle: kira_app::brain_runtime::BrainHandle,
    memory: kira_app::memory_emotion::MemoryHandle,
    emotion: kira_app::memory_emotion::EmotionHandle,
    voice: kira_app::voice::VoiceHandle,
) -> Result<(), String> {
    chat.with_attachment_file(cfg.data_dir.join("turn_attachments.json"));
    // Brain reads Memory through the same Runtime-owned handle. Its current
    // Settings schema does not yet expose the legacy brain_mode/role_routes
    // keys, so the first Host integration uses the canonical auto/rules defaults.
    let brain_settings_handle = settings_handle.clone();
    let settings_for_brain: Arc<dyn Fn(&str) -> BrainSettings + Send + Sync> =
        Arc::new(move |_character_id| {
            {
                    let brain_mode = brain_settings_handle
                        .get("brain_mode", None)
                        .ok()
                        .and_then(|value| value.as_str().map(String::from));
                    let brain_reflection = brain_settings_handle
                        .get("brain_reflection", None)
                        .ok()
                        .and_then(|value| value.as_str().map(String::from));
                    let role_routes = ["surface", "deep", "reflection", "memory"]
                        .into_iter()
                        .filter_map(|role| {
                            brain_settings_handle
                                .get(&format!("role_routes.{role}"), None)
                                .ok()
                                .and_then(|value| {
                                    value
                                        .as_str()
                                        .map(|route| (role.to_owned(), route.to_owned()))
                                })
                        })
                        .collect::<BTreeMap<String, String>>();
                    BrainSettings::from_values(
                        brain_mode.as_deref(),
                        brain_reflection.as_deref(),
                        Some(&role_routes),
                    )
            }
        });
    chat.attach_brain(BrainChatConfig {
        handle: brain_handle.clone(),
        settings_for_character: settings_for_brain,
        memory: Arc::new(memory.clone()),
    })?;

    chat.attach_emotion(emotion.clone())?;
    let voice_clock = voice.clone();
    chat.set_voice_turn_clock(Arc::new(move || {
        voice_clock.take_turn_clock(std::time::Duration::from_secs(30))
    }));

    Ok(())
}

/// Phase 20 (IPC registration): the Host command dispatcher and its handlers.
#[allow(clippy::too_many_arguments)]
fn register_host_ipc(
    cfg: &HostConfig,
    projects: Arc<crate::project::ProjectStore>,
    desktop_kill: kira_desktop::controller::KillSwitch,
    profiles: ProfileHandle,
    sessions: kira_app::session::SessionHandle,
    registry: Arc<RequestRegistry>,
    kode: Arc<crate::kode::KodeService>,
    hub: Arc<EventHub<HostEvent>>,
    chat: Arc<ChatService>,
    settings_handle: SettingsHandleArc,
    console: Arc<crate::device::ConsoleLog>,
    voice: kira_app::voice::VoiceHandle,
    device_inventory: kira_app::device_inventory::DeviceInventoryHandle,
    capture: crate::capture::CaptureHandle,
    crash_evidence: CrashEvidenceHandle,
    vision_live: crate::vision_live::VisionLiveController,
    news: Arc<kira_news::service::NewsService>,
    presence: Arc<crate::presence::PresenceService>,
    route_registry: Arc<crate::providers::RouteRegistry>,
    diagnostics: DiagnosticsHandle,
    emotion: kira_app::memory_emotion::EmotionHandle,
    memory: kira_app::memory_emotion::MemoryHandle,
    store: Arc<SqliteChatStore>,
) -> Result<(Dispatcher, crate::model_install::VoiceTaskRegistry), String> {
    let mut dispatcher = Dispatcher::new(Registry::load()?);
    crate::project::register(&mut dispatcher, projects)?;
    crate::desktop::register_ipc(&mut dispatcher, desktop_kill)?;
    let kode_sessions = sessions.clone();
    let kode_stop = kode.clone();
    crate::identity::register_with_stop_hook(
        &mut dispatcher,
        profiles.clone(),
        sessions,
        registry,
        Some(Arc::new(move |s: &str| kode_stop.stop_session(s))),
    )?;
    crate::kode::register(&mut dispatcher, kode.clone(), kode_sessions, hub.clone())?;
    crate::chat::register(&mut dispatcher, chat.clone())?;
    let voice_tasks = crate::model_install::VoiceTaskRegistry::default();
    crate::device::register_with_voice_tasks(
        &mut dispatcher,
        settings_handle.clone(),
        console.clone(),
        voice.clone(),
        device_inventory.clone(),
        profiles.clone(),
        cfg.data_dir.clone(),
        capture.clone(),
        cfg.mic_test_factory.as_ref().map(|f| f.0.clone()).unwrap_or_else(crate::mic_test::real_factory),
        Some(crash_evidence.clone()),
        voice_tasks.clone(),
    )?;
    crate::vision_live::register_commands(
        &mut dispatcher,
        settings_handle.clone(),
        vision_live.clone(),
        cfg.data_dir.clone(),
    )?;
    crate::voice::register(&mut dispatcher, settings_handle.clone(), cfg.data_dir.clone())?;
    crate::news::register(&mut dispatcher, news)?;
    crate::presence::register(&mut dispatcher, presence)?;
    crate::provider_test::register(&mut dispatcher, route_registry.clone(), settings_handle.clone(), cfg.data_dir.clone())?;
    crate::model_commands::install_key_project_resolver(cfg.data_dir.clone(), settings_handle.clone());
    crate::model_commands::register(&mut dispatcher, settings_handle.clone(), cfg.data_dir.clone())?;
    crate::providers::register(&mut dispatcher, route_registry, settings_handle.clone())?;
    crate::diagnostics::register(&mut dispatcher, diagnostics.clone())?;
    // KSE is in product scope again (owner decision): expose the supervisor health status.
    crate::emotion::register(&mut dispatcher, emotion)?;
    crate::memory::register(&mut dispatcher, memory, store.clone())?;
    crate::history::register(&mut dispatcher, store)?;
    Ok((dispatcher, voice_tasks))
}

/// Phase 21 (IPC registration): Skills and MCP; the MCP tool factory joins the Chat tool set.
fn register_skills_and_mcp(
    dispatcher: &mut Dispatcher,
    cfg: &HostConfig,
    tool_factories: &mut ToolFactories,
) -> Result<(), String> {
    let skills = Arc::new(
        kira_app::skills::SharedSkillService::new(cfg.data_dir.join("skills"))
            .map_err(|e| e.to_string())?,
    );
    crate::skills::register(dispatcher, skills, cfg.data_dir.clone())?;
    let mcp_runtime = crate::mcp::register(dispatcher, cfg.data_dir.clone())?;
    tool_factories.push(Arc::new(crate::mcp_runtime::McpToolFactory::new(mcp_runtime)));
    Ok(())
}

/// Phase 22 (wiring): composite Chat tools and the Live voice tool executor (OPT-081).
fn install_composite_tools(
    tool_factories: ToolFactories,
    chat: Arc<ChatService>,
    hub: Arc<EventHub<HostEvent>>,
    profiles: ProfileHandle,
    sessions_for_live: kira_app::session::SessionHandle,
    vision_live: crate::vision_live::VisionLiveController,
    live_tools: Arc<crate::voice_live::DeferredLiveTools>,
) {
    let composite_tools: Arc<dyn crate::chat_tools::ToolFactory> =
        Arc::new(crate::chat_tools::CompositeToolFactory::new(tool_factories));
    chat.set_tools(Arc::clone(&composite_tools));
    // OPT-081: the live voice model gets the Kira desktop tools through this same factory,
    // authorizer and owner-approval flow; it is a no-op for every other character.
    let live_profiles = profiles.clone();
    live_tools.install(Arc::new(crate::live_tool_port::PortLiveExecutor::new(
        composite_tools,
        crate::live_tool_port::live_approver(
            hub.clone(),
            chat.approvals(),
            Arc::new(move || {
                sessions_for_live
                    .with(|manager| {
                        let kira: Vec<String> = manager
                            .list()
                            .into_iter()
                            .filter(|ctx| ctx.character.as_str() == "kira")
                            .map(|ctx| ctx.session.as_str().to_owned())
                            .collect();
                        let focused = manager.focused().map(|id| id.as_str().to_owned());
                        Ok(focused.filter(|id| kira.contains(id)).or_else(|| kira.into_iter().next()))
                    })
                    .ok()
                    .flatten()
            }),
        ),
        Arc::new(move || live_profiles.with(|st| Ok(st.active_id().to_owned())).ok()),
    ).with_frames_active({
        let vision = vision_live.clone();
        Arc::new(move || vision.is_running())
    })));
}

/// Phase 23 (IPC registration): Settings and Brain-reflection commands.
fn register_settings_and_brain_ipc(
    dispatcher: &mut Dispatcher,
    settings_handle: SettingsHandleArc,
    profiles: ProfileHandle,
    brain_handle: kira_app::brain_runtime::BrainHandle,
) -> Result<(), String> {
    let active_profiles = profiles.clone();
    crate::settings::register(
        dispatcher,
        settings_handle,
        Arc::new(move || active_profiles.with(|st| Ok(st.active_id().to_owned())).ok()),
    )?;
    crate::brain_reflection::register(dispatcher, brain_handle, profiles.clone())?;
    Ok(())
}

/// The canonical baseline trait set Emotion requires for every character.
impl Host {
    /// The `Runtime` (service lifecycle) is not thread-safe and stays with the caller's main thread.
    pub fn start(cfg: HostConfig) -> Result<(Self, Runtime), String> {
        kira_app::telemetry_runtime::measure_result("host", "startup", None, Vec::new(), || {
            Self::start_with_crash_evidence_sink(cfg, Arc::new(HostCrashEvidenceStderrSink))
        })
    }

    /// Start with a host-created Crash Evidence sink. The caller is responsible for opening the
    /// sink file with the platform's restrictive app-data ACL before passing the handle.
    pub fn start_with_crash_evidence_sink(
        cfg: HostConfig,
        sink: Arc<dyn CrashEvidenceSink>,
    ) -> Result<(Self, Runtime), String> {
        // Phase order is load-bearing (see the phase notes above); each call below owns one phase.
        // OPT-076: per-phase durations, emitted once the telemetry sink exists (names only).
        let mut startup_timings = Vec::with_capacity(23);
        let mut mark = std::time::Instant::now();
        let credential_vault = open_credential_vault(&cfg)?;
        lap(&mut startup_timings, &mut mark, "open_credential_vault");
        let research = open_research_store(&cfg);
        lap(&mut startup_timings, &mut mark, "open_research_store");
        let SafetyServices { hub, registry, startup_health_service, startup_health, crash_service, crash_evidence } =
            create_safety_services(sink);
        lap(&mut startup_timings, &mut mark, "create_safety_services");
        let ProfileServices { pservice, profiles, sservice, sessions, diagnostics_service, diagnostics } =
            create_profile_session_diagnostics(&cfg, registry.clone(), crash_evidence.clone())?;
        lap(&mut startup_timings, &mut mark, "create_profile_session_diagnostics");
        let (setsvc, settings_handle) =
            create_settings_service(&cfg, hub.clone(), credential_vault.clone());
        lap(&mut startup_timings, &mut mark, "create_settings_service");
        let MediaServices {
            voice_service, voice, live_tools, device_inventory_service, device_inventory,
            capture_service, capture, vision_live, brain_service, brain_handle,
        } = create_media_services(&cfg, settings_handle.clone(), crash_evidence.clone());
        lap(&mut startup_timings, &mut mark, "create_media_services");
        let domain = create_memory_emotion_domain(&cfg, profiles.clone(), crash_evidence.clone())?;
        lap(&mut startup_timings, &mut mark, "create_memory_emotion_domain");
        let (runtime, emotion, memory) = build_and_start_runtime(
            domain,
            startup_health_service,
            crash_service,
            pservice,
            diagnostics_service,
            sservice,
            setsvc,
            voice_service,
            device_inventory_service,
            capture_service,
            brain_service,
        )?;
        lap(&mut startup_timings, &mut mark, "build_and_start_runtime");
        recover_settings_secrets(settings_handle.clone(), credential_vault.clone());
        lap(&mut startup_timings, &mut mark, "recover_settings_secrets");
        let store = open_chat_store(&cfg)?;
        lap(&mut startup_timings, &mut mark, "open_chat_store");
        let events = hub.subscribe();
        let (table, route_registry) = load_provider_routing(&cfg, settings_handle.clone());
        lap(&mut startup_timings, &mut mark, "load_provider_routing");
        let (gateway, planner) =
            build_gateway_and_planner(&cfg, settings_handle.clone(), table, route_registry.clone());
        lap(&mut startup_timings, &mut mark, "build_gateway_and_planner");
        let (presence, prompt, news) =
            create_presence_prompt_news(&cfg, gateway.clone(), planner.clone(), profiles.clone())?;
        lap(&mut startup_timings, &mut mark, "create_presence_prompt_news");
        let kode = open_kode(&cfg, gateway.clone(), planner.clone(), crash_evidence.clone())?;
        lap(&mut startup_timings, &mut mark, "open_kode");
        install_live_memory_provider(memory.clone());
        lap(&mut startup_timings, &mut mark, "install_live_memory_provider");
        let projects = open_projects(&cfg)?;
        lap(&mut startup_timings, &mut mark, "open_projects");
        let chat = create_chat_service(
            sessions.clone(),
            registry.clone(),
            hub.clone(),
            store.clone(),
            memory.clone(),
            prompt,
            gateway,
            planner,
            cfg.max_pending,
            crash_evidence.clone(),
            kode.clone(),
        )?;
        lap(&mut startup_timings, &mut mark, "create_chat_service");
        let ToolSetup { console, diagnostics_files, mut tool_factories, desktop_kill } = create_tool_setup(
            kode.clone(),
            projects.clone(),
            diagnostics.clone(),
            emotion.clone(),
            settings_handle.clone(),
            capture.clone(),
            voice.clone(),
            vision_live.clone(),
            &cfg.data_dir,
        );
        lap(&mut startup_timings, &mut mark, "create_tool_setup");
        attach_chat_runtime(
            chat.clone(),
            &cfg,
            settings_handle.clone(),
            brain_handle.clone(),
            memory.clone(),
            emotion.clone(),
            voice.clone(),
        )?;
        lap(&mut startup_timings, &mut mark, "attach_chat_runtime");
        let sessions_for_live = sessions.clone();
        let (mut dispatcher, voice_tasks) = register_host_ipc(
            &cfg,
            projects,
            desktop_kill,
            profiles.clone(),
            sessions,
            registry,
            kode.clone(),
            hub.clone(),
            chat.clone(),
            settings_handle.clone(),
            console.clone(),
            voice.clone(),
            device_inventory.clone(),
            capture.clone(),
            crash_evidence.clone(),
            vision_live.clone(),
            news,
            presence,
            route_registry,
            diagnostics.clone(),
            emotion,
            memory,
            store,
        )?;
        lap(&mut startup_timings, &mut mark, "register_host_ipc");
        register_skills_and_mcp(&mut dispatcher, &cfg, &mut tool_factories)?;
        lap(&mut startup_timings, &mut mark, "register_skills_and_mcp");
        install_composite_tools(
            tool_factories,
            chat.clone(),
            hub.clone(),
            profiles.clone(),
            sessions_for_live,
            vision_live.clone(),
            live_tools,
        );
        lap(&mut startup_timings, &mut mark, "install_composite_tools");
        register_settings_and_brain_ipc(&mut dispatcher, settings_handle, profiles, brain_handle)?;
        lap(&mut startup_timings, &mut mark, "register_settings_and_brain_ipc");
        Ok((
            Self {
                dispatcher,
                hub,
                events,
                crash_evidence,
                diagnostics,
                startup_health,
                console,
                diagnostics_files,
                kode,
                voice_tasks,
                event_lag_markers: std::sync::atomic::AtomicU64::new(0),
                vision_live,
                chat,
                research,
                credential_vault,
                startup_timings,
            },
            runtime,
        ))
    }

    /// Start with durable, bounded JSONL sinks supplied as already-secured file handles.
    /// Telemetry installation is process-global and must happen once per desktop process.
    pub fn start_with_file_sinks(
        cfg: HostConfig,
        crash_file: File,
        telemetry_file: File,
        startup_error_file: Option<File>,
        max_file_bytes: u64,
    ) -> Result<(Self, Runtime), String> {
        let crash_sink = Arc::new(
            JsonlCrashEvidenceFileSink::new(crash_file, max_file_bytes)
                .map_err(|error| error.to_string())?,
        );
        let (host, mut runtime) =
            Self::start_with_crash_evidence_sink(cfg, crash_sink.clone())?;
        let telemetry_sink = match
            crate::telemetry_file::install_jsonl_file_sink_with_reader(telemetry_file, max_file_bytes)
        {
            Ok(sink) => sink,
            Err(error) => {
                host.close();
                runtime.shutdown();
                return Err(error.to_string());
            }
        };
        if let Err(error) = host.diagnostics_files.attach(crash_sink, telemetry_sink, startup_error_file) {
            host.close();
            runtime.shutdown();
            return Err(error);
        }
        record_startup_timings(&host.startup_timings);
        Ok((host, runtime))
    }

    pub fn handle(&self, raw: &str) -> String {
        let started = std::time::Instant::now();
        let (response, parsed_command) = self.dispatcher.dispatch_value_with_command(raw);
        let out = response.to_string();
        let elapsed = started.elapsed();
        // Dispatcher already parsed, validated and allowlisted the command. Reuse that value
        // for telemetry and console observation; never parse the raw payload a second time.
        let command = parsed_command.as_deref().unwrap_or("unparsed");
        if crate::dispatch_watch::is_slow(elapsed) {
            crate::dispatch_watch::record_slow_handler(command, elapsed);
        }
        if !command.starts_with("console.") {
            self.console.observe(command, &out);
        }
        out
    }

    /// Names of the timed startup phases in the order they ran (OPT-076/077).
    pub fn startup_phases(&self) -> Vec<&'static str> {
        self.startup_timings.iter().map(|(phase, _)| *phase).collect()
    }

    pub fn unimplemented(&self) -> Vec<String> {
        self.dispatcher.unimplemented()
    }

    /// Events as ready-to-send v1 envelopes (redacted). Lagged subscribers are reported.
    pub fn drain_events(&self, now_iso: &str) -> Vec<String> {
        self.render_deliveries(self.events.drain(), now_iso)
    }

    /// Blocks until an event is published (or `timeout` elapses), then drains as envelopes.
    pub fn drain_events_wait(&self, now_iso: &str, timeout: std::time::Duration) -> Vec<String> {
        self.render_deliveries(self.events.drain_wait(timeout), now_iso)
    }

    /// Wakes a blocked `drain_events_wait` (shutdown).
    pub fn wake_events(&self) {
        self.events.wake();
    }

    fn render_deliveries(
        &self,
        deliveries: Vec<Delivery<HostEvent>>,
        now_iso: &str,
    ) -> Vec<String> {
        let mut out = Vec::new();
        for d in deliveries {
            match d {
                Delivery::Event { seq, event } => {
                    let mut payload = event.payload;
                    redact(&mut payload);
                    if let Ok(env) = event_envelope(
                        self.dispatcher.registry(),
                        &format!("evt-{seq}"),
                        event.event_type,
                        now_iso,
                        &event.scope,
                        payload,
                    ) {
                        out.push(env.to_string());
                    }
                }
                Delivery::Lagged { missed_from } => {
                    // Explicit lag policy (BUG-031): the subscriber was cut off, the UI is told
                    // to resync, and the occurrence is counted and recorded.
                    self.event_lag_markers.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    kira_app::telemetry_runtime::record(kira_core::telemetry::RuntimeEvent {
                        component: "host".to_owned(),
                        operation: "event_forwarder".to_owned(),
                        status: "lagged".to_owned(),
                        duration_ms: None,
                        trace_id: None,
                        details: vec![("missed_from".to_owned(), missed_from.to_string())],
                    });
                    let payload = serde_json::json!({"missed_from": missed_from});
                    if let Ok(env) = event_envelope(
                        self.dispatcher.registry(),
                        "evt-lagged",
                        "request_failed",
                        now_iso,
                        &Scope::default(),
                        payload,
                    ) {
                        out.push(env.to_string());
                    }
                }
            }
        }
        out
    }

    /// Number of times the event subscriber lagged (queue overflow) since start.
    pub fn event_lag_count(&self) -> u64 {
        self.event_lag_markers.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn hub(&self) -> &Arc<EventHub<HostEvent>> {
        &self.hub
    }

    /// Install the Runtime-owned panic hook after the host Runtime has started.
    pub fn install_crash_evidence_panic_hook(&self) -> Result<(), CrashEvidenceError> {
        self.crash_evidence.install_panic_hook()
    }

    /// Clone the Runtime-owned non-blocking exit-evidence handle for native host workers.
    pub fn crash_evidence_handle(&self) -> CrashEvidenceHandle {
        self.crash_evidence.clone()
    }

    /// Clone the Runtime-owned read-only health and fault diagnostics handle.
    pub fn diagnostics_handle(&self) -> DiagnosticsHandle {
        self.diagnostics.clone()
    }

    /// Startup-health handshake owned by the same Runtime as Diagnostics.
    pub fn startup_health_handle(&self) -> StartupHealthHandle {
        self.startup_health.clone()
    }

    /// After this no command runs. Call `runtime.shutdown()` right after.
    /// Kode task runner (one Harness run per task; elevated actions need the caller's approval).
    pub fn kode(&self) -> Arc<crate::kode::KodeService> {
        self.kode.clone()
    }

    /// Host-owned durable Research state, unavailable when its optional SQLite store failed to open.
    pub fn research_store(&self) -> Option<&Arc<ResearchStore>> {
        self.research.as_ref()
    }

    /// Clone the target-aware OS vault for migration/recovery services. It is never exposed over IPC.
    pub fn credential_vault(&self) -> Arc<dyn kira_app::credentials::CredentialVault> {
        Arc::clone(&self.credential_vault)
    }

    pub fn close(&self) {
        // Stop admitting Kode runs and cancel live ones (waking pending approvals with false)
        // before command admission closes; workers are then drained after the other teardown.
        let kode_cancelled = self.kode.begin_shutdown();
        // Close command admission first so no new stream can start during shutdown.
        self.dispatcher.close();
        // Brain reviews write to Emotion and Brain: stop them before the Runtime stops those.
        self.chat.shutdown_reflection();
        // Cancel and join Chat/compaction workers before Runtime-owned stores are torn down.
        // Detached workers could otherwise retain Runtime-backed adapters across shutdown.
        self.chat.shutdown_workers();
        // Stop consented screen sharing before Voice runtime teardown.
        let _ = self.vision_live.stop();
        // Cancel and drain voice workers (model download, file ASR).
        self.voice_tasks.shutdown(std::time::Duration::from_secs(3));
        let _ = crate::game_audio::reap_timed_out_workers();
        // Drain cancelled Kode workers and their process trees within a bounded grace.
        let report = self
            .kode
            .complete_shutdown(kode_cancelled, crate::kode::KODE_SHUTDOWN_GRACE);
        kira_app::telemetry_runtime::record(kira_core::telemetry::RuntimeEvent {
            component: "host".to_owned(),
            operation: "kode_shutdown".to_owned(),
            status: if report.remaining == 0 { "ok" } else { "timeout" }.to_owned(),
            duration_ms: None,
            trace_id: None,
            details: vec![
                ("cancelled".to_owned(), report.cancelled.to_string()),
                ("remaining".to_owned(), report.remaining.to_string()),
            ],
        });
    }
}

pub fn iso_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

pub fn parse_value(s: &str) -> Option<Value> {
    serde_json::from_str(s).ok()
}


#[cfg(test)]
mod news_profile_projection_tests {
    use super::*;
    use kira_app::character_profiles::CharacterProfile;

    #[test]
    fn projects_only_allowlisted_editorial_profile_fields_with_bounds() {
        let profile = CharacterProfile {
            extra: BTreeMap::from([
                ("subject_exclusions".to_owned(), serde_json::json!(["politics", "war"])),
                ("unrelated_secret".to_owned(), serde_json::json!("must not be projected")),
                ("preferred_vocabulary".to_owned(), serde_json::json!("friendly")),
            ]),
            ..CharacterProfile::default()
        };

        assert_eq!(
            profile_extra_projection(&profile, &["subject_exclusions"], 400),
            r#"["politics","war"]"#
        );
        assert_eq!(
            profile_extra_projection(&profile, &["preferred_vocabulary"], 400),
            r#""friendly""#
        );
        assert!(profile_extra_projection(&profile, &["unlisted_field"], 400).is_empty());
        let projected = format!(
            "{} {}",
            profile_extra_projection(&profile, &["subject_exclusions"], 400),
            profile_extra_projection(&profile, &["preferred_vocabulary"], 400),
        );
        assert!(!projected.contains("must not be projected"));
    }

    #[test]
    fn bounds_serialized_editorial_profile_metadata() {
        let profile = CharacterProfile {
            extra: BTreeMap::from([(
                "editorial_preferences".to_owned(),
                serde_json::json!("x".repeat(1_000)),
            )]),
            ..CharacterProfile::default()
        };
        assert_eq!(
            profile_extra_projection(&profile, &["editorial_preferences"], 24).chars().count(),
            24
        );
    }
}

/// BUG-053: the user's manual route and failover switch reach the planner every turn.
/// A missing/invalid failover value keeps the safe default (failover on).
fn apply_route_preferences(settings: &mut PolicySettings, manual_route_id: &str, failover_enabled: Option<bool>) {
    settings.manual_route_id = manual_route_id.to_owned();
    settings.failover_enabled = failover_enabled.unwrap_or(true);
}

#[cfg(test)]
mod route_preference_tests {
    use super::*;

    fn local(id: &str) -> Route {
        Route {
                minimal_thinking: false,
            id: id.into(),
            provider: "ollama".into(),
            model: id.into(),
            kind: Kind::Local,
            is_google: false,
            supports_vision: false,
            vision_enabled: false,
        }
    }

    fn plan(manual: &str, failover: Option<bool>) -> Vec<String> {
        let routes = vec![local("a"), local("b"), local("c")];
        let mut settings = PolicySettings::default();
        settings.role_provider_allowlist.insert("surface".into(), vec!["ollama".into()]);
        apply_route_preferences(&mut settings, manual, failover);
        select(&routes, &settings, Query { role: "surface", preferred_route_id: manual, ..Default::default() })
            .0
            .into_iter()
            .map(|r| r.id)
            .collect()
    }

    #[test]
    fn failover_switch_and_manual_route_shape_the_plan() {
        assert_eq!(plan("b", Some(true))[0], "b");
        assert_eq!(plan("b", Some(true)).len(), 3);
        assert_eq!(plan("b", Some(false)), vec!["b".to_owned()]);
        assert_eq!(plan("b", None).len(), 3, "missing value keeps failover on");
        assert_eq!(plan("ghost", Some(false)).len(), 3, "unknown manual route does not empty the plan");
    }
}
