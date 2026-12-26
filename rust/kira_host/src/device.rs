//! Host adapters for OS audio/capture, network clients and model-backed features.
//! Voice lifecycle, status, levels, events and cached device inventory are Rust-owned;
//! unported capture/model actions remain typed and fail closed. Settings-backed vision
//! configuration goes through the single Settings owner.
use kira_app::settings::{SettingsAuthorizer};
use crate::settings_runtime::{SettingsHandle};
use kira_app::crash_evidence::CrashEvidenceHandle;
use crate::model_install::{ProcessExitKind, ProcessExitObserver};
use kira_core::boundary::IntoEnvelope;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError};
use kira_app::voice::{GeminiLiveConfig, VoiceHandle, VoicePhase, VoiceSpeakRequest};
use crate::capture::CaptureHandle;
use base64::Engine;
use kira_app::device_inventory::DeviceInventoryHandle;
use kira_app::character_profiles::{CharacterProfile, CharacterProfileHandle, CharacterProfileRepository, ProfileDataCleaner};
use serde_json::{json, Value};
use kira_app::credentials::SecretLease;
use kira_voice_runtime::routing::VoiceRoute;
use kira_voice_runtime::LocalVoiceConfig;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn game_mode_permissions() -> Value {
    json!({
        "allowed": false,
        "capture": false,
        "ocr": false,
        "commentary": false,
        "reason": "no_game_mode_owner"
    })
}
#[cfg(test)]
mod search_tool_tests {
    #[test]
    fn search_is_added_beside_existing_setup() {
        let payload = super::with_google_search(r#"{"setup":{"model":"m"}}"#);
        assert_eq!(payload, r#"{"setup":{"model":"m","tools":[{"googleSearch":{}}]}}"#);
        assert_eq!(super::with_google_search("nope"), "nope");
    }
}

#[cfg(test)]
mod vision_rule_tests {
    use super::*;

    #[test]
    fn parses_explicit_allowlist_and_custom_blocklist_shapes() {
        let allow = parse_vision_rules(json!([
            "exe:game.exe",
            {"kind":"title","value":"*private*"}
        ]));
        assert!(allow.contains(&"exe:game.exe".to_owned()));
        assert!(allow.contains(&"title:*private*".to_owned()));

        let block = parse_vision_rules(json!({
            "exe": ["unsafe.exe", "password.exe"],
            "path": "*\\\\secure\\\\*"
        }));
        assert!(block.contains(&"exe:unsafe.exe".to_owned()));
        assert!(block.contains(&"exe:password.exe".to_owned()));
        assert!(block.contains(&"path:*\\\\secure\\\\*".to_owned()));
    }
}

fn unavailable(what: &str) -> IpcError {
    IpcError::new(
        "adapter_unavailable",
        &format!("{what} is not available in this build"),
        false,
    )
}

fn voice_local_fallback_allowed(configured: bool, require_gemini_live: bool) -> bool {
    configured && !require_gemini_live
}

#[cfg(test)]
mod eye_live_route_policy_tests {
    use super::voice_local_fallback_allowed;

    #[test]
    fn required_gemini_live_route_never_falls_back_to_local_voice() {
        assert!(!voice_local_fallback_allowed(true, true));
        assert!(!voice_local_fallback_allowed(false, true));
    }

    #[test]
    fn ordinary_live_voice_keeps_the_owners_local_fallback_preference() {
        assert!(voice_local_fallback_allowed(true, false));
        assert!(!voice_local_fallback_allowed(false, false));
    }
}

fn invalid(m: &str) -> IpcError {
    IpcError::new("invalid_payload", m, false)
}

fn fixed(d: &mut Dispatcher, name: &str, v: Value) -> Result<(), String> {
    d.register(name, Box::new(move |_| Ok(v.clone())))
}

/// The cadence mode lives in a Host-owned file (the shared settings schema has no `vision_mode` key).
fn read_vision_mode(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("vision_mode.txt"))
        .ok()
        .map(|t| t.trim().to_owned())
        .filter(|t| matches!(t.as_str(), "economic" | "smart" | "fast"))
        .unwrap_or_else(|| "smart".to_owned())
}

const VISION_KEYS: [&str; 9] = [
    "desktop_vision_enabled",
    "eye_mode_profile",
    "eye_live_min_interval_seconds",
    "eye_live_max_frames_per_minute",
    "desktop_vision_monitor_id",
    "desktop_vision_allowlist",
    "desktop_vision_blocklist",
    "desktop_vision_ocr_enabled",
    "vision_ocr_in_game_mode",
];

fn p<'a>(r: &'a CommandRequest, k: &str) -> Option<&'a Value> {
    r.payload.get(k)
}

/// The owner's screen allow and block lists. Every capture path reads them through here.
pub(crate) fn screen_rules<E>(
    get: impl Fn(&str) -> Result<Value, E>,
) -> Result<(Vec<String>, Vec<String>), E> {
    Ok((
        parse_vision_rules(get("desktop_vision_allowlist")?),
        parse_vision_rules(get("desktop_vision_blocklist")?),
    ))
}

