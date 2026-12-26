//! Single application-level owner for Local and Gemini Live Voice.
//!
//! Exactly one session can own the microphone and speaker. Hardware is opened only
//! on an explicit request; application startup/recovery never claims an audio device.
use crate::crash_evidence::CrashEvidenceHandle;
use crate::credentials::SecretLease;
use crate::settings::{SettingsError, SettingsReader};
use aone_core::boundary::IntoEnvelope;
use aone_voice_runtime::{
    resolve_voice_route, AsrExitKind, AsrExitObserver, AudioError, AudioSpec, LocalVoiceConfig,
    LocalVoiceEvent, LocalVoiceMetrics, LocalVoiceRuntime, RouteCapabilities, RouteDecision,
    TtsEngine, TtsEngineKind, TtsProfileSnapshot, TtsProsodySnapshot, VoiceRoute,
};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoicePhase {
    Built,
    Recovered,
    Ready,
    Stopping,
    Stopped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VoiceRuntimeStatus {
    pub phase: VoicePhase,
    pub opening: bool,
    pub active_route: Option<VoiceRoute>,
    pub last_error_code: Option<&'static str>,
    pub last_error_message: Option<&'static str>,
    pub last_error_detail: Option<String>,
}

#[derive(Clone, Debug)]
pub struct VoiceSpeakRequest {
    pub text: String,
    pub character_id: String,
    /// Optional per-utterance override; absent values come from Rust Settings.
    pub rate_milli: Option<u16>,
    pub volume_milli: Option<u16>,
    pub pitch_milli: i16,
    pub length_scale_milli: u16,
    pub noise_scale_milli: u16,
    pub noise_w_milli: u16,
    pub comma_pause_ms: u16,
    pub sentence_pause_ms: u16,
}

impl VoiceSpeakRequest {
    pub fn new(text: impl Into<String>, character_id: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            character_id: character_id.into(),
            rate_milli: None,
            volume_milli: None,
            pitch_milli: 0,
            length_scale_milli: 1000,
            noise_scale_milli: 667,
            noise_w_milli: 800,
            comma_pause_ms: 125,
            sentence_pause_ms: 265,
        }
    }
}

/// Fully resolved, immutable settings snapshot for one character's TTS request.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedVoiceProfile {
    pub character_id: String,
    pub engine: String,
    pub voice_id: Option<String>,
    pub model_id: Option<String>,
    pub fallback_model_id: Option<String>,
    pub rate_milli: u16,
    pub volume_milli: u16,
}

impl ResolvedVoiceProfile {
    pub fn from_settings(
        character_id: &str,
        character_profile: &Value,
        default_engine: &Value,
        legacy_engine: &Value,
        global_rate: &Value,
        global_volume: &Value,
        default_model: &Value,
        cloud_model: &Value,
    ) -> Result<Self, VoiceError> {
        let character_id = character_id.trim().to_ascii_lowercase();
        if character_id.is_empty()
            || character_id.len() > 80
            || !character_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(VoiceError::InvalidConfiguration);
        }

        let profile = character_profile.as_object();
        let profile_engine = profile
            .and_then(|values| values.get("engine").or_else(|| values.get("backend")))
            .and_then(Value::as_str)
            .unwrap_or("");
        let configured_engine = first_non_empty(&[
            profile_engine,
            default_engine.as_str().unwrap_or(""),
            legacy_engine.as_str().unwrap_or(""),
            "piper",
        ])
        .to_ascii_lowercase();
        let engine = match configured_engine.as_str() {
            "cloud" | "cloudwav" | "gemini" | "gemini_cloud" | "gemini_tts" | "google_cloud"
            | "cloud_wav" => "cloud_wav".to_owned(),
            _ => configured_engine,
        };

        let voice_id = profile
            .and_then(|values| values.get("voice_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let local_model = default_model
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let cloud_model = cloud_model
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let model_id = match engine.as_str() {
            "kitten" => profile
                .and_then(|values| values.get("model"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .or_else(|| voice_id.clone())
                .or_else(|| Some("mini".to_owned())),
            "cloud_wav" => cloud_model.clone(),
            _ => match voice_id.as_deref() {
                Some("mana") => None,
                Some(value) => Some(value.to_owned()),
                None => local_model.clone(),
            },
        };

        let rate = global_rate.as_i64().unwrap_or(0).clamp(-50, 50);
        let rate_milli = (1000_i64 + rate * 10).clamp(500, 1500) as u16;
        let volume = global_volume
            .as_f64()
            .filter(|value| value.is_finite())
            .unwrap_or(0.9);
        let volume_milli = (volume.clamp(0.0, 2.0) * 1000.0).round() as u16;

        Ok(Self {
            character_id,
            engine,
            voice_id,
            model_id,
            fallback_model_id: local_model,
            rate_milli,
            volume_milli,
        })
    }
}

/// Reads the scoped per-character TTS setting from the single Rust Settings owner.
pub trait VoiceProfileProvider: Send + Sync {
    fn resolve_profile(&self, character_id: &str) -> Result<ResolvedVoiceProfile, VoiceError>;
}

pub struct SettingsVoiceProfileProvider<R> {
    settings: R,
}

impl<R: SettingsReader> SettingsVoiceProfileProvider<R> {
    pub fn new(settings: R) -> Self {
        Self { settings }
    }
}

impl<R: SettingsReader> VoiceProfileProvider for SettingsVoiceProfileProvider<R> {
    fn resolve_profile(&self, character_id: &str) -> Result<ResolvedVoiceProfile, VoiceError> {
        let character_id = character_id.trim().to_ascii_lowercase();
        let keys = [
            "character_voice",
            "default_tts_backend",
            "tts_engine",
            "voice_rate",
            "voice_volume",
            "local_voice_tts_model",
            "gemini_tts_model",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
        let values = self
            .settings
            .get_many(&keys, Some(&character_id))
            .map_err(VoiceError::Settings)?;
        let value = |key: &str| {
            values
                .get(key)
                .cloned()
                .ok_or_else(|| VoiceError::Settings(SettingsError::NotReady))
        };
        let (profile, default_engine, legacy_engine, rate, volume, default_model, cloud_model) = (
            value("character_voice")?,
            value("default_tts_backend")?,
            value("tts_engine")?,
            value("voice_rate")?,
            value("voice_volume")?,
            value("local_voice_tts_model")?,
            value("gemini_tts_model")?,
        );

        ResolvedVoiceProfile::from_settings(
            &character_id,
            &profile,
            &default_engine,
            &legacy_engine,
            &rate,
            &volume,
            &default_model,
            &cloud_model,
        )
    }
}

fn contains_arabic_script(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(
            character as u32,
            0x0600..=0x06ff
                | 0x0750..=0x077f
                | 0x08a0..=0x08ff
                | 0xfb50..=0xfdff
                | 0xfe70..=0xfeff
        )
    })
}

fn first_non_empty<'a>(values: &[&'a str]) -> &'a str {
    values
        .iter()
        .copied()
        .find(|value| !value.trim().is_empty())
        .unwrap_or("piper")
}

/// Ephemeral Gemini Live connection input. The API key is never formatted, logged or
/// persisted by this service; callers obtain it from the secure provider adapter.
pub struct GeminiLiveConfig {
    pub api_key: SecretLease,
    /// Additional enabled Google keys, kept as zeroizing leases for ordered Live failover.
    pub fallback_api_keys: Vec<SecretLease>,
    /// Optional model used only after the primary model fails with every configured key.
    pub fallback_model: Option<String>,
    pub setup_payload: String,
    pub input_device: String,
    pub output_device: String,
    pub mic_gain: f32,
    pub output_gain: f32,
}

impl GeminiLiveConfig {
    fn validate(&self) -> Result<(), VoiceError> {
        if self
            .api_key
            .as_str()
            .map(|key| key.trim().is_empty() || key.len() > 4096)
            .unwrap_or(true)
        {
            return Err(VoiceError::InvalidConfiguration);
        }
        if self.setup_payload.is_empty() || self.setup_payload.len() > 128 * 1024 {
            return Err(VoiceError::InvalidConfiguration);
        }
        if self.input_device.len() > 512 || self.output_device.len() > 512 {
            return Err(VoiceError::InvalidConfiguration);
        }
        if !self.mic_gain.is_finite() || !self.output_gain.is_finite() {
            return Err(VoiceError::InvalidConfiguration);
        }
        Ok(())
    }
}

