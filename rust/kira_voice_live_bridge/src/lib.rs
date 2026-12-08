use kira_voice_runtime::{
    enumerate_devices, f32_to_i16, AudioBuffer, AudioDeviceRuntime, AudioError,
    AudioFrame, AudioResult, AudioSpec, DeviceDiagnosticsHandle, DeviceDiagnosticRing, DeviceMetrics, EndpointDirection, EndpointId, FrameMetadata,
    LinearResampler, PcmFramer, Resampler, RuntimeEvent, SampleFormat,
};
#[cfg(feature = "python-extension")]
use pyo3::{
    exceptions::{PyRuntimeError, PyValueError},
    prelude::*,
    types::{PyBytes, PyDict},
};
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc, Condvar, Mutex, MutexGuard,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

mod transport;
pub use transport::GeminiLiveTransport;

const INPUT_RATE: u32 = 16_000;
const OUTPUT_RATE: u32 = 24_000;
const INPUT_PACKET_SAMPLES: usize = 640;
const OUTPUT_PACKET_SAMPLES: usize = 960;
const INPUT_QUEUE_CAPACITY: usize = 12;
const OUTPUT_QUEUE_CAPACITY: usize = 60;
const EVENT_QUEUE_CAPACITY: usize = 32;
const MAX_CAPTURE_DRAIN_PER_TICK: usize = 32;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Shared {
    input: Mutex<VecDeque<[i16; INPUT_PACKET_SAMPLES]>>,
    input_ready: Condvar,
    output: Mutex<VecDeque<(u64, [i16; OUTPUT_PACKET_SAMPLES], Instant)>>,
    events: Mutex<VecDeque<String>>,
    closed: AtomicBool,
    turn_epoch: Arc<AtomicU64>,
    input_drops: AtomicU64,
    output_drops: AtomicU64,
    capture_drops: AtomicU64,
    playback_underruns: AtomicU64,
    callback_errors: AtomicU64,
    output_level_bits: AtomicU32,
}
impl Shared {
    fn new(turn_epoch: Arc<AtomicU64>) -> Self {
        Self {
            input: Mutex::new(VecDeque::with_capacity(INPUT_QUEUE_CAPACITY)),
            input_ready: Condvar::new(),
            output: Mutex::new(VecDeque::with_capacity(OUTPUT_QUEUE_CAPACITY)),
            events: Mutex::new(VecDeque::with_capacity(EVENT_QUEUE_CAPACITY)),
            closed: AtomicBool::new(false),
            turn_epoch,
            input_drops: AtomicU64::new(0),
            output_drops: AtomicU64::new(0),
            capture_drops: AtomicU64::new(0),
            playback_underruns: AtomicU64::new(0),
            callback_errors: AtomicU64::new(0),
            output_level_bits: AtomicU32::new(0.0f32.to_bits()),
        }
    }

    fn push_input(&self, packet: [i16; INPUT_PACKET_SAMPLES]) {
        let mut queue = lock(&self.input);
        if queue.len() >= INPUT_QUEUE_CAPACITY {
            queue.pop_front();
            self.input_drops.fetch_add(1, Ordering::Relaxed);
        }
        queue.push_back(packet);
        self.input_ready.notify_one();
    }

    fn push_output(&self, packet: [i16; OUTPUT_PACKET_SAMPLES]) {
        let epoch = self.turn_epoch.load(Ordering::Acquire);
        let _ = self.push_output_at_epoch(packet, epoch);
    }

    fn push_output_at_epoch(
        &self,
        packet: [i16; OUTPUT_PACKET_SAMPLES],
        expected_epoch: u64,
    ) -> bool {
        let mut queue = lock(&self.output);
        if self.turn_epoch.load(Ordering::Acquire) != expected_epoch {
            return false;
        }
        if queue.len() >= OUTPUT_QUEUE_CAPACITY {
            queue.pop_front();
            self.output_drops.fetch_add(1, Ordering::Relaxed);
        }
        queue.push_back((expected_epoch, packet, Instant::now()));
        true
    }

    fn push_event(&self, event: String) {
        let mut events = lock(&self.events);
        if events.len() >= EVENT_QUEUE_CAPACITY {
            events.pop_front();
        }
        events.push_back(event);
    }

    fn pop_output(&self) -> Option<(u64, [i16; OUTPUT_PACKET_SAMPLES], Instant)> {
        lock(&self.output).pop_front()
    }

    fn clear_input(&self) {
        lock(&self.input).clear();
    }

    fn clear_output(&self) {
        lock(&self.output).clear();
    }

