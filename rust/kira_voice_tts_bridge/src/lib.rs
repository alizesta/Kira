#![cfg(feature = "python-extension")]

#[allow(dead_code, unused_imports)]
mod local_runtime;

use kira_voice_runtime::{
    decode_wav_for_output, enumerate_devices, AudioBuffer, AudioError, AudioPlaybackRuntime, AudioResult,
    PiperProcessBackend, PiperWavAdapter, RuntimeEvent, TtsEngineKind, TtsEvent, TtsProfileSnapshot,
    TtsProsodySnapshot, TtsRequest, TtsScheduler, TtsSchedulerConfig,
};
use pyo3::{exceptions::{PyRuntimeError, PyValueError}, prelude::*, types::PyDict};
use kira_voice_runtime::{resolve_voice_route, RouteCapabilities, VoiceRoute, VoiceSettingsSnapshot};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

const MAX_PENDING_FRAME_BYTES: usize = 64 * 1024 * 1024;

struct PendingFrame {
    request_id: u64,
    turn_epoch: u64,
    frame: kira_voice_runtime::AudioFrame,
}

fn pending_frame_bytes(frames: &VecDeque<PendingFrame>) -> usize {
    frames.iter().fold(0usize, |total, pending| {
        total.saturating_add(pending.frame.buffer.valid_samples().saturating_mul(4))
    })
}

fn incoming_frame_bytes(frames: &[kira_voice_runtime::AudioFrame]) -> usize {
    frames.iter().fold(0usize, |total, frame| {
        total.saturating_add(frame.buffer.valid_samples().saturating_mul(4))
    })
}

struct SubmittedFrame {
    request_id: u64,
    turn_epoch: u64,
    frame_count: usize,
}

struct RequestState {
    turn_epoch: u64,
    character_id: String,
    expected_frames: usize,
    submitted_frames: usize,
    reclaimed_frames: usize,
    start_frame: Option<u64>,
    envelope: Vec<f32>,
    cancelled: bool,
    request_started_at: Instant,
}

#[pyclass(name = "TtsRuntime")]
struct PyTtsRuntime {
    scheduler: Option<TtsScheduler>,
    device: Option<AudioPlaybackRuntime>,
    active_turn_epoch: u64,
    pending_frames: VecDeque<PendingFrame>,
    submitted_frames: VecDeque<SubmittedFrame>,
    requests: HashMap<u64, RequestState>,
    submit_started_at: HashMap<u64, (u64, Instant)>,
    scheduled_frame_cursor: u64,
    playback_active: bool,
}

#[pymethods]
impl PyTtsRuntime {
    #[new]
    #[pyo3(signature = (python_path, project_root, temp_dir, output_device=String::new(), initial_turn_epoch=1, synthesis_timeout_seconds=120))]
    fn new(
        py: Python<'_>,
        python_path: String,
        project_root: String,
        temp_dir: String,
        output_device: String,
        initial_turn_epoch: u64,
        synthesis_timeout_seconds: u64,
    ) -> PyResult<Self> {
        if !(5..=120).contains(&synthesis_timeout_seconds) {
            return Err(PyValueError::new_err("synthesis timeout must be between 5 and 120 seconds"));
        }
        let create = move || -> AudioResult<(AudioPlaybackRuntime, TtsScheduler)> {
            let endpoint = if output_device.trim().is_empty() {
                None
            } else {
                let devices = enumerate_devices()?;
                let descriptor = devices.into_iter().find(|device| {
                    device.supports_output
                        && (device.id.name == output_device || device.id.stable_key() == output_device)
                }).ok_or_else(|| AudioError::DeviceUnavailable(
                    format!("requested TTS output device was not found: {output_device}")
                ))?;
                Some(descriptor.id)
            };
            let device = AudioPlaybackRuntime::open(endpoint, initial_turn_epoch)?;
            let backend = PiperProcessBackend::new(
                PathBuf::from(python_path),
                PathBuf::from(project_root),
                PathBuf::from(temp_dir),
                Duration::from_secs(120),
                Duration::from_secs(synthesis_timeout_seconds),
            )?;
            let engine = PiperWavAdapter::new(backend, device.output_spec)?;
            let scheduler = TtsScheduler::new(
                engine, TtsSchedulerConfig::default(), initial_turn_epoch,
            )?;
            Ok((device, scheduler))
        };
        let (device, scheduler) = py.detach(create)
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        let initial_played = device.poll_levels().played_frame_index;
        Ok(Self {
            scheduler: Some(scheduler),
            device: Some(device),
            active_turn_epoch: initial_turn_epoch,
            pending_frames: VecDeque::new(),
            submitted_frames: VecDeque::new(),
            requests: HashMap::new(),
            submit_started_at: HashMap::new(),
            scheduled_frame_cursor: initial_played,
            playback_active: false,
        })
    }