/// Application-owned port for the optional live Voice transport. The concrete audio/Google
/// bridge is supplied by the Host composition root, never imported by this crate.
pub trait LiveVoiceTransport: Send {
    fn send_video_frame(&self, jpeg: &[u8]) -> bool;
    fn clear_video_frame(&self);
    fn drain_events(&self) -> Vec<String>;
    fn interrupt(&self) -> Result<u64, VoiceError>;
    fn output_level(&self) -> f32;
    fn is_stopped(&self) -> bool;
    /// Why the transport last lost its session, when it knows.
    fn failure_reason(&self) -> Option<String> {
        None
    }
}

/// Host-owned factory for the live transport implementation.
pub trait LiveVoiceTransportFactory: Send + Sync {
    fn start(
        &self,
        config: GeminiLiveConfig,
        cancel: Arc<AtomicBool>,
    ) -> Result<Box<dyn LiveVoiceTransport>, VoiceError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceError {
    NotReady,
    AlreadyOpen,
    Opening,
    NotOpen,
    WrongRoute,
    InvalidConfiguration,
    LockPoisoned,
    OpenPanicked,
    LiveInitializationFailed,
    LiveInitializationFailedWithDetail(String),
    LiveOperationFailed,
    Backend(AudioError),
    Settings(SettingsError),
    ProfileUnavailable,
    UnsupportedTtsEngine(String),
}

impl std::fmt::Display for VoiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReady => f.write_str("Voice service is not ready"),
            Self::AlreadyOpen => f.write_str("A Voice session is already open"),
            Self::Opening => f.write_str("A Voice session is currently opening"),
            Self::NotOpen => f.write_str("No Voice session is open"),
            Self::WrongRoute => {
                f.write_str("The operation is not supported by the active Voice route")
            }
            Self::InvalidConfiguration => f.write_str("Voice configuration is invalid"),
            Self::LockPoisoned => f.write_str("Voice service state is unavailable"),
            Self::OpenPanicked => f.write_str("Local Voice initialization failed unexpectedly"),
            Self::LiveInitializationFailed | Self::LiveInitializationFailedWithDetail(_) => {
                f.write_str("Gemini Live could not be initialized")
            }
            Self::LiveOperationFailed => f.write_str("The Gemini Live operation failed"),
            Self::Backend(error) => write!(f, "{error}"),
            Self::Settings(error) => write!(f, "Voice settings are unavailable: {error}"),
            Self::ProfileUnavailable => {
                f.write_str("Per-character Voice settings are not connected")
            }
            Self::UnsupportedTtsEngine(engine) => write!(
                f,
                "The Local Rust Voice runtime does not support TTS engine '{engine}'"
            ),
        }
    }
}

impl std::error::Error for VoiceError {}

impl IntoEnvelope for VoiceError {
    fn code(&self) -> &'static str {
        match self {
            Self::NotReady => "voice.not_ready",
            Self::AlreadyOpen => "voice.already_open",
            Self::Opening => "voice.opening",
            Self::NotOpen => "voice.not_open",
            Self::WrongRoute => "voice.wrong_route",
            Self::InvalidConfiguration => "voice.invalid_configuration",
            Self::LockPoisoned => "voice.state_unavailable",
            Self::OpenPanicked => "voice.initialization_failed",
            Self::LiveInitializationFailed | Self::LiveInitializationFailedWithDetail(_) => {
                "voice.live_initialization_failed"
            }
            Self::LiveOperationFailed => "voice.live_operation_failed",
            Self::Backend(_) => "voice.backend",
            Self::Settings(_) => "voice.settings",
            Self::ProfileUnavailable => "voice.profile_unavailable",
            Self::UnsupportedTtsEngine(_) => "voice.unsupported_tts_engine",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::NotReady => "Voice is not ready.",
            Self::AlreadyOpen => "A Voice session is already active.",
            Self::Opening => "Voice is changing state. Try again shortly.",
            Self::NotOpen => "No Voice session is active.",
            Self::WrongRoute => "The operation is not supported by the active Voice route.",
            Self::InvalidConfiguration => "Voice configuration is invalid.",
            Self::LockPoisoned => "Voice is temporarily unavailable.",
            Self::OpenPanicked => "Voice could not be initialized.",
            Self::LiveInitializationFailed | Self::LiveInitializationFailedWithDetail(_) => {
                "Gemini Live could not be initialized."
            }
            Self::LiveOperationFailed => "The Voice operation could not be completed.",
            Self::Backend(_) | Self::Settings(_) => "The Voice operation could not be completed.",
            Self::ProfileUnavailable => "Per-character Voice settings are not available.",
            Self::UnsupportedTtsEngine(_) => {
                "The selected voice engine is not supported by this Local runtime."
            }
        }
    }
}

impl VoiceError {
    fn diagnostic_detail(&self) -> Option<&str> {
        match self {
            Self::LiveInitializationFailedWithDetail(detail) => Some(detail.as_str()),
            _ => None,
        }
    }
}

enum ActiveVoiceSession {
    Local(LocalVoiceRuntime),
    GeminiLive(Box<dyn LiveVoiceTransport>),
}

impl ActiveVoiceSession {
    fn route(&self) -> VoiceRoute {
        match self {
            Self::Local(_) => VoiceRoute::Local,
            Self::GeminiLive(_) => VoiceRoute::GeminiLive,
        }
    }
}

struct VoiceState {
    phase: VoicePhase,
    opening: bool,
    cancel_requested: bool,
    open_cancel: Option<Arc<AtomicBool>>,
    last_error_code: Option<&'static str>,
    last_error_message: Option<&'static str>,
    last_error_detail: Option<String>,
    session: Option<ActiveVoiceSession>,
}

struct SharedVoiceState {
    state: Mutex<VoiceState>,
    changed: Condvar,
}

pub type VoiceTtsEngineFactory =
    dyn Fn(AudioSpec) -> Result<Box<dyn TtsEngine>, AudioError> + Send + Sync;

/// Non-blocking child-process exit callback passed to an observer-aware TTS factory.
pub type VoiceProcessExitObserver = Arc<dyn Fn(Option<i32>) + Send + Sync>;
pub type VoiceTtsEngineFactoryWithExitObserver = dyn Fn(AudioSpec, VoiceProcessExitObserver) -> Result<Box<dyn TtsEngine>, AudioError>
    + Send
    + Sync;

#[derive(Clone)]
pub struct VoiceHandle {
    shared: Arc<SharedVoiceState>,
    profile_provider: Option<Arc<dyn VoiceProfileProvider>>,
    tts_engine_factory: Option<Arc<VoiceTtsEngineFactory>>,
    tts_engine_factory_with_exit_observer: Option<Arc<VoiceTtsEngineFactoryWithExitObserver>>,
    live_transport_factory: Option<Arc<dyn LiveVoiceTransportFactory>>,
    crash_evidence: Option<CrashEvidenceHandle>,
    events: Arc<Mutex<VecDeque<Value>>>,
    last_turn: VoiceTurnSlot,
}

/// (end of speech, final transcript) of the newest completed local turn, not yet claimed (OPT-064).
type VoiceTurnSlot = Arc<Mutex<Option<(std::time::Instant, std::time::Instant)>>>;

fn claim_turn(
    slot: &VoiceTurnSlot,
    max_age: Duration,
    now: std::time::Instant,
) -> Option<(std::time::Instant, std::time::Instant)> {
    let turn = slot.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    (now.saturating_duration_since(turn.1) <= max_age).then_some(turn)
}

pub fn plan_voice_route(
    requested: VoiceRoute,
    local_ready: bool,
    gemini_live_ready: bool,
    allow_local_fallback: bool,
) -> Result<RouteDecision, VoiceError> {
    resolve_voice_route(
        requested,
        RouteCapabilities {
            local_ready,
            gemini_live_ready,
            allow_local_fallback,
        },
    )
    .map_err(VoiceError::Backend)
}

impl VoiceHandle {
    /// Claim the newest local turn's clocks once, so its chat request can start at end of speech.
    pub fn take_turn_clock(
        &self,
        max_age: Duration,
    ) -> Option<(std::time::Instant, std::time::Instant)> {
        claim_turn(&self.last_turn, max_age, std::time::Instant::now())
    }

    pub fn drain_events(&self, limit: usize) -> Result<Vec<Value>, VoiceError> {
        let mut events = self.events.lock().map_err(|_| VoiceError::LockPoisoned)?;
        let count = limit.clamp(1, 128).min(events.len());
        Ok(events.drain(..count).collect())
    }

