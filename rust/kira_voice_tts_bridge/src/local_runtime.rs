//! Native full-duplex Local Voice session. The Rust runtime is the sole
//! CPAL owner for microphone capture, local ASR, TTS scheduling and playback.
use kira_voice_runtime::{
    enumerate_devices, mix_to_mono, AudioBuffer, AudioDeviceRuntime, AudioError,
    AudioFrame, AudioResult, AudioSpec, AsrEngine, DeviceMetrics, FrameMetadata,
    LinearResampler, MetricQuantiles, PiperProcessBackend, PiperWavAdapter,
    RuntimeEvent, SampleFormat, SherpaAsrConfig, SherpaAsrEngine, SpeechEvent,
    TtsEngineKind, TtsEvent, TtsProfileSnapshot, TtsProsodySnapshot, TtsRequest,
    TtsScheduler, TtsSchedulerConfig, VadConfig, VadEngine, VadResult, VadSegmenter,
};
use pyo3::{exceptions::{PyRuntimeError, PyValueError}, prelude::*, types::PyDict};
use std::{
    collections::{HashMap, VecDeque},
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
    time::{Duration, Instant},
};

const VAD_RATE: u32 = 16_000;
const VAD_BLOCK: usize = 512;
const MAX_PENDING_FRAME_BYTES: usize = 64 * 1024 * 1024;
const MAX_CAPTURE_FRAMES_PER_POLL: usize = 128;

struct PendingFrame {
    request_id: u64,
    turn_epoch: u64,
    frame: AudioFrame,
}

struct SubmittedFrame {
    request_id: u64,
    turn_epoch: u64,
    frame_count: usize,
}

struct RequestState {
    turn_epoch: u64,
    expected_frames: usize,
    submitted_frames: usize,
    reclaimed_frames: usize,
    started: bool,
    cancelled: bool,
    started_at: Instant,
}

struct LocalEvent {
    kind: &'static str,
    turn_epoch: u64,
    request_id: Option<u64>,
    text: Option<String>,
    code: Option<String>,
    message: Option<String>,
}

impl LocalEvent {
    fn new(kind: &'static str, turn_epoch: u64) -> Self {
        Self { kind, turn_epoch, request_id: None, text: None, code: None, message: None }
    }

    fn error(operation: &'static str, code: &'static str, message: impl Into<String>, epoch: u64) -> Self {
        Self {
            kind: "error",
            turn_epoch: epoch,
            request_id: None,
            text: None,
            code: Some(code.to_owned()),
            message: Some(format!("{operation}: {}", message.into())),
        }
    }
}

#[pyclass(name = "LocalVoiceRuntime")]
pub(crate) struct PyLocalVoiceRuntime {
    device: Option<AudioDeviceRuntime>,
    asr: Option<SherpaAsrEngine>,
    scheduler: Option<TtsScheduler>,
    vad: VadSegmenter,
    input_resampler: LinearResampler,
    mono_input_spec: AudioSpec,
    vad_spec: AudioSpec,
    capture_tail: VecDeque<f32>,
    tail_epoch: Option<u64>,
    tail_next_sample_index: u64,
    next_vad_sequence: u64,
    current_turn_epoch: u64,
    active_asr_epoch: Option<u64>,
    barge_in_enabled: bool,
    mic_gain: f32,
    input_level: f32,
    muted: bool,
    poll_error_streak: u32,
    next_request_id: u64,
    pending_frames: VecDeque<PendingFrame>,
    submitted_frames: VecDeque<SubmittedFrame>,
    requests: HashMap<u64, RequestState>,
}

fn selected_endpoint(selection: &str, input: bool) -> AudioResult<Option<kira_voice_runtime::EndpointId>> {
    let selected = selection.trim();
    if selected.is_empty() || selected.eq_ignore_ascii_case("default") {
        return Ok(None);
    }
    let mut desired_name = selected.to_owned();
    let mut desired_host = String::new();
    let mut desired_index = None;
    if let Some(token) = selected.strip_prefix("kira-pa-v1:") {
        let identity: serde_json::Value = serde_json::from_str(token)
            .map_err(|_| AudioError::InvalidConfiguration("stored audio endpoint token is malformed"))?;
        desired_name = identity.get("name").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_owned();
        desired_host = identity.get("hostapi").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_owned();
        desired_index = identity.get("index").and_then(serde_json::Value::as_u64)
            .and_then(|value| usize::try_from(value).ok());
    } else if selected.contains('|') {
        let parts = selected.split('|').collect::<Vec<_>>();
        if parts.len() >= 2 {
            desired_host = parts[0].trim().to_owned();
            desired_name = parts[1].trim().to_owned();
            desired_index = parts.get(2).and_then(|value| value.trim().parse::<usize>().ok());
        }
    }
    if desired_name.is_empty() {
        return Err(AudioError::InvalidConfiguration("selected audio endpoint has no device name"));
    }
    let devices = enumerate_devices()?;
    let mut matches = devices.into_iter().filter(|device| {
        (if input { device.supports_input } else { device.supports_output })
            && (desired_name.is_empty() || device.id.name.eq_ignore_ascii_case(&desired_name))
            && (desired_host.is_empty() || device.id.host_api.eq_ignore_ascii_case(&desired_host))
    }).collect::<Vec<_>>();
    if let Some(index) = desired_index {
        if let Some(position) = matches.iter().position(|device| device.id.index == Some(index)) {
            return Ok(Some(matches.swap_remove(position).id));
        }
    }
    matches.into_iter().next().map(|device| Some(device.id)).ok_or_else(|| {
        AudioError::DeviceUnavailable(format!(
            "selected {} device was not found: {selected}",
            if input { "input" } else { "output" }
        ))
    })
}