pub(crate) fn parse_vision_rules(value: Value) -> Vec<String> {
    fn add_entry(entry: Value, output: &mut Vec<String>) {
        match entry {
            Value::String(value) if !value.trim().is_empty() => output.push(value),
            Value::Object(fields) => {
                let kind = fields.get("kind").or_else(|| fields.get("type"))
                    .and_then(Value::as_str);
                let value = fields.get("value").or_else(|| fields.get("pattern"))
                    .and_then(Value::as_str);
                if let (Some(kind), Some(value)) = (kind, value) {
                    if ["exe", "title", "path"].contains(&kind) && !value.trim().is_empty() {
                        output.push(format!("{kind}:{value}"));
                    }
                }
            }
            _ => {}
        }
    }
    let mut output = Vec::new();
    match value {
        Value::Array(entries) => {
            for entry in entries { add_entry(entry, &mut output); }
        }
        Value::Object(entries) => {
            for (kind, rules) in entries {
                if !["exe", "title", "path"].contains(&kind.as_str()) { continue; }
                match rules {
                    Value::String(value) => add_entry(json!({"kind":kind,"value":value}), &mut output),
                    Value::Array(values) => {
                        for value in values {
                            if let Some(value) = value.as_str() {
                                add_entry(json!({"kind":kind,"value":value}), &mut output);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    output
}

fn voice_configuration_error() -> IpcError {
    IpcError::new(
        "voice.configuration",
        "Local Voice runtime files are not installed or configured.",
        false,
    )
}

fn setting_value<A: SettingsAuthorizer + 'static>(
    settings: &SettingsHandle<A>,
    key: &str,
) -> Result<Value, IpcError> {
    settings
        .get(key, None)
        .map_err(|_| IpcError::new("voice.settings", "Voice settings are unavailable.", false))
}

fn setting_string<A: SettingsAuthorizer + 'static>(
    settings: &SettingsHandle<A>,
    key: &str,
) -> Result<String, IpcError> {
    Ok(setting_value(settings, key)?
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_owned())
}

fn voice_host_file_name() -> &'static str {
    #[cfg(windows)]
    {
        "kira_voice_asr_host.exe"
    }
    #[cfg(not(windows))]
    {
        "kira_voice_asr_host"
    }
}

/// Resolve the bundled ASR sidecar without requiring a source checkout: the Tauri
/// resource directory and the installation directory come first; the repository
/// target tree is only a development fallback when the app runs inside a checkout.
fn locate_asr_host(
    name: &str,
    resource_dir: Option<&Path>,
    executable_dir: Option<&Path>,
    repository_root: Option<&Path>,
) -> Result<PathBuf, IpcError> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut push_layout = |dir: &Path| {
        candidates.push(dir.join(name));
        candidates.push(dir.join("resources").join(name));
        candidates.push(dir.join("binaries").join(name));
    };
    if let Some(dir) = resource_dir {
        push_layout(dir);
    }
    if let Some(dir) = executable_dir {
        push_layout(dir);
        if let Some(parent) = dir.parent() {
            push_layout(parent);
        }
    }
    if let Some(root) = repository_root {
        for profile in ["release", "debug"] {
            candidates.push(
                root.join("rust")
                    .join("target")
                    .join(profile)
                    .join(name),
            );
        }
    }
    for candidate in candidates {
        if candidate.is_file() {
            return candidate.canonicalize().map_err(|_| voice_configuration_error());
        }
    }
    Err(voice_configuration_error())
}

fn development_repository_root() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("KIRA_PROJECT_ROOT") {
        let path = PathBuf::from(value);
        if path.join("rust").join("Cargo.toml").is_file() {
            return path.canonicalize().ok();
        }
    }
    let executable = std::env::current_exe().ok()?;
    for ancestor in executable.ancestors() {
        if ancestor.join("rust").join("Cargo.toml").is_file() {
            return ancestor.canonicalize().ok();
        }
    }
    None
}

pub(crate) fn piper_executable(data_dir: &Path) -> Result<PathBuf, IpcError> {
    if let Some(value) = std::env::var_os("KIRA_PIPER") {
        let path = PathBuf::from(value);
        if path.is_file() {
            return path.canonicalize().map_err(|_| voice_configuration_error());
        }
        return Err(voice_configuration_error());
    }
    #[cfg(windows)]
    let name = "piper.exe";
    #[cfg(not(windows))]
    let name = "piper";
    let candidate = data_dir.join("voice").join("piper").join(name);
    if candidate.is_file() {
        return candidate.canonicalize().map_err(|_| voice_configuration_error());
    }
    Err(voice_configuration_error())
}

pub(crate) fn default_piper_model(data_dir: &Path) -> Result<PathBuf, IpcError> {
    const FILE: &str = "fa_IR-mana-medium.onnx";
    if let Some(value) = std::env::var_os("KIRA_PIPER_MODEL") {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Ok(path);
        }
        return Err(voice_configuration_error());
    }
    let installed = data_dir.join("voice").join("models").join(FILE);
    if installed.is_file() {
        return Ok(installed);
    }
    // Reuse a voice downloaded by earlier releases into the shared Hugging Face cache.
    let cache = std::env::var_os("HF_HUB_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join("huggingface").join("hub"));
    let snapshots = cache.join("models--MahtaFetrat--Mana-Persian-Piper").join("snapshots");
    if let Ok(entries) = fs::read_dir(snapshots) {
        for entry in entries.filter_map(Result::ok) {
            let candidate = entry.path().join(FILE);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(voice_configuration_error())
}

fn asr_host() -> Result<PathBuf, IpcError> {
    if let Some(value) = std::env::var_os("KIRA_VOICE_ASR_HOST") {
        let path = PathBuf::from(value);
        if path.is_file() {
            return path.canonicalize().map_err(|_| voice_configuration_error());
        }
        return Err(voice_configuration_error());
    }
    let resource_dir = std::env::var_os("KIRA_RESOURCE_DIR").map(PathBuf::from);
    let executable_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let repository_root = development_repository_root();
    locate_asr_host(
        voice_host_file_name(),
        resource_dir.as_deref(),
        executable_dir.as_deref(),
        repository_root.as_deref(),
    )
}

fn resolve_asr_model(
    data_dir: &Path,
    selected: &str,
) -> Result<(PathBuf, PathBuf), IpcError> {
    let hf_cache = std::env::var_os("HF_HUB_CACHE").map(PathBuf::from);
    resolve_asr_model_with_cache(data_dir, selected, hf_cache.as_deref())
}

fn resolve_asr_model_with_cache(
    data_dir: &Path,
    selected: &str,
    hf_cache: Option<&Path>,
) -> Result<(PathBuf, PathBuf), IpcError> {
    const INT8_REPO: &str = "SajjadMajdi/shenava-koochik-fa-int8";
    const FP32_REPO: &str = "Reza2kn/Shenava-Koochik-v1.0-sherpa-onnx";
    let selected = selected.trim();
    let candidate = PathBuf::from(selected);
    let expected = match selected {
        INT8_REPO => Some("model.int8.onnx"),
        FP32_REPO => Some("model.onnx"),
        _ => None,
    };
    let (model, snapshot) = if candidate.is_file() {
        (candidate.clone(), candidate.parent().unwrap_or(Path::new(".")).to_path_buf())
    } else if candidate.is_dir() {
        let names = [expected.unwrap_or(""), "model.int8.onnx", "model.onnx"];
        let model = names.iter().filter(|name| !name.is_empty())
            .map(|name| candidate.join(name))
            .find(|path| path.is_file())
            .ok_or_else(voice_configuration_error)?;
        (model, candidate.clone())
    } else if let Some(filename) = expected {
        let repo = selected.replace('/', "--");
        let cache = hf_cache
            .map(Path::to_path_buf)
            .unwrap_or_else(|| data_dir.join("huggingface").join("hub"));
        let snapshots = cache.join(format!("models--{repo}")).join("snapshots");
        let mut choices = fs::read_dir(snapshots)
            .map_err(|_| voice_configuration_error())?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .filter(|path| path.join(filename).is_file() && path.join("tokens.txt").is_file())
            .collect::<Vec<_>>();
        choices.sort_by_key(|path| {
            path.metadata().and_then(|metadata| metadata.modified())
                .unwrap_or(std::time::UNIX_EPOCH)
        });
        let snapshot = choices.pop().ok_or_else(voice_configuration_error)?;
        (snapshot.join(filename), snapshot)
    } else {
        return Err(voice_configuration_error());
    };
    let tokens = snapshot.join("tokens.txt");
    if !model.is_file() || !tokens.is_file() {
        return Err(voice_configuration_error());
    }
    Ok((
        model.canonicalize().map_err(|_| voice_configuration_error())?,
        tokens.canonicalize().map_err(|_| voice_configuration_error())?,
    ))
}

fn local_voice_config<A: SettingsAuthorizer + 'static>(
    settings: &SettingsHandle<A>,
    data_dir: &Path,
) -> Result<LocalVoiceConfig, IpcError> {
    let local_asr_enabled = setting_value(settings, "local_voice_asr")?
        .as_bool().unwrap_or(false);
    let realtime_enabled = setting_value(settings, "realtime_asr_enabled")?
        .as_bool().unwrap_or(false);
    let local_tts_enabled = setting_value(settings, "local_voice_tts")?
        .as_bool().unwrap_or(false);
    if !local_asr_enabled || !realtime_enabled || !local_tts_enabled
        || setting_string(settings, "local_voice_asr_backend")? != "shenava"
    {
        return Err(voice_configuration_error());
    }
    let piper = piper_executable(data_dir)?;
    let default_model = default_piper_model(data_dir)?;
    let host = asr_host()?;
    let model_id = setting_string(settings, "local_voice_asr_model")?;
    let (model, tokens) = resolve_asr_model(data_dir, &model_id)?;
    let number = |name: &str, fallback: i64| {
        setting_value(settings, name).ok().and_then(|value| value.as_i64()).unwrap_or(fallback)
    };
    let float = |name: &str, fallback: f64| {
        setting_value(settings, name).ok().and_then(|value| value.as_f64()).filter(|v| v.is_finite()).unwrap_or(fallback)
    };
    let boolean = |name: &str, fallback: bool| {
        setting_value(settings, name).ok().and_then(|value| value.as_bool()).unwrap_or(fallback)
    };
    let env_number = |name: &str, fallback: u64, low: u64, high: u64| {
        std::env::var(name).ok().and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(fallback).clamp(low, high)
    };
    Ok(LocalVoiceConfig {
        asr_host_path: host,
        asr_model_path: model,
        asr_tokens_path: tokens,
        piper_path: piper,
        default_voice_model: default_model,
        temp_dir: std::env::temp_dir().join("kira_local_voice_native"),
        input_device: setting_string(settings, "mic_device")?,
        output_device: setting_string(settings, "output_device")?,
        sensitivity: number("mic_sensitivity", 100).clamp(50, 200) as u16,
        barge_in_enabled: boolean("barge_in", true),
        mic_gain: (float("mic_gain", 100.0) / 100.0).clamp(0.5, 3.0) as f32,
        asr_threads: env_number("KIRA_ASR_THREADS", 4, 1, 8) as u8,
        asr_timeout_seconds: env_number("KIRA_ASR_TIMEOUT_SECONDS", 30, 5, 120),
        tts_timeout_seconds: env_number("KIRA_TTS_TIMEOUT_SECONDS", 120, 5, 120),
        initial_turn_epoch: 1,
    })
}

fn build_gemini_live_setup_payload(
    model: &str,
    voice_name: &str,
    language: Option<&str>,
    instruction: &mut String,
) -> String {
    let max_bytes = 48 * 1024;
    if instruction.len() > max_bytes {
        let mut boundary = max_bytes;
        while !instruction.is_char_boundary(boundary) {
            boundary -= 1;
        }
        instruction.truncate(boundary);
    }
    let speech_config = json!({
        "voiceConfig": {
            "prebuiltVoiceConfig": { "voiceName": voice_name }
        }
    });
    let mut input_transcription = json!({});
    if let Some(language) = language {
        input_transcription["languageCodes"] = json!([language]);
    }
    json!({
        "setup": {
            "model": format!("models/{}", model.trim_start_matches("models/")),
            // The Bidi setup message only accepts these under generationConfig.
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": speech_config
            },
            "inputAudioTranscription": input_transcription,
            "outputAudioTranscription": {},
            "realtimeInputConfig": {
                "automaticActivityDetection": {
                    "startOfSpeechSensitivity": "START_SENSITIVITY_HIGH",
                    "endOfSpeechSensitivity": "END_SENSITIVITY_HIGH",
                    "prefixPaddingMs": 40,
                    "silenceDurationMs": 480
                },
                "activityHandling": "START_OF_ACTIVITY_INTERRUPTS",
                "turnCoverage": "TURN_INCLUDES_ONLY_ACTIVITY"
            },
            "systemInstruction": {
                "parts": [{ "text": instruction }]
            }
        }
    }).to_string()
}

/// Reject invalid UTF-8 and blank values without copying the move-only vault lease.
/// A route change or device selection must cancel a session that is already active
/// or still opening, otherwise the open worker finishes with the old configuration.
fn voice_session_in_progress(active: bool, opening: bool) -> bool {
    active || opening
}

fn usable_secret_lease(lease: SecretLease) -> Option<SecretLease> {
    let secret = lease.as_str().ok()?;
    (!secret.trim().is_empty()).then_some(lease)
}

/// Gemini Live uses the built-in Google provider unless the owner picked another one.
const DEFAULT_LIVE_PROVIDER: &str = "google";

fn live_provider_or_default(configured: &str) -> String {
    let configured = configured.trim();
    if configured.is_empty() {
        DEFAULT_LIVE_PROVIDER.to_owned()
    } else {
        configured.to_owned()
    }
}

fn configured_live_model(configured: Option<String>) -> String {
    let model = configured
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "gemini-4-live".to_owned());
    let model = model.trim().strip_prefix("models/").unwrap_or(model.trim());
    if ["gemini-live-1", "gemini-3.8-live"]
        .iter()
        .any(|legacy| model.eq_ignore_ascii_case(legacy))
    {
        return "gemini-4-live".to_owned();
    }
    model.to_owned()
}
/// All switched-on Google keys in Credential Manager slot order. Disabled, blank and
/// invalid-UTF-8 slots are excluded; leases remain zeroizing and are not copied here.
fn enabled_google_leases(leases: Vec<SecretLease>) -> Vec<SecretLease> {
    leases.into_iter().filter(|lease| {
        lease.as_str().map(|text| {
            let text = text.trim();
            !text.is_empty() && !text.starts_with('#')
        }).unwrap_or(false)
    }).collect()
}

/// Long-term memory source for Gemini Live sessions (OPT-085). The Host installs it once at
/// bootstrap; it returns a bounded memory block for a character id, or an empty string.
pub type LiveMemoryProvider = std::sync::Arc<dyn Fn(&str) -> String + Send + Sync>;

static LIVE_MEMORY: std::sync::OnceLock<LiveMemoryProvider> = std::sync::OnceLock::new();

pub fn set_live_memory_provider(provider: LiveMemoryProvider) {
    let _ = LIVE_MEMORY.set(provider);
}

fn live_memory_block(character_id: &str) -> String {
    LIVE_MEMORY.get().map(|provider| provider(character_id)).unwrap_or_default()
}

const LIVE_SEARCH_GUIDANCE: &str = "\n\nWhen Google Search is available, use it for anything current or specific you are not sure of (game bosses, builds, quests, patch notes, prices, news) instead of guessing, and name the source in a few words.";

/// Adds Google's built-in search next to whatever tools the session declares later.
fn with_google_search(payload: &str) -> String {
    let Ok(mut setup) = serde_json::from_str::<Value>(payload) else { return payload.to_owned() };
    let Some(object) = setup.get_mut("setup").and_then(Value::as_object_mut) else { return payload.to_owned() };
    let tools = object.entry("tools").or_insert_with(|| json!([]));
    if let Some(tools) = tools.as_array_mut() {
        tools.push(json!({"googleSearch": {}}));
    }
    setup.to_string()
}

fn gemini_live_config<A, R, C>(
    settings: &SettingsHandle<A>,
    profiles: &CharacterProfileHandle<R, C>,
) -> Option<GeminiLiveConfig>
where
    A: SettingsAuthorizer + 'static,
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    kira_voice_live_bridge::set_screen_reactions(
        setting_value(settings, "gemini_live_proactive_audio").ok().and_then(|v| v.as_bool()).unwrap_or(true),
    );
    let provider = live_provider_or_default(&setting_string(settings, "gemini_live_provider").ok()?);
    let legacy_key = || {
        let secret_key = format!("providers.{provider}.api_key");
        settings
            .read_secret_lease_for_provider(&secret_key)
            .ok()
            .and_then(|state| state.ok())
            .and_then(usable_secret_lease)
    };
    let (api_key, fallback_api_keys) = if provider == DEFAULT_LIVE_PROVIDER {
        let mut keys = settings.read_google_key_leases()
            .map(enabled_google_leases)
            .unwrap_or_default()
            .into_iter();
        match keys.next() {
            Some(first) => (first, keys.collect()),
            None => (legacy_key()?, Vec::new()),
        }
    } else {
        (legacy_key()?, Vec::new())
    };

    // Gemini Live 1 is primary. The Host transport applies the owner-approved
    // Gemini 4/3.8 startup-only fallback chain when initial connection fails;
    // an established session never changes models.
    let model = configured_live_model(setting_string(settings, "gemini_live_model").ok());
    let voice_name = setting_string(settings, "gemini_voice").ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "Zephyr".to_owned());
    let language = setting_string(settings, "stt_language").ok().unwrap_or_default();
    let language = match language.trim().to_ascii_lowercase().as_str() {
        "fa" => Some("fa"),
        "en" => Some("en-US"),
        _ => None,
    };

    let profile = profiles.with(|store| Ok::<_, kira_app::character_profiles::ProfileError>(
        store.active_profile()
    )).ok().flatten().unwrap_or_else(|| CharacterProfile {
        id: "kira".to_owned(),
        name: "AOne".to_owned(),
        description: "AOne, the user's personal AI companion.".to_owned(),
        system_prompt: String::new(),
        ..CharacterProfile::default()
    });
    let mut instruction = format!(
        "You are {} (character id: {}). {}\n\n{}\n\n         This is AOne's direct real-time voice conversation. Preserve the active character identity,          relationship, temperament and speaking style. Do not present yourself as a generic assistant.          Respond in natural conversational Persian when the user speaks Persian; otherwise match the          language the user is speaking. Never claim to see a screen or hear content that was not sent.",
        profile.name, profile.id, profile.description, profile.system_prompt
    );
    instruction = kira_chat::context::with_memory(&instruction, &live_memory_block(&profile.id));
    let web_search = setting_value(settings, "web_search").ok().and_then(|v| v.as_bool()).unwrap_or(true);
    if web_search {
        instruction.push_str(LIVE_SEARCH_GUIDANCE);
    }
    let mut setup_payload = build_gemini_live_setup_payload(&model, &voice_name, language, &mut instruction);
    if web_search {
        setup_payload = with_google_search(&setup_payload);
    }
    let mic_gain = (setting_value(settings, "mic_gain").ok()
        .and_then(|value| value.as_f64()).unwrap_or(100.0) / 100.0).clamp(0.5, 3.0) as f32;
    let output_gain = setting_value(settings, "voice_volume").ok()
        .and_then(|value| value.as_f64()).unwrap_or(0.9).clamp(0.0, 1.0) as f32;

    Some(GeminiLiveConfig {
        api_key,
        fallback_api_keys,
        fallback_model: None,
        setup_payload,
        input_device: setting_string(settings, "mic_device").ok()?,
        output_device: setting_string(settings, "output_device").ok()?,
        mic_gain,
        output_gain,
    })
}

