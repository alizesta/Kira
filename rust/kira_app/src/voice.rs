//! Single application-level owner for Local Voice.
//!
//! Audio is opened only on explicit request. Runtime startup/recovery never claims a
//! microphone or speaker, and shutdown waits for an in-flight open before releasing
//! the one native LocalVoiceRuntime.
use kira_core::boundary::IntoEnvelope;
use kira_voice_runtime::{
    AudioError, LocalVoiceConfig, LocalVoiceEvent, LocalVoiceMetrics, LocalVoiceRuntime,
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
    pub local_open: bool,
}

#[derive(Clone, Debug)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceError {
    NotReady,
    AlreadyOpen,
    Opening,
    NotOpen,
    LockPoisoned,
    OpenPanicked,
    Backend(AudioError),
}

impl std::fmt::Display for VoiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReady => f.write_str("Voice service is not ready"),
            Self::AlreadyOpen => f.write_str("A local Voice session is already open"),
            Self::Opening => f.write_str("A local Voice session is currently opening"),
            Self::NotOpen => f.write_str("No local Voice session is open"),
            Self::LockPoisoned => f.write_str("Voice service state is unavailable"),
            Self::OpenPanicked => f.write_str("Local Voice initialization failed unexpectedly"),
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
            Self::LockPoisoned => "voice.state_unavailable",
            Self::OpenPanicked => "voice.initialization_failed",
            Self::Backend(_) => "voice.backend",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::NotReady => "Voice is not ready.",
            Self::AlreadyOpen => "A Voice session is already active.",
            Self::Opening => "Voice is changing state. Try again shortly.",
            Self::NotOpen => "No Voice session is active.",
            Self::LockPoisoned => "Voice is temporarily unavailable.",
            Self::OpenPanicked => "Voice could not be initialized.",
            Self::Backend(_) => "The Voice operation could not be completed.",
        }
    }
}

struct VoiceState {
    phase: VoicePhase,
    opening: bool,
    local: Option<LocalVoiceRuntime>,
}

struct SharedVoiceState {
    state: Mutex<VoiceState>,
    changed: Condvar,
}

#[derive(Clone)]
pub struct VoiceHandle {
    shared: Arc<SharedVoiceState>,
}

impl VoiceHandle {
    fn lock(&self) -> Result<MutexGuard<'_, VoiceState>, VoiceError> {
        self.shared.state.lock().map_err(|_| VoiceError::LockPoisoned)
    }

    fn ready_state(state: &VoiceState) -> Result<(), VoiceError> {
        if state.phase == VoicePhase::Ready {
            Ok(())
        } else {
            Err(VoiceError::NotReady)
        }
    }

    fn local_mut(state: &mut VoiceState) -> Result<&mut LocalVoiceRuntime, VoiceError> {
        Self::ready_state(state)?;
        state.local.as_mut().ok_or(VoiceError::NotOpen)
    }

    pub fn status(&self) -> Result<VoiceRuntimeStatus, VoiceError> {
        let state = self.lock()?;
        Ok(VoiceRuntimeStatus {
            phase: state.phase,
            opening: state.opening,
            local_open: state.local.is_some(),
        })
    }

    /// Initialize the local Piper + Shenava runtime on the calling worker.
    /// No device is opened until this explicit operation is requested.
    pub fn open_local(&self, config: LocalVoiceConfig) -> Result<(), VoiceError> {
        {
            let mut state = self.lock()?;
            Self::ready_state(&state)?;
            if state.opening {
                return Err(VoiceError::Opening);
            }
            if state.local.is_some() {
                return Err(VoiceError::AlreadyOpen);
            }
            state.opening = true;
        }

        let opened = catch_unwind(AssertUnwindSafe(|| LocalVoiceRuntime::open(config)));
        let opened = match opened {
            Ok(result) => result.map_err(VoiceError::Backend),
            Err(_) => Err(VoiceError::OpenPanicked),
        };

        let mut state = self.lock()?;
        state.opening = false;
        let result = match opened {
            Ok(runtime) if state.phase == VoicePhase::Ready => {
                state.local = Some(runtime);
                Ok(())
            }
            Ok(mut runtime) => {
                drop(state);
                runtime.shutdown();
                self.shared.changed.notify_all();
                return Err(VoiceError::NotReady);
            }
            Err(error) => Err(error),
        };
        self.shared.changed.notify_all();
        result
    }

    /// Close only the Local Voice session. The application service stays ready.
    pub fn close_local(&self) -> Result<(), VoiceError> {
        let runtime = {
            let mut state = self.lock()?;
            Self::ready_state(&state)?;
            if state.opening {
                return Err(VoiceError::Opening);
            }
            state.local.take()
        };
        if let Some(mut runtime) = runtime {
            runtime.shutdown();
        }
        Ok(())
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
        Self::local_mut(&mut state)?
            .interrupt()
            .map_err(VoiceError::Backend)
    }

    pub fn poll(&self) -> Result<Vec<LocalVoiceEvent>, VoiceError> {
        let mut state = self.lock()?;
        Self::local_mut(&mut state)?
            .poll()
            .map_err(VoiceError::Backend)
    }

    pub fn metrics(&self) -> Result<LocalVoiceMetrics, VoiceError> {
        let mut state = self.lock()?;
        Self::local_mut(&mut state)?
            .metrics()
            .map_err(VoiceError::Backend)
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
                    local: None,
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
        let mut state = self.shared.state.lock().map_err(|_| "Voice state lock is poisoned".to_owned())?;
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
        let mut state = self.shared.state.lock().map_err(|_| "Voice state lock is poisoned".to_owned())?;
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

        let mut local = state.local.take();
        state.phase = VoicePhase::Stopped;
        self.shared.changed.notify_all();
        drop(state);

        if let Some(runtime) = local.as_mut() {
            runtime.shutdown();
        }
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
        assert!(!status.local_open);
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

        assert_eq!(handle.poll(), Err(VoiceError::NotOpen));
        assert_eq!(handle.interrupt(), Err(VoiceError::NotOpen));
        assert_eq!(handle.set_muted(true), Err(VoiceError::NotOpen));
        assert!(matches!(handle.metrics(), Err(VoiceError::NotOpen)));

        runtime.shutdown();
    }

    #[test]
    fn closing_an_absent_session_is_idempotent_while_service_is_ready() {
        let service = VoiceRuntimeService::new();
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        assert!(handle.close_local().is_ok());
        assert!(handle.close_local().is_ok());
        assert!(!handle.status().unwrap().local_open);

        runtime.shutdown();
    }

    #[test]
    fn stopped_service_rejects_late_voice_operations() {
        let service = VoiceRuntimeService::new();
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();
        runtime.shutdown();

        assert_eq!(handle.poll(), Err(VoiceError::NotReady));
        assert_eq!(handle.status().unwrap().phase, VoicePhase::Stopped);
    }
}