    fn read_input(&self, timeout_ms: u64) -> Option<[i16; INPUT_PACKET_SAMPLES]> {
        let mut queue = lock(&self.input);
        if queue.is_empty() && !self.closed.load(Ordering::Acquire) {
            let duration = Duration::from_millis(timeout_ms.clamp(1, 1000));
            let waited = self.input_ready.wait_timeout(queue, duration);
            queue = match waited {
                Ok((guard, _)) => guard,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
        queue.pop_front()
    }
}

pub struct LiveAudioRuntime {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    input_device: String,
    output_device: String,
    diagnostics: DeviceDiagnosticsHandle,
}
impl LiveAudioRuntime {
    pub fn open(
        input_selection: &str,
        output_selection: &str,
        mic_gain: f32,
        output_gain: f32,
        initial_epoch: u64,
    ) -> AudioResult<Self> {
        let input = resolve_requested_endpoint(input_selection, EndpointDirection::Input)?;
        let output = resolve_requested_endpoint(output_selection, EndpointDirection::Output)?;
        let runtime = AudioDeviceRuntime::open(input, output, initial_epoch)?;
        let diagnostics = runtime.diagnostics_handle();
        let worker_diagnostics = diagnostics.clone();
        let input_device = runtime.input_endpoint.name.clone();
        let output_device = runtime.output_endpoint.name.clone();
        let shared_epoch = runtime.playback.shared_turn_epoch();
        let shared = Arc::new(Shared::new(shared_epoch));
        let worker_shared = Arc::clone(&shared);
        let mic_gain = if mic_gain.is_finite() { mic_gain.clamp(0.5, 3.0) } else { 1.0 };
        let output_gain = if output_gain.is_finite() { output_gain.clamp(0.0, 1.0) } else { 0.9 };
        let worker = thread::Builder::new()
            .name("kira-gemini-live-audio".to_owned())
            .spawn(move || live_audio_worker(runtime, worker_shared, worker_diagnostics, mic_gain, output_gain))
            .map_err(|error| AudioError::EngineFailure(format!("could not start Gemini Live audio worker: {error}")))?;
        Ok(Self { shared, worker: Some(worker), input_device, output_device, diagnostics })
    }

    pub fn input_device(&self) -> &str { &self.input_device }
    pub fn output_device(&self) -> &str { &self.output_device }

    pub fn read_input_packet(&self, timeout_ms: u64) -> Option<[i16; INPUT_PACKET_SAMPLES]> {
        self.shared.read_input(timeout_ms)
    }

    pub fn submit_output_packet(&self, payload: &[u8]) -> AudioResult<()> {
        let epoch = self.shared.turn_epoch.load(Ordering::Acquire);
        self.submit_output_packet_at_epoch(payload, epoch).map(|_| ())
    }

    pub fn submit_output_packet_at_epoch(
        &self,
        payload: &[u8],
        expected_epoch: u64,
    ) -> AudioResult<bool> {
        let packet = decode_output_packet(payload)?;
        Ok(self.shared.push_output_at_epoch(packet, expected_epoch))
    }

    pub fn clear_input_queue(&self) {
        self.shared.clear_input();
    }

    pub fn interrupt(&self) -> AudioResult<u64> {
        self.diagnostics.mark_barge_in_started();
        // Advance the epoch before clearing the queue. A concurrent submitter
        // can then only enqueue with the old epoch (and will be rejected), or
        // the new epoch; the device worker discards every stale packet.
        let mut current = self.shared.turn_epoch.load(Ordering::Acquire);
        let next = loop {
            let next = current.checked_add(1)
                .ok_or(AudioError::InvalidState("Gemini Live turn epoch is exhausted"))?;
            match self.shared.turn_epoch.compare_exchange_weak(
                current, next, Ordering::AcqRel, Ordering::Acquire,
            ) {
                Ok(_) => break next,
                Err(actual) => current = actual,
            }
        };
        self.shared.clear_output();
        Ok(next)
    }

    pub fn output_level(&self) -> f32 {
        let started = Instant::now();
        let level = f32::from_bits(self.shared.output_level_bits.load(Ordering::Acquire));
        self.diagnostics.record_level_tap_ns(
            started.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64,
        );
        level
    }

    pub fn drain_events(&self) -> Vec<String> {
        let mut events = lock(&self.shared.events);
        events.drain(..).collect()
    }

    pub fn metrics(&self) -> LiveMetrics {
        LiveMetrics {
            input_queue_drops: self.shared.input_drops.load(Ordering::Relaxed),
            output_queue_drops: self.shared.output_drops.load(Ordering::Relaxed),
            capture_drops: self.shared.capture_drops.load(Ordering::Relaxed),
            playback_underruns: self.shared.playback_underruns.load(Ordering::Relaxed),
            callback_errors: self.shared.callback_errors.load(Ordering::Relaxed),
            device: self.diagnostics.metrics(),
        }
    }

    pub fn diagnostic_ring(&self) -> DeviceDiagnosticRing {
        self.diagnostics.diagnostic_ring()
    }

    pub fn close(&mut self) {
        self.shared.closed.store(true, Ordering::Release);
        self.shared.input_ready.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Drop for LiveAudioRuntime {
    fn drop(&mut self) { self.close(); }
}

#[derive(Debug, Clone, Copy)]
pub struct LiveMetrics {
    pub input_queue_drops: u64,
    pub output_queue_drops: u64,
    pub capture_drops: u64,
    pub playback_underruns: u64,
    pub callback_errors: u64,
    pub device: DeviceMetrics,
}

fn decode_output_packet(payload: &[u8]) -> AudioResult<[i16; OUTPUT_PACKET_SAMPLES]> {
    if payload.len() != OUTPUT_PACKET_SAMPLES * 2 {
        return Err(AudioError::InvalidBuffer(
            "Gemini Live output packet must contain exactly 960 mono i16 samples",
        ));
    }
    let mut packet = [0i16; OUTPUT_PACKET_SAMPLES];
    for (destination, bytes) in packet.iter_mut().zip(payload.chunks_exact(2)) {
        *destination = i16::from_le_bytes([bytes[0], bytes[1]]);
    }
    Ok(packet)
}

fn normalize_host_api(value: &str) -> String {
    let normalized = value.chars().filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase()).collect::<String>();
    normalized.strip_prefix("windows").unwrap_or(&normalized).to_owned()
}

fn resolve_requested_endpoint(
    selection: &str,
    direction: EndpointDirection,
) -> AudioResult<Option<EndpointId>> {
    let wanted = selection.trim();
    if wanted.is_empty() { return Ok(None); }
    let devices = enumerate_devices()?;

    let mut desired_name = wanted.to_owned();
    let mut desired_host = String::new();
    let mut desired_index: Option<usize> = None;

    if let Some(token) = wanted.strip_prefix("kira-pa-v1:") {
        let identity: serde_json::Value = serde_json::from_str(token)
            .map_err(|_| AudioError::InvalidConfiguration("stored microphone endpoint token is malformed"))?;
        desired_name = identity.get("name").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_owned();
        desired_host = identity.get("hostapi").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_owned();
        desired_index = identity.get("index").and_then(serde_json::Value::as_u64).and_then(|value| usize::try_from(value).ok());
    } else if wanted.contains('|') {
        let parts = wanted.split('|').collect::<Vec<_>>();
        if parts.len() >= 2 {
            desired_host = parts[0].trim().to_owned();
            desired_name = parts[1].trim().to_owned();
            desired_index = parts.get(2).and_then(|value| value.parse::<usize>().ok());
        }
    }

    if desired_name.is_empty() { return Ok(None); }
    let desired_host = normalize_host_api(&desired_host);
    let mut matches = devices.into_iter().filter(|device| {
        let supported = match direction {
            EndpointDirection::Input => device.supports_input,
            EndpointDirection::Output => device.supports_output,
        };
        if !supported || device.id.name != desired_name { return false; }
        if desired_host.is_empty() { return true; }
        normalize_host_api(&device.id.host_api) == desired_host
    }).collect::<Vec<_>>();

    if let Some(index) = desired_index {
        if let Some(found) = matches.iter().find(|device| device.id.index == Some(index)) {
            return Ok(Some(found.id.clone()));
        }
    }
    if matches.len() == 1 { return Ok(matches.pop().map(|device| device.id)); }
    if matches.is_empty() && !desired_host.is_empty() {
        // PortAudio's "Windows WASAPI" label and CPAL's "WASAPI" label differ
        // on some systems; an unambiguous exact endpoint name remains safe.
        let mut name_matches = enumerate_devices()?.into_iter().filter(|device| {
            let supported = match direction {
                EndpointDirection::Input => device.supports_input,
                EndpointDirection::Output => device.supports_output,
            };
            supported && device.id.name == desired_name
        }).collect::<Vec<_>>();
        if name_matches.len() == 1 { return Ok(name_matches.pop().map(|device| device.id)); }
    }
    // Unknown or ambiguous saved IDs intentionally resolve to the OS default.
    Ok(None)
}

fn live_audio_worker(
    mut runtime: AudioDeviceRuntime,
    shared: Arc<Shared>,
    diagnostics: DeviceDiagnosticsHandle,
    mic_gain: f32,
    output_gain: f32,
) {
    let source_input_spec = match AudioSpec::new(runtime.input_spec.sample_rate_hz(), 1, SampleFormat::F32) {
        Ok(spec) => spec,
        Err(error) => {
            shared.push_event(format!("input configuration failed: {error}"));
            runtime.stop();
            return;
        }
    };
    let live_input_spec = match AudioSpec::new(INPUT_RATE, 1, SampleFormat::F32) {
        Ok(spec) => spec,
        Err(error) => {
            shared.push_event(format!("Live input configuration failed: {error}"));
            runtime.stop();
            return;
        }
    };
    let live_output_source_spec = match AudioSpec::new(OUTPUT_RATE, 1, SampleFormat::F32) {
        Ok(spec) => spec,
        Err(error) => {
            shared.push_event(format!("Live output configuration failed: {error}"));
            runtime.stop();
            return;
        }
    };

    let mut input_resampler = LinearResampler::new(source_input_spec, live_input_spec);
    let mut input_framer = match PcmFramer::new(INPUT_PACKET_SAMPLES, 0) {
        Ok(framer) => framer,
        Err(error) => {
            shared.push_event(format!("could not initialize Live input framer: {error}"));
            runtime.stop();
            return;
        }
    };
    let mut output_resampler = LinearResampler::new(live_output_source_spec, runtime.output_spec);
    let mut mono_samples = Vec::<f32>::with_capacity(4096);
    let mut free_buffers = Vec::<AudioBuffer>::with_capacity(32);
    let mut pending_frame: Option<AudioFrame> = None;
    let mut pending_first_audio_at: Option<Instant> = None;
    let mut first_audio_epoch: Option<u64> = None;
    let mut active_epoch = shared.turn_epoch.load(Ordering::Acquire);
    let mut output_input_index = 0u64;
    let mut output_frame_index = 0u64;
    let mut output_sequence = 0u64;
    let mut output_error_reported = false;
    let mut input_error_reported = false;

    while !shared.closed.load(Ordering::Acquire) {
        let mut did_work = false;
        let epoch = shared.turn_epoch.load(Ordering::Acquire);
        if epoch != active_epoch {
            output_resampler.reset();
            output_input_index = 0;
            output_frame_index = 0;
            output_sequence = 0;
            if let Some(stale) = pending_frame.take() {
                free_buffers.push(stale.buffer);
            }
            pending_first_audio_at = None;
            first_audio_epoch = None;
            active_epoch = epoch;
            did_work = true;
        }

        runtime.playback.reclaim_into(&mut free_buffers);

        for _ in 0..MAX_CAPTURE_DRAIN_PER_TICK {
            let Some(frame) = runtime.capture.try_read() else { break; };
            did_work = true;
            let processing_started = Instant::now();
            let input_result = process_capture_frame(
                &frame, source_input_spec, &mut input_resampler, &mut input_framer,
                &mut mono_samples, mic_gain, &shared,
            );
            diagnostics.record_dsp_processing_ns(
                processing_started.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64,
            );
            if let Err(error) = input_result {
                shared.push_event(format!("input packet processing failed: {error}"));
            }
            if runtime.capture.recycle(frame).is_err() {
                shared.push_event("capture buffer could not be recycled".to_owned());
            }
        }

        if pending_frame.is_none() {
            if let Some((packet_epoch, packet, packet_arrived_at)) = shared.pop_output() {
                did_work = true;
                let current_epoch = shared.turn_epoch.load(Ordering::Acquire);
                if packet_epoch == current_epoch {
                    if packet_epoch != active_epoch {
                        output_resampler.reset();
                        output_input_index = 0;
                        output_frame_index = 0;
                        output_sequence = 0;
                        active_epoch = packet_epoch;
                    }
                    let processing_started = Instant::now();
                    let output_result = make_output_frame(
                        &packet, output_gain, live_output_source_spec, runtime.output_spec,
                        &mut output_resampler, &mut output_input_index, &mut output_frame_index,
                        &mut output_sequence, packet_epoch, &mut free_buffers,
                    );
                    diagnostics.record_dsp_processing_ns(
                        processing_started.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64,
                    );
                    match output_result {
                        Ok(frame) => {
                            if frame.is_some() && first_audio_epoch != Some(packet_epoch) {
                                pending_first_audio_at = Some(packet_arrived_at);
                                first_audio_epoch = Some(packet_epoch);
                            }
                            pending_frame = frame;
                        }
                        Err(error) => shared.push_event(format!("output packet processing failed: {error}")),
                    }
                }
            }
        }

        if let Some(frame) = pending_frame.take() {
            match runtime.try_submit_tts_frame_at(frame, pending_first_audio_at) {
                Ok(()) => {
                    pending_first_audio_at = None;
                    did_work = true;
                }
                Err((AudioError::QueueFull, frame)) => pending_frame = Some(frame),
                Err((error, frame)) => {
                    pending_first_audio_at = None;
                    free_buffers.push(frame.buffer);
                    if !matches!(error, AudioError::Cancelled { .. }) {
                        shared.push_event(format!("output frame rejected: {error}"));
                    }
                }
            }
        }

        for event in runtime.drain_device_events() {
            match event {
                RuntimeEvent::DeviceLost { input: true, device_id } => {
                    if !input_error_reported {
                        shared.push_event(format!("microphone device lost: {device_id}"));
                        input_error_reported = true;
                    }
                }
                RuntimeEvent::DeviceLost { input: false, device_id } => {
                    if !output_error_reported {
                        shared.push_event(format!("speaker device lost: {device_id}"));
                        output_error_reported = true;
                    }
                }
                RuntimeEvent::Error { operation, message } => {
                    shared.push_event(format!("{operation}: {message}"));
                }
                _ => {}
            }
        }
        let metrics = runtime.metrics();
        shared.capture_drops.store(metrics.capture_drops, Ordering::Relaxed);
        shared.playback_underruns.store(metrics.playback_underruns, Ordering::Relaxed);
        shared.callback_errors.store(metrics.callback_errors, Ordering::Relaxed);
        shared.output_level_bits.store(runtime.poll_levels().rms.to_bits(), Ordering::Release);

        if !did_work {
            thread::sleep(Duration::from_millis(1));
        }
    }

    shared.output_level_bits.store(0.0f32.to_bits(), Ordering::Release);
    runtime.stop();
}

fn process_capture_frame(
    frame: &AudioFrame,
    source_mono_spec: AudioSpec,
    resampler: &mut LinearResampler,
    framer: &mut PcmFramer,
    mono_samples: &mut Vec<f32>,
    mic_gain: f32,
    shared: &Shared,
) -> AudioResult<()> {
    let channels = usize::from(frame.spec.channels());
    let samples = frame.buffer.f32()?;
    if samples.len() % channels != 0 {
        return Err(AudioError::InvalidBuffer("captured PCM is not channel aligned"));
    }
    mono_samples.clear();
    mono_samples.reserve(samples.len() / channels);
    for chunk in samples.chunks_exact(channels) {
        let total = chunk.iter().copied().filter(|sample| sample.is_finite()).sum::<f32>();
        mono_samples.push((total / channels as f32 * mic_gain).clamp(-1.0, 1.0));
    }

    let mut source_buffer = AudioBuffer::new(SampleFormat::F32, mono_samples.len());
    source_buffer.f32_capacity_mut()?.copy_from_slice(mono_samples);
    source_buffer.set_valid_samples(mono_samples.len())?;
    let source_frame = AudioFrame::new(source_mono_spec, frame.metadata, source_buffer)?;
    let estimated_frames = kira_voice_runtime::resampled_frame_count(
        frame.frame_count(), source_mono_spec.sample_rate_hz(), INPUT_RATE,
    )?.saturating_add(8);
    let mut output_buffer = AudioBuffer::new(SampleFormat::F32, estimated_frames);
    resampler.process(&source_frame, &mut output_buffer)?;
    let converted = output_buffer.f32()?;
    framer.push(converted, |samples, _first_sample| {
        let mut packet = [0i16; INPUT_PACKET_SAMPLES];
        if f32_to_i16(samples, &mut packet).is_ok() {
            shared.push_input(packet);
        }
    })?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn make_output_frame(
    packet: &[i16; OUTPUT_PACKET_SAMPLES],
    output_gain: f32,
    source_spec: AudioSpec,
    output_spec: AudioSpec,
    resampler: &mut LinearResampler,
    input_sample_index: &mut u64,
    output_sample_index: &mut u64,
    sequence: &mut u64,
    epoch: u64,
    free_buffers: &mut Vec<AudioBuffer>,
) -> AudioResult<Option<AudioFrame>> {
    let mut input_buffer = AudioBuffer::new(SampleFormat::F32, OUTPUT_PACKET_SAMPLES);
    let destination = input_buffer.f32_capacity_mut()?;
    for (target, sample) in destination.iter_mut().zip(packet.iter().copied()) {
        *target = (f32::from(sample) / 32768.0 * output_gain).clamp(-1.0, 1.0);
    }
    input_buffer.set_valid_samples(OUTPUT_PACKET_SAMPLES)?;
    let input_metadata = FrameMetadata {
        sequence: *sequence,
        first_sample_index: *input_sample_index,
        captured_at_ns: 0,
        turn_epoch: epoch,
    };
    let input_frame = AudioFrame::new(source_spec, input_metadata, input_buffer)?;
    *input_sample_index = input_sample_index.checked_add(OUTPUT_PACKET_SAMPLES as u64)
        .ok_or(AudioError::InvalidBuffer("Live output input clock overflow"))?;
    *sequence = sequence.checked_add(1)
        .ok_or(AudioError::InvalidBuffer("Live output sequence overflow"))?;

    let capacity_frames = kira_voice_runtime::resampled_frame_count(
        OUTPUT_PACKET_SAMPLES, OUTPUT_RATE, output_spec.sample_rate_hz(),
    )?.saturating_add(8);
    let capacity_samples = output_spec.samples_for_frames(capacity_frames)?;
    let reusable_index = free_buffers.iter().position(|buffer| buffer.capacity_samples() >= capacity_samples);
    let mut output_buffer = if let Some(index) = reusable_index {
        free_buffers.swap_remove(index)
    } else {
        AudioBuffer::new(SampleFormat::F32, capacity_samples)
    };
    output_buffer.clear();
    resampler.process(&input_frame, &mut output_buffer)?;
    let frame_count = output_buffer.valid_samples() / usize::from(output_spec.channels());
    if frame_count == 0 { return Ok(None); }
    let metadata = FrameMetadata {
        sequence: *sequence,
        first_sample_index: *output_sample_index,
        captured_at_ns: 0,
        turn_epoch: epoch,
    };
    *output_sample_index = output_sample_index.checked_add(frame_count as u64)
        .ok_or(AudioError::InvalidBuffer("Live output device clock overflow"))?;
    let frame = AudioFrame::new(output_spec, metadata, output_buffer)?;
    Ok(Some(frame))
}

#[cfg(feature = "python-extension")]
#[pyclass(name = "LiveAudioRuntime")]
struct PyLiveAudioRuntime {
    runtime: Option<LiveAudioRuntime>,
}

#[cfg(feature = "python-extension")]
#[pymethods]
impl PyLiveAudioRuntime {
    #[new]
    #[pyo3(signature = (input_device=String::new(), output_device=String::new(), mic_gain=1.0, output_gain=0.9, initial_turn_epoch=1))]
    fn new(
        py: Python<'_>,
        input_device: String,
        output_device: String,
        mic_gain: f32,
        output_gain: f32,
        initial_turn_epoch: u64,
    ) -> PyResult<Self> {
        let runtime = py.detach(move || {
            LiveAudioRuntime::open(
                &input_device, &output_device, mic_gain, output_gain, initial_turn_epoch,
            )
        }).map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        Ok(Self { runtime: Some(runtime) })
    }

    fn read_input_packet(
        &self,
        py: Python<'_>,
        timeout_ms: u64,
    ) -> PyResult<Option<Py<PyBytes>>> {
        let runtime = self.runtime.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("Gemini Live audio runtime is closed"))?;
        let shared = Arc::clone(&runtime.shared);
        let packet = py.detach(move || shared.read_input(timeout_ms));
        match packet {
            Some(samples) => {
                let mut bytes = Vec::with_capacity(INPUT_PACKET_SAMPLES * 2);
                for sample in samples {
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }
                Ok(Some(PyBytes::new(py, &bytes).unbind()))
            }
            None => Ok(None),
        }
    }

    fn submit_output_packet(&self, payload: Vec<u8>) -> PyResult<()> {
        self.runtime.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("Gemini Live audio runtime is closed"))?
            .submit_output_packet(&payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    fn clear_input_queue(&self) -> PyResult<()> {
        self.runtime.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("Gemini Live audio runtime is closed"))?
            .clear_input_queue();
        Ok(())
    }

    fn interrupt(&self) -> PyResult<u64> {
        self.runtime.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("Gemini Live audio runtime is closed"))?
            .interrupt()
            .map_err(|error| PyRuntimeError::new_err(error.to_string()))
    }

    fn output_level(&self) -> PyResult<f32> {
        Ok(self.runtime.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("Gemini Live audio runtime is closed"))?
            .output_level())
    }

    fn poll_events(&self) -> PyResult<Vec<String>> {
        Ok(self.runtime.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("Gemini Live audio runtime is closed"))?
            .drain_events())
    }