#[cfg(test)]
mod voice_config_tests {
    use super::*;
    use std::fs;

    #[test]
    fn builds_gemini_live_1_setup_with_the_expected_audio_protocol() {
        let mut instruction = "پاسخ طبیعی و فارسی".to_owned();
        let payload = build_gemini_live_setup_payload(
            "models/gemini-live-1",
            "Zephyr",
            Some("fa"),
            &mut instruction,
        );
        let value: Value = serde_json::from_str(&payload).unwrap();
        let setup = &value["setup"];
        assert_eq!(setup["model"], "models/gemini-live-1");
        let generation = &setup["generationConfig"];
        assert_eq!(generation["responseModalities"][0], "AUDIO");
        assert_eq!(generation["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"], "Zephyr");
        // Native-audio Live models pick the spoken language themselves and reject a code here.
        assert!(generation["speechConfig"].get("languageCode").is_none());
        assert!(setup.get("responseModalities").is_none() && setup.get("speechConfig").is_none());
        assert_eq!(setup["inputAudioTranscription"]["languageCodes"][0], "fa");
        assert_eq!(setup["realtimeInputConfig"]["automaticActivityDetection"]["silenceDurationMs"], 480);
        assert_eq!(setup["systemInstruction"]["parts"][0]["text"], "پاسخ طبیعی و فارسی");
    }

    #[test]
    fn gemini_live_setup_truncates_long_persian_prompts_at_utf8_boundaries() {
        let mut instruction = "پ".repeat(40_000);
        let payload = build_gemini_live_setup_payload(
            "gemini-live-1",
            "Zephyr",
            None,
            &mut instruction,
        );
        assert!(instruction.len() <= 48 * 1024);
        assert!(instruction.is_char_boundary(instruction.len()));
        let value: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(value["setup"]["model"], "models/gemini-live-1");
        assert_eq!(value["setup"]["systemInstruction"]["parts"][0]["text"].as_str(), Some(instruction.as_str()));
    }