    fn lock(&self) -> Result<MutexGuard<'_, VoiceState>, VoiceError> {
        self.shared
            .state
            .lock()
            .map_err(|_| VoiceError::LockPoisoned)
    }

    fn begin_open(&self) -> Result<Arc<AtomicBool>, VoiceError> {
        let mut state = self.lock()?;
        if state.phase != VoicePhase::Ready {
            return Err(VoiceError::NotReady);
        }
        if state.opening {
            return Err(VoiceError::Opening);
        }
        if state.session.is_some() {
            return Err(VoiceError::AlreadyOpen);
        }
        state.opening = true;
        state.cancel_requested = false;
        let cancel = Arc::new(AtomicBool::new(false));
        state.open_cancel = Some(Arc::clone(&cancel));
        state.last_error_code = None;
        state.last_error_message = None;
        state.last_error_detail = None;
        Ok(cancel)
    }

    fn record_error(&self, error: &VoiceError) {
        if let Ok(mut state) = self.shared.state.lock() {
            state.last_error_code = Some(error.code());
            state.last_error_message = Some(error.safe_message());
            state.last_error_detail = error.diagnostic_detail().map(str::to_owned);
            self.shared.changed.notify_all();
        }
        enqueue_voice_event(
            &self.events,
            json!({
                "kind": "error",
                "code": error.code(),
                "message": error.safe_message()
            }),
        );
    }

    fn finish_open(
        &self,
        opened: Result<ActiveVoiceSession, VoiceError>,
    ) -> Result<(), VoiceError> {
        let mut state = match self.shared.state.lock() {
            Ok(state) => state,
            Err(poisoned) => {
                let mut state = poisoned.into_inner();
                state.opening = false;
                state.phase = VoicePhase::Stopped;
                state.open_cancel = None;
                state.session.take();
                self.shared.changed.notify_all();
                return Err(VoiceError::LockPoisoned);
            }
        };
        state.opening = false;
        state.open_cancel = None;
        let result = match opened {
            Ok(session) if state.phase == VoicePhase::Ready && !state.cancel_requested => {
                enqueue_voice_event(
                    &self.events,
                    json!({
                        "kind": "started",
                        "route": session.route().as_str()
                    }),
                );
                state.session = Some(session);
                state.cancel_requested = false;
                state.last_error_code = None;
                state.last_error_message = None;
                state.last_error_detail = None;
                Ok(())
            }
            Ok(session) => {
                let cancelled = state.cancel_requested;
                state.cancel_requested = false;
                state.phase = if cancelled {
                    VoicePhase::Ready
                } else {
                    VoicePhase::Stopped
                };
                state.last_error_code = Some("voice.not_ready");
                state.last_error_message = Some("Voice start was cancelled.");
                state.last_error_detail = None;
                enqueue_voice_event(
                    &self.events,
                    json!({
                        "kind": "cancelled",
                        "code": "voice.not_ready",
                        "message": "Voice start was cancelled."
                    }),
                );
                drop(state);
                drop(session);
                self.shared.changed.notify_all();
                return Err(VoiceError::NotReady);
            }
            Err(_error) if state.cancel_requested => {
                state.cancel_requested = false;
                state.phase = VoicePhase::Ready;
                state.last_error_code = Some("voice.not_ready");
                state.last_error_message = Some("Voice start was cancelled.");
                state.last_error_detail = None;
                enqueue_voice_event(
                    &self.events,
                    json!({
                        "kind": "cancelled",
                        "code": "voice.not_ready",
                        "message": "Voice start was cancelled."
                    }),
                );
                Err(VoiceError::NotReady)
            }
            Err(error) => {
                state.last_error_code = Some(error.code());
                state.last_error_message = Some(error.safe_message());
                state.last_error_detail = error.diagnostic_detail().map(str::to_owned);
                enqueue_voice_event(
                    &self.events,
                    json!({
                        "kind": "error",
                        "code": error.code(),
                        "message": error.safe_message()
                    }),
                );
                if state.phase == VoicePhase::Stopping {
                    state.phase = VoicePhase::Stopped;
                }
                Err(error)
            }
        };
        self.shared.changed.notify_all();
        result
    }

    fn local_mut(state: &mut VoiceState) -> Result<&mut LocalVoiceRuntime, VoiceError> {
        if state.phase != VoicePhase::Ready {
            return Err(VoiceError::NotReady);
        }
        match state.session.as_mut().ok_or(VoiceError::NotOpen)? {
            ActiveVoiceSession::Local(runtime) => Ok(runtime),
            ActiveVoiceSession::GeminiLive(_) => Err(VoiceError::WrongRoute),
        }
    }

    fn live(state: &VoiceState) -> Result<&dyn LiveVoiceTransport, VoiceError> {
        if state.phase != VoicePhase::Ready {
            return Err(VoiceError::NotReady);
        }
        match state.session.as_ref().ok_or(VoiceError::NotOpen)? {
            ActiveVoiceSession::GeminiLive(runtime) => Ok(runtime.as_ref()),
            ActiveVoiceSession::Local(_) => Err(VoiceError::WrongRoute),
        }
    }

    pub fn status(&self) -> Result<VoiceRuntimeStatus, VoiceError> {
        let state = self.lock()?;
        Ok(VoiceRuntimeStatus {
            phase: state.phase,
            opening: state.opening,
            active_route: state.session.as_ref().map(ActiveVoiceSession::route),
            last_error_code: state.last_error_code,
            last_error_message: state.last_error_message,
            last_error_detail: state.last_error_detail.clone(),
        })
    }

    pub fn open_local(&self, config: LocalVoiceConfig) -> Result<(), VoiceError> {
        let _cancel = self.begin_open()?;
        let factory = self.tts_engine_factory.as_ref().map(Arc::clone);
        let observer_factory = self
            .tts_engine_factory_with_exit_observer
            .as_ref()
            .map(Arc::clone);
        let exit_observer = self.piper_process_exit_observer();
        let asr_exit_observer = self.asr_exit_observer();
        let opened = catch_unwind(AssertUnwindSafe(|| match (factory, observer_factory) {
            (Some(factory), _) => LocalVoiceRuntime::open_with_tts_engine_and_exit_observer(
                config,
                move |spec| factory(spec),
                Arc::clone(&asr_exit_observer),
            ),
            (None, Some(factory)) => LocalVoiceRuntime::open_with_tts_engine_and_exit_observer(
                config,
                move |spec| factory(spec, Arc::clone(&exit_observer)),
                Arc::clone(&asr_exit_observer),
            ),
            (None, None) => LocalVoiceRuntime::open_with_piper_and_exit_observers(
                config,
                move |exit_code| exit_observer(exit_code),
                asr_exit_observer,
            ),
        }));
        let opened = match opened {
            Ok(result) => result
                .map(ActiveVoiceSession::Local)
                .map_err(VoiceError::Backend),
            Err(_) => Err(VoiceError::OpenPanicked),
        };
        self.finish_open(opened)
    }

    pub fn open_gemini_live(&self, config: GeminiLiveConfig) -> Result<(), VoiceError> {
        if let Err(error) = config.validate() {
            self.record_error(&error);
            return Err(error);
        }
        let Some(factory) = self.live_transport_factory.as_ref().map(Arc::clone) else {
            let error = VoiceError::LiveInitializationFailed;
            self.record_error(&error);
            return Err(error);
        };
        let cancel = self.begin_open()?;
        let opened = catch_unwind(AssertUnwindSafe(|| factory.start(config, cancel)));
        let opened = match opened {
            Ok(Ok(runtime)) => Ok(ActiveVoiceSession::GeminiLive(runtime)),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(VoiceError::LiveInitializationFailed),
        };
        self.finish_open(opened)
    }

    /// Resolve the requested route using explicit configuration availability. Local
    /// fallback is used only when the caller has enabled it.
    pub fn open_route(
        &self,
        requested: VoiceRoute,
        local_config: Option<LocalVoiceConfig>,
        live_config: Option<GeminiLiveConfig>,
        allow_local_fallback: bool,
    ) -> Result<RouteDecision, VoiceError> {
        let decision = match plan_voice_route(
            requested,
            local_config.is_some(),
            live_config.is_some() && self.live_transport_factory.is_some(),
            allow_local_fallback,
        ) {
            Ok(decision) => decision,
            Err(error) => {
                self.record_error(&error);
                return Err(error);
            }
        };
        match decision.active {
            VoiceRoute::Local => {
                let config = local_config.ok_or(VoiceError::InvalidConfiguration)?;
                self.open_local(config)?;
                Ok(decision)
            }
            VoiceRoute::GeminiLive => {
                let config = live_config.ok_or(VoiceError::InvalidConfiguration)?;
                match self.open_gemini_live(config) {
                    Ok(()) => Ok(decision),
                    Err(VoiceError::NotReady) => Err(VoiceError::NotReady),
                    Err(_error)
                        if requested == VoiceRoute::GeminiLive
                            && allow_local_fallback
                            && local_config.is_some() =>
                    {
                        let local = local_config.ok_or(VoiceError::InvalidConfiguration)?;
                        self.open_local(local)?;
                        Ok(RouteDecision {
                            requested,
                            active: VoiceRoute::Local,
                            fallback_reason: Some("gemini_live_unavailable"),
                        })
                    }
                    Err(error) => Err(error),
                }
            }
        }
    }

    pub fn close_active(&self) -> Result<(), VoiceError> {
        let session = {
            let mut state = self.lock()?;
            if state.phase != VoicePhase::Ready {
                return Err(VoiceError::NotReady);
            }
            if state.opening {
                // Only the attempt is cancelled. The service stays Ready, otherwise every
                // later start/stop fails with voice.not_ready until the worker unwinds.
                state.cancel_requested = true;
                if let Some(cancel) = state.open_cancel.as_ref() {
                    cancel.store(true, Ordering::Release);
                }
                self.shared.changed.notify_all();
                // Give the worker a moment, so an immediate restart is not rejected.
                let _ = self.shared.changed.wait_timeout_while(
                    state,
                    std::time::Duration::from_secs(5),
                    |state| state.opening,
                );
                return Ok(());
            }
            state.session.take()
        };
        drop(session);
        Ok(())
    }

    /// Backward-compatible close operation for callers managing Local Voice.
    pub fn close_local(&self) -> Result<(), VoiceError> {
        {
            let state = self.lock()?;
            if state.phase != VoicePhase::Ready {
                return Err(VoiceError::NotReady);
            }
            if state.opening {
                return Err(VoiceError::Opening);
            }
            if matches!(
                state.session.as_ref(),
                Some(ActiveVoiceSession::GeminiLive(_))
            ) {
                return Err(VoiceError::WrongRoute);
            }
        }
        self.close_active()
    }

    pub fn resolved_profile(&self, character_id: &str) -> Result<ResolvedVoiceProfile, VoiceError> {
        let provider = self
            .profile_provider
            .as_ref()
            .ok_or(VoiceError::ProfileUnavailable)?;
        provider.resolve_profile(character_id)
    }

    pub fn speak(&self, request: VoiceSpeakRequest) -> Result<u64, VoiceError> {
        // Check session ownership before touching Settings, then re-check after the
        // profile snapshot is resolved so a concurrent close cannot race playback.
        {
            let state = self.lock()?;
            if state.phase != VoicePhase::Ready {
                return Err(VoiceError::NotReady);
            }
            match state.session.as_ref().ok_or(VoiceError::NotOpen)? {
                ActiveVoiceSession::Local(_) => {}
                ActiveVoiceSession::GeminiLive(_) => return Err(VoiceError::WrongRoute),
            }
        }

        let profile = self.resolved_profile(&request.character_id)?;
        // Kitten is English-only. Match the Python bridge contract: Persian/Arabic
        // text falls back to the same character's configured local Piper model.
        let fallback_to_piper = profile.engine == "kitten" && contains_arabic_script(&request.text);
        let engine = if fallback_to_piper {
            TtsEngineKind::Piper
        } else {
            match profile.engine.as_str() {
                "piper" => TtsEngineKind::Piper,
                "kitten" => TtsEngineKind::Kitten,
                "cloud_wav" => TtsEngineKind::CloudWav,
                other => return Err(VoiceError::UnsupportedTtsEngine(other.to_owned())),
            }
        };
        let has_tts_engine_factory = self.tts_engine_factory.is_some()
            || self.tts_engine_factory_with_exit_observer.is_some();
        if engine != TtsEngineKind::Piper && !has_tts_engine_factory {
            return Err(VoiceError::UnsupportedTtsEngine(profile.engine));
        }
        let (voice_id, model_id) = if fallback_to_piper {
            (None, profile.fallback_model_id)
        } else {
            (profile.voice_id, profile.model_id)
        };
        let snapshot = TtsProfileSnapshot {
            character_id: profile.character_id,
            engine,
            voice_id,
            model_id,
            rate_milli: request.rate_milli.unwrap_or(profile.rate_milli),
            volume_milli: request.volume_milli.unwrap_or(profile.volume_milli),
            prosody: TtsProsodySnapshot {
                pitch_milli: request.pitch_milli.clamp(-550, 550),
                length_scale_milli: request.length_scale_milli.clamp(500, 1500),
                noise_scale_milli: request.noise_scale_milli.clamp(500, 900),
                noise_w_milli: request.noise_w_milli.clamp(600, 950),
                comma_pause_ms: request.comma_pause_ms.min(1500),
                sentence_pause_ms: request.sentence_pause_ms.min(2500),
            },
        };

        let mut state = self.lock()?;
        Self::local_mut(&mut state)?
            .speak_with_profile(request.text, snapshot)
            .map_err(VoiceError::Backend)
    }

    pub fn set_muted(&self, muted: bool) -> Result<(), VoiceError> {
        let mut state = self.lock()?;
        Self::local_mut(&mut state)?.set_muted(muted);
        Ok(())
    }

    pub fn interrupt(&self) -> Result<u64, VoiceError> {
        let mut state = self.lock()?;
        if state.phase != VoicePhase::Ready {
            return Err(VoiceError::NotReady);
        }
        match state.session.as_mut().ok_or(VoiceError::NotOpen)? {
            ActiveVoiceSession::Local(runtime) => runtime.interrupt().map_err(VoiceError::Backend),
            ActiveVoiceSession::GeminiLive(runtime) => runtime
                .interrupt()
                .map_err(|_| VoiceError::LiveOperationFailed),
        }
    }

    pub fn poll_local(&self) -> Result<Vec<LocalVoiceEvent>, VoiceError> {
        let mut state = self.lock()?;
        Self::local_mut(&mut state)?
            .poll()
            .map_err(VoiceError::Backend)
    }

    pub fn local_metrics(&self) -> Result<LocalVoiceMetrics, VoiceError> {
        let mut state = self.lock()?;
        Self::local_mut(&mut state)?
            .metrics()
            .map_err(VoiceError::Backend)
    }

    pub fn send_live_video_frame(&self, jpeg: &[u8]) -> Result<bool, VoiceError> {
        let state = self.lock()?;
        Ok(Self::live(&state)?.send_video_frame(jpeg))
    }

    pub fn clear_live_video_frame(&self) -> Result<(), VoiceError> {
        let state = self.lock()?;
        Self::live(&state)?.clear_video_frame();
        Ok(())
    }

    /// Release a Live session whose transport has given up, so status stops claiming
    /// "ready" and the next start opens a new one. Returns the reason if it did.
    pub fn reap_stopped_live(&self) -> Option<String> {
        let (session, reason) = {
            let mut state = self.lock().ok()?;
            let reason = match state.session.as_ref() {
                Some(ActiveVoiceSession::GeminiLive(runtime)) if runtime.is_stopped() => runtime
                    .failure_reason()
                    .unwrap_or_else(|| "Gemini Live session ended".to_owned()),
                _ => return None,
            };
            state.last_error_code = Some("voice.live_operation_failed");
            state.last_error_message = Some("Gemini Live disconnected.");
            state.last_error_detail = Some(reason.clone());
            (state.session.take(), reason)
        };
        drop(session);
        enqueue_voice_event(
            &self.events,
            json!({
                "kind": "error",
                "code": "voice.live_operation_failed",
                "message": reason.clone()
            }),
        );
        Some(reason)
    }

    pub fn drain_live_events(&self) -> Result<Vec<String>, VoiceError> {
        let state = self.lock()?;
        Ok(Self::live(&state)?.drain_events())
    }

    pub fn live_output_level(&self) -> Result<f32, VoiceError> {
        let state = self.lock()?;
        Ok(Self::live(&state)?.output_level())
    }

    pub fn is_live_stopped(&self) -> Result<bool, VoiceError> {
        let state = self.lock()?;
        Ok(Self::live(&state)?.is_stopped())
    }

    fn asr_exit_observer(&self) -> AsrExitObserver {
        match self.crash_evidence.clone() {
            Some(evidence) => Arc::new(move |kind, name, exit_code| match kind {
                AsrExitKind::NativeWorker => {
                    let _ = evidence.try_record_worker_exit(name, exit_code);
                }
                AsrExitKind::ChildProcess => {
                    let _ = evidence.try_record_process_exit(name, exit_code);
                }
            }),
            None => Arc::new(|_, _, _| {}),
        }
    }

    fn piper_process_exit_observer(&self) -> VoiceProcessExitObserver {
        match self.crash_evidence.clone() {
            Some(evidence) => Arc::new(move |exit_code| {
                let _ = evidence.try_record_process_exit("piper_python_host", exit_code);
            }),
            None => Arc::new(|_| {}),
        }
    }
}