    fn metrics(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        let metrics = self.runtime.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("Gemini Live audio runtime is closed"))?
            .metrics();
        let dict = PyDict::new(py);
        dict.set_item("input_queue_drops", metrics.input_queue_drops)?;
        dict.set_item("output_queue_drops", metrics.output_queue_drops)?;
        dict.set_item("capture_drops", metrics.capture_drops)?;
        dict.set_item("playback_underruns", metrics.playback_underruns)?;
        dict.set_item("callback_errors", metrics.callback_errors)?;
        dict.set_item("input_device", self.runtime.as_ref().map(LiveAudioRuntime::input_device).unwrap_or(""))?;
        dict.set_item("output_device", self.runtime.as_ref().map(LiveAudioRuntime::output_device).unwrap_or(""))?;
        let device = PyDict::new(py);
        device.set_item("captured_samples", metrics.device.captured_samples)?;
        device.set_item("played_samples", metrics.device.played_samples)?;
        device.set_item("capture_drops", metrics.device.capture_drops)?;
        device.set_item("playback_underruns", metrics.device.playback_underruns)?;
        device.set_item("callback_errors", metrics.device.callback_errors)?;
        device.set_item("capture_queue_depth", metrics.device.capture_queue_depth)?;
        device.set_item("playback_queue_depth", metrics.device.playback_queue_depth)?;
        device.set_item("capture_queue_high_water", metrics.device.capture_queue_high_water)?;
        device.set_item("playback_queue_high_water", metrics.device.playback_queue_high_water)?;
        device.set_item("output_latency_frames", metrics.device.output_latency_frames)?;
        let first_audio_latency = PyDict::new(py);
        first_audio_latency.set_item("samples", metrics.device.first_audio_latency.samples)?;
        first_audio_latency.set_item("p50_ns", metrics.device.first_audio_latency.p50_ns)?;
        first_audio_latency.set_item("p95_ns", metrics.device.first_audio_latency.p95_ns)?;
        first_audio_latency.set_item("p99_ns", metrics.device.first_audio_latency.p99_ns)?;
        first_audio_latency.set_item("max_ns", metrics.device.first_audio_latency.max_ns)?;
        device.set_item("first_audio_latency", first_audio_latency)?;
        let barge_in_latency = PyDict::new(py);
        barge_in_latency.set_item("samples", metrics.device.barge_in_latency.samples)?;
        barge_in_latency.set_item("p50_ns", metrics.device.barge_in_latency.p50_ns)?;
        barge_in_latency.set_item("p95_ns", metrics.device.barge_in_latency.p95_ns)?;
        barge_in_latency.set_item("p99_ns", metrics.device.barge_in_latency.p99_ns)?;
        barge_in_latency.set_item("max_ns", metrics.device.barge_in_latency.max_ns)?;
        device.set_item("barge_in_latency", barge_in_latency)?;
        let level_tap = PyDict::new(py);
        level_tap.set_item("samples", metrics.device.level_tap.samples)?;
        level_tap.set_item("p50_ns", metrics.device.level_tap.p50_ns)?;
        level_tap.set_item("p95_ns", metrics.device.level_tap.p95_ns)?;
        level_tap.set_item("p99_ns", metrics.device.level_tap.p99_ns)?;
        level_tap.set_item("max_ns", metrics.device.level_tap.max_ns)?;
        device.set_item("level_tap", level_tap)?;
        let capture_callback = PyDict::new(py);
        capture_callback.set_item("samples", metrics.device.capture_callback.samples)?;
        capture_callback.set_item("p50_ns", metrics.device.capture_callback.p50_ns)?;
        capture_callback.set_item("p95_ns", metrics.device.capture_callback.p95_ns)?;
        capture_callback.set_item("p99_ns", metrics.device.capture_callback.p99_ns)?;
        capture_callback.set_item("max_ns", metrics.device.capture_callback.max_ns)?;
        device.set_item("capture_callback", capture_callback)?;
        let playback_callback = PyDict::new(py);
        playback_callback.set_item("samples", metrics.device.playback_callback.samples)?;
        playback_callback.set_item("p50_ns", metrics.device.playback_callback.p50_ns)?;
        playback_callback.set_item("p95_ns", metrics.device.playback_callback.p95_ns)?;
        playback_callback.set_item("p99_ns", metrics.device.playback_callback.p99_ns)?;
        playback_callback.set_item("max_ns", metrics.device.playback_callback.max_ns)?;
        device.set_item("playback_callback", playback_callback)?;
        let capture_queue_age = PyDict::new(py);
        capture_queue_age.set_item("samples", metrics.device.capture_queue_age.samples)?;
        capture_queue_age.set_item("p50_ns", metrics.device.capture_queue_age.p50_ns)?;
        capture_queue_age.set_item("p95_ns", metrics.device.capture_queue_age.p95_ns)?;
        capture_queue_age.set_item("p99_ns", metrics.device.capture_queue_age.p99_ns)?;
        capture_queue_age.set_item("max_ns", metrics.device.capture_queue_age.max_ns)?;
        device.set_item("capture_queue_age", capture_queue_age)?;
        let playback_queue_age = PyDict::new(py);
        playback_queue_age.set_item("samples", metrics.device.playback_queue_age.samples)?;
        playback_queue_age.set_item("p50_ns", metrics.device.playback_queue_age.p50_ns)?;
        playback_queue_age.set_item("p95_ns", metrics.device.playback_queue_age.p95_ns)?;
        playback_queue_age.set_item("p99_ns", metrics.device.playback_queue_age.p99_ns)?;
        playback_queue_age.set_item("max_ns", metrics.device.playback_queue_age.max_ns)?;
        device.set_item("playback_queue_age", playback_queue_age)?;
        let dsp_processing = PyDict::new(py);
        dsp_processing.set_item("samples", metrics.device.dsp_processing.samples)?;
        dsp_processing.set_item("p50_ns", metrics.device.dsp_processing.p50_ns)?;
        dsp_processing.set_item("p95_ns", metrics.device.dsp_processing.p95_ns)?;
        dsp_processing.set_item("p99_ns", metrics.device.dsp_processing.p99_ns)?;
        dsp_processing.set_item("max_ns", metrics.device.dsp_processing.max_ns)?;
        device.set_item("dsp_processing", dsp_processing)?;