    #[test]
    fn resolves_direct_model_file_and_sibling_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("custom.onnx");
        let tokens = dir.path().join("tokens.txt");
        fs::write(&model, b"model").unwrap();
        fs::write(&tokens, b"tokens").unwrap();

        let resolved = resolve_asr_model(dir.path(), model.to_str().unwrap()).unwrap();
        assert_eq!(resolved.0, model.canonicalize().unwrap());
        assert_eq!(resolved.1, tokens.canonicalize().unwrap());
    }

    #[test]
    fn resolves_known_huggingface_snapshot_from_the_app_data_cache() {
        const REPO: &str = "SajjadMajdi/shenava-koochik-fa-int8";
        let dir = tempfile::tempdir().unwrap();
        let snapshot = dir.path()
            .join("huggingface").join("hub")
            .join("models--SajjadMajdi--shenava-koochik-fa-int8")
            .join("snapshots").join("revision-a");
        fs::create_dir_all(&snapshot).unwrap();
        fs::write(snapshot.join("model.int8.onnx"), b"model").unwrap();
        fs::write(snapshot.join("tokens.txt"), b"tokens").unwrap();

        let resolved = resolve_asr_model_with_cache(dir.path(), REPO, None).unwrap();
        assert_eq!(resolved.0, snapshot.join("model.int8.onnx").canonicalize().unwrap());
        assert_eq!(resolved.1, snapshot.join("tokens.txt").canonicalize().unwrap());
    }

    #[test]
    fn rejects_unknown_model_repositories_and_incomplete_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        assert!(resolve_asr_model(dir.path(), "unknown/model").is_err());
        let snapshot = dir.path()
            .join("huggingface").join("hub")
            .join("models--SajjadMajdi--shenava-koochik-fa-int8")
            .join("snapshots").join("incomplete");
        fs::create_dir_all(&snapshot).unwrap();
        fs::write(snapshot.join("model.int8.onnx"), b"model").unwrap();
        assert!(resolve_asr_model(dir.path(), "SajjadMajdi/shenava-koochik-fa-int8").is_err());
    }
}


/// Screen text is free-form, so drop anything that looks like a key and bound its length.
fn safe_report(message: &str) -> String {
    let words: Vec<&str> = message
        .split_whitespace()
        .map(|word| {
            let secret = ["AIza", "sk-", "key=", "Bearer"].iter().any(|mark| word.contains(mark));
            if secret { "[redacted]" } else { word }
        })
        .collect();
    words.join(" ").chars().take(500).collect()
}

/// Bounded in-memory console of Host command failures (code + command only, never payloads).
#[derive(Default)]
pub struct ConsoleLog {
    entries: std::sync::Mutex<std::collections::VecDeque<Value>>,
}

const CONSOLE_CAP: usize = 1000;

impl ConsoleLog {
    pub fn record(&self, level: &str, message: &str) {
        if let Ok(mut g) = self.entries.lock() {
            if g.len() >= CONSOLE_CAP {
                g.pop_front();
            }
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            g.push_back(json!({"ts_ms": ts, "level": level, "message": message}));
        }
    }

    /// Record a failed command response; successful ones are ignored.
    pub fn observe(&self, command: &str, response: &str) {
        let Ok(v) = serde_json::from_str::<Value>(response) else {
            return;
        };
        if v["ok"] == true {
            return;
        }
        let code = v["error"]["code"].as_str().unwrap_or("unknown");
        let level = if matches!(code, "internal_error" | "bridge_closed") {
            "error"
        } else {
            "warning"
        };
        self.record(level, &format!("{command} failed: {code}"));
    }