/// OPT-064: end-of-speech -> final-transcript clock. Sees event kinds and epochs only, never text.
#[derive(Default)]
struct TurnEndpointClock {
    ended: Option<(u64, std::time::Instant)>,
}

impl TurnEndpointClock {
    fn observe(&mut self, kind: &str, epoch: u64, now: std::time::Instant) -> Option<f64> {
        match (kind, self.ended) {
            ("speech_ended", _) => self.ended = Some((epoch, now)),
            ("transcript_final", Some((ended_epoch, at))) if ended_epoch == epoch => {
                self.ended = None;
                return Some(now.saturating_duration_since(at).as_secs_f64() * 1_000.0);
            }
            ("speech_started" | "asr_error", _) => self.ended = None,
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod turn_endpoint_clock_tests {
    use super::{claim_turn, TurnEndpointClock, VoiceTurnSlot};
    use std::time::{Duration, Instant};

    #[test]
    fn a_turn_clock_is_claimed_once_and_expires() {
        let t = Instant::now();
        let max = Duration::from_secs(30);
        let slot = VoiceTurnSlot::default();
        *slot.lock().unwrap() = Some((t, t));
        assert_eq!(claim_turn(&slot, max, t), Some((t, t)));
        assert_eq!(claim_turn(&slot, max, t), None);
        *slot.lock().unwrap() = Some((t, t));
        assert_eq!(claim_turn(&slot, max, t + Duration::from_secs(31)), None);
    }

    #[test]
    fn measures_only_a_final_of_the_same_uninterrupted_turn() {
        let t = Instant::now();
        let later = t + Duration::from_millis(250);
        let mut c = TurnEndpointClock::default();
        assert_eq!(c.observe("speech_ended", 1, t), None);
        assert_eq!(c.observe("transcript_final", 1, later), Some(250.0));
        assert_eq!(c.observe("transcript_final", 1, later), None);
        c.observe("speech_ended", 2, t);
        c.observe("speech_started", 3, t);
        assert_eq!(c.observe("transcript_final", 2, later), None);
    }
}

struct VoicePollerExitGuard {
    evidence: Option<CrashEvidenceHandle>,
    exit_code: Option<i32>,
}

impl Drop for VoicePollerExitGuard {
    fn drop(&mut self) {
        if let Some(exit_code) =
            crate::crash_evidence::abnormal_worker_exit(std::thread::panicking(), self.exit_code)
        {
            if let Some(evidence) = &self.evidence {
                let _ = evidence.try_record_worker_exit("voice_event_poller", Some(exit_code));
            }
        }
    }
}

pub struct VoiceRuntimeService {
    shared: Arc<SharedVoiceState>,
    profile_provider: Option<Arc<dyn VoiceProfileProvider>>,
    tts_engine_factory: Option<Arc<VoiceTtsEngineFactory>>,
    tts_engine_factory_with_exit_observer: Option<Arc<VoiceTtsEngineFactoryWithExitObserver>>,
    live_transport_factory: Option<Arc<dyn LiveVoiceTransportFactory>>,
    crash_evidence: Option<CrashEvidenceHandle>,
    events: Arc<Mutex<VecDeque<Value>>>,
    last_turn: VoiceTurnSlot,
    poller_stop: Arc<(Mutex<bool>, Condvar)>,
    poller: Option<JoinHandle<()>>,
    poller_done: Option<Receiver<()>>,
}

impl VoiceRuntimeService {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(SharedVoiceState {
                state: Mutex::new(VoiceState {
                    phase: VoicePhase::Built,
                    opening: false,
                    cancel_requested: false,
                    open_cancel: None,
                    last_error_code: None,
                    last_error_message: None,
                    last_error_detail: None,
                    session: None,
                }),
                changed: Condvar::new(),
            }),
            profile_provider: None,
            tts_engine_factory: None,
            tts_engine_factory_with_exit_observer: None,
            live_transport_factory: None,
            crash_evidence: None,
            events: Arc::new(Mutex::new(VecDeque::new())),
            last_turn: VoiceTurnSlot::default(),
            poller_stop: Arc::new((Mutex::new(false), Condvar::new())),
            poller: None,
            poller_done: None,
        }
    }

    pub fn with_profile_provider(mut self, provider: Arc<dyn VoiceProfileProvider>) -> Self {
        self.profile_provider = Some(provider);
        self
    }

    /// Installs the engine router used by Local Voice. One router owns Piper, Kitten
    /// and Cloud WAV adapters behind the existing single TTS scheduler.
    pub fn with_tts_engine_factory(mut self, factory: Arc<VoiceTtsEngineFactory>) -> Self {
        self.tts_engine_factory = Some(factory);
        self.tts_engine_factory_with_exit_observer = None;
        self
    }

    /// Installs a TTS factory that receives a non-blocking child-process exit observer.
    /// Piper adapters can pass the callback to PiperProcessBackend::with_exit_observer.
    pub fn with_tts_engine_factory_with_exit_observer(
        mut self,
        factory: Arc<VoiceTtsEngineFactoryWithExitObserver>,
    ) -> Self {
        self.tts_engine_factory = None;
        self.tts_engine_factory_with_exit_observer = Some(factory);
        self
    }

    /// Inject the Host-owned live transport implementation without importing its crate here.
    pub fn with_live_transport_factory(
        mut self,
        factory: Arc<dyn LiveVoiceTransportFactory>,
    ) -> Self {
        self.live_transport_factory = Some(factory);
        self
    }

    /// Make Voice depend on Crash Evidence so child processes are torn down before its queue.
    pub fn with_crash_evidence(mut self, evidence: CrashEvidenceHandle) -> Self {
        self.crash_evidence = Some(evidence);
        self
    }

    pub fn with_settings<R>(self, settings: R) -> Self
    where
        R: SettingsReader + 'static,
    {
        self.with_profile_provider(Arc::new(SettingsVoiceProfileProvider::new(settings)))
    }

    pub fn handle(&self) -> VoiceHandle {
        VoiceHandle {
            shared: Arc::clone(&self.shared),
            profile_provider: self.profile_provider.as_ref().map(Arc::clone),
            tts_engine_factory: self.tts_engine_factory.as_ref().map(Arc::clone),
            tts_engine_factory_with_exit_observer: self
                .tts_engine_factory_with_exit_observer
                .as_ref()
                .map(Arc::clone),
            live_transport_factory: self.live_transport_factory.as_ref().map(Arc::clone),
            crash_evidence: self.crash_evidence.clone(),
            events: Arc::clone(&self.events),
            last_turn: Arc::clone(&self.last_turn),
        }
    }

    fn start_poller(&mut self) -> Result<(), String> {
        if self.poller.is_some() {
            return Ok(());
        }
        if let Ok(mut stop) = self.poller_stop.0.lock() {
            *stop = false;
        }
        let handle = self.handle();
        let events = Arc::clone(&self.events);
        let stop = Arc::clone(&self.poller_stop);
        let crash_evidence = self.crash_evidence.clone();
        let (done_tx, done_rx) = sync_channel(1);
        let worker = thread::Builder::new()
            .name("aone-voice-event-poller".to_owned())
            .spawn(move || {
                let mut exit_guard = VoicePollerExitGuard {
                    evidence: crash_evidence,
                    exit_code: None,
                };
                let mut endpoint_clock = TurnEndpointClock::default();
                let outcome = catch_unwind(AssertUnwindSafe(|| loop {
                    let stopped = match stop.0.lock() {
                        Ok(stopped) => *stopped,
                        Err(poisoned) => *poisoned.into_inner(),
                    };
                    if stopped {
                        break;
                    }
                    let mut poll_interval = Duration::from_millis(250);
                    if let Ok(status) = handle.status() {
                        if status.phase == VoicePhase::Ready {
                            match status.active_route {
                                Some(VoiceRoute::Local) => {
                                    poll_interval = Duration::from_millis(20);
                                    match handle.poll_local() {
                                        Ok(items) => {
                                            for event in items {
                                                let observed_at = std::time::Instant::now();
                                                if let Some(ms) = endpoint_clock.observe(
                                                    event.kind,
                                                    event.turn_epoch,
                                                    observed_at,
                                                ) {
                                                    if let Some(ended) = observed_at.checked_sub(
                                                        Duration::from_secs_f64(ms / 1_000.0),
                                                    ) {
                                                        *handle
                                                            .last_turn
                                                            .lock()
                                                            .unwrap_or_else(|e| e.into_inner()) =
                                                            Some((ended, observed_at));
                                                    }
                                                    crate::telemetry_runtime::record(
                                                        aone_core::telemetry::RuntimeEvent {
                                                            component: "voice".to_owned(),
                                                            operation: "request_latency".to_owned(),
                                                            status: "measured".to_owned(),
                                                            duration_ms: None,
                                                            trace_id: None,
                                                            details: vec![
                                                                (
                                                                    "schema".to_owned(),
                                                                    "1".to_owned(),
                                                                ),
                                                                (
                                                                    "origin".to_owned(),
                                                                    "end_of_speech".to_owned(),
                                                                ),
                                                                (
                                                                    "turn_endpoint_ms".to_owned(),
                                                                    format!("{ms:.3}"),
                                                                ),
                                                            ],
                                                        },
                                                    );
                                                }
                                                enqueue_voice_event(
                                                    &events,
                                                    json!({
                                                        "kind": event.kind,
                                                        "turn_epoch": event.turn_epoch,
                                                        "request_id": event.request_id,
                                                        "text": event.text,
                                                        "code": event.code,
                                                        "message": event.message
                                                    }),
                                                );
                                            }
                                        }
                                        Err(error) if session_already_gone(&error) => {}
                                        Err(error) => {
                                            handle.record_error(&error);
                                            let _ = handle.close_active();
                                        }
                                    }
                                }
                                Some(VoiceRoute::GeminiLive) => {
                                    poll_interval = Duration::from_millis(20);
                                    match handle.drain_live_events() {
                                        Ok(items) => {
                                            for message in items {
                                                record_live_failure(&message);
                                                enqueue_voice_event(
                                                    &events,
                                                    json!({
                                                        "kind": "live",
                                                        "message": message
                                                    }),
                                                );
                                            }
                                        }
                                        Err(error) if session_already_gone(&error) => {}
                                        Err(error) => {
                                            handle.record_error(&error);
                                            let _ = handle.close_active();
                                        }
                                    }
                                    let _ = handle.reap_stopped_live();
                                }
                                None => {}
                            }
                        }
                    }
                    let (lock, wake) = &*stop;
                    let state = match lock.lock() {
                        Ok(state) => state,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    let (state, _) =
                        match wake.wait_timeout_while(state, poll_interval, |state| !*state) {
                            Ok(result) => result,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                    if *state {
                        break;
                    }
                }));
                exit_guard.exit_code = Some(if outcome.is_ok() { 0 } else { 1 });
                if outcome.is_err() {
                    // A poller panic must not leave a live audio session behind.
                    let _ = catch_unwind(AssertUnwindSafe(|| handle.close_active()));
                }
                let _ = done_tx.send(());
            })
            .map_err(|_| "Voice event poller could not start".to_owned())?;
        self.poller = Some(worker);
        self.poller_done = Some(done_rx);
        Ok(())
    }

    fn stop_poller(&mut self) {
        const POLLER_STOP_TIMEOUT: Duration = Duration::from_millis(500);
        match self.poller_stop.0.lock() {
            Ok(mut stop) => {
                *stop = true;
                self.poller_stop.1.notify_all();
            }
            Err(poisoned) => {
                let mut stop = poisoned.into_inner();
                *stop = true;
                self.poller_stop.1.notify_all();
            }
        }
        if let Some(worker) = self.poller.take() {
            let finished = self
                .poller_done
                .take()
                .is_some_and(|done| done.recv_timeout(POLLER_STOP_TIMEOUT).is_ok());
            if finished {
                let _ = worker.join();
            } else {
                drop(worker);
            }
        }
    }
}

impl Default for VoiceRuntimeService {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for VoiceRuntimeService {
    fn drop(&mut self) {
        self.stop_poller();
    }
}

impl crate::Service for VoiceRuntimeService {
    fn name(&self) -> &'static str {
        "voice"
    }

    fn depends_on(&self) -> &'static [&'static str] {
        match (
            self.profile_provider.is_some(),
            self.crash_evidence.is_some(),
        ) {
            (false, false) => &[],
            (true, false) => &["settings"],
            (false, true) => &["crash_evidence"],
            (true, true) => &["settings", "crash_evidence"],
        }
    }

    fn recover(&mut self) -> Result<(), String> {
        let mut state = self
            .shared
            .state
            .lock()
            .map_err(|_| "Voice state lock is poisoned".to_owned())?;
        match state.phase {
            VoicePhase::Built => {
                state.phase = VoicePhase::Recovered;
                Ok(())
            }
            VoicePhase::Recovered => Ok(()),
            _ => Err("Voice service cannot recover from its current lifecycle phase".to_owned()),
        }
    }

    fn start(&mut self) -> Result<(), String> {
        {
            let mut state = self
                .shared
                .state
                .lock()
                .map_err(|_| "Voice state lock is poisoned".to_owned())?;
            match state.phase {
                VoicePhase::Recovered => {
                    state.phase = VoicePhase::Ready;
                }
                VoicePhase::Ready => {}
                _ => return Err("Voice service must recover before start".to_owned()),
            }
        }
        self.start_poller()?;
        Ok(())
    }

    fn stop(&mut self) {
        self.stop_poller();
        const OPEN_STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1);
        let mut state = match self.shared.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        state.phase = VoicePhase::Stopping;
        state.cancel_requested = false;
        if let Some(cancel) = state.open_cancel.as_ref() {
            cancel.store(true, Ordering::Release);
        }

        let (next, _) =
            match self
                .shared
                .changed
                .wait_timeout_while(state, OPEN_STOP_TIMEOUT, |state| state.opening)
            {
                Ok(result) => result,
                Err(poisoned) => poisoned.into_inner(),
            };
        state = next;
        if state.opening {
            // The open worker cannot be force-killed safely. Mark the service stopped;
            // finish_open will discard any late session rather than publishing it.
            state.phase = VoicePhase::Stopped;
            state.cancel_requested = false;
            state.open_cancel = None;
            self.shared.changed.notify_all();
            return;
        }

        let session = state.session.take();
        state.phase = VoicePhase::Stopped;
        state.cancel_requested = false;
        state.open_cancel = None;
        self.shared.changed.notify_all();
        drop(state);
        drop(session);
    }
}

/// The session was closed or replaced between the status check and the poll. That is not a
/// failure: reporting it showed a false error and could close the session opened just after.
fn session_already_gone(error: &VoiceError) -> bool {
    matches!(
        error,
        VoiceError::NotOpen | VoiceError::NotReady | VoiceError::WrongRoute
    )
}

/// Live errors, with their reason, go to the diagnostic log. Reasons are already redacted.
fn record_live_failure(message: &str) {
    let Ok(event) = serde_json::from_str::<Value>(message) else {
        return;
    };
    let kind = event["type"].as_str().unwrap_or_default();
    if !matches!(
        kind,
        "fatal_error"
            | "startup_failed"
            | "reconnecting"
            | "session_reset"
            | "device_error"
            | "recoverable_error"
    ) {
        return;
    }
    let reason = event["details"]["message"]
        .as_str()
        .or_else(|| event["details"]["reason"].as_str())
        .unwrap_or_default();
    crate::telemetry_runtime::record(aone_core::telemetry::RuntimeEvent {
        component: "voice_live".to_owned(),
        operation: kind.to_owned(),
        status: "error".to_owned(),
        duration_ms: None,
        trace_id: None,
        details: vec![("reason".to_owned(), reason.chars().take(500).collect())],
    });
}

fn enqueue_voice_event(events: &Arc<Mutex<VecDeque<Value>>>, event: Value) {
    const MAX_QUEUED_VOICE_EVENTS: usize = 256;
    if let Ok(mut events) = events.lock() {
        if events.len() >= MAX_QUEUED_VOICE_EVENTS {
            events.pop_front();
        }
        events.push_back(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Phase, RuntimeBuilder};

    struct FakeLiveTransport {
        dropped: Arc<std::sync::atomic::AtomicBool>,
        frames_sent: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Drop for FakeLiveTransport {
        fn drop(&mut self) {
            self.dropped
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl LiveVoiceTransport for FakeLiveTransport {
        fn send_video_frame(&self, jpeg: &[u8]) -> bool {
            if jpeg == b"jpeg" {
                self.frames_sent
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                true
            } else {
                false
            }
        }

        fn clear_video_frame(&self) {}

        fn drain_events(&self) -> Vec<String> {
            vec!["connected".to_owned()]
        }

        fn interrupt(&self) -> Result<u64, VoiceError> {
            Ok(77)
        }

        fn output_level(&self) -> f32 {
            0.25
        }

        fn is_stopped(&self) -> bool {
            false
        }
    }

    struct FakeLiveTransportFactory {
        starts: Arc<std::sync::atomic::AtomicUsize>,
        dropped: Arc<std::sync::atomic::AtomicBool>,
        frames_sent: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl LiveVoiceTransportFactory for FakeLiveTransportFactory {
        fn start(
            &self,
            config: GeminiLiveConfig,
            _cancel: Arc<AtomicBool>,
        ) -> Result<Box<dyn LiveVoiceTransport>, VoiceError> {
            assert_eq!(config.api_key.as_str(), Ok("test-key"));
            self.starts
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Box::new(FakeLiveTransport {
                dropped: Arc::clone(&self.dropped),
                frames_sent: Arc::clone(&self.frames_sent),
            }))
        }
    }

    struct FailingLiveTransportFactory;

    impl LiveVoiceTransportFactory for FailingLiveTransportFactory {
        fn start(
            &self,
            _config: GeminiLiveConfig,
            _cancel: Arc<AtomicBool>,
        ) -> Result<Box<dyn LiveVoiceTransport>, VoiceError> {
            Err(VoiceError::LiveInitializationFailedWithDetail(
                "gemini-live-1 · Google key slot 1: HTTP 503 UNAVAILABLE".to_owned(),
            ))
        }
    }

    fn valid_live_config() -> GeminiLiveConfig {
        GeminiLiveConfig {
            api_key: SecretLease::new(b"test-key".to_vec()).expect("test secret lease"),
            fallback_api_keys: Vec::new(),
            fallback_model: None,
            setup_payload: r#"{"setup":{}}"#.into(),
            input_device: "test-input".into(),
            output_device: "test-output".into(),
            mic_gain: 1.0,
            output_gain: 1.0,
        }
    }

    #[test]
    fn live_voice_transport_is_injected_and_dropped_with_the_runtime_session() {
        let starts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let frames_sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let factory = Arc::new(FakeLiveTransportFactory {
            starts: Arc::clone(&starts),
            dropped: Arc::clone(&dropped),
            frames_sent: Arc::clone(&frames_sent),
        });
        let service = VoiceRuntimeService::new().with_live_transport_factory(factory);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        // No transport, microphone capture or frame forwarding exists before explicit consent.
        assert_eq!(starts.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(frames_sent.load(std::sync::atomic::Ordering::SeqCst), 0);
        handle.open_gemini_live(valid_live_config()).unwrap();
        assert_eq!(starts.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(handle.send_live_video_frame(b"jpeg"), Ok(true));
        assert_eq!(frames_sent.load(std::sync::atomic::Ordering::SeqCst), 1);
        handle.clear_live_video_frame().unwrap();
        assert_eq!(handle.drain_live_events().unwrap(), vec!["connected"]);
        assert_eq!(handle.interrupt().unwrap(), 77);
        assert_eq!(handle.live_output_level().unwrap(), 0.25);
        assert_eq!(handle.is_live_stopped().unwrap(), false);

        runtime.shutdown();
        assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn gemini_live_fails_closed_when_host_does_not_inject_a_transport_factory() {
        let service = VoiceRuntimeService::new();
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        assert_eq!(
            handle.open_gemini_live(valid_live_config()),
            Err(VoiceError::LiveInitializationFailed)
        );
        assert_eq!(
            handle.status().unwrap().last_error_code,
            Some("voice.live_initialization_failed")
        );
        runtime.shutdown();
    }

    #[test]
    fn voice_status_preserves_the_safe_gemini_live_startup_diagnostic() {
        let service = VoiceRuntimeService::new()
            .with_live_transport_factory(Arc::new(FailingLiveTransportFactory));
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        let error = handle
            .open_gemini_live(valid_live_config())
            .expect_err("the fake transport intentionally fails");
        assert_eq!(error.code(), "voice.live_initialization_failed");
        let status = handle.status().unwrap();
        assert_eq!(
            status.last_error_code,
            Some("voice.live_initialization_failed")
        );
        assert_eq!(
            status.last_error_detail.as_deref(),
            Some("gemini-live-1 · Google key slot 1: HTTP 503 UNAVAILABLE")
        );

        runtime.shutdown();
    }

    #[test]
    fn voice_event_queue_is_bounded_and_drained_in_fifo_order() {
        let service = VoiceRuntimeService::new();
        let handle = service.handle();
        for id in 0..260 {
            enqueue_voice_event(&service.events, json!({"id": id}));
        }

        let first = handle.drain_events(0).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0]["id"], 4);
        let next = handle.drain_events(500).unwrap();
        assert_eq!(next.len(), 128);
        assert_eq!(next[0]["id"], 5);
        assert_eq!(next[127]["id"], 132);
        let last = handle.drain_events(128).unwrap();
        assert_eq!(last.len(), 127);
        assert_eq!(last[0]["id"], 133);
        assert_eq!(last[126]["id"], 259);
    }

    #[test]
    fn voice_event_poller_starts_and_stops_with_runtime_lifecycle() {
        let mut service = VoiceRuntimeService::new();
        crate::Service::recover(&mut service).unwrap();
        crate::Service::start(&mut service).unwrap();
        assert!(service.poller.is_some());
        crate::Service::stop(&mut service);
        assert!(service.poller.is_none());
        assert!(service.poller_done.is_none());
    }

    #[test]
    fn close_active_cancels_an_in_flight_voice_open_and_restores_ready_state() {
        let mut service = VoiceRuntimeService::new();
        crate::Service::recover(&mut service).unwrap();
        crate::Service::start(&mut service).unwrap();
        let handle = service.handle();
        let cancel = handle.begin_open().unwrap();

        assert_eq!(handle.close_active(), Ok(()));
        assert!(cancel.load(Ordering::Acquire));
        let cancelling = handle.status().unwrap();
        assert_eq!(cancelling.phase, VoicePhase::Ready);
        assert!(cancelling.opening);
        // a second stop while the worker unwinds must not fail
        assert_eq!(handle.close_active(), Ok(()));

        assert_eq!(
            handle.finish_open(Err(VoiceError::OpenPanicked)),
            Err(VoiceError::NotReady)
        );
        let cancelled = handle.status().unwrap();
        assert_eq!(cancelled.phase, VoicePhase::Ready);
        assert!(!cancelled.opening);
        assert_eq!(cancelled.last_error_code, Some("voice.not_ready"));
        crate::Service::stop(&mut service);
    }

    #[test]
    fn runtime_shutdown_is_bounded_while_a_voice_route_is_opening() {
        let mut service = VoiceRuntimeService::new();
        crate::Service::recover(&mut service).unwrap();
        crate::Service::start(&mut service).unwrap();
        let handle = service.handle();
        {
            let mut state = handle.lock().unwrap();
            state.opening = true;
        }

        let started = std::time::Instant::now();
        crate::Service::stop(&mut service);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        let stopped = handle.status().unwrap();
        assert_eq!(stopped.phase, VoicePhase::Stopped);
        assert!(stopped.opening);

        assert_eq!(
            handle.finish_open(Err(VoiceError::OpenPanicked)),
            Err(VoiceError::OpenPanicked)
        );
        let settled = handle.status().unwrap();
        assert_eq!(settled.phase, VoicePhase::Stopped);
        assert!(!settled.opening);
    }

    #[test]
    fn kitten_profile_uses_piper_for_persian_and_keeps_its_local_fallback_model() {
        let profile = ResolvedVoiceProfile::from_settings(
            "kira",
            &serde_json::json!({"engine":"kitten","voice_id":"expr-voice-2-female"}),
            &serde_json::json!("piper"),
            &serde_json::json!("piper"),
            &serde_json::json!(0),
            &serde_json::json!(0.9),
            &serde_json::json!("A:/voices/default.onnx"),
            &Value::Null,
        )
        .expect("Kitten profile");
        assert_eq!(profile.engine, "kitten");
        assert_eq!(profile.model_id.as_deref(), Some("expr-voice-2-female"));
        assert_eq!(
            profile.fallback_model_id.as_deref(),
            Some("A:/voices/default.onnx")
        );
        assert!(contains_arabic_script("سلام دنیا"));
        assert!(!contains_arabic_script("Hello there"));
    }

    #[test]
    fn cloud_tts_aliases_resolve_to_the_shared_cloud_wav_engine() {
        for alias in ["cloud", "gemini", "gemini_cloud", "gemini_tts", "cloud_wav"] {
            let profile = ResolvedVoiceProfile::from_settings(
                "kira",
                &Value::Null,
                &serde_json::json!(alias),
                &Value::Null,
                &serde_json::json!(0),
                &serde_json::json!(0.9),
                &Value::Null,
                &serde_json::json!("gemini-2.5-flash-preview-tts"),
            )
            .expect("cloud profile");
            assert_eq!(profile.engine, "cloud_wav");
        }
    }

    #[test]
    fn voice_profile_uses_scoped_backend_and_clamps_global_audio_controls() {
        let profile = ResolvedVoiceProfile::from_settings(
            "kira",
            &serde_json::json!({"backend":"kitten","voice_id":"aone-voice"}),
            &serde_json::json!("piper"),
            &serde_json::json!("piper"),
            &serde_json::json!(500),
            &serde_json::json!(3.0),
            &serde_json::json!(""),
            &Value::Null,
        )
        .unwrap();

        assert_eq!(profile.engine, "kitten");
        assert_eq!(profile.rate_milli, 1500);
        assert_eq!(profile.volume_milli, 2000);
    }

    #[test]
    fn voice_profile_rejects_invalid_character_identity() {
        let result = ResolvedVoiceProfile::from_settings(
            "../kira",
            &serde_json::json!({}),
            &serde_json::json!("piper"),
            &serde_json::json!("piper"),
            &serde_json::json!(0),
            &serde_json::json!(0.9),
            &serde_json::json!(""),
            &Value::Null,
        );
        assert_eq!(result, Err(VoiceError::InvalidConfiguration));
    }

    struct PiperExitEvidenceCollector {
        records: std::sync::Mutex<Vec<crate::crash_evidence::CrashEvidence>>,
    }

    impl crate::crash_evidence::CrashEvidenceSink for PiperExitEvidenceCollector {
        fn record(&self, evidence: &crate::crash_evidence::CrashEvidence) -> Result<(), ()> {
            self.records.lock().map_err(|_| ())?.push(evidence.clone());
            Ok(())
        }
    }

    #[test]
    fn voice_piper_exit_observer_records_before_crash_evidence_runtime_stops() {
        let sink = Arc::new(PiperExitEvidenceCollector {
            records: std::sync::Mutex::new(Vec::new()),
        });
        let crash_service =
            crate::crash_evidence::CrashEvidenceRuntimeService::new_without_panic_hook(
                4,
                sink.clone(),
            );
        let crash_handle = crash_service.handle();
        let voice_service = VoiceRuntimeService::new().with_crash_evidence(crash_handle);
        let voice_handle = voice_service.handle();
        let mut runtime = RuntimeBuilder::new()
            .register(voice_service)
            .register(crash_service)
            .build()
            .expect("Runtime dependency ordering");
        assert_eq!(
            runtime.start_order().as_slice(),
            &["crash_evidence", "voice"][..]
        );
        runtime.start().expect("Runtime start");

        let observer = voice_handle.piper_process_exit_observer();
        observer(Some(23));
        let asr_observer = voice_handle.asr_exit_observer();
        asr_observer(AsrExitKind::NativeWorker, "sherpa_asr_worker", None);
        asr_observer(AsrExitKind::ChildProcess, "sherpa_asr_host", Some(17));
        runtime.shutdown();

        let records = sink.records.lock().expect("Crash Evidence records");
        // Normal poller shutdown is not crash evidence anymore (BUG-066).
        assert_eq!(records.len(), 3);
        assert_eq!(
            records
                .iter()
                .filter(|record| record.kind
                    == crate::crash_evidence::CrashEvidenceKind::ChildProcessExit)
                .count(),
            2
        );
        assert_eq!(
            records
                .iter()
                .filter(|record| record.kind
                    == crate::crash_evidence::CrashEvidenceKind::NativeWorkerExit)
                .count(),
            1
        );
        assert!(records.iter().any(|record| record.process_name.as_deref()
            == Some("sherpa_asr_host")
            && record.exit_code == Some(17)));
        assert!(records
            .iter()
            .any(|record| record.worker_name.as_deref() == Some("sherpa_asr_worker")));
        assert!(!records
            .iter()
            .any(|record| record.worker_name.as_deref() == Some("voice_event_poller")));
        assert_eq!(
            records[0].process_name.as_deref(),
            Some("piper_python_host")
        );
        assert_eq!(records[0].exit_code, Some(23));
        assert_eq!(
            records[0].payload_kind,
            crate::crash_evidence::PanicPayloadKind::None
        );
    }

    #[test]
    fn voice_service_is_registered_and_started_without_claiming_audio_devices() {
        let service = VoiceRuntimeService::new();
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();

        assert_eq!(handle.status().unwrap().phase, VoicePhase::Built);
        runtime.start().unwrap();

        let status = handle.status().unwrap();
        assert_eq!(status.phase, VoicePhase::Ready);
        assert!(!status.opening);
        assert_eq!(status.active_route, None);
        assert_eq!(runtime.phase(), Phase::Ready);

        runtime.shutdown();
        assert_eq!(handle.status().unwrap().phase, VoicePhase::Stopped);
    }

    #[test]
    fn local_voice_cannot_open_before_the_application_runtime_is_ready() {
        let service = VoiceRuntimeService::new();
        let handle = service.handle();
        let config = LocalVoiceConfig {
            asr_host_path: "host.exe".into(),
            asr_model_path: "model.onnx".into(),
            asr_tokens_path: "tokens.txt".into(),
            piper_path: "piper.exe".into(),
            default_voice_model: "voice.onnx".into(),
            temp_dir: "tmp".into(),
            input_device: String::new(),
            output_device: String::new(),
            sensitivity: 100,
            barge_in_enabled: true,
            mic_gain: 1.0,
            asr_threads: 4,
            asr_timeout_seconds: 30,
            tts_timeout_seconds: 120,
            initial_turn_epoch: 1,
        };

        assert_eq!(handle.open_local(config), Err(VoiceError::NotReady));
        assert_eq!(handle.status().unwrap().phase, VoicePhase::Built);
        assert!(!handle.status().unwrap().opening);
    }

    #[test]
    fn local_operations_fail_closed_when_no_session_is_open() {
        let service = VoiceRuntimeService::new();
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        assert_eq!(handle.poll_local(), Err(VoiceError::NotOpen));
        assert_eq!(handle.interrupt(), Err(VoiceError::NotOpen));
        assert_eq!(handle.set_muted(true), Err(VoiceError::NotOpen));
        assert!(matches!(handle.local_metrics(), Err(VoiceError::NotOpen)));

        runtime.shutdown();
    }

    #[test]
    fn closing_an_absent_session_is_idempotent_while_service_is_ready() {
        let service = VoiceRuntimeService::new();
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        assert!(handle.close_active().is_ok());
        assert!(handle.close_active().is_ok());
        assert!(handle.close_local().is_ok());
        assert_eq!(handle.status().unwrap().active_route, None);

        runtime.shutdown();
    }

    #[test]
    fn stopped_service_rejects_late_voice_operations() {
        let service = VoiceRuntimeService::new();
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();
        runtime.shutdown();

        assert_eq!(handle.poll_local(), Err(VoiceError::NotReady));
        assert_eq!(handle.status().unwrap().phase, VoicePhase::Stopped);
    }

    #[test]
    fn route_selection_uses_local_fallback_only_when_explicitly_enabled() {
        let fallback = plan_voice_route(VoiceRoute::GeminiLive, true, false, true).unwrap();
        assert_eq!(fallback.active, VoiceRoute::Local);
        assert_eq!(fallback.fallback_reason, Some("gemini_live_unavailable"));

        assert!(plan_voice_route(VoiceRoute::GeminiLive, true, false, false).is_err());
    }

    #[test]
    fn an_available_live_route_is_not_silently_replaced_by_local() {
        let decision = plan_voice_route(VoiceRoute::GeminiLive, true, true, true).unwrap();
        assert_eq!(decision.active, VoiceRoute::GeminiLive);
        assert_eq!(decision.fallback_reason, None);
    }
}
