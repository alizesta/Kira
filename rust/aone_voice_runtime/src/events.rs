use crate::AudioSpec;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeRoute { Local, GeminiLive }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TtsRequest {
    pub request_id: u64, pub turn_epoch: u64, pub character_id: String, pub text: String,
    pub voice_id: Option<String>, pub model_id: Option<String>, pub rate_milli: i32, pub volume_milli: u16,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeCommand {
    Start, Stop, SetRoute(RuntimeRoute), SelectInputDevice(String), SelectOutputDevice(String),
    Interrupt { turn_epoch: u64 }, UpdateCaptureSpec(AudioSpec), UpdatePlaybackSpec(AudioSpec),
    Synthesize(TtsRequest), CancelTts { request_id: u64, turn_epoch: u64 },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeEvent {
    Started, Stopped, StateChanged(crate::RuntimeState), RouteChanged(RuntimeRoute),
    DeviceSelected { input: bool, device_id: String }, DeviceLost { input: bool, device_id: String },
    AsrReady,
    TranscriptPartial { turn_epoch: u64, text: String }, TranscriptDraft { draft_id: u64, turn_epoch: u64, text: String }, TranscriptFinal { turn_epoch: u64, text: String },
    AsrDraftError { draft_id: u64, turn_epoch: u64, code: String, message: String },
    AsrError { turn_epoch: u64, code: String, message: String },
    SpeechStarted { turn_epoch: u64, sample_index: u64 }, SpeechEnded { turn_epoch: u64, sample_index: u64 },
    PlaybackStarted { turn_epoch: u64 }, PlaybackFinished { turn_epoch: u64 }, PlaybackInterrupted { turn_epoch: u64 },
    TtsCompleted { request_id: u64, turn_epoch: u64 }, Error { operation: &'static str, message: String },
    MetricsSnapshot { captured_frames: u64, played_frames: u64, dropped_frames: u64, underruns: u64 },
}