    #[pyo3(signature = (turn_epoch))]
    fn begin_turn(&mut self, turn_epoch: u64) -> PyResult<()> {
        self.scheduler.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("TTS runtime is closed"))?
            .begin_turn(turn_epoch)
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        let device = self.device.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("TTS runtime is closed"))?;
        if self.playback_active && device.playback.outstanding() > 0 {
            device.diagnostics_handle().mark_barge_in_started();
        }
        device.begin_playback_turn(turn_epoch);
        self.scheduled_frame_cursor = device.poll_levels().played_frame_index;
        self.active_turn_epoch = turn_epoch;
        self.pending_frames.retain(|pending| pending.turn_epoch == turn_epoch);
        for state in self.requests.values_mut() {
            if state.turn_epoch != turn_epoch {
                state.cancelled = true;
            }
        }
        self.requests.retain(|_, state| {
            !state.cancelled || state.reclaimed_frames < state.submitted_frames
        });
        self.submit_started_at.retain(|_, (epoch, _)| *epoch == turn_epoch);
        self.playback_active = false;
        Ok(())
    }

    #[pyo3(signature = (
        request_id, turn_epoch, sentence_index, character_id, text,
        voice_id=String::new(), model_id=String::new(), rate_milli=1000, volume_milli=1000,
        pitch_milli=0, length_scale_milli=1000, noise_scale_milli=667,
        noise_w_milli=800, comma_pause_ms=180, sentence_pause_ms=320
    ))]
    #[allow(clippy::too_many_arguments)]
    fn submit_sentence(
        &mut self,
        request_id: u64,
        turn_epoch: u64,
        sentence_index: u32,
        character_id: String,
        text: String,
        voice_id: String,
        model_id: String,
        rate_milli: u16,
        volume_milli: u16,
        pitch_milli: i16,
        length_scale_milli: u16,
        noise_scale_milli: u16,
        noise_w_milli: u16,
        comma_pause_ms: u16,
        sentence_pause_ms: u16,
    ) -> PyResult<()> {
        if turn_epoch != self.active_turn_epoch {
            return Err(PyRuntimeError::new_err("TTS request belongs to a stale turn"));
        }
        if request_id == 0
            || character_id.trim().is_empty()
            || character_id.len() > 80
            || character_id.contains('\0')
            || self.requests.contains_key(&request_id)
        {
            return Err(PyValueError::new_err("TTS request identity or character_id is invalid or already active"));
        }
        let profile = TtsProfileSnapshot {
            character_id: character_id.clone(),
            engine: TtsEngineKind::Piper,
            voice_id: if voice_id.is_empty() { None } else { Some(voice_id.clone()) },
            model_id: if model_id.is_empty() { None } else { Some(model_id.clone()) },
            rate_milli,
            volume_milli,
            prosody: TtsProsodySnapshot {
                pitch_milli,
                length_scale_milli,
                noise_scale_milli,
                noise_w_milli,
                comma_pause_ms,
                sentence_pause_ms,
            },
        };
        let request = TtsRequest {
            request_id,
            turn_epoch,
            character_id,
            text,
            voice_id: profile.voice_id.clone(),
            model_id: profile.model_id.clone(),
            rate_milli: i32::from(rate_milli),
            volume_milli,
        };
        self.scheduler.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("TTS runtime is closed"))?
            .submit(request, profile, sentence_index)
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        self.submit_started_at.insert(request_id, (turn_epoch, Instant::now()));
        Ok(())
    }

    fn play_wav(
        &mut self,
        request_id: u64,
        turn_epoch: u64,
        character_id: String,
        path: String,
        volume_milli: u16,
    ) -> PyResult<()> {
        if turn_epoch != self.active_turn_epoch {
            return Err(PyRuntimeError::new_err("WAV playback belongs to a stale turn"));
        }
        if request_id == 0 || volume_milli > 2000 || self.requests.contains_key(&request_id) {
            return Err(PyValueError::new_err("WAV playback request identity or volume is invalid"));
        }
        let path = PathBuf::from(path);
        let metadata = fs::metadata(&path)
            .map_err(|error| PyRuntimeError::new_err(format!("could not inspect WAV file: {error}")))?;
        if metadata.len() < 44 || metadata.len() > 64 * 1024 * 1024 {
            return Err(PyValueError::new_err("WAV file is empty or exceeds the 64 MiB limit"));
        }
        let payload = fs::read(&path)
            .map_err(|error| PyRuntimeError::new_err(format!("could not read WAV file: {error}")))?;
        let device = self.device.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("TTS runtime is closed"))?;
        let (frames, envelope) = decode_wav_for_output(
            &payload, device.output_spec, turn_epoch, volume_milli,
        ).map_err(|error| PyValueError::new_err(error.to_string()))?;
        let additional_bytes = incoming_frame_bytes(&frames);
        let queued_bytes = pending_frame_bytes(&self.pending_frames);
        if queued_bytes.saturating_add(additional_bytes) > MAX_PENDING_FRAME_BYTES {
            return Err(PyValueError::new_err("TTS playback staging queue is full (64 MiB limit)"));
        }
        let expected_frames = frames.iter().map(|frame| frame.frame_count()).sum();
        self.requests.insert(request_id, RequestState {
            turn_epoch,
            character_id,
            expected_frames,
            submitted_frames: 0,
            reclaimed_frames: 0,
            start_frame: None,
            envelope,
            cancelled: false,
            request_started_at: Instant::now(),
        });
        for frame in frames {
            self.pending_frames.push_back(PendingFrame { request_id, turn_epoch, frame });
        }
        Ok(())
    }

    fn poll_events(&mut self, py: Python<'_>) -> PyResult<Vec<Py<PyDict>>> {
        let mut output = Vec::new();
        if let Some(device) = self.device.as_ref() {
            for event in device.drain_device_events() {
                match event {
                    RuntimeEvent::DeviceLost { device_id, .. } => {
                        push_event(py, &mut output, "device_lost", 0, self.active_turn_epoch, Some(&device_id))?;
                    }
                    RuntimeEvent::Error { message, .. } => {
                        push_event(py, &mut output, "device_error", 0, self.active_turn_epoch, Some(&message))?;
                    }
                    _ => {}
                }
            }
        }
        self.reclaim_played(&mut output, py)?;
        let events = self.scheduler.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("TTS runtime is closed"))?
            .poll_events(8);
        for event in events {
            match event {
                TtsEvent::SynthesisReady {
                    request_id, turn_epoch, character_id, frames, envelope, ..
                } => {
                    if turn_epoch != self.active_turn_epoch {
                        continue;
                    }
                    let additional_bytes = incoming_frame_bytes(&frames);
                    let queued_bytes = pending_frame_bytes(&self.pending_frames);
                    if queued_bytes.saturating_add(additional_bytes) > MAX_PENDING_FRAME_BYTES {
                        push_event(
                            py, &mut output, "synthesis_failed", request_id, turn_epoch,
                            Some("TTS playback staging queue is full (64 MiB limit)"),
                        )?;
                        continue;
                    }
                    let expected_frames = frames.iter().map(|frame| frame.frame_count()).sum();
                    let request_started_at = self.submit_started_at.remove(&request_id)
                        .filter(|(epoch, _)| *epoch == turn_epoch)
                        .map(|(_, started_at)| started_at)
                        .unwrap_or_else(Instant::now);
                    self.requests.insert(request_id, RequestState {
                        turn_epoch,
                        character_id,
                        expected_frames,
                        submitted_frames: 0,
                        reclaimed_frames: 0,
                        start_frame: None,
                        envelope,
                        cancelled: false,
                        request_started_at,
                    });
                    for frame in frames {
                        self.pending_frames.push_back(PendingFrame { request_id, turn_epoch, frame });
                    }
                }
                TtsEvent::SynthesisFailed { request_id, turn_epoch, message } => {
                    self.submit_started_at.remove(&request_id);
                    push_event(py, &mut output, "synthesis_failed", request_id, turn_epoch, Some(&message))?;
                }
                TtsEvent::SynthesisCancelled { request_id, turn_epoch } => {
                    self.submit_started_at.remove(&request_id);
                    let remove = if let Some(state) = self.requests.get_mut(&request_id) {
                        state.cancelled = true;
                        state.submitted_frames == state.reclaimed_frames
                    } else {
                        false
                    };
                    if remove {
                        self.requests.remove(&request_id);
                    }
                    push_event(py, &mut output, "synthesis_cancelled", request_id, turn_epoch, None)?;
                }
            }
        }
        self.pump_playback(&mut output, py)?;
        self.reclaim_played(&mut output, py)?;
        Ok(output)
    }

    fn poll_levels(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        let device = self.device.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("TTS runtime is closed"))?;
        let level_tap_started = Instant::now();
        let snapshot = device.poll_levels();
        device.diagnostics_handle().record_level_tap_ns(
            level_tap_started.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64,
        );
        let channels = usize::from(device.output_spec.channels()).max(1);
        let hop_frames = (device.output_spec.sample_rate_hz() as u64 * 40 / 1000).max(1);
        let mut level = 0.0f32;
        let mut request_id = 0u64;
        let mut character_id = String::new();
        for (id, state) in &self.requests {
            if state.cancelled { continue; }
            if let Some(start) = state.start_frame {
                let end = start.saturating_add(state.submitted_frames as u64);
                if snapshot.audible_frame_index >= start && snapshot.audible_frame_index < end {
                    let envelope_index = ((snapshot.audible_frame_index - start) / hop_frames) as usize;
                    level = state.envelope.get(envelope_index).copied().unwrap_or(0.0);
                    request_id = *id;
                    character_id = state.character_id.clone();
                    break;
                }
            }
        }
        let dict = PyDict::new(py);
        dict.set_item("rms", snapshot.rms)?;
        dict.set_item("level", level)?;
        dict.set_item("request_id", request_id)?;
        dict.set_item("character_id", character_id)?;
        dict.set_item("played_frame_index", snapshot.played_frame_index)?;
        dict.set_item("audible_frame_index", snapshot.audible_frame_index)?;
        dict.set_item("output_latency_frames", snapshot.output_latency_frames)?;
        dict.set_item("channels", channels)?;
        Ok(dict.unbind())
    }

    fn is_idle(&self) -> bool {
        let scheduler_idle = self.scheduler.as_ref().map(TtsScheduler::is_idle).unwrap_or(true);
        let playback_idle = self.device.as_ref().map(|device| device.playback.outstanding() == 0).unwrap_or(true);
        scheduler_idle && playback_idle && self.pending_frames.is_empty()
            && self.submitted_frames.is_empty() && self.requests.is_empty()
    }

    fn metrics(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        let dict = PyDict::new(py);
        if let Some(scheduler) = &self.scheduler {
            let metrics = scheduler.metrics();
            dict.set_item("submitted", metrics.submitted)?;
            dict.set_item("synthesized", metrics.synthesized)?;
            dict.set_item("failed", metrics.failed)?;
            dict.set_item("cancelled", metrics.cancelled)?;
            dict.set_item("retried", metrics.retried)?;
            dict.set_item("queue_overflows", metrics.queue_overflows)?;
            dict.set_item("dropped_events", metrics.dropped_events)?;
            dict.set_item("synthesis_duration_samples", metrics.synthesis_duration.samples)?;
            dict.set_item("synthesis_duration_p50_ns", metrics.synthesis_duration.p50_ns)?;
            dict.set_item("synthesis_duration_p95_ns", metrics.synthesis_duration.p95_ns)?;
            dict.set_item("synthesis_duration_p99_ns", metrics.synthesis_duration.p99_ns)?;
            dict.set_item("synthesis_duration_max_ns", metrics.synthesis_duration.max_ns)?;
            dict.set_item("synthesis_duration_samples_ns", scheduler.synthesis_duration_samples_ns())?;
        }
        if let Some(device) = &self.device {
            let metrics = device.metrics();
            dict.set_item("playback_underruns", metrics.playback_underruns)?;
            dict.set_item("callback_errors", metrics.callback_errors)?;
            dict.set_item("output_latency_frames", metrics.output_latency_frames)?;
            dict.set_item("output_device", device.output_endpoint.name.clone())?;
            dict.set_item("playback_callback_samples", metrics.playback_callback.samples)?;
            dict.set_item("playback_callback_p50_ns", metrics.playback_callback.p50_ns)?;
            dict.set_item("playback_callback_p95_ns", metrics.playback_callback.p95_ns)?;
            dict.set_item("playback_callback_p99_ns", metrics.playback_callback.p99_ns)?;
            dict.set_item("playback_queue_age_samples", metrics.playback_queue_age.samples)?;
            dict.set_item("playback_queue_age_p50_ns", metrics.playback_queue_age.p50_ns)?;
            dict.set_item("playback_queue_age_p95_ns", metrics.playback_queue_age.p95_ns)?;
            dict.set_item("playback_queue_age_p99_ns", metrics.playback_queue_age.p99_ns)?;
            dict.set_item("first_audio_samples", metrics.first_audio_latency.samples)?;
            dict.set_item("first_audio_p50_ns", metrics.first_audio_latency.p50_ns)?;
            dict.set_item("first_audio_p95_ns", metrics.first_audio_latency.p95_ns)?;
            dict.set_item("first_audio_p99_ns", metrics.first_audio_latency.p99_ns)?;
            dict.set_item("barge_in_samples", metrics.barge_in_latency.samples)?;
            dict.set_item("barge_in_p50_ns", metrics.barge_in_latency.p50_ns)?;
            dict.set_item("barge_in_p95_ns", metrics.barge_in_latency.p95_ns)?;
            dict.set_item("barge_in_p99_ns", metrics.barge_in_latency.p99_ns)?;
            dict.set_item("level_tap_samples", metrics.level_tap.samples)?;
            dict.set_item("level_tap_p50_ns", metrics.level_tap.p50_ns)?;
            dict.set_item("level_tap_p95_ns", metrics.level_tap.p95_ns)?;
            dict.set_item("level_tap_p99_ns", metrics.level_tap.p99_ns)?;
            dict.set_item("playback_queue_depth", metrics.playback_queue_depth)?;
            dict.set_item("playback_queue_high_water", metrics.playback_queue_high_water)?;
            let ring = device.diagnostic_ring();
            let samples = PyDict::new(py);
            samples.set_item("playback_callback_ns", ring.playback_callback_ns)?;
            samples.set_item("playback_queue_age_ns", ring.playback_queue_age_ns)?;
            samples.set_item("first_audio_latency_ns", ring.first_audio_latency_ns)?;
            samples.set_item("barge_in_latency_ns", ring.barge_in_latency_ns)?;
            samples.set_item("level_tap_ns", ring.level_tap_ns)?;
            samples.set_item("dsp_processing_ns", ring.dsp_processing_ns)?;
            dict.set_item("diagnostic_samples", samples)?;
        }
        Ok(dict.unbind())
    }

    fn close(&mut self, py: Python<'_>) {
        let mut scheduler = self.scheduler.take();
        let device = self.device.take();
        self.pending_frames.clear();
        self.submitted_frames.clear();
        self.requests.clear();
        self.submit_started_at.clear();
        py.detach(move || {
            if let Some(scheduler) = scheduler.as_mut() {
                scheduler.shutdown();
            }
            drop(scheduler);
            if let Some(device) = device {
                device.stop();
            }
        });
    }
}