    pub(crate) fn snapshot(&self, limit: usize, query: &str, level: &str) -> Vec<Value> {
        let rank = |l: &str| {
            ["debug", "info", "warning", "error", "critical", "fatal"]
                .iter()
                .position(|x| *x == l)
                .unwrap_or(0)
        };
        let q = query.to_lowercase();
        let g = match self.entries.lock() {
            Ok(g) => g,
            Err(_) => return vec![],
        };
        let mut out: Vec<Value> = g
            .iter()
            .filter(|e| level == "all" || rank(e["level"].as_str().unwrap_or("")) >= rank(level))
            .filter(|e| {
                q.is_empty()
                    || e["message"]
                        .as_str()
                        .is_some_and(|m| m.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        let skip = out.len().saturating_sub(limit);
        out.drain(..skip);
        out
    }

    fn clear(&self) {
        if let Ok(mut g) = self.entries.lock() {
            g.clear();
        }
    }
}

struct DeviceWorkerExitGuard {
    evidence: Option<CrashEvidenceHandle>,
    worker_name: &'static str,
}

impl Drop for DeviceWorkerExitGuard {
    fn drop(&mut self) {
        if let Some(exit_code) = kira_app::crash_evidence::abnormal_worker_exit(std::thread::panicking(), None) {
            if let Some(evidence) = &self.evidence {
                let _ = evidence.record_worker_exit_bounded(self.worker_name, Some(exit_code));
            }
        }
    }
}

struct AtomicBusyReset(Arc<std::sync::atomic::AtomicBool>);

impl Drop for AtomicBusyReset {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

fn crash_evidence_process_observer(
    evidence: Option<CrashEvidenceHandle>,
) -> ProcessExitObserver {
    match evidence {
        Some(evidence) => Arc::new(move |kind, name, exit_code| match kind {
            ProcessExitKind::NativeWorker => {
                let _ = evidence.try_record_worker_exit(name, exit_code);
            }
            ProcessExitKind::ChildProcess => {
                let _ = evidence.try_record_process_exit(name, exit_code);
            }
        }),
        None => Arc::new(|_, _, _| {}),
    }
}

pub fn register<A, R, C>(
    d: &mut Dispatcher,
    h: SettingsHandle<A>,
    console: std::sync::Arc<ConsoleLog>,
    voice: VoiceHandle,
    device_inventory: DeviceInventoryHandle,
    profiles: CharacterProfileHandle<R, C>,
    data_dir: PathBuf,
    capture: CaptureHandle,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    register_with_mic_factory(
        d, h, console, voice, device_inventory, profiles, data_dir, capture,
        crate::mic_test::real_factory(),
    )
}

/// Same as [`register`] with an injectable microphone-test backend (fake devices in tests).
pub fn register_with_mic_factory<A, R, C>(
    d: &mut Dispatcher,
    h: SettingsHandle<A>,
    console: std::sync::Arc<ConsoleLog>,
    voice: VoiceHandle,
    device_inventory: DeviceInventoryHandle,
    profiles: CharacterProfileHandle<R, C>,
    data_dir: PathBuf,
    capture: CaptureHandle,
    mic_factory: crate::mic_test::MicSessionFactory,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    register_with_mic_factory_and_crash_evidence(
        d, h, console, voice, device_inventory, profiles, data_dir, capture, mic_factory, None,
    )
}

pub fn register_with_mic_factory_and_crash_evidence<A, R, C>(
    d: &mut Dispatcher,
    h: SettingsHandle<A>,
    console: std::sync::Arc<ConsoleLog>,
    voice: VoiceHandle,
    device_inventory: DeviceInventoryHandle,
    profiles: CharacterProfileHandle<R, C>,
    data_dir: PathBuf,
    capture: CaptureHandle,
    mic_factory: crate::mic_test::MicSessionFactory,
    crash_evidence: Option<CrashEvidenceHandle>,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    register_with_voice_tasks(
        d, h, console, voice, device_inventory, profiles, data_dir, capture, mic_factory,
        crash_evidence, crate::model_install::VoiceTaskRegistry::default(),
    )
}

/// Same as above with the Host-owned registry that shutdown cancels and drains (BUG-089).
pub fn register_with_voice_tasks<A, R, C>(
    d: &mut Dispatcher,
    h: SettingsHandle<A>,
    console: std::sync::Arc<ConsoleLog>,
    voice: VoiceHandle,
    device_inventory: DeviceInventoryHandle,
    profiles: CharacterProfileHandle<R, C>,
    data_dir: PathBuf,
    capture: CaptureHandle,
    mic_factory: crate::mic_test::MicSessionFactory,
    crash_evidence: Option<CrashEvidenceHandle>,
    voice_tasks: crate::model_install::VoiceTaskRegistry,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    let task_events = crate::model_install::VoiceTaskEvents::default();
    let mic_test = crate::mic_test::MicTestService::new(mic_factory, task_events.clone())
        .with_crash_evidence(crash_evidence.clone());
    let call_muted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // ---- vision configuration (real, via Settings; protected keys need a one-shot grant)
    let set = move |h: &SettingsHandle<A>, key: &str, v: Value| -> Result<(), IpcError> {
        h.set(key, v, None)
            .map(|_| ())
            .map_err(|e| IpcError::new(e.code(), e.safe_message(), false))
    };
    let hh = h.clone();
    let capture_state = capture.clone();
    let state_dir = data_dir.clone();
    d.register(
        "vision.get_state",
        Box::new(move |_| {
            let keys: Vec<String> = VISION_KEYS.iter().map(|k| (*k).to_owned()).collect();
            let values = hh.get_many(&keys, None).map_err(|_| {
                IpcError::new("internal_error", "vision settings unavailable", true)
            })?;
            let eye_mode_enabled = values.get("desktop_vision_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Ok(json!({
                "settings": values,
                "capture_available": capture_state.available(),
                "eye_mode_enabled": eye_mode_enabled,
                "vision_mode": read_vision_mode(&state_dir)
            }))
        }),
    )?;
    // vision.snapshot is the read-only state snapshot (legacy adapter's `snapshot`), not a capture.
    let (snap_settings, snap_capture) = (h.clone(), capture.clone());
    let snap_dir = data_dir.clone();
    d.register(
        "vision.snapshot",
        Box::new(move |_| {
            let keys: Vec<String> = VISION_KEYS.iter().map(|k| (*k).to_owned()).collect();
            let values = snap_settings.get_many(&keys, None).map_err(|_| {
                IpcError::new("internal_error", "vision settings unavailable", true)
            })?;
            Ok(json!({"settings": values, "capture_available": snap_capture.available(),
                      "vision_mode": read_vision_mode(&snap_dir),
                      "eye_mode_enabled": values.get("desktop_vision_enabled").cloned().unwrap_or(json!(false))}))
        }),
    )?;
    let capture_handle = capture.clone();
    let capture_settings = h.clone();
    d.register(
        "vision.capture_attachment",
        Box::new(move |r| {
            if p(r, "user_confirmed").and_then(Value::as_bool) != Some(true) {
                return Err(IpcError::new(
                    "vision.consent_required",
                    "Screen capture requires an explicit user action.",
                    false,
                ));
            }
            let (allowlist, blocklist) = screen_rules(|key| setting_value(&capture_settings, key))?;
            let profile = setting_string(&capture_settings, "eye_mode_profile")
                .unwrap_or_else(|_| "economic".to_owned());
            let monitor_id = setting_string(&capture_settings, "desktop_vision_monitor_id")?;
            let session_id = r.character_id.clone().unwrap_or_else(|| "kira".to_owned());
            let max_frames = setting_value(&capture_settings, "eye_live_max_frames_per_minute")
                .ok().and_then(|value| value.as_u64()).unwrap_or(10).min(120) as usize;
            let min_interval_seconds = setting_value(&capture_settings, "eye_live_min_interval_seconds")
                .ok().and_then(|value| value.as_f64()).unwrap_or(1.0).clamp(0.0, 60.0);
            let min_interval = std::time::Duration::from_secs_f64(min_interval_seconds);
            let captured = capture_handle.capture(
                session_id,
                profile,
                monitor_id,
                allowlist,
                blocklist,
                max_frames,
                min_interval,
            ).map_err(|error| {
                IpcError::new(error.code(), error.safe_message(), false)
            })?;
            let size = captured.image.len();
            let b64 = base64::engine::general_purpose::STANDARD.encode(&captured.image);
            Ok(json!({
                "name": "screen-capture.png",
                "mime": "image/png",
                "size": size,
                "width": captured.width,
                "height": captured.height,
                "b64": b64
            }))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "vision.set_eye_enabled",
        Box::new(move |r| {
            if p(r, "user_confirmed").and_then(Value::as_bool) != Some(true) {
                return Err(IpcError::new(
                    "settings.confirmation_required",
                    "Changing Eye Mode requires an explicit owner action.",
                    false,
                ));
            }
            let enabled = p(r, "enabled")
                .and_then(Value::as_bool)
                .ok_or_else(|| invalid("enabled must be a boolean"))?;
            hh.set_with_owner_confirmation(
                "desktop_vision_enabled",
                json!(enabled),
                None,
            )
            .map_err(|error| IpcError::new(error.code(), error.safe_message(), false))?;
            Ok(json!({"enabled": enabled}))
        }),
    )?;
    let (hh, s) = (h.clone(), set);
    d.register(
        "vision.set_profile",
        Box::new(move |r| {
            s(
                &hh,
                "eye_mode_profile",
                p(r, "profile").cloned().unwrap_or(Value::Null),
            )?;
            Ok(json!({"profile": p(r, "profile")}))
        }),
    )?;
    let mode_dir = data_dir.clone();
    d.register(
        "vision.set_mode",
        Box::new(move |r| {
            let mode = p(r, "mode").and_then(Value::as_str).unwrap_or_default();
            if !matches!(mode, "economic" | "smart" | "fast") {
                return Err(invalid("mode must be economic, smart or fast"));
            }
            let tmp = mode_dir.join("vision_mode.txt.tmp");
            std::fs::write(&tmp, mode)
                .and_then(|_| std::fs::rename(&tmp, mode_dir.join("vision_mode.txt")))
                .map_err(|_| IpcError::new("internal_error", "vision mode could not be saved", true))?;
            Ok(json!({"mode": mode}))
        }),
    )?;
    let (hh, s) = (h.clone(), set);
    d.register(
        "vision.set_monitor",
        Box::new(move |r| {
            s(
                &hh,
                "desktop_vision_monitor_id",
                p(r, "monitor_id").cloned().unwrap_or(json!("")),
            )?;
            Ok(json!({"monitor_id": p(r, "monitor_id")}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "vision.set_budget",
        Box::new(move |r| {
            let secs = p(r, "interval_seconds")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .ceil() as i64;
            let frames = p(r, "frames_per_minute").cloned().unwrap_or(json!(1));
            hh.set_many(
                &std::collections::BTreeMap::from([
                    ("eye_live_min_interval_seconds".to_owned(), json!(secs)),
                    ("eye_live_max_frames_per_minute".to_owned(), frames),
                ]),
                None,
            )
            .map_err(|e| IpcError::new(e.code(), e.safe_message(), false))?;
            Ok(json!({"interval_seconds": secs, "frames_per_minute": p(r, "frames_per_minute")}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "vision.allow_window",
        Box::new(move |r| {
            if p(r, "user_confirmed").and_then(Value::as_bool) != Some(true) {
                return Err(IpcError::new(
                    "settings.confirmation_required",
                    "Changing Vision privacy rules requires an explicit owner action.",
                    false,
                ));
            }
            let kind = p(r, "kind").and_then(Value::as_str).unwrap_or_default();
            let value = p(r, "value")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            if value.is_empty() || !["exe", "title", "path"].contains(&kind) {
                return Err(invalid("invalid window rule"));
            }
            let entry = format!("{kind}:{value}");
            hh.append_unique_string_with_owner_confirmation(
                "desktop_vision_allowlist",
                &entry,
                None,
            )
            .map_err(|error| IpcError::new(error.code(), error.safe_message(), false))?;
            Ok(json!({"allowed": entry}))
        }),
    )?;
    let command_voice = voice.clone();
    let command_settings = h.clone();
    let command_inventory = device_inventory.clone();
    let command_profiles = profiles.clone();
    let command_data_dir = data_dir.clone();
    let command_mic = mic_test.clone();
    let command_muted = call_muted.clone();
    let command_events = task_events.clone();
    let route_worker_evidence = crash_evidence.clone();
    d.register(
        "voice.command",
        Box::new(move |r| {
            let operation = p(r, "operation").and_then(Value::as_str).unwrap_or_default();
            match operation {
                "start" | "start_capture" | "start_call" => {
                    command_mic.stop();
                    command_muted.store(false, std::sync::atomic::Ordering::Release);
                    let route = match p(r, "route").and_then(Value::as_str) {
                        Some(route) => route.to_owned(),
                        None if operation == "start_capture" => "local".to_owned(),
                        None => setting_string(&command_settings, "voice_engine")?,
                    };
                    let requested = match route.as_str() {
                        "local" => VoiceRoute::Local,
                        "gemini_live" => VoiceRoute::GeminiLive,
                        _ => return Err(invalid("unsupported voice route")),
                    };
                    let require_gemini_live = match p(r, "require_gemini_live") {
                        None => false,
                        Some(value) => value.as_bool().ok_or_else(|| invalid("require_gemini_live must be a boolean"))?,
                    };
                    if require_gemini_live && requested != VoiceRoute::GeminiLive {
                        return Err(invalid("require_gemini_live only applies to the Gemini Live route"));
                    }
                    let configured_local_fallback = setting_value(&command_settings, "voice_local_fallback")
                        .ok().and_then(|value| value.as_bool()).unwrap_or(false);
                    let allow_local_fallback =
                        voice_local_fallback_allowed(configured_local_fallback, require_gemini_live);
                    let local_config = if requested == VoiceRoute::Local {
                        Some(local_voice_config(&command_settings, &command_data_dir)?)
                    } else if allow_local_fallback {
                        local_voice_config(&command_settings, &command_data_dir).ok()
                    } else {
                        None
                    };
                    let live_config = if requested == VoiceRoute::GeminiLive {
                        gemini_live_config(&command_settings, &command_profiles)
                    } else {
                        None
                    };
                    let worker_voice = command_voice.clone();
                    let worker_evidence = route_worker_evidence.clone();
                    std::thread::Builder::new()
                        .name("kira-voice-route-open".to_owned())
                        .spawn(move || {
                            let _exit_guard = DeviceWorkerExitGuard {
                                evidence: worker_evidence,
                                worker_name: "voice_route_open",
                            };
                            let _ = worker_voice.open_route(
                                requested,
                                local_config,
                                live_config,
                                allow_local_fallback,
                            );
                        })
                        .map_err(|_| IpcError::new(
                            "voice.worker_unavailable",
                            "Voice startup worker could not be created.",
                            true,
                        ))?;
                    command_events.push("CallState", json!({"state": "starting", "route": requested.as_str(), "muted": false}));
                    Ok(json!({
                        "operation": operation,
                        "started": true,
                        "accepted": true,
                        "opening": true,
                        "route": requested.as_str(),
                        "requested_route": requested.as_str()
                    }))
                }
                "stop" | "stop_primary" | "stop_capture" | "stop_call" | "release_output_for_live_route" => {
                    command_voice.close_active().map_err(|error| {
                        IpcError::new(error.code(), error.safe_message(), false)
                    })?;
                    command_muted.store(false, std::sync::atomic::Ordering::Release);
                    command_events.push("CallState", json!({"state": "stopped", "muted": false}));
                    Ok(json!({"operation": operation, "stopped": true}))
                }
                "interrupt" => {
                    let epoch = command_voice.interrupt().map_err(|error| {
                        IpcError::new(error.code(), error.safe_message(), false)
                    })?;
                    Ok(json!({"operation": operation, "turn_epoch": epoch}))
                }
                "set_route" => {
                    let route = p(r, "route").and_then(Value::as_str).unwrap_or_default();
                    if !["local", "gemini_live"].contains(&route) {
                        return Err(invalid("unsupported voice route"));
                    }
                    let current = command_voice.status().map_err(|error| {
                        IpcError::new(error.code(), error.safe_message(), false)
                    })?;
                    if voice_session_in_progress(current.active_route.is_some(), current.opening) {
                        command_voice.close_active().map_err(|error| {
                            IpcError::new(error.code(), error.safe_message(), false)
                        })?;
                    }
                    command_settings.set("voice_engine", json!(route), None)
                        .map_err(|_| IpcError::new("voice.settings", "Voice route could not be saved.", false))?;
                    Ok(json!({"operation": operation, "route": route}))
                }
                "select_devices" => {
                    let snapshot = command_inventory.snapshot();
                    if !snapshot.available || snapshot.stale {
                        return Err(unavailable("a fresh audio device inventory"));
                    }
                    let mut updates = Vec::new();
                    for (field, key, input) in [
                        ("input_device", "mic_device", true),
                        ("output_device", "output_device", false),
                    ] {
                        let Some(selection) = p(r, field).and_then(Value::as_object) else { continue; };
                        let name = selection.get("name").and_then(Value::as_str).unwrap_or_default();
                        let host_api = selection.get("host_api").and_then(Value::as_str).unwrap_or_default();
                        let index = selection.get("index").and_then(Value::as_u64)
                            .and_then(|value| usize::try_from(value).ok())
                            .ok_or_else(|| invalid("selected audio device is missing its stable index"))?;
                        if name.is_empty() || host_api.is_empty() {
                            return Err(invalid("selected audio device is missing its stable identity"));
                        }
                        let found = snapshot.devices.iter().find(|device| {
                            (if input { device.supports_input } else { device.supports_output })
                                && device.id.name == name
                                && device.id.host_api == host_api
                                && device.id.index == Some(index)
                        }).ok_or_else(|| invalid("selected audio device is not in the current inventory"))?;
                        updates.push((key, found.id.stable_key()));
                    }
                    if updates.is_empty() {
                        return Err(invalid("no audio devices were selected"));
                    }
                    let current = command_voice.status().map_err(|error| {
                        IpcError::new(error.code(), error.safe_message(), false)
                    })?;
                    if voice_session_in_progress(current.active_route.is_some(), current.opening) {
                        command_voice.close_active().map_err(|error| {
                            IpcError::new(error.code(), error.safe_message(), false)
                        })?;
                    }
                    let settings_batch = updates
                        .iter()
                        .map(|(key, value)| ((*key).to_owned(), json!(value)))
                        .collect::<std::collections::BTreeMap<_, _>>();
                    command_settings
                        .set_many(&settings_batch, None)
                        .map_err(|_| IpcError::new(
                            "voice.settings",
                            "Audio device selection could not be saved.",
                            false,
                        ))?;
                    Ok(json!({"operation": operation, "updated": updates.iter().map(|(key, _)| *key).collect::<Vec<_>>()}))
                }
                "mute" | "unmute" | "set_muted" => {
                    let muted = match operation {
                        "mute" => true,
                        "unmute" => false,
                        _ => p(r, "muted").and_then(Value::as_bool)
                            .ok_or_else(|| invalid("muted must be a boolean"))?,
                    };
                    command_voice.set_muted(muted).map_err(|error| {
                        IpcError::new(error.code(), error.safe_message(), false)
                    })?;
                    command_muted.store(muted, std::sync::atomic::Ordering::Release);
                    command_events.push("CallState", json!({"state": if muted { "muted" } else { "unmuted" }, "muted": muted}));
                    Ok(json!({"operation": operation, "muted": muted}))
                }
                "start_mic_test" | "stop_mic_test" => {
                    if operation == "stop_mic_test" {
                        return Ok(json!({"operation": operation, "stopped": command_mic.stop()}));
                    }
                    let current = command_voice.status().map_err(|error| {
                        IpcError::new(error.code(), error.safe_message(), false)
                    })?;
                    if current.active_route.is_some() || current.opening {
                        return Err(IpcError::new("voice.busy", "Stop the voice session before testing the microphone.", false));
                    }
                    let loopback = p(r, "loopback").and_then(Value::as_bool).unwrap_or(true);
                    let input = crate::mic_test::parse_endpoint(&setting_string(&command_settings, "mic_device").unwrap_or_default());
                    let output = crate::mic_test::parse_endpoint(&setting_string(&command_settings, "output_device").unwrap_or_default());
                    command_mic.start(crate::mic_test::MicTestRequest { input, output, loopback })?;
                    Ok(json!({"operation": operation, "started": true, "loopback": loopback}))
                }
                "set_backend" => {
                    let backend = p(r, "backend").and_then(Value::as_str).unwrap_or_default();
                    match backend {
                        "rust" => Ok(json!({"operation": operation, "selected": "rust", "available": true})),
                        "python" => Err(IpcError::new("voice.backend_unavailable", "The Python voice backend has been retired; Rust owns Voice.", false)),
                        _ => Err(invalid("unsupported voice backend")),
                    }
                }
                _ => Err(unavailable("the requested voice operation")),
            }
        }),
    )?;
    let speak_voice = voice.clone();
    d.register(
        "voice.speak",
        Box::new(move |r| {
            let text = p(r, "text").and_then(Value::as_str).unwrap_or_default();
            let character_id = p(r, "character_id").and_then(Value::as_str).unwrap_or_default();
            let request = VoiceSpeakRequest::new(text, character_id);
            let request_id = speak_voice.speak(request).map_err(|error| {
                IpcError::new(error.code(), error.safe_message(), false)
            })?;
            Ok(json!({"request_id": request_id}))
        }),
    )?;
    // ---- reads that report an honest empty/unavailable state
    let status_voice = voice.clone();
    let status_mic = mic_test.clone();
    let status_muted = call_muted.clone();
    let status_dir = data_dir.clone();
    d.register(
        "voice.status",
        Box::new(move |_| {
            let status = status_voice.status().map_err(|_| {
                IpcError::new("internal_error", "voice status is unavailable", true)
            })?;
            let phase = match status.phase {
                VoicePhase::Built => "built",
                VoicePhase::Recovered => "recovered",
                VoicePhase::Ready => "ready",
                VoicePhase::Stopping => "stopping",
                VoicePhase::Stopped => "stopped",
            };
            let route = status.active_route.map(VoiceRoute::as_str);
            Ok(json!({
                "available": status.phase == VoicePhase::Ready,
                "phase": phase,
                "opening": status.opening,
                "active_route": route,
                "device_open": route.is_some(),
                "call_active": route.is_some() || status.opening,
                "muted": status_muted.load(std::sync::atomic::Ordering::Acquire),
                "mic_test_active": status_mic.is_active(),
                "last_error_code": status.last_error_code,
                "last_error_message": status.last_error_message,
                "last_error_detail": status.last_error_detail,
                "tts_engines": crate::voice_tts::availability(&status_dir)
            }))
        }),
    )?;
    d.register(
        "voice.devices",
        Box::new(move |r| {
            let direction = p(r, "direction").and_then(Value::as_str).unwrap_or("");
            if !direction.is_empty() && !["input", "output"].contains(&direction) {
                return Err(invalid("unsupported audio device direction"));
            }
            let snapshot = device_inventory.snapshot();
            let devices = snapshot.devices.into_iter()
                .filter(|device| match direction {
                    "input" => device.supports_input,
                    "output" => device.supports_output,
                    _ => device.supports_input || device.supports_output,
                })
                .map(|device| json!({
                    "id": device.id.stable_key(),
                    "host_api": device.id.host_api,
                    "name": device.id.name,
                    "index": device.id.index,
                    "is_default_input": device.is_default_input,
                    "is_default_output": device.is_default_output,
                    "supports_input": device.supports_input,
                    "supports_output": device.supports_output
                }))
                .collect::<Vec<_>>();
            Ok(json!({
                "available": snapshot.available,
                "stale": snapshot.stale,
                "generation": snapshot.generation,
                "last_error": snapshot.last_error,
                "devices": devices
            }))
        }),
    )?;
    let levels_voice = voice.clone();
    let levels_mic = mic_test.clone();
    d.register(
        "voice.levels",
        Box::new(move |_| {
            if levels_mic.is_active() {
                let (input, output) = levels_mic.levels();
                return Ok(json!({"available": true, "input": input, "output": output, "source": "mic_test"}));
            }
            let status = levels_voice.status().map_err(|_| {
                IpcError::new("internal_error", "voice levels are unavailable", true)
            })?;
            let (available, input, output) = match status.active_route {
                Some(VoiceRoute::Local) => {
                    let metrics = levels_voice.local_metrics().map_err(|_| {
                        IpcError::new("internal_error", "local audio levels are unavailable", true)
                    })?;
                    (true, metrics.input_level, metrics.output_level)
                }
                Some(VoiceRoute::GeminiLive) => {
                    let output = levels_voice.live_output_level().map_err(|_| {
                        IpcError::new("internal_error", "live audio levels are unavailable", true)
                    })?;
                    (true, 0.0, output)
                }
                None => (status.phase == VoicePhase::Ready, 0.0, 0.0),
            };
            Ok(json!({"available": available, "input": input, "output": output}))
        }),
    )?;
    let events_tasks = task_events.clone();
    let events_voice = voice.clone();
    d.register(
        "voice.events",
        Box::new(move |r| {
            let limit = p(r, "limit").and_then(Value::as_u64).unwrap_or(64).clamp(1, 128) as usize;
            let status = events_voice.status().map_err(|_| {
                IpcError::new("internal_error", "voice events are unavailable", true)
            })?;
            let mut events = events_voice.drain_events(limit).map_err(|_| {
                IpcError::new("internal_error", "voice event queue is unavailable", true)
            })?;
            events.extend(events_tasks.drain(limit));
            Ok(json!({"available": status.phase == VoicePhase::Ready, "events": events}))
        }),
    )?;
    let install_state = crate::model_install::InstallState::default();
    let catalog_install = install_state.clone();
    let start_install = install_state.clone();
    let start_dir = data_dir.clone();
    let start_events = task_events.clone();
    let install_crash_evidence = crash_evidence.clone();
    let file_events = task_events.clone();
    let file_settings = h.clone();
    let file_dir = data_dir.clone();
    let file_crash_evidence = crash_evidence.clone();
    let file_busy = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let file_cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let file_tasks = voice_tasks.clone();
    let install_tasks = voice_tasks.clone();
    let cancel_file = file_cancel.clone();
    let cancel_file_busy = file_busy.clone();
    d.register(
        "voice.transcribe_file",
        Box::new(move |r| {
            use base64::Engine as _;
            let filename = p(r, "filename").and_then(Value::as_str).unwrap_or_default();
            let filename = Path::new(filename).file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
            if !filename.to_ascii_lowercase().ends_with(".wav") {
                return Err(invalid("only WAV files are supported"));
            }
            let encoded = p(r, "audio_b64").and_then(Value::as_str).unwrap_or_default();
            let audio = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| invalid("WAV upload encoding is invalid"))?;
            if audio.len() > 10 * 1024 * 1024 {
                return Err(invalid("WAV file exceeds the 10 MiB limit"));
            }
            let samples = crate::model_install::decode_wav_16k_mono(&audio)
                .map_err(|_| invalid("uploaded audio is not a supported WAV file"))?;
            let host = asr_host()?;
            let model_id = setting_string(&file_settings, "local_voice_asr_model")?;
            let (model, tokens) = resolve_asr_model(&file_dir, &model_id)?;
            if file_busy.swap(true, std::sync::atomic::Ordering::SeqCst) {
                return Err(IpcError::new("voice_task_busy", "another voice file task is running", true));
            }
            let busy = file_busy.clone();
            let events = file_events.clone();
            let size = audio.len();
            let name = filename.clone();
            let worker_evidence = file_crash_evidence.clone();
            let process_observer = crash_evidence_process_observer(worker_evidence.clone());
            file_cancel.store(false, std::sync::atomic::Ordering::SeqCst);
            let task_cancel = file_cancel.clone();
            let spawned = file_tasks.spawn("kira-voice-file-asr", file_cancel.clone(), move || {
                let _exit_guard = DeviceWorkerExitGuard {
                    evidence: worker_evidence,
                    worker_name: "voice_file_asr",
                };
                let _busy_reset = AtomicBusyReset(busy.clone());
                match crate::model_install::transcribe_cancellable(
                    &host, &model, &tokens, &samples, 60, process_observer, &task_cancel,
                ) {
                    Ok(text) => events.push("FileTranscriptionCompleted", json!({"filename": name, "transcript": text.chars().take(12000).collect::<String>()})),
                    Err(code) => events.push("FileTranscriptionFailed", json!({"filename": name, "error_code": code, "message": "WAV transcription failed."})),
                }
            });
            if !spawned {
                file_busy.store(false, std::sync::atomic::Ordering::SeqCst);
                return Err(IpcError::new("internal_error", "could not start transcription", true));
            }
            Ok(json!({"accepted": true, "filename": filename, "size_bytes": size}))
        }),
    )?;
    d.register(
        "voice.install_model",
        Box::new(move |r| {
            let model = p(r, "model_id").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
            if crate::model_install::files_for(&model).is_none() {
                return Err(invalid("unknown model"));
            }
            let cache = std::env::var_os("HF_HUB_CACHE")
                .map(PathBuf::from)
                .unwrap_or_else(|| start_dir.join("huggingface").join("hub"));
            if !crate::model_install::start_registered(
                &start_install,
                model.clone(),
                cache,
                start_events.clone(),
                install_crash_evidence.clone(),
                &install_tasks,
            ) {
                return Err(IpcError::new("voice_task_busy", "a model install is already running", true));
            }
            Ok(json!({"accepted": true, "engine_id": "shenava", "model_id": model}))
        }),
    )?;
    d.register(
        "voice.cancel_file_transcription",
        Box::new(move |_| {
            let running = cancel_file_busy.load(std::sync::atomic::Ordering::SeqCst);
            if running {
                cancel_file.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            Ok(json!({"cancelled": running}))
        }),
    )?;
    let cancel_install = install_state.clone();
    d.register(
        "voice.cancel_model_install",
        Box::new(move |_| {
            let running = cancel_install.running.load(std::sync::atomic::Ordering::SeqCst);
            if running {
                cancel_install.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            Ok(json!({"cancelled": running}))
        }),
    )?;
    let catalog_dir = data_dir.clone();
    d.register(
        "voice.model_catalog",
        Box::new(move |_| {
            // Known local ASR models; `installed` means the model + tokens are present on disk.
            let models: Vec<Value> = [
                ("SajjadMajdi/shenava-koochik-fa-int8", "Shenava Koochik (int8)"),
                ("Reza2kn/Shenava-Koochik-v1.0-sherpa-onnx", "Shenava Koochik (fp32)"),
            ]
            .iter()
            .map(|(id, label)| {
                let hf = std::env::var_os("HF_HUB_CACHE").map(PathBuf::from);
                let installed =
                    resolve_asr_model_with_cache(&catalog_dir, id, hf.as_deref()).is_ok();
                json!({"engine_id": "shenava", "model_id": id, "label": label, "installed": installed})
            })
            .collect();
            let (running, last) = catalog_install.status();
            Ok(json!({"available": true, "installable": true, "models": models,
                "install": {"running": running, "last": last}}))
        }),
    )?;
    let c = console.clone();
    d.register(
        "console.report",
        Box::new(move |r| {
            let message = p(r, "message").and_then(Value::as_str).unwrap_or_default();
            let level = match p(r, "level").and_then(Value::as_str) {
                Some("warning") => "warning",
                _ => "error",
            };
            c.record(level, &format!("screen: {}", safe_report(message)));
            Ok(json!({"recorded": true}))
        }),
    )?;
    let c = console.clone();
    d.register(
        "console.snapshot",
        Box::new(move |r| {
            let limit = p(r, "limit").and_then(Value::as_u64).unwrap_or(200) as usize;
            let query = p(r, "query").and_then(Value::as_str).unwrap_or("");
            let level = p(r, "level").and_then(Value::as_str).unwrap_or("all");
            Ok(json!({"entries": c.snapshot(limit, query, level)}))
        }),
    )?;
    d.register(
        "console.clear",
        Box::new(move |_| {
            console.clear();
            Ok(json!({"cleared": true}))
        }),
    )?;
    // Status-only surface: all Game Mode capabilities remain denied until an owner exists.
    fixed(d, "game_mode.permissions", game_mode_permissions())?;
    let hh = h;
    let mcp_dir = data_dir.clone();
    d.register(
        "mcp.list",
        Box::new(move |_| {
            let mode = hh
                .get("mcp_mode", None)
                .ok()
                .unwrap_or(Value::Null);
            let cfg = crate::mcp_config_store::load(&mcp_dir);
            let lvl = |n: u8| match n {
                kira_app::mcp_config::LEVEL_READ => "read",
                kira_app::mcp_config::LEVEL_ACTION => "action",
                _ => "sensitive",
            };
            let servers: Vec<Value> = cfg
                .servers
                .values()
                .map(|s| {
                    json!({
                        "name": s.name,
                        "transport": if s.url.is_empty() { "stdio" } else { "http" },
                        "default_level": lvl(s.default_level),
                        "max_tools": s.max_tools,
                        "timeout_secs": s.timeout_secs,
                        "keywords": s.keywords,
                    })
                })
                .collect();
            let agents: Vec<Value> = cfg
                .agents
                .values()
                .map(|a| json!({"name": a.name, "keywords": a.keywords, "timeout_secs": a.timeout_secs}))
                .collect();
            let error = if cfg.error.is_empty() { Value::Null } else { json!(cfg.error) };
            Ok(json!({"available": false, "reason": "mcp_runtime_unavailable", "mode": mode, "servers": servers, "agents": agents, "error": error}))
        }),
    )
}


#[cfg(test)]
mod game_mode_policy_tests {
    use super::*;

    #[test]
    fn game_mode_remains_fail_closed_without_an_owner() {
        let permissions = game_mode_permissions();
        for key in ["allowed", "capture", "ocr", "commentary"] {
            assert_eq!(permissions[key], false, "{key} must remain denied");
        }
        assert_eq!(permissions.as_object().map(|fields| fields.len()), Some(5), "Game Mode must expose only its active policy fields");
        assert_eq!(permissions["reason"], "no_game_mode_owner");
    }
}

#[cfg(test)]
mod secret_copy_tests {
    use super::usable_secret_lease;
    use kira_app::credentials::SecretLease;

    #[test]
    fn device_or_route_change_stops_an_opening_session_too() {
        assert!(super::voice_session_in_progress(false, true));
        assert!(super::voice_session_in_progress(true, false));
        assert!(!super::voice_session_in_progress(false, false));
    }

    #[test]
    fn usable_secret_lease_is_retained_without_copying_its_buffer() {
        let lease = SecretLease::new(b"abc123".to_vec()).unwrap();
        let original_buffer = lease.as_bytes().as_ptr();
        let retained = usable_secret_lease(lease)
            .expect("usable lease should be retained");
        assert_eq!(retained.as_str(), Ok("abc123"));
        assert_eq!(
            retained.as_bytes().as_ptr(),
            original_buffer,
            "validating the lease must preserve its original zeroizing allocation"
        );
    }

    #[test]
    fn blank_and_invalid_utf8_secrets_are_rejected() {
        assert!(usable_secret_lease(SecretLease::new(b"  \n".to_vec()).unwrap()).is_none());
        assert!(
            usable_secret_lease(SecretLease::new(vec![0xff, 0xfe, b'k']).unwrap()).is_none(),
            "invalid UTF-8 must be rejected without creating a String copy"
        );
    }
}

#[cfg(test)]
mod live_provider_default_tests {
    use super::{enabled_google_leases, live_provider_or_default, DEFAULT_LIVE_PROVIDER};
    use kira_app::credentials::SecretLease;

    #[test]
    fn an_empty_live_provider_means_the_built_in_google_provider() {
        assert_eq!(DEFAULT_LIVE_PROVIDER, "google");
        assert_eq!(live_provider_or_default(""), "google");
        assert_eq!(live_provider_or_default("  \n"), "google");
    }

    #[test]
    fn an_explicit_live_provider_is_kept() {
        assert_eq!(live_provider_or_default(" custom-x "), "custom-x");
        assert_eq!(live_provider_or_default("google"), "google");
    }

    #[test]
    fn live_model_defaults_to_4_live_and_preserves_explicit_owner_selection() {
        assert_eq!(super::configured_live_model(None), "gemini-4-live");
        assert_eq!(super::configured_live_model(Some(String::new())), "gemini-4-live");
        assert_eq!(super::configured_live_model(Some("  ".into())), "gemini-4-live");
        assert_eq!(super::configured_live_model(Some("models/gemini-live-1".into())), "gemini-4-live");
        assert_eq!(super::configured_live_model(Some("gemini-4-live".into())), "gemini-4-live");
        assert_eq!(super::configured_live_model(Some("gemini-3.8-live".into())), "gemini-4-live");
        assert_eq!(super::configured_live_model(Some("gemini-live-custom".into())), "gemini-live-custom");
    }

    #[test]
    fn all_switched_on_google_keys_are_kept_in_slot_order() {
        let leases = vec![
            SecretLease::new(b"#key-off".to_vec()).unwrap(),
            SecretLease::new(b"  \n".to_vec()).unwrap(),
            SecretLease::new(vec![0xff, 0xfe]).unwrap(),
            SecretLease::new(b"key-on".to_vec()).unwrap(),
            SecretLease::new(b"key-later".to_vec()).unwrap(),
        ];
        let chosen = enabled_google_leases(leases);
        assert_eq!(chosen.len(), 2);
        assert_eq!(chosen[0].as_str(), Ok("key-on"));
        assert_eq!(chosen[1].as_str(), Ok("key-later"));
    }

    #[test]
    fn no_google_key_means_no_live_key() {
        assert!(enabled_google_leases(Vec::new()).is_empty());
        let only_off = vec![SecretLease::new(b"#key-off".to_vec()).unwrap()];
        assert!(enabled_google_leases(only_off).is_empty());
    }
}

#[cfg(test)]
mod asr_host_resolution_tests {
    use super::locate_asr_host;

    #[test]
    fn installed_layout_resolves_without_repository_root() {
        let root = tempfile::tempdir().unwrap();
        let install_dir = root.path().join("Program Files").join("AOne");
        std::fs::create_dir_all(&install_dir).unwrap();
        let bundled = install_dir.join("kira_voice_asr_host.exe");
        std::fs::write(&bundled, b"stub").unwrap();

        let resolved = locate_asr_host(
            "kira_voice_asr_host.exe",
            Some(&install_dir),
            Some(&install_dir),
            None,
        )
        .unwrap();
        assert_eq!(resolved, bundled.canonicalize().unwrap());
    }

    #[test]
    fn exe_adjacent_sidecar_wins_over_repository_fallback() {
        let root = tempfile::tempdir().unwrap();
        let install_dir = root.path().join("install");
        let repo = root.path().join("repo");
        std::fs::create_dir_all(&install_dir).unwrap();
        std::fs::create_dir_all(repo.join("rust").join("target").join("release")).unwrap();
        let adjacent = install_dir.join("kira_voice_asr_host.exe");
        let repo_binary = repo
            .join("rust")
            .join("target")
            .join("release")
            .join("kira_voice_asr_host.exe");
        std::fs::write(&adjacent, b"adjacent").unwrap();
        std::fs::write(&repo_binary, b"repo").unwrap();

        let resolved = locate_asr_host(
            "kira_voice_asr_host.exe",
            None,
            Some(&install_dir),
            Some(&repo),
        )
        .unwrap();
        assert_eq!(resolved, adjacent.canonicalize().unwrap());
    }

    #[test]
    fn development_repository_fallback_still_resolves_target_binary() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        let target_dir = repo.join("rust").join("target").join("debug");
        std::fs::create_dir_all(&target_dir).unwrap();
        let binary = target_dir.join("kira_voice_asr_host.exe");
        std::fs::write(&binary, b"stub").unwrap();

        let resolved = locate_asr_host(
            "kira_voice_asr_host.exe",
            None,
            Some(&repo.join("ui").join("src-tauri").join("target").join("debug")),
            Some(&repo),
        )
        .unwrap();
        assert_eq!(resolved, binary.canonicalize().unwrap());
    }

    #[test]
    fn missing_sidecar_fails_closed_even_when_install_directories_exist() {
        let root = tempfile::tempdir().unwrap();
        let install_dir = root.path().join("install");
        std::fs::create_dir_all(&install_dir).unwrap();
        let error = locate_asr_host(
            "kira_voice_asr_host.exe",
            Some(&install_dir),
            Some(&install_dir),
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "voice.configuration");
    }
}