fn map_audio_error(error: AudioError) -> PyErr {
    let message = error.to_string();
    match error {
        AudioError::InvalidConfiguration(_) | AudioError::InvalidBuffer(_) |
        AudioError::UnsupportedFormat(_) | AudioError::InvalidState(_) =>
            PyValueError::new_err(message),
        _ => PyRuntimeError::new_err(message),
    }
}

impl PyLocalVoiceRuntime {
    fn build(
        asr_host_path: String,
        asr_model_path: String,
        asr_tokens_path: String,
        python_path: String,
        project_root: String,
        temp_dir: String,
        input_device: String,
        output_device: String,
        sensitivity: u16,
        barge_in_enabled: bool,
        mic_gain: f32,
        asr_threads: u8,
        asr_timeout_seconds: u64,
        tts_timeout_seconds: u64,
        initial_turn_epoch: u64,
    ) -> AudioResult<Self> {
        if initial_turn_epoch == 0 {
            return Err(AudioError::InvalidConfiguration("initial turn epoch must be positive"));
        }
        let asr_config = SherpaAsrConfig::new(
            PathBuf::from(asr_host_path),
            PathBuf::from(asr_model_path),
            PathBuf::from(asr_tokens_path),
            asr_threads,
            Duration::from_secs(asr_timeout_seconds),
        )?;
        let mut asr = SherpaAsrEngine::new(asr_config)?;
        asr.warmup()?;

        let piper = PiperProcessBackend::new(
            PathBuf::from(python_path),
            PathBuf::from(project_root),
            PathBuf::from(temp_dir),
            Duration::from_secs(120),
            Duration::from_secs(tts_timeout_seconds),
        )?;

        let input = selected_endpoint(&input_device, true)?;
        let output = selected_endpoint(&output_device, false)?;
        let device = AudioDeviceRuntime::open(input, output, initial_turn_epoch)?;

        let mono_input_spec = AudioSpec::new(
            device.input_spec.sample_rate_hz(), 1, SampleFormat::F32,
        )?;
        let vad_spec = AudioSpec::new(VAD_RATE, 1, SampleFormat::F32)?;
        let input_resampler = LinearResampler::new(mono_input_spec, vad_spec);
        let mut vad_config = VadConfig::default();
        vad_config.sensitivity = sensitivity.clamp(50, 200);
        let vad = VadSegmenter::new(vad_config)?;
        let engine = PiperWavAdapter::new(piper, device.output_spec)?;
        let scheduler = TtsScheduler::new(engine, TtsSchedulerConfig::default(), initial_turn_epoch)?;

        Ok(Self {
            device: Some(device),
            asr: Some(asr),
            scheduler: Some(scheduler),
            vad,
            input_resampler,
            mono_input_spec,
            vad_spec,
            capture_tail: VecDeque::with_capacity(VAD_BLOCK * 4),
            tail_epoch: None,
            tail_next_sample_index: 0,
            next_vad_sequence: 1,
            current_turn_epoch: initial_turn_epoch,
            active_asr_epoch: None,
            barge_in_enabled,
            mic_gain: if mic_gain.is_finite() { mic_gain.clamp(0.5, 3.0) } else { 1.0 },
            input_level: 0.0,
            muted: false,
            poll_error_streak: 0,
            next_request_id: 1,
            pending_frames: VecDeque::new(),
            submitted_frames: VecDeque::new(),
            requests: HashMap::new(),
        })
    }

    fn start_asr_turn(&mut self, epoch: u64) -> AudioResult<()> {
        if self.active_asr_epoch == Some(epoch) {
            return Ok(());
        }
        if let Some(previous) = self.active_asr_epoch.take() {
            if let Some(asr) = self.asr.as_mut() {
                let _ = asr.cancel_turn(previous);
            }
        }
        self.asr.as_mut()
            .ok_or(AudioError::InvalidState("Local ASR runtime is closed"))?
            .start_turn(epoch, self.vad_spec)?;
        self.active_asr_epoch = Some(epoch);
        Ok(())
    }

    fn advance_turn_for_barge_in(&mut self, events: &mut Vec<LocalEvent>) -> AudioResult<u64> {
        let next = self.current_turn_epoch.checked_add(1)
            .ok_or(AudioError::InvalidState("voice turn epoch exhausted"))?;
        if let Some(previous) = self.active_asr_epoch.take() {
            if let Some(asr) = self.asr.as_mut() {
                let _ = asr.cancel_turn(previous);
            }
        }
        self.scheduler.as_ref()
            .ok_or(AudioError::InvalidState("Local TTS runtime is closed"))?
            .begin_turn(next)?;
        let device = self.device.as_ref()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        device.begin_playback_turn(next);
        device.diagnostics_handle().mark_barge_in_started();
        self.vad.advance_turn_epoch(next);
        let old_epoch = self.current_turn_epoch;
        self.current_turn_epoch = next;
        self.capture_tail.clear();
        self.tail_epoch = Some(next);
        for state in self.requests.values_mut() {
            if state.turn_epoch == old_epoch {
                state.cancelled = true;
            }
        }
        self.pending_frames.retain(|frame| frame.turn_epoch == next);
        self.requests.retain(|_, state| {
            !(state.cancelled && state.reclaimed_frames >= state.submitted_frames)
        });
        self.start_asr_turn(next)?;
        events.push(LocalEvent::new("playback_interrupted", next));
        Ok(next)
    }