        dict.set_item("device_metrics", device)?;
        let runtime = self.runtime.as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("Gemini Live audio runtime is closed"))?;
        let ring = runtime.diagnostic_ring();
        let samples = PyDict::new(py);
        samples.set_item("capture_callback_ns", ring.capture_callback_ns)?;
        samples.set_item("playback_callback_ns", ring.playback_callback_ns)?;
        samples.set_item("capture_queue_age_ns", ring.capture_queue_age_ns)?;
        samples.set_item("playback_queue_age_ns", ring.playback_queue_age_ns)?;
        samples.set_item("dsp_processing_ns", ring.dsp_processing_ns)?;
        samples.set_item("first_audio_latency_ns", ring.first_audio_latency_ns)?;
        dict.set_item("diagnostic_samples", samples)?;
        Ok(dict.unbind())
    }

    fn close(&mut self, py: Python<'_>) {
        if let Some(mut runtime) = self.runtime.take() {
            py.detach(move || runtime.close());
        }
    }

    fn is_closed(&self) -> bool { self.runtime.is_none() }
}


#[cfg(feature = "python-extension")]
#[pyclass(name = "GeminiLiveTransport")]
struct PyGeminiLiveTransport {
    transport: Option<transport::GeminiLiveTransport>,
}

#[cfg(feature = "python-extension")]
#[pymethods]
impl PyGeminiLiveTransport {
    #[new]
    #[pyo3(signature = (api_key, setup_json, input_device=String::new(), output_device=String::new(), mic_gain=1.0, output_gain=0.9))]
    fn new(
        py: Python<'_>,
        api_key: String,
        setup_json: String,
        input_device: String,
        output_device: String,
        mic_gain: f32,
        output_gain: f32,
    ) -> PyResult<Self> {
        let transport = py.detach(move || {
            transport::GeminiLiveTransport::start(
                api_key, setup_json, input_device, output_device, mic_gain, output_gain,
            )
        }).map_err(PyRuntimeError::new_err)?;
        Ok(Self { transport: Some(transport) })
    }