impl PyTtsRuntime {
    fn pump_playback(&mut self, events: &mut Vec<Py<PyDict>>, py: Python<'_>) -> PyResult<()> {
        let device = self.device.as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("TTS runtime is closed"))?;
        while let Some(pending) = self.pending_frames.pop_front() {
            if pending.turn_epoch != self.active_turn_epoch {
                continue;
            }
            let frame_count = pending.frame.frame_count();
            let request_started_at = self.requests.get(&pending.request_id)
                .filter(|state| state.start_frame.is_none())
                .map(|state| state.request_started_at);
            match device.try_submit_tts_frame_at(pending.frame, request_started_at) {
                Ok(()) => {
                    let mut announce_start = false;
                    if let Some(state) = self.requests.get_mut(&pending.request_id) {
                        if state.start_frame.is_none() {
                            if device.playback.outstanding() == 1 {
                                self.scheduled_frame_cursor = device.poll_levels().played_frame_index;
                            }
                            state.start_frame = Some(self.scheduled_frame_cursor);
                        }
                        state.submitted_frames = state.submitted_frames.saturating_add(frame_count);
                        self.scheduled_frame_cursor = self.scheduled_frame_cursor.saturating_add(frame_count as u64);
                        announce_start = !state.cancelled && !self.playback_active
                            && pending.turn_epoch == self.active_turn_epoch;
                    }
                    // Every device buffer needs metadata, or reclaim attribution drifts.
                    self.submitted_frames.push_back(SubmittedFrame {
                        request_id: pending.request_id,
                        turn_epoch: pending.turn_epoch,
                        frame_count,
                    });
                    if announce_start {
                        self.playback_active = true;
                        push_event(py, events, "playback_started", pending.request_id, pending.turn_epoch, None)?;
                    }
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
                    let request_id = pending.request_id;
                    let turn_epoch = pending.turn_epoch;
                    self.pending_frames.retain(|queued| queued.request_id != request_id);
                    let remove_request = if let Some(state) = self.requests.get_mut(&request_id) {
                        state.cancelled = true;
                        state.reclaimed_frames >= state.submitted_frames
                    } else {
                        false
                    };
                    if remove_request {
                        self.requests.remove(&request_id);
                    }
                    let event_type = if matches!(&error, AudioError::Cancelled { .. }) {
                        "playback_cancelled"
                    } else {
                        "playback_error"
                    };
                    push_event(py, events, event_type, request_id, turn_epoch, Some(&error.to_string()))?;
                }
            }
        }
        Ok(())
    }

    fn reclaim_played(&mut self, events: &mut Vec<Py<PyDict>>, py: Python<'_>) -> PyResult<()> {
        let device = self.device.as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("TTS runtime is closed"))?;
        let mut reclaimed = Vec::<AudioBuffer>::new();
        device.reclaim_playback(&mut reclaimed);
        for buffer in reclaimed {
            let Some(meta) = self.submitted_frames.pop_front() else { break; };
            let frame_count = meta.frame_count;
            let mut completed = false;
            let mut cancelled_complete = false;
            if let Some(state) = self.requests.get_mut(&meta.request_id) {
                if state.turn_epoch == meta.turn_epoch {
                    state.reclaimed_frames = state.reclaimed_frames.saturating_add(frame_count);
                    completed = !state.cancelled && state.reclaimed_frames >= state.expected_frames;
                    cancelled_complete = state.cancelled && state.reclaimed_frames >= state.submitted_frames;
                }
            }
            if completed {
                push_event(py, events, "playback_finished", meta.request_id, meta.turn_epoch, None)?;
                self.requests.remove(&meta.request_id);
            } else if cancelled_complete {
                self.requests.remove(&meta.request_id);
            }
            let _ = buffer.valid_samples();
        }
        if self.requests.is_empty() && self.pending_frames.is_empty() && self.scheduler.as_ref().map(TtsScheduler::is_idle).unwrap_or(true) {
            self.playback_active = false;
        }
        Ok(())
    }
}