    fn process_capture_frame(
        &mut self,
        frame: &AudioFrame,
        events: &mut Vec<LocalEvent>,
    ) -> AudioResult<()> {
        if frame.metadata.turn_epoch < self.current_turn_epoch {
            return Ok(());
        }
        if frame.metadata.turn_epoch > self.current_turn_epoch {
            self.current_turn_epoch = frame.metadata.turn_epoch;
            self.capture_tail.clear();
            self.tail_epoch = None;
            if let Some(active) = self.active_asr_epoch.take() {
                if let Some(asr) = self.asr.as_mut() {
                    let _ = asr.cancel_turn(active);
                }
            }
        }

        let source = frame.buffer.f32()?;
        let source_frames = frame.frame_count();
        let mut mono_buffer = AudioBuffer::new(SampleFormat::F32, source_frames);
        mix_to_mono(source, frame.spec.channels(), mono_buffer.f32_capacity_mut()?)?;
        if (self.mic_gain - 1.0).abs() > f32::EPSILON {
            for sample in mono_buffer.f32_capacity_mut()?.iter_mut().take(source_frames) {
                *sample = (*sample * self.mic_gain).clamp(-1.0, 1.0);
            }
        }
        mono_buffer.set_valid_samples(source_frames)?;
        if source_frames > 0 {
            let mut sum_squares = 0.0f64;
            for sample in mono_buffer.f32()?.iter().take(source_frames) {
                let value = f64::from(*sample);
                sum_squares += value * value;
            }
            self.input_level = (sum_squares / source_frames as f64).sqrt().clamp(0.0, 1.0) as f32;
        } else {
            self.input_level = 0.0;
        }
        let mono_frame = AudioFrame::new(self.mono_input_spec, frame.metadata, mono_buffer)?;

        let capacity = kira_voice_runtime::resampled_frame_count(
            source_frames, self.mono_input_spec.sample_rate_hz(), VAD_RATE,
        )?.saturating_add(8);
        let output = AudioBuffer::new(SampleFormat::F32, capacity);
        let resampled = self.input_resampler.process_frame(&mono_frame, output)?;
        let epoch = resampled.metadata.turn_epoch;
        let first_sample_index = resampled.metadata.first_sample_index;
        let samples = resampled.buffer.f32()?;

        if self.tail_epoch != Some(epoch) {
            self.capture_tail.clear();
            self.tail_epoch = Some(epoch);
            self.tail_next_sample_index = first_sample_index;
        } else if self.tail_next_sample_index.saturating_add(self.capture_tail.len() as u64) != first_sample_index {
            self.capture_tail.clear();
            self.tail_next_sample_index = first_sample_index;
        }
        self.capture_tail.extend(samples.iter().copied());

        while self.capture_tail.len() >= VAD_BLOCK {
            let block: Vec<f32> = self.capture_tail.drain(..VAD_BLOCK).collect();
            let block_start = self.tail_next_sample_index;
            self.tail_next_sample_index = self.tail_next_sample_index.saturating_add(VAD_BLOCK as u64);
            self.process_vad_block(&block, block_start, epoch, events)?;
        }
        Ok(())
    }

    fn process_vad_block(
        &mut self,
        samples: &[f32],
        first_sample_index: u64,
        epoch: u64,
        events: &mut Vec<LocalEvent>,
    ) -> AudioResult<()> {
        let device = self.device.as_ref()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        let speaking = device.playback.outstanding() > 0
            || self.scheduler.as_ref().is_some_and(|scheduler| !scheduler.is_idle());
        let output_level = device.output_level();
        if self.muted || (speaking && !self.barge_in_enabled) {
            return Ok(());
        }

        self.vad.set_playback_reference(speaking, output_level);
        let mut buffer = AudioBuffer::new(SampleFormat::F32, VAD_BLOCK);
        buffer.f32_capacity_mut()?.copy_from_slice(samples);
        buffer.set_valid_samples(VAD_BLOCK)?;
        let frame = AudioFrame::new(self.vad_spec, FrameMetadata {
            sequence: self.next_vad_sequence,
            first_sample_index,
            captured_at_ns: 0,
            turn_epoch: epoch,
        }, buffer)?;
        self.next_vad_sequence = self.next_vad_sequence.saturating_add(1);

        match self.vad.process(&frame)? {
            VadResult::SpeechStarted { .. } => {
                self.start_asr_turn(epoch)?;
                events.push(LocalEvent::new("speech_started", epoch));
            }
            VadResult::SpeechBargeIn { .. } => {
                let next = self.advance_turn_for_barge_in(events)?;
                events.push(LocalEvent::new("speech_started", next));
            }
            VadResult::SpeechEnded { .. } => {
                self.finish_asr_turn(epoch, events)?;
                events.push(LocalEvent::new("speech_ended", epoch));
            }
            VadResult::SpeechOngoing | VadResult::Silence => {}
        }
        Ok(())
    }

