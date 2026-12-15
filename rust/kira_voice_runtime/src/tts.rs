//! Bounded sentence-level TTS scheduling. Synthesis stays on a worker; device
//! callbacks consume only already-prepared PCM buffers from the playback queue.
use crate::{
    AudioBuffer, AudioError, AudioFrame, AudioResult, DiagnosticRing, MetricQuantiles,
    TtsEngine, TtsRequest,
};
use std::collections::{HashMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex, MutexGuard,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const DEFAULT_TTS_PREFETCH_WINDOW: usize = 2;
pub const DEFAULT_TTS_EVENT_CAPACITY: usize = 8;
const MAX_TTS_PREFETCH_WINDOW: usize = 8;
const MAX_TTS_EVENT_CAPACITY: usize = 64;
const TTS_ENVELOPE_HOP_MS: u32 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TtsEngineKind {
    Piper,
    Kitten,
    CloudWav,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TtsProsodySnapshot {
    /// Semitones multiplied by 1000. The Python Piper path is currently limited
    /// to ±550 milli-semitones.
    pub pitch_milli: i16,
    /// 1000 is the neutral duration/noise scale.
    pub length_scale_milli: u16,
    pub noise_scale_milli: u16,
    pub noise_w_milli: u16,
    pub comma_pause_ms: u16,
    pub sentence_pause_ms: u16,
}
impl Default for TtsProsodySnapshot {
    fn default() -> Self {
        Self {
            pitch_milli: 0,
            length_scale_milli: 1000,
            noise_scale_milli: 667,
            noise_w_milli: 800,
            comma_pause_ms: 180,
            sentence_pause_ms: 320,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TtsProfileSnapshot {
    pub character_id: String,
    pub engine: TtsEngineKind,
    pub voice_id: Option<String>,
    pub model_id: Option<String>,
    /// Playback speed ratio in thousandths; 1000 is normal speed.
    pub rate_milli: u16,
    /// Output gain ratio in thousandths; 1000 is unity gain.
    pub volume_milli: u16,
    pub prosody: TtsProsodySnapshot,
}
impl TtsProfileSnapshot {
    pub fn validate(&self) -> AudioResult<()> {
        if self.character_id.trim().is_empty() || self.character_id.len() > 80 {
            return Err(AudioError::InvalidConfiguration("TTS character_id must contain 1–80 bytes"));
        }
        if !(500..=1500).contains(&self.rate_milli) {
            return Err(AudioError::InvalidConfiguration("TTS rate must be between 0.5x and 1.5x"));
        }
        if self.volume_milli > 2000 {
            return Err(AudioError::InvalidConfiguration("TTS volume cannot exceed 2.0x"));
        }
        let p = self.prosody;
        if !(-550..=550).contains(&p.pitch_milli)
            || !(500..=1500).contains(&p.length_scale_milli)
            || !(500..=900).contains(&p.noise_scale_milli)
            || !(600..=950).contains(&p.noise_w_milli)
            || p.comma_pause_ms > 2000
            || p.sentence_pause_ms > 4000
        {
            return Err(AudioError::InvalidConfiguration("TTS prosody is outside the supported bounds"));
        }
        for identifier in [self.voice_id.as_deref(), self.model_id.as_deref()].into_iter().flatten() {
            if identifier.len() > 1024 || identifier.contains('\0') {
                return Err(AudioError::InvalidConfiguration("TTS voice/model identifier is invalid"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TtsSchedulerConfig {
    /// Queued sentences in addition to the active synthesis request.
    pub prefetch_window: usize,
    /// Maximum completed/error events awaiting the runtime owner.
    pub event_capacity: usize,
    /// Total additional attempts after the first synthesis error.
    pub max_retries: u8,
}
impl Default for TtsSchedulerConfig {
    fn default() -> Self {
        Self {
            prefetch_window: DEFAULT_TTS_PREFETCH_WINDOW,
            event_capacity: DEFAULT_TTS_EVENT_CAPACITY,
            max_retries: 1,
        }
    }
}
impl TtsSchedulerConfig {
    fn validate(self) -> AudioResult<Self> {
        if self.prefetch_window == 0 || self.prefetch_window > MAX_TTS_PREFETCH_WINDOW
            || self.event_capacity == 0 || self.event_capacity > MAX_TTS_EVENT_CAPACITY
            || self.max_retries > 2
        {
            return Err(AudioError::InvalidConfiguration("TTS scheduler queue/retry limits are invalid"));
        }
        Ok(self)
    }
}

#[derive(Debug, Clone)]
pub struct TtsCancellationToken {
    cancelled: Arc<AtomicBool>,
}
impl TtsCancellationToken {
    pub fn new() -> Self {
        Self { cancelled: Arc::new(AtomicBool::new(false)) }
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

#[derive(Debug)]
pub struct TtsSynthesis {
    frames: Vec<AudioFrame>,
    envelope: Vec<f32>,
}
impl TtsSynthesis {
    pub fn from_frames(frames: Vec<AudioFrame>, turn_epoch: u64) -> AudioResult<Self> {
        if frames.is_empty() {
            return Err(AudioError::InvalidBuffer("TTS engine returned no audio frames"));
        }
        let spec = frames[0].spec;
        let mut expected_sample_index = frames[0].metadata.first_sample_index;
        let mut levels = Vec::new();
        let hop_frames = ((u64::from(spec.sample_rate_hz()) * u64::from(TTS_ENVELOPE_HOP_MS)) / 1000)
            .max(1) as usize;
        let channels = usize::from(spec.channels());
        let mut hop_energy = 0.0f64;
        let mut hop_count = 0usize;

        for frame in &frames {
            if frame.spec != spec || frame.metadata.turn_epoch != turn_epoch {
                return Err(AudioError::InvalidBuffer("TTS frames changed format or turn epoch"));
            }
            if frame.metadata.first_sample_index != expected_sample_index || frame.frame_count() == 0 {
                return Err(AudioError::InvalidBuffer("TTS frames must be non-empty and sample-contiguous"));
            }
            expected_sample_index = expected_sample_index
                .checked_add(frame.frame_count() as u64)
                .ok_or(AudioError::InvalidBuffer("TTS sample clock overflow"))?;

            for frame_index in 0..frame.frame_count() {
                let mut frame_energy = 0.0f64;
                for channel in 0..channels {
                    let sample_index = frame_index * channels + channel;
                    let sample = match &frame.buffer {
                        AudioBuffer::F32 { samples, .. } => {
                            let value = samples[sample_index];
                            if !value.is_finite() {
                                return Err(AudioError::InvalidBuffer("TTS output contains a non-finite sample"));
                            }
                            f64::from(value.clamp(-1.0, 1.0))
                        }
                        AudioBuffer::I16 { samples, .. } => f64::from(samples[sample_index]) / 32768.0,
                    };
                    frame_energy += sample * sample;
                }
                hop_energy += frame_energy / channels as f64;
                hop_count += 1;
                if hop_count == hop_frames {
                    levels.push((hop_energy / hop_count as f64).sqrt() as f32);
                    hop_energy = 0.0;
                    hop_count = 0;
                }
            }
        }
        if hop_count > 0 {
            levels.push((hop_energy / hop_count as f64).sqrt() as f32);
        }
        if levels.is_empty() {
            return Err(AudioError::InvalidBuffer("TTS output contains no measurable audio"));
        }
        let mut sorted = levels.clone();
        sorted.sort_by(f32::total_cmp);
        let percentile_position = (sorted.len().saturating_sub(1) as f32) * 0.95;
        let lower = percentile_position.floor() as usize;
        let upper = percentile_position.ceil() as usize;
        let fraction = percentile_position - lower as f32;
        let reference = sorted[lower] + (sorted[upper] - sorted[lower]) * fraction;
        let reference = if reference.is_finite() && reference > f32::EPSILON { reference } else { 1.0 };
        let envelope = levels
            .into_iter()
            .map(|level| (level / reference).clamp(0.0, 1.0).powf(0.8))
            .collect();
        Ok(Self { frames, envelope })
    }

    pub fn frames(&self) -> &[AudioFrame] { &self.frames }
    pub fn envelope(&self) -> &[f32] { &self.envelope }
    pub fn into_parts(self) -> (Vec<AudioFrame>, Vec<f32>) { (self.frames, self.envelope) }
}

#[derive(Debug)]
pub enum TtsEvent {
    SynthesisReady {
        request_id: u64,
        turn_epoch: u64,
        character_id: String,
        sentence_index: u32,
        frames: Vec<AudioFrame>,
        envelope: Vec<f32>,
    },
    SynthesisFailed {
        request_id: u64,
        turn_epoch: u64,
        message: String,
    },
    SynthesisCancelled {
        request_id: u64,
        turn_epoch: u64,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TtsMetrics {
    pub submitted: u64,
    pub synthesized: u64,
    pub failed: u64,
    pub cancelled: u64,
    pub retried: u64,
    pub queue_overflows: u64,
    pub dropped_events: u64,
    pub synthesis_duration: MetricQuantiles,
}

struct Job {
    request: TtsRequest,
    profile: TtsProfileSnapshot,
    sentence_index: u32,
    token: TtsCancellationToken,
}
struct State {
    pending: VecDeque<Job>,
    events: VecDeque<TtsEvent>,
    active: HashMap<(u64, u64), TtsCancellationToken>,
    active_turn_epoch: u64,
    shutting_down: bool,
    metrics: TtsMetrics,
}
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    config: TtsSchedulerConfig,
    synthesis_duration_ns: DiagnosticRing,
}
fn lock_state(shared: &Shared) -> MutexGuard<'_, State> {
    shared.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct TtsScheduler {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}
impl TtsScheduler {
    pub fn new(
        engine: impl TtsEngine,
        config: TtsSchedulerConfig,
        initial_turn_epoch: u64,
    ) -> AudioResult<Self> {
        let config = config.validate()?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                pending: VecDeque::with_capacity(config.prefetch_window),
                events: VecDeque::with_capacity(config.event_capacity),
                active: HashMap::new(),
                active_turn_epoch: initial_turn_epoch,
                shutting_down: false,
                metrics: TtsMetrics::default(),
            }),
            changed: Condvar::new(),
            config,
            synthesis_duration_ns: DiagnosticRing::default(),
        });
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("kira-tts-scheduler".to_owned())
            .spawn(move || worker_loop(Box::new(engine), worker_shared))
            .map_err(|error| AudioError::EngineFailure(format!("could not start TTS worker: {error}")))?;
        Ok(Self { shared, worker: Some(worker) })
    }

    pub fn begin_turn(&self, turn_epoch: u64) -> AudioResult<()> {
        let mut state = lock_state(&self.shared);
        if state.shutting_down {
            return Err(AudioError::InvalidState("TTS scheduler is shutting down"));
        }
        if state.active_turn_epoch == turn_epoch {
            return Ok(());
        }
        state.active_turn_epoch = turn_epoch;
        let mut cancelled = Vec::new();
        state.pending.retain(|job| {
            if job.request.turn_epoch != turn_epoch {
                job.token.cancel();
                cancelled.push((job.request.request_id, job.request.turn_epoch));
                false
            } else {
                true
            }
        });
        for token in state.active.values() {
            token.cancel();
        }
        for (request_id, old_epoch) in cancelled {
            push_terminal_event(&self.shared, &mut state, TtsEvent::SynthesisCancelled {
                request_id,
                turn_epoch: old_epoch,
            });
            state.metrics.cancelled = state.metrics.cancelled.saturating_add(1);
        }
        self.shared.changed.notify_all();
        Ok(())
    }

    pub fn submit(
        &self,
        request: TtsRequest,
        profile: TtsProfileSnapshot,
        sentence_index: u32,
    ) -> AudioResult<()> {
        profile.validate()?;
        if request.request_id == 0 || request.text.trim().is_empty() || request.text.len() > 32_000 {
            return Err(AudioError::InvalidConfiguration("TTS request id/text is invalid"));
        }
        if request.character_id != profile.character_id
            || request.voice_id != profile.voice_id
            || request.model_id != profile.model_id
            || request.rate_milli != i32::from(profile.rate_milli)
            || request.volume_milli != profile.volume_milli
        {
            return Err(AudioError::InvalidConfiguration("TTS request does not match its immutable profile snapshot"));
        }
        let mut state = lock_state(&self.shared);
        if state.shutting_down {
            return Err(AudioError::InvalidState("TTS scheduler is shutting down"));
        }
        if request.turn_epoch != state.active_turn_epoch {
            return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
        }
        if state.events.len() >= self.shared.config.event_capacity {
            // The owner has not drained terminal events yet: apply backpressure instead of
            // ever dropping a terminal event later.
            state.metrics.queue_overflows = state.metrics.queue_overflows.saturating_add(1);
            return Err(AudioError::QueueFull);
        }
        if state.pending.len() >= self.shared.config.prefetch_window {
            state.metrics.queue_overflows = state.metrics.queue_overflows.saturating_add(1);
            return Err(AudioError::QueueFull);
        }
        if state.pending.iter().any(|job| job.request.request_id == request.request_id)
            || state.active.keys().any(|(id, _)| *id == request.request_id)
        {
            return Err(AudioError::InvalidConfiguration("TTS request id is already in flight"));
        }
        state.pending.push_back(Job {
            request,
            profile,
            sentence_index,
            token: TtsCancellationToken::new(),
        });
        state.metrics.submitted = state.metrics.submitted.saturating_add(1);
        self.shared.changed.notify_one();
        Ok(())
    }

    pub fn cancel_request(&self, request_id: u64, turn_epoch: u64) -> bool {
        let mut state = lock_state(&self.shared);
        let mut removed_pending = false;
        state.pending.retain(|job| {
            let matches = job.request.request_id == request_id && job.request.turn_epoch == turn_epoch;
            if matches {
                job.token.cancel();
                removed_pending = true;
            }
            !matches
        });
        let active = if let Some(token) = state.active.get(&(request_id, turn_epoch)) {
            token.cancel();
            true
        } else {
            false
        };
        if removed_pending {
            push_terminal_event(&self.shared, &mut state, TtsEvent::SynthesisCancelled { request_id, turn_epoch });
            state.metrics.cancelled = state.metrics.cancelled.saturating_add(1);
        }
        if removed_pending || active {
            self.shared.changed.notify_all();
        }
        removed_pending || active
    }

    pub fn poll_events(&self, max_events: usize) -> Vec<TtsEvent> {
        if max_events == 0 { return Vec::new(); }
        let mut state = lock_state(&self.shared);
        let count = max_events.min(state.events.len());
        let events = state.events.drain(..count).collect();
        self.shared.changed.notify_all();
        events
    }

    pub fn metrics(&self) -> TtsMetrics {
        let mut metrics = lock_state(&self.shared).metrics;
        metrics.synthesis_duration = self.shared.synthesis_duration_ns.quantiles();
        metrics
    }

    pub fn synthesis_duration_samples_ns(&self) -> Vec<u64> {
        self.shared.synthesis_duration_ns.samples()
    }

    pub fn is_idle(&self) -> bool {
        let state = lock_state(&self.shared);
        state.pending.is_empty() && state.active.is_empty() && state.events.is_empty()
    }

    pub fn shutdown(&mut self) {
        {
            let mut state = lock_state(&self.shared);
            if !state.shutting_down {
                state.shutting_down = true;
                for token in state.active.values() { token.cancel(); }
                for job in &state.pending { job.token.cancel(); }
                state.pending.clear();
            }
            self.shared.changed.notify_all();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Drop for TtsScheduler {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Every request ends with exactly one terminal event; dropping it would leave the owner waiting
/// forever for a request the scheduler already finished. The queue is therefore never allowed to
/// drop terminal events. Growth is bounded instead by `submit`, which refuses new work while
/// `event_capacity` events are waiting, so at most `event_capacity + prefetch_window + 1`
/// events can ever be queued (one per queued or active request).
fn push_terminal_event(_shared: &Shared, state: &mut State, event: TtsEvent) {
    state.events.push_back(event);
}

fn worker_loop(mut engine: Box<dyn TtsEngine>, shared: Arc<Shared>) {
    loop {
        let job = {
            let mut state = lock_state(&shared);
            while state.pending.is_empty() && !state.shutting_down {
                state = shared.changed.wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
            if state.shutting_down {
                return;
            }
            let Some(job) = state.pending.pop_front() else { continue; };
            if job.request.turn_epoch != state.active_turn_epoch {
                push_terminal_event(&shared, &mut state, TtsEvent::SynthesisCancelled {
                    request_id: job.request.request_id,
                    turn_epoch: job.request.turn_epoch,
                });
                state.metrics.cancelled = state.metrics.cancelled.saturating_add(1);
                continue;
            }
            state.active.insert((job.request.request_id, job.request.turn_epoch), job.token.clone());
            job
        };

        let mut attempts = 0u8;
        let synthesis = loop {
            if job.token.is_cancelled() {
                break Err(AudioError::Cancelled { turn_epoch: job.request.turn_epoch }.to_string());
            }
            let synthesis_started = Instant::now();
            let result = catch_unwind(AssertUnwindSafe(|| {
                engine.synthesize(&job.request, job.sentence_index, &job.profile, &job.token)
            }));
            shared.synthesis_duration_ns.record_ns(
                synthesis_started.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64,
            );
            let result = match result {
                Ok(result) => result,
                Err(_) => Err(AudioError::EngineFailure("TTS engine panicked".to_owned())),
            };
            match result {
                Ok(frames) => match TtsSynthesis::from_frames(frames, job.request.turn_epoch) {
                    Ok(synthesis) => break Ok(synthesis),
                    Err(_error) if attempts < shared.config.max_retries && !job.token.is_cancelled() => {
                        attempts = attempts.saturating_add(1);
                        let mut state = lock_state(&shared);
                        state.metrics.retried = state.metrics.retried.saturating_add(1);
                    }
                    Err(error) => break Err(error.to_string()),
                },
                Err(AudioError::Cancelled { .. }) => {
                    job.token.cancel();
                    break Err(AudioError::Cancelled { turn_epoch: job.request.turn_epoch }.to_string());
                }
                Err(_error) if attempts < shared.config.max_retries && !job.token.is_cancelled() => {
                    attempts = attempts.saturating_add(1);
                    let mut state = lock_state(&shared);
                    state.metrics.retried = state.metrics.retried.saturating_add(1);
                }
                Err(error) => break Err(error.to_string()),
            }
        };

        let mut state = lock_state(&shared);
        let cancelled = job.token.is_cancelled()
            || state.shutting_down
            || state.active_turn_epoch != job.request.turn_epoch;
        if cancelled {
            state.active.remove(&(job.request.request_id, job.request.turn_epoch));
            push_terminal_event(&shared, &mut state, TtsEvent::SynthesisCancelled {
                request_id: job.request.request_id,
                turn_epoch: job.request.turn_epoch,
            });
            state.metrics.cancelled = state.metrics.cancelled.saturating_add(1);
            shared.changed.notify_all();
            continue;
        }

        match synthesis {
            Ok(synthesis) => {
                while state.events.len() >= shared.config.event_capacity
                    && !state.shutting_down
                    && !job.token.is_cancelled()
                    && state.active_turn_epoch == job.request.turn_epoch
                {
                    let (next, _) = shared.changed.wait_timeout(state, Duration::from_millis(50))
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state = next;
                }
                if state.shutting_down || job.token.is_cancelled()
                    || state.active_turn_epoch != job.request.turn_epoch
                {
                    push_terminal_event(&shared, &mut state, TtsEvent::SynthesisCancelled {
                        request_id: job.request.request_id,
                        turn_epoch: job.request.turn_epoch,
                    });
                    state.metrics.cancelled = state.metrics.cancelled.saturating_add(1);
                } else {
                    let (frames, envelope) = synthesis.into_parts();
                    state.events.push_back(TtsEvent::SynthesisReady {
                        request_id: job.request.request_id,
                        turn_epoch: job.request.turn_epoch,
                        character_id: job.profile.character_id,
                        sentence_index: job.sentence_index,
                        frames,
                        envelope,
                    });
                    state.metrics.synthesized = state.metrics.synthesized.saturating_add(1);
                }
            }
            Err(message) => {
                push_terminal_event(&shared, &mut state, TtsEvent::SynthesisFailed {
                    request_id: job.request.request_id,
                    turn_epoch: job.request.turn_epoch,
                    message,
                });
                state.metrics.failed = state.metrics.failed.saturating_add(1);
            }
        }
        state.active.remove(&(job.request.request_id, job.request.turn_epoch));
        shared.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioSpec, SampleFormat};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Instant, Duration};

    struct FakeEngine {
        calls: Arc<AtomicUsize>,
        fail_first: bool,
        wait_for_cancel: bool,
    }
    impl TtsEngine for FakeEngine {
        fn synthesize(
            &mut self,
            request: &TtsRequest,
            _sentence_index: u32,
            _profile: &TtsProfileSnapshot,
            cancellation: &TtsCancellationToken,
        ) -> AudioResult<Vec<AudioFrame>> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            if self.wait_for_cancel {
                let deadline = Instant::now() + Duration::from_secs(2);
                while Instant::now() < deadline {
                    if cancellation.is_cancelled() {
                        return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
                    }
                    thread::sleep(Duration::from_millis(2));
                }
            }
            if self.fail_first && self.calls.load(Ordering::Acquire) == 1 {
                return Err(AudioError::EngineFailure("transient synthesis failure".to_owned()));
            }
            let spec = AudioSpec::new(24_000, 1, SampleFormat::F32)?;
            let mut buffer = AudioBuffer::new(SampleFormat::F32, 960);
            buffer.f32_capacity_mut()?.fill(0.1);
            buffer.set_valid_samples(960)?;
            let frame = AudioFrame::new(
                spec,
                crate::FrameMetadata {
                    sequence: request.request_id,
                    first_sample_index: 0,
                    captured_at_ns: 0,
                    turn_epoch: request.turn_epoch,
                },
                buffer,
            )?;
            Ok(vec![frame])
        }
    }

    fn request(id: u64, epoch: u64, character_id: &str) -> (TtsRequest, TtsProfileSnapshot) {
        let profile = TtsProfileSnapshot {
            character_id: character_id.to_owned(),
            engine: TtsEngineKind::Piper,
            voice_id: Some("mana".to_owned()),
            model_id: Some("mana.onnx".to_owned()),
            rate_milli: 1000,
            volume_milli: 1000,
            prosody: TtsProsodySnapshot::default(),
        };
        let request = TtsRequest {
            request_id: id,
            turn_epoch: epoch,
            character_id: character_id.to_owned(),
            text: "سلام".to_owned(),
            voice_id: profile.voice_id.clone(),
            model_id: profile.model_id.clone(),
            rate_milli: i32::from(profile.rate_milli),
            volume_milli: profile.volume_milli,
        };
        (request, profile)
    }

    fn wait_for_event(scheduler: &TtsScheduler) -> Option<TtsEvent> {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let mut events = scheduler.poll_events(1);
            if !events.is_empty() { return events.pop(); }
            thread::sleep(Duration::from_millis(2));
        }
        None
    }

    #[test]
    fn rejects_profile_cross_character_or_rate_mismatch() {
        let calls = Arc::new(AtomicUsize::new(0));
        let engine = FakeEngine { calls: Arc::clone(&calls), fail_first: false, wait_for_cancel: false };
        let scheduler = TtsScheduler::new(engine, TtsSchedulerConfig::default(), 1).expect("scheduler");
        let (mut request, profile) = request(1, 1, "kira");
        request.character_id = "ren".to_owned();
        assert!(scheduler.submit(request, profile, 0).is_err());
    }

    #[test]
    fn synthesis_runs_on_worker_and_emits_a_40ms_rms_envelope() {
        let calls = Arc::new(AtomicUsize::new(0));
        let engine = FakeEngine { calls: Arc::clone(&calls), fail_first: false, wait_for_cancel: false };
        let scheduler = TtsScheduler::new(engine, TtsSchedulerConfig::default(), 1).expect("scheduler");
        let (request, profile) = request(1, 1, "kira");
        scheduler.submit(request, profile, 0).expect("submit");
        let event = wait_for_event(&scheduler).expect("ready event");
        match event {
            TtsEvent::SynthesisReady { frames, envelope, character_id, .. } => {
                assert_eq!(frames.len(), 1);
                assert_eq!(character_id, "kira");
                assert_eq!(envelope.len(), 1);
                assert!(envelope[0] > 0.0 && envelope[0] <= 1.0);
            }
            _ => panic!("unexpected TTS event"),
        }
        assert_eq!(calls.load(Ordering::Acquire), 1);
    }

    #[test]
    fn scheduler_is_not_idle_until_ready_events_are_drained() {
        let calls = Arc::new(AtomicUsize::new(0));
        let engine = FakeEngine { calls: Arc::clone(&calls), fail_first: false, wait_for_cancel: false };
        let scheduler = TtsScheduler::new(engine, TtsSchedulerConfig::default(), 1).expect("scheduler");
        let (request, profile) = request(1, 1, "kira");
        scheduler.submit(request, profile, 0).expect("submit");

        let deadline = Instant::now() + Duration::from_secs(2);
        while scheduler.metrics().synthesized == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(scheduler.metrics().synthesized, 1);
        assert!(!scheduler.is_idle());
        assert_eq!(scheduler.poll_events(1).len(), 1);
        assert!(scheduler.is_idle());
        assert_eq!(calls.load(Ordering::Acquire), 1);
    }

    #[test]
    fn new_turn_cancels_active_synthesis_and_discards_stale_audio() {
        let calls = Arc::new(AtomicUsize::new(0));
        let engine = FakeEngine { calls: Arc::clone(&calls), fail_first: false, wait_for_cancel: true };
        let scheduler = TtsScheduler::new(engine, TtsSchedulerConfig::default(), 1).expect("scheduler");
        let (request, profile) = request(1, 1, "mika");
        scheduler.submit(request, profile, 0).expect("submit");
        let deadline = Instant::now() + Duration::from_secs(1);
        while calls.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
        scheduler.begin_turn(2).expect("new turn");
        let event = wait_for_event(&scheduler).expect("cancel event");
        assert!(matches!(event, TtsEvent::SynthesisCancelled { request_id: 1, turn_epoch: 1 }));
    }

    #[test]
    fn terminal_cancellations_are_preserved_when_the_event_queue_is_full() {
        let calls = Arc::new(AtomicUsize::new(0));
        let engine = FakeEngine {
            calls: Arc::clone(&calls),
            fail_first: false,
            wait_for_cancel: true,
        };
        let config = TtsSchedulerConfig {
            prefetch_window: 2,
            event_capacity: 1,
            max_retries: 0,
        };
        let scheduler = TtsScheduler::new(engine, config, 1).expect("scheduler");

        let (active, profile) = request(1, 1, "kira");
        scheduler.submit(active, profile, 0).expect("submit active request");
        let deadline = Instant::now() + Duration::from_secs(1);
        while calls.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(calls.load(Ordering::Acquire), 1, "first request must be active");

        for id in [2, 3] {
            let (pending, profile) = request(id, 1, "kira");
            scheduler.submit(pending, profile, id as u32).expect("submit pending request");
        }

        // Fill the normal event capacity with one pending cancellation.
        assert!(scheduler.cancel_request(2, 1));
        // This cancels the remaining pending request and the active request while the event
        // queue is already full. All three requests must still receive exactly one terminal event.
        scheduler.begin_turn(2).expect("advance turn");

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut events = Vec::new();
        while events.len() < 3 && Instant::now() < deadline {
            events.extend(scheduler.poll_events(8));
            if events.len() < 3 {
                thread::sleep(Duration::from_millis(2));
            }
        }

        assert_eq!(events.len(), 3, "no terminal cancellation may be dropped");
        let mut request_ids = events
            .into_iter()
            .map(|event| match event {
                TtsEvent::SynthesisCancelled { request_id, turn_epoch } => {
                    assert_eq!(turn_epoch, 1);
                    request_id
                }
                other => panic!("unexpected TTS event: {other:?}"),
            })
            .collect::<Vec<_>>();
        request_ids.sort_unstable();
        assert_eq!(request_ids, vec![1, 2, 3]);
        assert_eq!(scheduler.metrics().dropped_events, 0);
    }

    #[test]
    fn bounded_retry_runs_no_more_than_the_configured_attempts() {
        let calls = Arc::new(AtomicUsize::new(0));
        let engine = FakeEngine { calls: Arc::clone(&calls), fail_first: true, wait_for_cancel: false };
        let scheduler = TtsScheduler::new(engine, TtsSchedulerConfig { max_retries: 1, ..TtsSchedulerConfig::default() }, 1)
            .expect("scheduler");
        let (request, profile) = request(1, 1, "ren");
        scheduler.submit(request, profile, 0).expect("submit");
        let event = wait_for_event(&scheduler).expect("ready after retry");
        assert!(matches!(event, TtsEvent::SynthesisReady { .. }));
        assert_eq!(calls.load(Ordering::Acquire), 2);
        assert_eq!(scheduler.metrics().retried, 1);
    }
}