fn push_event(
    py: Python<'_>,
    output: &mut Vec<Py<PyDict>>,
    event_type: &str,
    request_id: u64,
    turn_epoch: u64,
    message: Option<&str>,
) -> PyResult<()> {
    let dict = PyDict::new(py);
    dict.set_item("type", event_type)?;
    dict.set_item("request_id", request_id)?;
    dict.set_item("turn_epoch", turn_epoch)?;
    if let Some(message) = message {
        dict.set_item("message", message)?;
    }
    output.push(dict.unbind());
    Ok(())
}

#[pyfunction]
fn resolve_route(
    requested: &str,
    local_ready: bool,
    gemini_live_ready: bool,
    allow_local_fallback: bool,
) -> PyResult<(String, String)> {
    catch_unwind(AssertUnwindSafe(|| {
        let route = VoiceRoute::parse(requested)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let decision = resolve_voice_route(route, RouteCapabilities {
            local_ready,
            gemini_live_ready,
            allow_local_fallback,
        }).map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        Ok((
            decision.active.as_str().to_string(),
            decision.fallback_reason.unwrap_or("").to_string(),
        ))
    }))
    .map_err(|_| PyRuntimeError::new_err("native voice route policy panicked"))?
}

#[pyfunction]
fn validate_settings_snapshot(payload: &str) -> PyResult<String> {
    catch_unwind(AssertUnwindSafe(|| {
        VoiceSettingsSnapshot::from_legacy_json(payload)
            .and_then(|snapshot| snapshot.to_json())
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }))
    .map_err(|_| PyRuntimeError::new_err("native voice settings validation panicked"))?
}

#[pymodule]
fn kira_voice_tts_bridge(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyTtsRuntime>()?;
    module.add_class::<local_runtime::PyLocalVoiceRuntime>()?;
    module.add_function(wrap_pyfunction!(resolve_route, module)?)?;
    module.add_function(wrap_pyfunction!(validate_settings_snapshot, module)?)?;
    Ok(())
}
