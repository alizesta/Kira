//! Core Voice runtime: bounded audio buffers/queues, device ownership, capture/playback, routing,
//! DSP/VAD/turn buffering, local ASR and TTS scheduling.
//!
//! The crate exposes typed device/audio contracts and engine adapters. It does not own user
//! consent, character policy, provider selection policy, or UI state; those belong to App/Host.
//! Native workers are owned by their runtime handles and must be stopped/joined during teardown.
#![allow(unused_imports, unused_mut)]
mod audio;
mod asr;
mod buffer;
mod config;
mod contracts;
mod error;
mod events;
mod lifecycle;
mod local;
pub mod routing;
mod tts;
mod tts_wav;
mod piper_host;
mod devices;
mod diagnostics;
pub mod dsp;
pub mod vad;
pub mod turn;
pub use asr::{AsrExitKind, AsrExitObserver, SherpaAsrConfig, SherpaAsrEngine};
pub use audio::{AudioBuffer, AudioFrame, AudioSpec, FrameMetadata, SampleClock, SampleFormat};
pub use buffer::{create_buffer_pool, BufferPoolAcquire, BufferPoolReturn, QueueMetrics, SpscQueue, SpscConsumer, SpscProducer};
pub use config::{OverflowPolicy, RuntimeConfig, UnderrunPolicy};
pub use contracts::{AsrEngine, CaptureDevice, PlaybackDevice, ProviderTransport, Resampler, TtsEngine, VadEngine, VadResult};
pub use error::{AudioError, AudioResult};
pub use events::{RuntimeCommand, RuntimeEvent, RuntimeRoute, TtsRequest};
pub use lifecycle::RuntimeState;
pub use local::{LocalVoiceConfig, LocalVoiceEvent, LocalVoiceMetrics, LocalVoiceRuntime};
pub use routing::{resolve_voice_route, RouteCapabilities, RouteDecision, VoiceRoute, VoiceSettingsSnapshot, VOICE_SETTINGS_SCHEMA_VERSION};

pub use devices::{enumerate_devices, AudioDeviceRuntime, AudioPlaybackRuntime, CaptureReceiver, DeviceDescriptor, DeviceDiagnosticsHandle, DeviceMetrics, DeviceMonitor, EndpointDirection, EndpointId, PlaybackLevelSnapshot, PlaybackSender};
pub use diagnostics::{DeviceDiagnosticRing, DiagnosticRing, MetricQuantiles};

pub use dsp::{duplicate_mono, f32_to_i16, i16_to_f32, mix_to_mono, normalize_f32, resample_linear, resampled_frame_count, LinearResampler, PcmFramer};
pub use turn::{TurnHoldBuffer, TurnHoldConfig, TurnHoldStatus, DEFAULT_MAX_HOLD};
pub use vad::{SpeechEvent, SpeechEventKind, SpectralNoiseReducer, VadConfig, VadSegmenter};

pub use tts::{TtsCancellationToken, TtsEngineKind, TtsEvent, TtsMetrics, TtsProfileSnapshot, TtsProsodySnapshot, TtsScheduler, TtsSchedulerConfig, TtsSynthesis, DEFAULT_TTS_EVENT_CAPACITY, DEFAULT_TTS_PREFETCH_WINDOW};

pub use tts_wav::{decode_pcm_wav, decode_wav_for_output, CloudWavAdapter, KittenWavAdapter, PiperWavAdapter, RoutedWavTtsEngine, WavSynthesisBackend};
pub use piper_host::PiperProcessBackend;