    fn finish_asr_turn(&mut self, epoch: u64, events: &mut Vec<LocalEvent>) -> AudioResult<()> {
        if self.active_asr_epoch != Some(epoch) {
            self.start_asr_turn(epoch)?;
        }
        let Some(samples) = self.vad.last_segment() else {
            if let Some(asr) = self.asr.as_mut() {
                let _ = asr.cancel_turn(epoch);
            }
            self.active_asr_epoch = None;
            return Ok(());
        };
        let mut buffer = AudioBuffer::new(SampleFormat::F32, samples.len());
        buffer.f32_capacity_mut()?.copy_from_slice(samples);
        buffer.set_valid_samples(samples.len())?;
        let frame = AudioFrame::new(self.vad_spec, FrameMetadata {
            sequence: self.next_vad_sequence,
            first_sample_index: 0,
            captured_at_ns: 0,
            turn_epoch: epoch,
        }, buffer)?;
        self.next_vad_sequence = self.next_vad_sequence.saturating_add(1);
        let asr = self.asr.as_mut()
            .ok_or(AudioError::InvalidState("Local ASR runtime is closed"))?;
        asr.submit(frame)?;
        asr.finish_turn(epoch)?;
        self.active_asr_epoch = None;
        let mut event = LocalEvent::new("asr_submitted", epoch);
        event.message = Some(format!("{} samples", samples.len()));
        events.push(event);
        Ok(())
    }

