use crate::{AudioBuffer, AudioFrame, AudioResult, AudioSpec, RuntimeEvent, RuntimeRoute, TtsCancellationToken, TtsProfileSnapshot, TtsRequest};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadResult { Silence, SpeechStarted { sample_index: u64 }, SpeechBargeIn { sample_index: u64 }, SpeechOngoing, SpeechEnded { sample_index: u64 } }
/// Device callbacks write to preallocated queues; this method drains frames on a worker.
pub trait CaptureDevice: Send {
    fn open(&mut self, requested: AudioSpec) -> AudioResult<AudioSpec>;
    fn read_frame(&mut self) -> AudioResult<Option<AudioFrame>>;
    fn start(&mut self) -> AudioResult<()>;
    fn stop(&mut self) -> AudioResult<()>;
    fn close(&mut self) -> AudioResult<()>;
}
pub trait PlaybackDevice: Send {
    fn open(&mut self, requested: AudioSpec) -> AudioResult<AudioSpec>;
    fn start(&mut self) -> AudioResult<()>;
    fn submit(&mut self, frame: AudioFrame) -> AudioResult<()>;
    fn stop(&mut self) -> AudioResult<()>;
    fn close(&mut self) -> AudioResult<()>;
}
pub trait Resampler: Send {
    fn input_spec(&self) -> AudioSpec;
    fn output_spec(&self) -> AudioSpec;
    fn process(&mut self, input: &AudioFrame, output: &mut AudioBuffer) -> AudioResult<usize>;
    fn reset(&mut self);
}
pub trait VadEngine: Send { fn process(&mut self, frame: &AudioFrame) -> AudioResult<VadResult>; fn reset(&mut self); }
pub trait AsrEngine: Send {
    fn start_turn(&mut self, turn_epoch: u64, input_spec: AudioSpec) -> AudioResult<()>;
    fn submit(&mut self, frame: AudioFrame) -> AudioResult<()>;
    fn finish_turn(&mut self, turn_epoch: u64) -> AudioResult<()>;
    /// Queue a bounded speculative recognition of the current utterance snapshot.
    /// Drafts are provisional and never enter the provider/tool dispatch path.
    fn submit_draft(&mut self, turn_epoch: u64, samples: &[f32]) -> AudioResult<u64>;
    fn cancel_draft(&mut self, draft_id: u64) -> AudioResult<()>;
    fn cancel_turn(&mut self, turn_epoch: u64) -> AudioResult<()>;
    fn drain_events(&mut self) -> AudioResult<Vec<RuntimeEvent>>;
}
pub trait TtsEngine: Send + 'static {
    /// Runs on the bounded TTS worker, never on a real-time device callback.
    /// Engine implementations must check the cancellation token between chunks
    /// and return AudioError::Cancelled when the request epoch becomes stale.
    fn synthesize(
        &mut self,
        request: &TtsRequest,
        sentence_index: u32,
        profile: &TtsProfileSnapshot,
        cancellation: &TtsCancellationToken,
    ) -> AudioResult<Vec<AudioFrame>>;
}

impl<T> TtsEngine for Box<T>
where
    T: TtsEngine + ?Sized,
{
    fn synthesize(
        &mut self,
        request: &TtsRequest,
        sentence_index: u32,
        profile: &TtsProfileSnapshot,
        cancellation: &TtsCancellationToken,
    ) -> AudioResult<Vec<AudioFrame>> {
        (**self).synthesize(request, sentence_index, profile, cancellation)
    }
}
pub trait ProviderTransport: Send {
    fn connect(&mut self, route: RuntimeRoute) -> AudioResult<()>;
    fn send_audio(&mut self, frame: AudioFrame) -> AudioResult<()>;
    fn poll_events(&mut self) -> AudioResult<Vec<RuntimeEvent>>;
    fn interrupt(&mut self, turn_epoch: u64) -> AudioResult<()>;
    fn disconnect(&mut self) -> AudioResult<()>;
}