    fn send_video_frame(&self, jpeg: Vec<u8>) -> bool {
        self.transport.as_ref().is_some_and(|transport| transport.send_video_frame(&jpeg))
    }

    fn clear_video_frame(&self) {
        if let Some(transport) = self.transport.as_ref() {
            transport.clear_video_frame();
        }
    }

    fn drain_events(&self) -> Vec<String> {
        self.transport.as_ref().map(transport::GeminiLiveTransport::drain_events).unwrap_or_default()
    }

    fn stop(&mut self, py: Python<'_>) {
        if let Some(mut transport) = self.transport.take() {
            py.detach(move || transport.stop());
        }
    }

    fn is_stopped(&self) -> bool {
        self.transport.as_ref().is_none_or(transport::GeminiLiveTransport::is_stopped)
    }
}

#[cfg(feature = "python-extension")]
#[pymodule]
fn kira_voice_live_bridge(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyLiveAudioRuntime>()?;
    module.add_class::<PyGeminiLiveTransport>()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_packet_queues_drop_oldest() {
        let shared = Shared::new(Arc::new(AtomicU64::new(1)));
        for index in 0..(INPUT_QUEUE_CAPACITY + 1) {
            let mut packet = [0i16; INPUT_PACKET_SAMPLES];
            packet[0] = index as i16;
            shared.push_input(packet);
        }
        assert_eq!(shared.input_drops.load(Ordering::Relaxed), 1);
        assert_eq!(shared.read_input(1).map(|packet| packet[0]), Some(1));

        for index in 0..(OUTPUT_QUEUE_CAPACITY + 1) {
            let mut packet = [0i16; OUTPUT_PACKET_SAMPLES];
            packet[0] = index as i16;
            shared.push_output(packet);
        }
        assert_eq!(shared.output_drops.load(Ordering::Relaxed), 1);
        assert_eq!(shared.pop_output().map(|(_, packet, _)| packet[0]), Some(1));
    }

    #[test]
    fn queued_output_packets_keep_the_epoch_at_submission_time() {
        let epoch = Arc::new(AtomicU64::new(3));
        let shared = Shared::new(Arc::clone(&epoch));
        assert!(shared.push_output_at_epoch([7i16; OUTPUT_PACKET_SAMPLES], 3));
        epoch.store(4, Ordering::Release);
        let (packet_epoch, packet, _) = shared.pop_output().expect("queued packet");
        assert_eq!(packet_epoch, 3);
        assert_eq!(packet[0], 7);
        assert_eq!(epoch.load(Ordering::Acquire), 4);
    }

    #[test]
    fn output_submitted_with_a_stale_epoch_is_rejected() {
        let epoch = Arc::new(AtomicU64::new(4));
        let shared = Shared::new(Arc::clone(&epoch));
        assert!(!shared.push_output_at_epoch([9i16; OUTPUT_PACKET_SAMPLES], 3));
        assert!(shared.pop_output().is_none());
    }

    #[test]
    fn output_packets_require_exact_40ms_i16_mono_payload() {
        let mut payload = vec![0u8; OUTPUT_PACKET_SAMPLES * 2];
        payload[0..2].copy_from_slice(&i16::MIN.to_le_bytes());
        payload[2..4].copy_from_slice(&i16::MAX.to_le_bytes());
        let decoded = decode_output_packet(&payload).expect("valid 40 ms packet");
        assert_eq!(decoded[0], i16::MIN);
        assert_eq!(decoded[1], i16::MAX);
        assert!(decode_output_packet(&payload[..payload.len() - 2]).is_err());
    }
}