    fn poll_capture(&mut self, events: &mut Vec<LocalEvent>) -> AudioResult<()> {
        let mut processed = 0usize;
        while processed < MAX_CAPTURE_FRAMES_PER_POLL {
            let frame = match self.device.as_mut() {
                Some(device) => device.capture.try_read(),
                None => None,
            };
            let Some(frame) = frame else { break; };
            let result = self.process_capture_frame(&frame, events);
            if let Some(device) = self.device.as_mut() {
                let _ = device.capture.recycle(frame);
            }
            result?;
            processed += 1;
        }
        if let Some(device) = self.device.as_ref() {
            for event in device.drain_device_events() {
                match event {
                    RuntimeEvent::DeviceLost { input, device_id } => {
                        let mut item = LocalEvent::new("device_lost", self.current_turn_epoch);
                        item.code = Some(if input { "input_device_lost" } else { "output_device_lost" }.to_owned());
                        item.message = Some(device_id);
                        events.push(item);
                    }
                    RuntimeEvent::Error { operation, message } => {
                        events.push(LocalEvent::error(operation, "device_error", message, self.current_turn_epoch));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn poll_asr(&mut self, events: &mut Vec<LocalEvent>) -> AudioResult<()> {
        let Some(asr) = self.asr.as_mut() else { return Ok(()); };
        for event in asr.drain_events()? {
            match event {
                RuntimeEvent::TranscriptFinal { turn_epoch, text } => {
                    if turn_epoch == self.current_turn_epoch {
                        let mut item = LocalEvent::new("transcript_final", turn_epoch);
                        item.text = Some(text);
                        events.push(item);
                    }
                }
                RuntimeEvent::TranscriptPartial { turn_epoch, text } => {
                    if turn_epoch == self.current_turn_epoch {
                        let mut item = LocalEvent::new("transcript_partial", turn_epoch);
                        item.text = Some(text);
                        events.push(item);
                    }
                }
                RuntimeEvent::AsrError { turn_epoch, code, message } => {
                    if turn_epoch == self.current_turn_epoch {
                        let mut item = LocalEvent::new("asr_error", turn_epoch);
                        item.code = Some(code);
                        item.message = Some(message);
                        events.push(item);
                    }
                }
                RuntimeEvent::Error { operation, message } => {
                    events.push(LocalEvent::error(operation, "asr_runtime_error", message, self.current_turn_epoch));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn poll_tts(&mut self, events: &mut Vec<LocalEvent>) -> AudioResult<()> {
        let Some(scheduler) = self.scheduler.as_ref() else { return Ok(()); };
        for event in scheduler.poll_events(64) {
            match event {
                TtsEvent::SynthesisReady { request_id, turn_epoch, frames, .. } => {
                    if turn_epoch != self.current_turn_epoch {
                        continue;
                    }
                    let expected_frames = frames.iter().map(AudioFrame::frame_count).sum::<usize>();
                    let incoming_bytes = frames.iter().fold(0usize, |total, frame| {
                        total.saturating_add(frame.buffer.valid_samples().saturating_mul(4))
                    });
                    if self.pending_bytes().saturating_add(incoming_bytes) > MAX_PENDING_FRAME_BYTES {
                        self.requests.remove(&request_id);
                        events.push(LocalEvent::error(
                            "tts_queue", "pending_audio_limit",
                            "Native TTS pending audio exceeded its 64 MiB bound", turn_epoch,
                        ));
                        continue;
                    }
                    if let Some(state) = self.requests.get_mut(&request_id) {
                        state.expected_frames = expected_frames;
                    } else {
                        self.requests.insert(request_id, RequestState {
                            turn_epoch,
                            expected_frames,
                            submitted_frames: 0,
                            reclaimed_frames: 0,
                            started: false,
                            cancelled: false,
                            started_at: Instant::now(),
                        });
                    }
                    for frame in frames {
                        self.pending_frames.push_back(PendingFrame { request_id, turn_epoch, frame });
                    }
                }
                TtsEvent::SynthesisFailed { request_id, turn_epoch, message } => {
                    self.requests.remove(&request_id);
                    let mut item = LocalEvent::error("tts_synthesis", "tts_synthesis_failed", message, turn_epoch);
                    item.request_id = Some(request_id);
                    events.push(item);
                }
                TtsEvent::SynthesisCancelled { request_id, turn_epoch } => {
                    let remove = if let Some(state) = self.requests.get_mut(&request_id) {
                        state.cancelled = true;
                        state.reclaimed_frames >= state.submitted_frames
                    } else {
                        false
                    };
                    if remove {
                        self.requests.remove(&request_id);
                    }
                    let mut item = LocalEvent::new("synthesis_cancelled", turn_epoch);
                    item.request_id = Some(request_id);
                    events.push(item);
                }
            }
        }
        Ok(())
    }

    fn pump_playback(&mut self, events: &mut Vec<LocalEvent>) -> AudioResult<()> {
        let device = self.device.as_mut()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        let mut attempts = 0usize;
        while attempts < 64 {
            let Some(pending) = self.pending_frames.pop_front() else { break; };
            if pending.turn_epoch != self.current_turn_epoch {
                attempts += 1;
                continue;
            }
            let started_at = self.requests.get(&pending.request_id)
                .filter(|state| state.turn_epoch == pending.turn_epoch)
                .map(|state| state.started_at);
            let frame_count = pending.frame.frame_count();
            match device.try_submit_tts_frame_at(pending.frame, started_at) {
                Ok(()) => {
                    let mut announce_start = false;
                    if let Some(state) = self.requests.get_mut(&pending.request_id) {
                        state.submitted_frames = state.submitted_frames.saturating_add(frame_count);
                        if !state.started && !state.cancelled {
                            state.started = true;
                            announce_start = true;
                        }
                    }
                    if announce_start {
                        let mut item = LocalEvent::new("playback_started", pending.turn_epoch);
                        item.request_id = Some(pending.request_id);
                        events.push(item);
                    }
                    self.submitted_frames.push_back(SubmittedFrame {
                        request_id: pending.request_id,
                        turn_epoch: pending.turn_epoch,
                        frame_count,
                    });
                }
                Err((AudioError::QueueFull, frame)) => {
                    self.pending_frames.push_front(PendingFrame {
                        request_id: pending.request_id,
                        turn_epoch: pending.turn_epoch,
                        frame,
                    });
                    break;
                }
                Err((error, _frame)) => {
                    let mut item = LocalEvent::error("tts_playback", "playback_submit_failed", error.to_string(), pending.turn_epoch);
                    item.request_id = Some(pending.request_id);
                    events.push(item);
                }
            }
            attempts += 1;
        }
        Ok(())
    }

    fn reclaim_playback(&mut self, events: &mut Vec<LocalEvent>) -> AudioResult<()> {
        let device = self.device.as_mut()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        let mut reclaimed = Vec::<AudioBuffer>::new();
        device.reclaim_playback(&mut reclaimed);
        for _buffer in reclaimed {
            let Some(meta) = self.submitted_frames.pop_front() else { break; };
            let mut finished = false;
            let mut remove = false;
            if let Some(state) = self.requests.get_mut(&meta.request_id) {
                if state.turn_epoch == meta.turn_epoch {
                    state.reclaimed_frames = state.reclaimed_frames.saturating_add(meta.frame_count);
                    finished = !state.cancelled
                        && state.expected_frames > 0
                        && state.reclaimed_frames >= state.expected_frames;
                    remove = state.cancelled && state.reclaimed_frames >= state.submitted_frames;
                }
            }
            if finished {
                let mut item = LocalEvent::new("playback_finished", meta.turn_epoch);
                item.request_id = Some(meta.request_id);
                events.push(item);
                remove = true;
            }
            if remove {
                self.requests.remove(&meta.request_id);
            }
        }
        Ok(())
    }

    fn poll_native(&mut self) -> AudioResult<Vec<LocalEvent>> {
        let mut events = Vec::new();
        self.poll_capture(&mut events)?;
        self.poll_asr(&mut events)?;
        self.poll_tts(&mut events)?;
        self.pump_playback(&mut events)?;
        self.reclaim_playback(&mut events)?;
        Ok(events)
    }

    fn advance_epoch(&mut self) -> AudioResult<u64> {
        let old = self.current_turn_epoch;
        let next = old.checked_add(1)
            .ok_or(AudioError::InvalidState("voice turn epoch exhausted"))?;
        if let Some(active) = self.active_asr_epoch.take() {
            if let Some(asr) = self.asr.as_mut() {
                let _ = asr.cancel_turn(active);
            }
        }
        self.scheduler.as_ref()
            .ok_or(AudioError::InvalidState("Local TTS runtime is closed"))?
            .begin_turn(next)?;
        let device = self.device.as_ref()
            .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
        device.begin_playback_turn(next);
        self.vad.advance_turn_epoch(next);
        self.current_turn_epoch = next;
        self.capture_tail.clear();
        self.tail_epoch = Some(next);
        for state in self.requests.values_mut() {
            if state.turn_epoch == old {
                state.cancelled = true;
            }
        }
        self.pending_frames.retain(|frame| frame.turn_epoch == next);
        self.requests.retain(|_, state| {
            !(state.cancelled && state.reclaimed_frames >= state.submitted_frames)
        });
        Ok(next)
    }

    fn close_runtime(&mut self) {
        self.pending_frames.clear();
        self.submitted_frames.clear();
        self.requests.clear();
        if let Some(scheduler) = self.scheduler.as_mut() {
            scheduler.shutdown();
        }
        self.scheduler.take();
        self.asr.take();
        if let Some(device) = self.device.take() {
            device.stop();
        }
        self.active_asr_epoch = None;
        self.capture_tail.clear();
    }

    fn is_speaking_native(&self) -> bool {
        !self.pending_frames.is_empty()
            || !self.submitted_frames.is_empty()
            || self.device.as_ref().is_some_and(|device| device.playback.outstanding() > 0)
            || self.scheduler.as_ref().is_some_and(|scheduler| !scheduler.is_idle())
    }

    fn pending_bytes(&self) -> usize {
        self.pending_frames.iter().fold(0usize, |total, pending| {
            total.saturating_add(pending.frame.buffer.valid_samples().saturating_mul(4))
        })
    }
}

#[pymethods]
impl PyLocalVoiceRuntime {
    #[new]
    #[pyo3(signature = (
        asr_host_path, asr_model_path, asr_tokens_path, python_path, project_root, temp_dir,
        input_device=String::new(), output_device=String::new(), sensitivity=100, barge_in_enabled=true,
        asr_threads=4, asr_timeout_seconds=30, tts_timeout_seconds=120, initial_turn_epoch=1,
        mic_gain_milli=1000
    ))]
    fn new(
        py: Python<'_>,
        asr_host_path: String,
        asr_model_path: String,
        asr_tokens_path: String,
        python_path: String,
        project_root: String,
        temp_dir: String,
        input_device: String,
        output_device: String,
        sensitivity: u16,
        barge_in_enabled: bool,
        asr_threads: u8,
        asr_timeout_seconds: u64,
        tts_timeout_seconds: u64,
        initial_turn_epoch: u64,
        mic_gain_milli: u16,
    ) -> PyResult<Self> {
        if !(5..=120).contains(&asr_timeout_seconds) || !(5..=120).contains(&tts_timeout_seconds) {
            return Err(PyValueError::new_err("ASR/TTS timeout must be between 5 and 120 seconds"));
        }
        if !(1..=8).contains(&asr_threads) || !(50..=200).contains(&sensitivity) {
            return Err(PyValueError::new_err("ASR threads or microphone sensitivity is outside supported bounds"));
        }
        let build = move || {
            catch_unwind(AssertUnwindSafe(|| Self::build(
                asr_host_path, asr_model_path, asr_tokens_path, python_path,
                project_root, temp_dir, input_device, output_device, sensitivity,
                barge_in_enabled, f32::from(mic_gain_milli.clamp(500, 3000)) / 1000.0,
                asr_threads, asr_timeout_seconds, tts_timeout_seconds, initial_turn_epoch,
            )))
            .map_err(|_| AudioError::EngineFailure("native Local Voice initialization panicked".to_owned()))?
        };
        let runtime = py.detach(build)
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        Ok(runtime)
    }

    #[pyo3(signature = (
        text, character_id, voice_id, model_id, rate_milli, volume_milli, pitch_milli,
        length_scale_milli=1000, noise_scale_milli=667, noise_w_milli=800,
        comma_pause_ms=180, sentence_pause_ms=320
    ))]
    fn speak(
        &mut self,
        text: String,
        character_id: String,
        voice_id: Option<String>,
        model_id: Option<String>,
        rate_milli: u16,
        volume_milli: u16,
        pitch_milli: i16,
        length_scale_milli: u16,
        noise_scale_milli: u16,
        noise_w_milli: u16,
        comma_pause_ms: u16,
        sentence_pause_ms: u16,
    ) -> PyResult<u64> {
        let result = catch_unwind(AssertUnwindSafe(|| -> AudioResult<u64> {
            if text.trim().is_empty() || text.len() > 32_000 {
                return Err(AudioError::InvalidConfiguration("TTS text is empty or too long"));
            }
            if character_id.trim().is_empty() || character_id.len() > 80 {
                return Err(AudioError::InvalidConfiguration("TTS character_id is invalid"));
            }
            let request_id = self.next_request_id;
            self.next_request_id = self.next_request_id.checked_add(1)
                .ok_or(AudioError::InvalidState("TTS request identifier exhausted"))?;
            let profile = TtsProfileSnapshot {
                character_id: character_id.clone(),
                engine: TtsEngineKind::Piper,
                voice_id: voice_id.clone(),
                model_id: model_id.clone(),
                rate_milli,
                volume_milli,
                prosody: TtsProsodySnapshot {
                    pitch_milli: pitch_milli.clamp(-550, 550),
                    length_scale_milli: length_scale_milli.clamp(500, 1500),
                    noise_scale_milli: noise_scale_milli.clamp(500, 900),
                    noise_w_milli: noise_w_milli.clamp(600, 950),
                    comma_pause_ms: comma_pause_ms.min(1500),
                    sentence_pause_ms: sentence_pause_ms.min(2500),
                },
            };
            profile.validate()?;
            let request = TtsRequest {
                request_id,
                turn_epoch: self.current_turn_epoch,
                character_id,
                text,
                voice_id,
                model_id,
                rate_milli: i32::from(rate_milli),
                volume_milli,
            };
            self.scheduler.as_ref()
                .ok_or(AudioError::InvalidState("Local TTS runtime is closed"))?
                .submit(request, profile, 0)?;
            self.requests.insert(request_id, RequestState {
                turn_epoch: self.current_turn_epoch,
                expected_frames: 0,
                submitted_frames: 0,
                reclaimed_frames: 0,
                started: false,
                cancelled: false,
                started_at: Instant::now(),
            });
            Ok(request_id)
        }));
        match result {
            Ok(Ok(request_id)) => Ok(request_id),
            Ok(Err(error)) => Err(map_audio_error(error)),
            Err(_) => Err(PyRuntimeError::new_err("native Local Voice TTS operation panicked")),
        }
    }

    fn set_muted(&mut self, muted: bool) -> PyResult<()> {
        match catch_unwind(AssertUnwindSafe(|| { self.muted = muted; })) {
            Ok(()) => Ok(()),
            Err(_) => Err(PyRuntimeError::new_err("native Local Voice mute operation panicked")),
        }
    }

    fn interrupt(&mut self) -> PyResult<u64> {
        match catch_unwind(AssertUnwindSafe(|| self.advance_epoch())) {
            Ok(Ok(epoch)) => Ok(epoch),
            Ok(Err(error)) => Err(map_audio_error(error)),
            Err(_) => Err(PyRuntimeError::new_err("native Local Voice interruption panicked")),
        }
    }

    fn poll_events(&mut self, py: Python<'_>) -> PyResult<Vec<Py<PyDict>>> {
        let events = match catch_unwind(AssertUnwindSafe(|| self.poll_native())) {
            Ok(Ok(events)) => {
                self.poll_error_streak = 0;
                events
            }
            Ok(Err(error)) => {
                self.poll_error_streak = self.poll_error_streak.saturating_add(1);
                if self.poll_error_streak == 1 || self.poll_error_streak % 100 == 0 {
                    vec![LocalEvent::error(
                        "runtime_poll", "runtime_poll_failed", error.to_string(), self.current_turn_epoch,
                    )]
                } else {
                    Vec::new()
                }
            }
            Err(_) => {
                self.poll_error_streak = self.poll_error_streak.saturating_add(1);
                if self.poll_error_streak == 1 || self.poll_error_streak % 100 == 0 {
                    vec![LocalEvent::error(
                        "runtime_poll", "runtime_poll_panicked",
                        "native Local Voice polling panicked", self.current_turn_epoch,
                    )]
                } else {
                    Vec::new()
                }
            }
        };
        let mut result = Vec::with_capacity(events.len());
        for event in events {
            let dict = PyDict::new(py);
            dict.set_item("type", event.kind)?;
            dict.set_item("turn_epoch", event.turn_epoch)?;
            if let Some(request_id) = event.request_id { dict.set_item("request_id", request_id)?; }
            if let Some(text) = event.text { dict.set_item("text", text)?; }
            if let Some(code) = event.code { dict.set_item("code", code)?; }
            if let Some(message) = event.message { dict.set_item("message", message)?; }
            result.push(dict.unbind());
        }
        Ok(result)
    }

    fn poll_levels(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.device.as_ref()
                .map(|device| device.metrics())
                .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))
        }));
        let metrics = match result {
            Ok(Ok(metrics)) => metrics,
            Ok(Err(error)) => return Err(map_audio_error(error)),
            Err(_) => return Err(PyRuntimeError::new_err("native Local Voice level polling panicked")),
        };
        let result = metrics_to_dict(py, &metrics)?;
        let output_level = self.device.as_ref().map(|device| device.output_level()).unwrap_or(0.0);
        result.bind(py).set_item("input_level", self.input_level)?;
        result.bind(py).set_item("output_level", output_level)?;
        Ok(result)
    }

    fn metrics(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        let result = catch_unwind(AssertUnwindSafe(|| {
            let device = self.device.as_ref()
                .map(|value| value.metrics())
                .ok_or(AudioError::InvalidState("Local audio device runtime is closed"))?;
            let asr = self.asr.as_ref()
                .map(SherpaAsrEngine::inference_metrics)
                .ok_or(AudioError::InvalidState("Local ASR runtime is closed"))?;
            let tts = self.scheduler.as_ref()
                .map(TtsScheduler::metrics)
                .ok_or(AudioError::InvalidState("Local TTS runtime is closed"))?;
            Ok::<_, AudioError>((device, asr, tts))
        }));
        let (device, asr, tts) = match result {
            Ok(Ok(values)) => values,
            Ok(Err(error)) => return Err(map_audio_error(error)),
            Err(_) => return Err(PyRuntimeError::new_err("native Local Voice diagnostics panicked")),
        };
        let dict = PyDict::new(py);
        dict.set_item("turn_epoch", self.current_turn_epoch)?;
        dict.set_item("is_speaking", self.is_speaking_native())?;
        dict.set_item("pending_frame_bytes", self.pending_bytes())?;
        dict.set_item("asr_inference", quantiles_to_dict(py, asr)?)?;
        dict.set_item("asr_samples_ns", self.asr.as_ref().map(SherpaAsrEngine::inference_samples_ns).unwrap_or_default())?;
        dict.set_item("tts_submitted", tts.submitted)?;
        dict.set_item("tts_synthesized", tts.synthesized)?;
        dict.set_item("tts_failed", tts.failed)?;
        dict.set_item("tts_cancelled", tts.cancelled)?;
        dict.set_item("tts_queue_overflows", tts.queue_overflows)?;
        dict.set_item("tts_synthesis_duration", quantiles_to_dict(py, tts.synthesis_duration)?)?;
        dict.set_item("device_metrics", metrics_to_dict(py, &device)?)?;
        if let Some(runtime) = self.device.as_ref() {
            let ring = runtime.diagnostic_ring();
            let samples = PyDict::new(py);
            samples.set_item("capture_callback_ns", ring.capture_callback_ns)?;
            samples.set_item("playback_callback_ns", ring.playback_callback_ns)?;
            samples.set_item("capture_queue_age_ns", ring.capture_queue_age_ns)?;
            samples.set_item("playback_queue_age_ns", ring.playback_queue_age_ns)?;
            samples.set_item("dsp_processing_ns", ring.dsp_processing_ns)?;
            samples.set_item("first_audio_latency_ns", ring.first_audio_latency_ns)?;
            samples.set_item("barge_in_latency_ns", ring.barge_in_latency_ns)?;
            samples.set_item("level_tap_ns", ring.level_tap_ns)?;
            dict.set_item("diagnostic_samples", samples)?;
            dict.set_item("input_device", runtime.input_endpoint.name.clone())?;
            dict.set_item("output_device", runtime.output_endpoint.name.clone())?;
        }
        Ok(dict.unbind())
    }

    fn is_speaking(&self) -> bool {
        self.is_speaking_native()
    }

    fn is_closed(&self) -> bool {
        self.device.is_none() || self.asr.is_none() || self.scheduler.is_none()
    }

    fn close(&mut self, py: Python<'_>) -> PyResult<()> {
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.pending_frames.clear();
            self.submitted_frames.clear();
            self.requests.clear();
            let mut scheduler = self.scheduler.take();
            let asr = self.asr.take();
            let device = self.device.take();
            self.active_asr_epoch = None;
            self.capture_tail.clear();
            py.detach(move || {
                if let Some(runtime) = scheduler.as_mut() {
                    runtime.shutdown();
                }
                drop(scheduler);
                drop(asr);
                if let Some(runtime) = device {
                    runtime.stop();
                }
            });
        }));
        match result {
            Ok(()) => Ok(()),
            Err(_) => Err(PyRuntimeError::new_err("native Local Voice shutdown panicked")),
        }
    }
}

