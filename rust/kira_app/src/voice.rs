//! Single application-level owner for Local and Gemini Live Voice.
//!
//! Exactly one session can own the microphone and speaker. Hardware is opened only
//! on an explicit request; application startup/recovery never claims an audio device.
use kira_core::boundary::IntoEnvelope;
use kira_voice_live_bridge::GeminiLiveTransport;
use kira_voice_runtime::{
    resolve_voice_route, AudioError, LocalVoiceConfig, LocalVoiceEvent, LocalVoiceMetrics,
    LocalVoiceRuntime, RouteCapabilities, RouteDecision, VoiceRoute,
};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoicePhase {
    Built,
    Recovered,
    Ready,
    Stopping,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VoiceRuntimeStatus {
    pub phase: VoicePhase,
    pub opening: bool,
    pub active_route: Option<VoiceRoute>,
}

#[derive(Clone)]
pub struct VoiceSpeakRequest {
    pub text: String,
    pub character_id: String,
    pub voice_id: Option<String>,
    pub model_id: Option<String>,
    pub rate_milli: u16,
    pub volume_milli: u16,
    pub pitch_milli: i16,
    pub length_scale_milli: u16,
    pub noise_scale_milli: u16,
    pub noise_w_milli: u16,
    pub comma_pause_ms: u16,
    pub sentence_pause_ms: u16,
}

/// Ephemeral Gemini Live connection input. The API key is never formatted, logged or
/// persisted by this service; callers obtain it from the secure provider adapter.
pub struct GeminiLiveConfig {
    pub api_key: String,
    pub setup_payload: String,
    pub input_device: String,
    pub output_device: String,
    pub mic_gain: f32,
    pub output_gain: f32,
}

impl GeminiLiveConfig {
    fn validate(&self) -> Result<(), VoiceError> {
        if self.api_key.trim().is_empty() || self.api_key.len() > 4096 {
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
    LiveOperationFailed,
    Backend(AudioError),
}

impl std::fmt::Display for VoiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReady => f.write_str("Voice service is not ready"),
            Self::AlreadyOpen => f.write_str("A Voice session is already open"),
            Self::Opening => f.write_str("A Voice session is currently opening"),
            Self::NotOpen => f.write_str("No Voice session is open"),
            Self::WrongRoute => f.write_str("The operation is not supported by the active Voice route"),
            Self::InvalidConfiguration => f.write_str("Voice configuration is invalid"),
            Self::LockPoisoned => f.write_str("Voice service state is unavailable"),
            Self::OpenPanicked => f.write_str("Local Voice initialization failed unexpectedly"),
            Self::LiveInitializationFailed => f.write_str("Gemini Live could not be initialized"),
            Self::LiveOperationFailed => f.write_str("The Gemini Live operation failed"),
            Self::Backend(error) => write!(f, "{error}"),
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
            Self::LiveInitializationFailed => "voice.live_initialization_failed",
            Self::LiveOperationFailed => "voice.live_operation_failed",
            Self::Backend(_) => "voice.backend",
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
            Self::LiveInitializationFailed => "Gemini Live could not be initialized.",
            Self::LiveOperationFailed => "The Voice operation could not be completed.",
            Self::Backend(_) => "The Voice operation could not be completed.",
        }
    }
}

enum ActiveVoiceSession {
    Local(LocalVoiceRuntime),
    GeminiLive(GeminiLiveTransport),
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
    session: Option<ActiveVoiceSession>,
}

struct SharedVoiceState {
    state: Mutex<VoiceState>,
    changed: Condvar,
}

#[derive(Clone)]
pub struct VoiceHandle {
    shared: Arc<SharedVoiceState>,
}

pub fn plan_voice_route(
    requested: VoiceRoute,
    local_ready: bool,
    gemini_live_ready: bool,
    allow_local_fallback: bool,
) -> Result<RouteDecision, VoiceError> {
    resolve_voice_route(requested, RouteCapabilities {
        local_ready,
        gemini_live_ready,
        allow_local_fallback,
    }).map_err(VoiceError::Backend)
}