fn metrics_to_dict(py: Python<'_>, metrics: &DeviceMetrics) -> PyResult<Py<PyDict>> {
    let dict = PyDict::new(py);
    dict.set_item("captured_samples", metrics.captured_samples)?;
    dict.set_item("played_samples", metrics.played_samples)?;
    dict.set_item("capture_drops", metrics.capture_drops)?;
    dict.set_item("playback_underruns", metrics.playback_underruns)?;
    dict.set_item("callback_errors", metrics.callback_errors)?;
    dict.set_item("capture_queue_depth", metrics.capture_queue_depth)?;
    dict.set_item("playback_queue_depth", metrics.playback_queue_depth)?;
    dict.set_item("capture_queue_high_water", metrics.capture_queue_high_water)?;
    dict.set_item("playback_queue_high_water", metrics.playback_queue_high_water)?;
    dict.set_item("output_latency_frames", metrics.output_latency_frames)?;
    dict.set_item("capture_callback", quantiles_to_dict(py, metrics.capture_callback)?)?;
    dict.set_item("playback_callback", quantiles_to_dict(py, metrics.playback_callback)?)?;
    dict.set_item("capture_queue_age", quantiles_to_dict(py, metrics.capture_queue_age)?)?;
    dict.set_item("playback_queue_age", quantiles_to_dict(py, metrics.playback_queue_age)?)?;
    dict.set_item("dsp_processing", quantiles_to_dict(py, metrics.dsp_processing)?)?;
    dict.set_item("first_audio_latency", quantiles_to_dict(py, metrics.first_audio_latency)?)?;
    dict.set_item("barge_in_latency", quantiles_to_dict(py, metrics.barge_in_latency)?)?;
    dict.set_item("level_tap", quantiles_to_dict(py, metrics.level_tap)?)?;
    Ok(dict.unbind())
}

fn quantiles_to_dict(py: Python<'_>, quantiles: MetricQuantiles) -> PyResult<Py<PyDict>> {
    let dict = PyDict::new(py);
    dict.set_item("samples", quantiles.samples)?;
    dict.set_item("p50_ns", quantiles.p50_ns)?;
    dict.set_item("p95_ns", quantiles.p95_ns)?;
    dict.set_item("p99_ns", quantiles.p99_ns)?;
    dict.set_item("max_ns", quantiles.max_ns)?;
    Ok(dict.unbind())
}