impl VoiceHandle {
    fn lock(&self) -> Result<MutexGuard<'_, VoiceState>, VoiceError> {
        self.shared.state.lock().map_err(|_| VoiceError::LockPoisoned)
    }

    fn begin_open(&self) -> Result<(), VoiceError> {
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
        Ok(())
    }

    fn finish_open(&self, opened: Result<ActiveVoiceSession, VoiceError>) -> Result<(), VoiceError> {
        let mut state = match self.shared.state.lock() {
            Ok(state) => state,
            Err(poisoned) => {
                let mut state = poisoned.into_inner();
                state.opening = false;
                state.phase = VoicePhase::Stopped;
                state.session.take();
                self.shared.changed.notify_all();
                return Err(VoiceError::LockPoisoned);
            }
        };
        state.opening = false;
        let result = match opened {
            Ok(session) if state.phase == VoicePhase::Ready => {
                state.session = Some(session);
                Ok(())
            }
            Ok(session) => {
                drop(state);
                drop(session);
                self.shared.changed.notify_all();
                return Err(VoiceError::NotReady);
            }
            Err(error) => Err(error),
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

    fn live(state: &VoiceState) -> Result<&GeminiLiveTransport, VoiceError> {
        if state.phase != VoicePhase::Ready {
            return Err(VoiceError::NotReady);
        }
        match state.session.as_ref().ok_or(VoiceError::NotOpen)? {
            ActiveVoiceSession::GeminiLive(runtime) => Ok(runtime),
            ActiveVoiceSession::Local(_) => Err(VoiceError::WrongRoute),
        }
    }

    pub fn status(&self) -> Result<VoiceRuntimeStatus, VoiceError> {
        let state = self.lock()?;
        Ok(VoiceRuntimeStatus {
            phase: state.phase,
            opening: state.opening,
            active_route: state.session.as_ref().map(ActiveVoiceSession::route),
        })
    }

    pub fn open_local(&self, config: LocalVoiceConfig) -> Result<(), VoiceError> {
        self.begin_open()?;
        let opened = catch_unwind(AssertUnwindSafe(|| LocalVoiceRuntime::open(config)));
        let opened = match opened {
            Ok(result) => result
                .map(ActiveVoiceSession::Local)
                .map_err(VoiceError::Backend),
            Err(_) => Err(VoiceError::OpenPanicked),
        };
        self.finish_open(opened)
    }

    pub fn open_gemini_live(&self, config: GeminiLiveConfig) -> Result<(), VoiceError> {
        config.validate()?;
        self.begin_open()?;
        let opened = catch_unwind(AssertUnwindSafe(|| {
            GeminiLiveTransport::start(
                config.api_key,
                config.setup_payload,
                config.input_device,
                config.output_device,
                config.mic_gain,
                config.output_gain,
            )
        }));
        let opened = match opened {
            Ok(Ok(runtime)) => Ok(ActiveVoiceSession::GeminiLive(runtime)),
            Ok(Err(_)) | Err(_) => Err(VoiceError::LiveInitializationFailed),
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
        let decision = plan_voice_route(
            requested,
            local_config.is_some(),
            live_config.is_some(),
            allow_local_fallback,
        )?;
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
                    Err(_error) if requested == VoiceRoute::GeminiLive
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
                return Err(VoiceError::Opening);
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
            if matches!(state.session.as_ref(), Some(ActiveVoiceSession::GeminiLive(_))) {
                return Err(VoiceError::WrongRoute);
            }
        }
        self.close_active()
    }

    pub fn speak(&self, request: VoiceSpeakRequest) -> Result<u64, VoiceError> {
        let mut state = self.lock()?;
        Self::local_mut(&mut state)?
            .speak(
                request.text,
                request.character_id,
                request.voice_id,
                request.model_id,
                request.rate_milli,
                request.volume_milli,
                request.pitch_milli,
                request.length_scale_milli,
                request.noise_scale_milli,
                request.noise_w_milli,
                request.comma_pause_ms,
                request.sentence_pause_ms,
            )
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
        Self::local_mut(&mut state)?.poll().map_err(VoiceError::Backend)
    }

    pub fn local_metrics(&self) -> Result<LocalVoiceMetrics, VoiceError> {
        let mut state = self.lock()?;
        Self::local_mut(&mut state)?.metrics().map_err(VoiceError::Backend)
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
}

pub struct VoiceRuntimeService {
    shared: Arc<SharedVoiceState>,
}

impl VoiceRuntimeService {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(SharedVoiceState {
                state: Mutex::new(VoiceState {
                    phase: VoicePhase::Built,
                    opening: false,
                    session: None,
                }),
                changed: Condvar::new(),
            }),
        }
    }

    pub fn handle(&self) -> VoiceHandle {
        VoiceHandle {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl Default for VoiceRuntimeService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::Service for VoiceRuntimeService {
    fn name(&self) -> &'static str {
        "voice"
    }

    fn recover(&mut self) -> Result<(), String> {
        let mut state = self.shared.state.lock()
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
        let mut state = self.shared.state.lock()
            .map_err(|_| "Voice state lock is poisoned".to_owned())?;
        match state.phase {
            VoicePhase::Recovered => {
                state.phase = VoicePhase::Ready;
                Ok(())
            }
            VoicePhase::Ready => Ok(()),
            _ => Err("Voice service must recover before start".to_owned()),
        }
    }

    fn stop(&mut self) {
        let mut state = match self.shared.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        state.phase = VoicePhase::Stopping;

        while state.opening {
            state = match self.shared.changed.wait(state) {
                Ok(state) => state,
                Err(poisoned) => poisoned.into_inner(),
            };
        }

        let session = state.session.take();
        state.phase = VoicePhase::Stopped;
        self.shared.changed.notify_all();
        drop(state);
        drop(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Phase, RuntimeBuilder};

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
            python_path: "python.exe".into(),
            project_root: ".".into(),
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
