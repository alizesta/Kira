//! CPAL device ownership and real-time-safe PCM hand-off.
use crate::{create_buffer_pool, AudioBuffer, AudioError, AudioFrame, AudioResult, BufferPoolReturn, DeviceDiagnosticRing, DiagnosticRing, MetricQuantiles, RuntimeEvent, SampleClock, SampleFormat, SpscConsumer, SpscProducer, SpscQueue};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat as CpalFormat, Stream, StreamConfig};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const CAPTURE_CAPACITY: usize = 16;
const PLAYBACK_CAPACITY: usize = 32;
const MAX_CALLBACK_FRAMES: usize = 4096;
const FIRST_CALLBACK_TIMEOUT: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EndpointId { pub host_api: String, pub name: String, pub index: Option<usize> }
impl EndpointId {
    pub fn legacy(name: impl Into<String>) -> Self {
        Self { host_api: String::new(), name: name.into(), index: None }
    }
    pub fn host_aware(host_api: impl Into<String>, name: impl Into<String>, index: Option<usize>) -> Self {
        Self { host_api: host_api.into(), name: name.into(), index }
    }
    pub fn stable_key(&self) -> String {
        match self.index {
            Some(index) => format!("{}|{}|{}", self.host_api, self.name, index),
            None => format!("{}|{}", self.host_api, self.name),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeviceDescriptor {
    pub id: EndpointId,
    pub is_default_input: bool,
    pub is_default_output: bool,
    pub supports_input: bool,
    pub supports_output: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointDirection { Input, Output }
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeviceMetrics {
    pub captured_samples: u64,
    pub played_samples: u64,
    pub played_frames: u64,
    pub output_level_frame_index: u64,
    pub capture_drops: u64,
    pub playback_underruns: u64,
    pub callback_errors: u64,
    pub output_latency_frames: u64,
    pub capture_callback: MetricQuantiles,
    pub playback_callback: MetricQuantiles,
    pub capture_queue_age: MetricQuantiles,
    pub playback_queue_age: MetricQuantiles,
    pub dsp_processing: MetricQuantiles,
    pub first_audio_latency: MetricQuantiles,
    pub barge_in_latency: MetricQuantiles,
    pub level_tap: MetricQuantiles,
    pub capture_queue_depth: usize,
    pub playback_queue_depth: usize,
    pub capture_queue_high_water: usize,
    pub playback_queue_high_water: usize,
}

fn monotonic_now_ns() -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now)
        .elapsed()
        .as_nanos()
        .min(u128::from(u64::MAX)) as u64
}

#[derive(Default)]
struct SharedMetrics {
    input_error_pending: AtomicBool,
    output_error_pending: AtomicBool,
    captured_samples: AtomicU64,
    played_samples: AtomicU64,
    played_frames: AtomicU64,
    output_level_frame_index: AtomicU64,
    capture_drops: AtomicU64,
    playback_underruns: AtomicU64,
    callback_errors: AtomicU64,
    output_level_bits: AtomicU32,
    output_latency_frames: AtomicU64,
    input_failed: AtomicBool,
    output_failed: AtomicBool,
    capture_callback_ns: DiagnosticRing,
    playback_callback_ns: DiagnosticRing,
    capture_queue_age_ns: DiagnosticRing,
    playback_queue_age_ns: DiagnosticRing,
    dsp_processing_ns: DiagnosticRing,
    first_audio_latency_ns: DiagnosticRing,
    barge_in_started_ns: AtomicU64,
    barge_in_latency_ns: DiagnosticRing,
    level_tap_ns: DiagnosticRing,
    capture_queue_depth: AtomicUsize,
    playback_queue_depth: AtomicUsize,
    capture_queue_high_water: AtomicUsize,
    playback_queue_high_water: AtomicUsize,
}

fn update_queue_depth(current: &AtomicUsize, high_water: &AtomicUsize, depth: usize) {
    current.store(depth, Ordering::Relaxed);
    high_water.fetch_max(depth, Ordering::Relaxed);
}

fn snapshot_metrics(shared: &SharedMetrics) -> DeviceMetrics {
    DeviceMetrics {
        captured_samples: shared.captured_samples.load(Ordering::Relaxed),
        played_samples: shared.played_samples.load(Ordering::Relaxed),
        played_frames: shared.played_frames.load(Ordering::Relaxed),
        output_level_frame_index: shared.output_level_frame_index.load(Ordering::Relaxed),
        capture_drops: shared.capture_drops.load(Ordering::Relaxed),
        playback_underruns: shared.playback_underruns.load(Ordering::Relaxed),
        callback_errors: shared.callback_errors.load(Ordering::Relaxed),
        output_latency_frames: shared.output_latency_frames.load(Ordering::Relaxed),
        capture_callback: shared.capture_callback_ns.quantiles(),
        playback_callback: shared.playback_callback_ns.quantiles(),
        capture_queue_age: shared.capture_queue_age_ns.quantiles(),
        playback_queue_age: shared.playback_queue_age_ns.quantiles(),
        dsp_processing: shared.dsp_processing_ns.quantiles(),
        first_audio_latency: shared.first_audio_latency_ns.quantiles(),
        barge_in_latency: shared.barge_in_latency_ns.quantiles(),
        level_tap: shared.level_tap_ns.quantiles(),
        capture_queue_depth: shared.capture_queue_depth.load(Ordering::Relaxed),
        playback_queue_depth: shared.playback_queue_depth.load(Ordering::Relaxed),
        capture_queue_high_water: shared.capture_queue_high_water.load(Ordering::Relaxed),
        playback_queue_high_water: shared.playback_queue_high_water.load(Ordering::Relaxed),
    }
}

#[derive(Clone, Default)]
pub struct DeviceDiagnosticsHandle { shared: Arc<SharedMetrics> }

impl DeviceDiagnosticsHandle {
    pub fn metrics(&self) -> DeviceMetrics { snapshot_metrics(&self.shared) }

    pub fn diagnostic_ring(&self) -> DeviceDiagnosticRing {
        DeviceDiagnosticRing {
            capture_callback_ns: self.shared.capture_callback_ns.samples(),
            playback_callback_ns: self.shared.playback_callback_ns.samples(),
            capture_queue_age_ns: self.shared.capture_queue_age_ns.samples(),
            playback_queue_age_ns: self.shared.playback_queue_age_ns.samples(),
            dsp_processing_ns: self.shared.dsp_processing_ns.samples(),
            first_audio_latency_ns: self.shared.first_audio_latency_ns.samples(),
            barge_in_latency_ns: self.shared.barge_in_latency_ns.samples(),
            level_tap_ns: self.shared.level_tap_ns.samples(),
        }
    }

    pub fn record_dsp_processing_ns(&self, duration_ns: u64) {
        self.shared.dsp_processing_ns.record_ns(duration_ns);
    }

    pub fn record_first_audio_latency_ns(&self, duration_ns: u64) {
        self.shared.first_audio_latency_ns.record_ns(duration_ns);
    }

    pub fn mark_barge_in_started(&self) {
        self.shared.barge_in_started_ns.store(monotonic_now_ns(), Ordering::Release);
    }

    pub fn record_level_tap_ns(&self, duration_ns: u64) {
        self.shared.level_tap_ns.record_ns(duration_ns);
    }
}

struct CallbackTimer<'a> { ring: &'a DiagnosticRing, started: Instant }
impl<'a> CallbackTimer<'a> {
    fn new(ring: &'a DiagnosticRing) -> Self { Self { ring, started: Instant::now() } }
}
impl Drop for CallbackTimer<'_> {
    fn drop(&mut self) {
        self.ring.record_ns(self.started.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64);
    }
}

pub struct CaptureReceiver {
    queue: SpscConsumer<AudioFrame>,
    recycle: BufferPoolReturn,
    clock_origin: Instant,
    metrics: Arc<SharedMetrics>,
}
impl CaptureReceiver {
    pub fn try_read(&mut self) -> Option<AudioFrame> {
        let frame = self.queue.try_pop()?;
        let now_ns = self.clock_origin.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
        self.metrics.capture_queue_age_ns.record_ns(now_ns.saturating_sub(frame.metadata.captured_at_ns));
        update_queue_depth(
            &self.metrics.capture_queue_depth,
            &self.metrics.capture_queue_high_water,
            self.queue.metrics().queued,
        );
        Some(frame)
    }
    pub fn recycle(&mut self, frame: AudioFrame) -> Result<(), AudioBuffer> {
        self.recycle.recycle(frame.buffer)
    }
    pub fn queued(&self) -> usize {
        let depth = self.queue.metrics().queued;
        update_queue_depth(&self.metrics.capture_queue_depth, &self.metrics.capture_queue_high_water, depth);
        depth
    }
}

struct QueuedPlaybackBuffer {
    buffer: AudioBuffer,
    /// Turn epoch active when the buffer was submitted; lets the output
    /// callback flush only genuinely stale audio after an epoch change.
    epoch: u64,
    enqueued_at: Instant,
    request_started_at: Option<Instant>,
}

pub struct PlaybackSender {
    queue: SpscProducer<QueuedPlaybackBuffer>,
    returned: SpscConsumer<AudioBuffer>,
    outstanding: Arc<AtomicUsize>,
    turn_epoch: Arc<AtomicU64>,
    capacity: usize,
    channels: u16,
    metrics: Arc<SharedMetrics>,
}
impl PlaybackSender {
    /// Submit preallocated interleaved F32 PCM. Reclaim returned buffers on this worker.
    pub fn submit(&mut self, buffer: AudioBuffer) -> Result<(), AudioBuffer> {
        self.submit_for_request(buffer, None)
    }

    /// Submit PCM linked to a TTS request. The output callback measures delay
    /// until it consumes the first sample, rather than producer enqueue time.
    pub fn submit_for_request(
        &mut self,
        buffer: AudioBuffer,
        request_started_at: Option<Instant>,
    ) -> Result<(), AudioBuffer> {
        let epoch = self.turn_epoch.load(Ordering::Acquire);
        self.submit_for_epoch(buffer, request_started_at, epoch)
    }

    /// Submit PCM tagged with the epoch of the frame that produced it (BUG-057). The tag is never
    /// re-read from the shared atomic, so audio of a turn that was barged-in mid-submit stays stale
    /// and is dropped by the output callback instead of being relabelled as the new turn.
    pub fn submit_for_epoch(
        &mut self,
        buffer: AudioBuffer,
        request_started_at: Option<Instant>,
        epoch: u64,
    ) -> Result<(), AudioBuffer> {
        if buffer.format() != SampleFormat::F32 || buffer.valid_samples() % usize::from(self.channels) != 0 {
            return Err(buffer);
        }
        let mut current = self.outstanding.load(Ordering::Acquire);
        loop {
            if current >= self.capacity { return Err(buffer); }
            match self.outstanding.compare_exchange_weak(current, current + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break,
                Err(actual) => current = actual,
            }
        }
        let entry = QueuedPlaybackBuffer {
            buffer,
            epoch,
            enqueued_at: Instant::now(),
            request_started_at,
        };
        match self.queue.try_push(entry) {
            Ok(()) => {
                let depth = self.queue.metrics().queued;
                update_queue_depth(&self.metrics.playback_queue_depth, &self.metrics.playback_queue_high_water, depth);
                Ok(())
            }
            Err(entry) => {
                self.outstanding.fetch_sub(1, Ordering::AcqRel);
                Err(entry.buffer)
            }
        }
    }
    pub fn reclaim_into(&mut self, destination: &mut Vec<AudioBuffer>) -> usize {
        let mut count = 0;
        while let Some(buffer) = self.returned.try_pop() {
            self.outstanding.fetch_sub(1, Ordering::AcqRel);
            destination.push(buffer);
            count += 1;
        }
        count
    }
    pub fn set_turn_epoch(&self, epoch: u64) { self.turn_epoch.store(epoch, Ordering::Release); }
    pub fn active_turn_epoch(&self) -> u64 { self.turn_epoch.load(Ordering::Acquire) }
    pub fn shared_turn_epoch(&self) -> Arc<AtomicU64> { Arc::clone(&self.turn_epoch) }
    pub fn queued(&self) -> usize { self.queue.metrics().queued }
    pub fn outstanding(&self) -> usize { self.outstanding.load(Ordering::Acquire) }
}

static DEVICE_OWNER_ACTIVE: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn CreateSemaphoreW(
        attributes: *mut std::ffi::c_void,
        initial_count: i32,
        maximum_count: i32,
        name: *const u16,
    ) -> *mut std::ffi::c_void;
    fn WaitForSingleObject(handle: *mut std::ffi::c_void, milliseconds: u32) -> u32;
    fn ReleaseSemaphore(
        handle: *mut std::ffi::c_void,
        release_count: i32,
        previous_count: *mut i32,
    ) -> i32;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    fn GetCurrentProcessId() -> u32;
}

struct DeviceOwnerGuard {
    // A named per-process Windows semaphore backs the in-process flag so that every copy of
    // this crate's statics (separate DLL/worker images) still serialises CPAL stream opens
    // across TTS and Gemini Live. Release is RAII, including on panic unwind.
    #[cfg(windows)]
    semaphore_handle: usize,
}

impl DeviceOwnerGuard {
    fn acquire() -> AudioResult<Self> {
        DEVICE_OWNER_ACTIVE.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| AudioError::InvalidState("a voice runtime already owns the audio devices"))?;

        #[cfg(windows)]
        {
            const WAIT_OBJECT_0: u32 = 0;
            let process_id = unsafe { GetCurrentProcessId() };
            let owner_semaphore = format!("Local\\KiraVoiceDeviceOwnerV1-{process_id}");
            let mut name = owner_semaphore.encode_utf16().collect::<Vec<_>>();
            name.push(0);
            let handle = unsafe {
                CreateSemaphoreW(std::ptr::null_mut(), 1, 1, name.as_ptr())
            };
            if handle.is_null() {
                DEVICE_OWNER_ACTIVE.store(false, Ordering::Release);
                return Err(AudioError::DeviceFailure(
                    "could not create the shared voice-device ownership semaphore".into(),
                ));
            }
            let wait_result = unsafe { WaitForSingleObject(handle, 0) };
            if wait_result != WAIT_OBJECT_0 {
                unsafe { CloseHandle(handle); }
                DEVICE_OWNER_ACTIVE.store(false, Ordering::Release);
                return Err(AudioError::InvalidState(
                    "another Kira voice bridge already owns the audio devices",
                ));
            }
            Ok(Self { semaphore_handle: handle as usize })
        }

        #[cfg(not(windows))]
        {
            Ok(Self {})
        }
    }
}

impl Drop for DeviceOwnerGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            let handle = self.semaphore_handle as *mut std::ffi::c_void;
            unsafe {
                ReleaseSemaphore(handle, 1, std::ptr::null_mut());
                CloseHandle(handle);
            }
        }
        DEVICE_OWNER_ACTIVE.store(false, Ordering::Release);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaybackLevelSnapshot {
    pub rms: f32,
    pub played_frame_index: u64,
    pub audible_frame_index: u64,
    pub output_latency_frames: u64,
}

/// Output-only device owner for the staged TTS cutover. It shares the same
/// process-wide owner guard as the full-duplex runtime, so the two cannot
/// accidentally open competing CPAL streams.
pub struct AudioPlaybackRuntime {
    output_stream: Stream,
    pub playback: PlaybackSender,
    pub output_endpoint: EndpointId,
    pub output_spec: crate::AudioSpec,
    metrics: Arc<SharedMetrics>,
    _owner_guard: DeviceOwnerGuard,
}
impl AudioPlaybackRuntime {
    pub fn open(output: Option<EndpointId>, epoch: u64) -> AudioResult<Self> {
        let owner_guard = DeviceOwnerGuard::acquire()?;
        let _ = monotonic_now_ns();
        let host = cpal::default_host();
        let metrics = Arc::new(SharedMetrics::default());
        let turn_epoch = Arc::new(AtomicU64::new(epoch));
        let (output_stream, playback, output_endpoint, output_spec) =
            open_output(&host, output.as_ref(), turn_epoch, Arc::clone(&metrics))?;
        Ok(Self {
            output_stream, playback, output_endpoint, output_spec,
            metrics, _owner_guard: owner_guard,
        })
    }

    pub fn output_failed(&self) -> bool {
        self.metrics.output_failed.load(Ordering::Acquire)
    }

    pub fn try_submit_tts_frame(&mut self, frame: AudioFrame) -> Result<(), (AudioError, AudioFrame)> {
        self.try_submit_tts_frame_at(frame, None)
    }

    pub fn try_submit_tts_frame_at(
        &mut self,
        frame: AudioFrame,
        request_started_at: Option<Instant>,
    ) -> Result<(), (AudioError, AudioFrame)> {
        if frame.metadata.turn_epoch != self.playback.active_turn_epoch() {
            return Err((AudioError::Cancelled { turn_epoch: frame.metadata.turn_epoch }, frame));
        }
        if frame.spec != self.output_spec || frame.buffer.format() != SampleFormat::F32 {
            return Err((AudioError::UnsupportedFormat("TTS frame must match the active F32 playback device specification"), frame));
        }
        let AudioFrame { spec, metadata, buffer } = frame;
        match self.playback.submit_for_epoch(buffer, request_started_at, metadata.turn_epoch) {
            Ok(()) => Ok(()),
            Err(buffer) => Err((AudioError::QueueFull, AudioFrame { spec, metadata, buffer })),
        }
    }

    pub fn begin_playback_turn(&self, epoch: u64) {
        self.playback.set_turn_epoch(epoch);
    }

    pub fn reclaim_playback(&mut self, destination: &mut Vec<AudioBuffer>) -> usize {
        self.playback.reclaim_into(destination)
    }

    pub fn poll_levels(&self) -> PlaybackLevelSnapshot {
        PlaybackLevelSnapshot {
            rms: f32::from_bits(self.metrics.output_level_bits.load(Ordering::Acquire)),
            played_frame_index: self.metrics.played_frames.load(Ordering::Acquire),
            audible_frame_index: self.metrics.output_level_frame_index.load(Ordering::Acquire),
            output_latency_frames: self.metrics.output_latency_frames.load(Ordering::Acquire),
        }
    }

    pub fn metrics(&self) -> DeviceMetrics { snapshot_metrics(&self.metrics) }
    pub fn diagnostics_handle(&self) -> DeviceDiagnosticsHandle {
        DeviceDiagnosticsHandle { shared: Arc::clone(&self.metrics) }
    }
    pub fn diagnostic_ring(&self) -> DeviceDiagnosticRing {
        self.diagnostics_handle().diagnostic_ring()
    }

    pub fn drain_device_events(&self) -> Vec<RuntimeEvent> {
        if self.metrics.output_error_pending.swap(false, Ordering::AcqRel) {
            vec![
                RuntimeEvent::DeviceLost { input: false, device_id: self.output_endpoint.stable_key() },
                RuntimeEvent::Error {
                    operation: "output_stream",
                    message: "Output stream reported a backend failure; reopen the device runtime on a worker".into(),
                },
            ]
        } else {
            Vec::new()
        }
    }

    pub fn stop(self) {
        drop(self.output_stream);
    }
}

pub struct AudioDeviceRuntime {
    input_stream: Stream,
    output_stream: Stream,
    pub capture: CaptureReceiver,
    pub playback: PlaybackSender,
    pub input_endpoint: EndpointId,
    pub output_endpoint: EndpointId,
    pub input_spec: crate::AudioSpec,
    pub output_spec: crate::AudioSpec,
    metrics: Arc<SharedMetrics>,
    _owner_guard: DeviceOwnerGuard,
}
impl AudioDeviceRuntime {
    /// One selected endpoint attempt plus one Windows-default retry per direction.
    pub fn open(input: Option<EndpointId>, output: Option<EndpointId>, epoch: u64) -> AudioResult<Self> {
        let owner_guard = DeviceOwnerGuard::acquire()?;
        let _ = monotonic_now_ns();
        let host = cpal::default_host();
        let metrics = Arc::new(SharedMetrics::default());
        let turn_epoch = Arc::new(AtomicU64::new(epoch));
        let (input_stream, capture, input_endpoint, input_spec) =
            open_input(&host, input.as_ref(), Arc::clone(&turn_epoch), Arc::clone(&metrics))?;
        let (output_stream, playback, output_endpoint, output_spec) =
            open_output(&host, output.as_ref(), Arc::clone(&turn_epoch), Arc::clone(&metrics))?;
        Ok(Self { input_stream, output_stream, capture, playback, input_endpoint, output_endpoint, input_spec, output_spec, metrics, _owner_guard: owner_guard })
    }
    pub fn input_failed(&self) -> bool { self.metrics.input_failed.load(Ordering::Acquire) }
    pub fn output_failed(&self) -> bool { self.metrics.output_failed.load(Ordering::Acquire) }
    pub fn output_level(&self) -> f32 { f32::from_bits(self.metrics.output_level_bits.load(Ordering::Acquire)) }
    /// Worker-side bridge from a fully prepared synthesis frame into the single
    /// CPAL output owner. Frames must already match the active device format.
    pub fn try_submit_tts_frame(&mut self, frame: AudioFrame) -> Result<(), (AudioError, AudioFrame)> {
        self.try_submit_tts_frame_at(frame, None)
    }

    pub fn try_submit_tts_frame_at(
        &mut self,
        frame: AudioFrame,
        request_started_at: Option<Instant>,
    ) -> Result<(), (AudioError, AudioFrame)> {
        if frame.metadata.turn_epoch != self.playback.active_turn_epoch() {
            return Err((AudioError::Cancelled { turn_epoch: frame.metadata.turn_epoch }, frame));
        }
        if frame.spec != self.output_spec || frame.buffer.format() != SampleFormat::F32 {
            return Err((AudioError::UnsupportedFormat("TTS frame must match the active F32 playback device specification"), frame));
        }
        let AudioFrame { spec, metadata, buffer } = frame;
        match self.playback.submit_for_epoch(buffer, request_started_at, metadata.turn_epoch) {
            Ok(()) => Ok(()),
            Err(buffer) => Err((AudioError::QueueFull, AudioFrame { spec, metadata, buffer })),
        }
    }
    /// Reclaim playback buffers the output callback has finished with or flushed.
    pub fn reclaim_playback(&mut self, destination: &mut Vec<AudioBuffer>) -> usize {
        self.playback.reclaim_into(destination)
    }
    pub fn submit_tts_frame(&mut self, frame: AudioFrame) -> AudioResult<()> {
        self.try_submit_tts_frame(frame).map_err(|(error, _frame)| error)
    }
    /// Invalidate queued output from the previous conversational turn.
    pub fn begin_playback_turn(&self, epoch: u64) {
        self.playback.set_turn_epoch(epoch);
    }
    /// Current output level aligned to the predicted audible sample clock.
    /// Call from a non-real-time worker/UI poll; never from an audio callback.
    pub fn poll_levels(&self) -> PlaybackLevelSnapshot {
        PlaybackLevelSnapshot {
            rms: self.output_level(),
            played_frame_index: self.metrics.played_frames.load(Ordering::Acquire),
            audible_frame_index: self.output_level_frame_index(),
            output_latency_frames: self.output_latency_frames(),
        }
    }
    /// Convert asynchronous backend failures into control-plane events on the caller's worker.
    pub fn drain_device_events(&self) -> Vec<RuntimeEvent> {
        let mut events = Vec::new();
        if self.metrics.input_error_pending.swap(false, Ordering::AcqRel) {
            events.push(RuntimeEvent::DeviceLost { input: true, device_id: self.input_endpoint.stable_key() });
            events.push(RuntimeEvent::Error { operation: "input_stream", message: "Input stream reported a backend failure; reopen the device runtime on a worker".into() });
        }
        if self.metrics.output_error_pending.swap(false, Ordering::AcqRel) {
            events.push(RuntimeEvent::DeviceLost { input: false, device_id: self.output_endpoint.stable_key() });
            events.push(RuntimeEvent::Error { operation: "output_stream", message: "Output stream reported a backend failure; reopen the device runtime on a worker".into() });
        }
        events
    }
    pub fn output_latency_frames(&self) -> u64 { self.metrics.output_latency_frames.load(Ordering::Acquire) }
    /// Sample-clock frame index at which the most recent RMS level is predicted to be audible.
    pub fn output_level_frame_index(&self) -> u64 { self.metrics.output_level_frame_index.load(Ordering::Acquire) }
    pub fn metrics(&self) -> DeviceMetrics { snapshot_metrics(&self.metrics) }
    pub fn diagnostics_handle(&self) -> DeviceDiagnosticsHandle {
        DeviceDiagnosticsHandle { shared: Arc::clone(&self.metrics) }
    }
    pub fn diagnostic_ring(&self) -> DeviceDiagnosticRing {
        self.diagnostics_handle().diagnostic_ring()
    }
    /// Drop both streams on a worker thread before opening replacement endpoints.
    pub fn stop(self) { drop(self.input_stream); drop(self.output_stream); }
}

// SAFETY: cpal's `Stream` is marked !Send/!Sync only for cross-platform
// portability. After opening, the runtimes never call into the stream; they
// only drop it (the WASAPI stream talks to its own audio thread through a
// channel). Every `&self` method on both runtimes touches atomics only, so
// sharing references across threads is sound. All queue endpoints are still
// used exclusively through `&mut self`.
unsafe impl Send for AudioDeviceRuntime {}
unsafe impl Sync for AudioDeviceRuntime {}
unsafe impl Send for AudioPlaybackRuntime {}
unsafe impl Sync for AudioPlaybackRuntime {}

pub struct DeviceMonitor { last_poll: Instant, snapshot: Vec<DeviceDescriptor> }
impl DeviceMonitor {
    pub fn new() -> AudioResult<Self> { Ok(Self { last_poll: Instant::now(), snapshot: enumerate_devices()? }) }
    /// Worker-thread debounced polling; audio callbacks never enumerate or recover devices.
    pub fn poll_changed(&mut self) -> AudioResult<Option<Vec<DeviceDescriptor>>> {
        if self.last_poll.elapsed() < POLL_INTERVAL { return Ok(None); }
        self.last_poll = Instant::now();
        let current = enumerate_devices()?;
        if current == self.snapshot { return Ok(None); }
        self.snapshot.clone_from(&current);
        Ok(Some(current))
    }
}

pub fn enumerate_devices() -> AudioResult<Vec<DeviceDescriptor>> {
    let host = cpal::default_host();
    let host_api = host.id().name().to_owned();
    let default_input = host.default_input_device().and_then(|d| d.name().ok());
    let default_output = host.default_output_device().and_then(|d| d.name().ok());
    let devices = host.devices().map_err(|e| AudioError::DeviceFailure(e.to_string()))?;
    let mut result = Vec::new();
    for (index, device) in devices.enumerate() {
        let name = match device.name() { Ok(name) => name, Err(_) => continue };
        let supports_input = device.supported_input_configs().map(|mut c| c.next().is_some()).unwrap_or(false);
        let supports_output = device.supported_output_configs().map(|mut c| c.next().is_some()).unwrap_or(false);
        result.push(DeviceDescriptor {
            id: EndpointId { host_api: host_api.clone(), name: name.clone(), index: Some(index) },
            is_default_input: default_input.as_deref() == Some(name.as_str()),
            is_default_output: default_output.as_deref() == Some(name.as_str()),
            supports_input, supports_output,
        });
    }
    result.sort();
    Ok(result)
}

fn resolve_device(host: &cpal::Host, requested: Option<&EndpointId>, direction: EndpointDirection) -> AudioResult<(Device, EndpointId)> {
    let host_api = host.id().name().to_owned();
    if let Some(wanted) = requested {
        let devices = host.devices().map_err(|e| AudioError::DeviceFailure(e.to_string()))?;
        let mut name_match = None;
        let mut ambiguous_name = false;
        for (index, device) in devices.enumerate() {
            let name = match device.name() { Ok(name) => name, Err(_) => continue };
            let supported = match direction {
                EndpointDirection::Input => device.supported_input_configs().map(|mut c| c.next().is_some()).unwrap_or(false),
                EndpointDirection::Output => device.supported_output_configs().map(|mut c| c.next().is_some()).unwrap_or(false),
            };
            let host_matches = wanted.host_api.is_empty() || wanted.host_api == host_api;
            if !supported || wanted.name != name || !host_matches { continue; }
            let resolved = EndpointId { host_api: host_api.clone(), name, index: Some(index) };
            if wanted.index.map_or(true, |wanted_index| wanted_index == index) {
                return Ok((device, resolved));
            }
            if name_match.is_none() && !ambiguous_name {
                name_match = Some((device, resolved));
            } else {
                ambiguous_name = true;
                name_match = None;
            }
        }
        // PortAudio and CPAL enumeration indices can differ; preserve only an unambiguous host/name match.
        if !ambiguous_name {
            if let Some((device, endpoint)) = name_match { return Ok((device, endpoint)); }
        }
    }
    let device = match direction {
        EndpointDirection::Input => host.default_input_device(),
        EndpointDirection::Output => host.default_output_device(),
    }.ok_or_else(|| AudioError::DeviceUnavailable(format!("no default {direction:?} endpoint")))?;
    let name = device.name().map_err(|e| AudioError::DeviceFailure(e.to_string()))?;
    Ok((device, EndpointId { host_api, name, index: None }))
}

fn open_input(host: &cpal::Host, requested: Option<&EndpointId>, epoch: Arc<AtomicU64>, metrics: Arc<SharedMetrics>)
    -> AudioResult<(Stream, CaptureReceiver, EndpointId, crate::AudioSpec)> {
    let (device, endpoint) = resolve_device(host, requested, EndpointDirection::Input)?;
    if let Ok((stream, receiver, spec, callbacks)) = build_input(&device, Arc::clone(&epoch), Arc::clone(&metrics)) {
        if wait_for_callback(&callbacks) { return Ok((stream, receiver, endpoint, spec)); }
    }
    metrics.input_failed.store(false, Ordering::Release);
    metrics.input_error_pending.store(false, Ordering::Release);
    let (default, fallback_id) = resolve_device(host, None, EndpointDirection::Input)?;
    let same_endpoint = default_id_eq(&endpoint, &fallback_id);
    let (stream, receiver, spec, callbacks) = build_input(&default, epoch, metrics)?;
    if !wait_for_callback(&callbacks) {
        let detail = if same_endpoint { "Windows default input endpoint failed its retry callback watchdog" } else { "Windows default input endpoint produced no callback within 2 seconds" };
        return Err(AudioError::DeviceFailure(detail.into()));
    }
    Ok((stream, receiver, fallback_id, spec))
}

fn build_input(device: &Device, epoch: Arc<AtomicU64>, metrics: Arc<SharedMetrics>)
    -> AudioResult<(Stream, CaptureReceiver, crate::AudioSpec, Arc<AtomicU64>)> {
    let supported = device.default_input_config().map_err(|e| AudioError::DeviceFailure(format!("microphone: {e}")))?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let channels = config.channels;
    let sample_rate = config.sample_rate.0;
    let capacity = MAX_CALLBACK_FRAMES.saturating_mul(usize::from(channels));
    let (mut pool, pool_return) = create_buffer_pool(SampleFormat::F32, CAPTURE_CAPACITY, capacity)?;
    let (mut producer, consumer) = SpscQueue::new::<AudioFrame>(CAPTURE_CAPACITY)?;
    let callbacks = Arc::new(AtomicU64::new(0));
    let callback_count = Arc::clone(&callbacks);
    let callback_metrics = Arc::clone(&metrics);
    let error_metrics = Arc::clone(&metrics);
    let callback_epoch = Arc::clone(&epoch);
    let spec = crate::AudioSpec::new(sample_rate, channels, SampleFormat::F32)?;
    let capture_clock_origin = Instant::now();
    let mut sample_clock = SampleClock::with_origin(capture_clock_origin);

    let stream = match format {
        CpalFormat::F32 => device.build_input_stream::<f32, _, _>(&config,
            move |data, _| {
                let _timing = CallbackTimer::new(&callback_metrics.capture_callback_ns);
                callback_count.fetch_add(1, Ordering::Relaxed);
                if data.len() > capacity { callback_metrics.capture_drops.fetch_add(1, Ordering::Relaxed); return; }
                let Some(mut buffer) = pool.acquire() else { callback_metrics.capture_drops.fetch_add(1, Ordering::Relaxed); return; };
                let copied = match buffer.f32_capacity_mut() {
                    Ok(dst) if dst.len() >= data.len() => { dst[..data.len()].copy_from_slice(data); true }
                    _ => false,
                };
                if !copied {
                    callback_metrics.capture_drops.fetch_add(1, Ordering::Relaxed);
                    std::mem::forget(buffer);
                    callback_metrics.callback_errors.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                publish_capture(buffer, data.len(), spec, &mut sample_clock, &callback_epoch, &mut producer, &callback_metrics);
            },
            move |_| { error_metrics.input_failed.store(true, Ordering::Release); error_metrics.input_error_pending.store(true, Ordering::Release); error_metrics.callback_errors.fetch_add(1, Ordering::Relaxed); }, None),
        CpalFormat::I16 => device.build_input_stream::<i16, _, _>(&config,
            move |data, _| {
                let _timing = CallbackTimer::new(&callback_metrics.capture_callback_ns);
                callback_count.fetch_add(1, Ordering::Relaxed);
                if data.len() > capacity { callback_metrics.capture_drops.fetch_add(1, Ordering::Relaxed); return; }
                let Some(mut buffer) = pool.acquire() else { callback_metrics.capture_drops.fetch_add(1, Ordering::Relaxed); return; };
                let copied = match buffer.f32_capacity_mut() {
                    Ok(dst) if dst.len() >= data.len() => {
                        for (target, source) in dst.iter_mut().zip(data.iter()) { *target = f32::from(*source) / 32768.0; }
                        true
                    }
                    _ => false,
                };
                if !copied {
                    callback_metrics.capture_drops.fetch_add(1, Ordering::Relaxed);
                    std::mem::forget(buffer);
                    callback_metrics.callback_errors.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                publish_capture(buffer, data.len(), spec, &mut sample_clock, &callback_epoch, &mut producer, &callback_metrics);
            },
            move |_| { error_metrics.input_failed.store(true, Ordering::Release); error_metrics.input_error_pending.store(true, Ordering::Release); error_metrics.callback_errors.fetch_add(1, Ordering::Relaxed); }, None),
        CpalFormat::U16 => device.build_input_stream::<u16, _, _>(&config,
            move |data, _| {
                let _timing = CallbackTimer::new(&callback_metrics.capture_callback_ns);
                callback_count.fetch_add(1, Ordering::Relaxed);
                if data.len() > capacity { callback_metrics.capture_drops.fetch_add(1, Ordering::Relaxed); return; }
                let Some(mut buffer) = pool.acquire() else { callback_metrics.capture_drops.fetch_add(1, Ordering::Relaxed); return; };
                let copied = match buffer.f32_capacity_mut() {
                    Ok(dst) if dst.len() >= data.len() => {
                        for (target, source) in dst.iter_mut().zip(data.iter()) { *target = (f32::from(*source) - 32768.0) / 32768.0; }
                        true
                    }
                    _ => false,
                };
                if !copied {
                    callback_metrics.capture_drops.fetch_add(1, Ordering::Relaxed);
                    std::mem::forget(buffer);
                    callback_metrics.callback_errors.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                publish_capture(buffer, data.len(), spec, &mut sample_clock, &callback_epoch, &mut producer, &callback_metrics);
            },
            move |_| { error_metrics.input_failed.store(true, Ordering::Release); error_metrics.input_error_pending.store(true, Ordering::Release); error_metrics.callback_errors.fetch_add(1, Ordering::Relaxed); }, None),
        other => return Err(AudioError::DeviceFailure(format!("unsupported input sample format: {other:?}"))),
    }.map_err(|e| AudioError::DeviceFailure(format!("microphone: {e}")))?;
    stream.play().map_err(|e| AudioError::DeviceFailure(format!("microphone: {e}")))?;
    Ok((stream, CaptureReceiver {
        queue: consumer,
        recycle: pool_return,
        clock_origin: capture_clock_origin,
        metrics: Arc::clone(&metrics),
    }, spec, callbacks))
}


fn publish_capture(
    mut buffer: AudioBuffer,
    valid_samples: usize,
    spec: crate::AudioSpec,
    clock: &mut SampleClock,
    epoch: &AtomicU64,
    producer: &mut SpscProducer<AudioFrame>,
    metrics: &SharedMetrics,
) {
    if buffer.set_valid_samples(valid_samples).is_err() {
        metrics.capture_drops.fetch_add(1, Ordering::Relaxed);
        std::mem::forget(buffer);
        metrics.callback_errors.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let frame_count = valid_samples / usize::from(spec.channels());
    let metadata = match clock.stamp(frame_count, epoch.load(Ordering::Acquire)) {
        Ok(metadata) => metadata,
        Err(_) => {
            metrics.capture_drops.fetch_add(1, Ordering::Relaxed);
            std::mem::forget(buffer);
            metrics.callback_errors.fetch_add(1, Ordering::Relaxed);
            return;
        }
    };
    if valid_samples % usize::from(spec.channels()) != 0 {
        metrics.capture_drops.fetch_add(1, Ordering::Relaxed);
        std::mem::forget(buffer);
        metrics.callback_errors.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let frame = AudioFrame { spec, metadata, buffer };
    if let Err(frame) = producer.try_push(frame) {
        metrics.capture_drops.fetch_add(1, Ordering::Relaxed);
        std::mem::forget(frame);
        metrics.callback_errors.fetch_add(1, Ordering::Relaxed);
        return;
    }
    update_queue_depth(&metrics.capture_queue_depth, &metrics.capture_queue_high_water, producer.metrics().queued);
    metrics.captured_samples.fetch_add(valid_samples as u64, Ordering::Relaxed);
}

fn open_output(host: &cpal::Host, requested: Option<&EndpointId>, epoch: Arc<AtomicU64>, metrics: Arc<SharedMetrics>)
    -> AudioResult<(Stream, PlaybackSender, EndpointId, crate::AudioSpec)> {
    let (device, endpoint) = resolve_device(host, requested, EndpointDirection::Output)?;
    if let Ok((stream, sender, spec, callbacks)) = build_output(&device, Arc::clone(&epoch), Arc::clone(&metrics)) {
        if wait_for_callback(&callbacks) { return Ok((stream, sender, endpoint, spec)); }
    }
    metrics.output_failed.store(false, Ordering::Release);
    metrics.output_error_pending.store(false, Ordering::Release);
    let (default, fallback_id) = resolve_device(host, None, EndpointDirection::Output)?;
    let same_endpoint = default_id_eq(&endpoint, &fallback_id);
    let (stream, sender, spec, callbacks) = build_output(&default, epoch, metrics)?;
    if !wait_for_callback(&callbacks) {
        let detail = if same_endpoint { "Windows default output endpoint failed its retry callback watchdog" } else { "Windows default output endpoint produced no callback within 2 seconds" };
        return Err(AudioError::DeviceFailure(detail.into()));
    }
    Ok((stream, sender, fallback_id, spec))
}

fn build_output(device: &Device, epoch: Arc<AtomicU64>, metrics: Arc<SharedMetrics>)
    -> AudioResult<(Stream, PlaybackSender, crate::AudioSpec, Arc<AtomicU64>)> {
    let supported = device.default_output_config().map_err(|e| AudioError::DeviceFailure(format!("speaker: {e}")))?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let channels = config.channels;
    let sample_rate = config.sample_rate.0;
    let (queue_producer, mut queue_consumer) = SpscQueue::new::<QueuedPlaybackBuffer>(PLAYBACK_CAPACITY)?;
    let (mut returned_producer, returned_consumer) = SpscQueue::new(PLAYBACK_CAPACITY)?;
    let outstanding = Arc::new(AtomicUsize::new(0));
    let callback_epoch = Arc::clone(&epoch);
    let callback_outstanding = Arc::clone(&outstanding);
    let callbacks = Arc::new(AtomicU64::new(0));
    let callback_count = Arc::clone(&callbacks);
    let callback_metrics = Arc::clone(&metrics);
    let error_metrics = Arc::clone(&metrics);
    let mut current: Option<QueuedPlaybackBuffer> = None;
    let mut offset = 0usize;
    let mut seen_epoch = epoch.load(Ordering::Acquire);

    let stream = match format {
        CpalFormat::F32 => device.build_output_stream::<f32, _, _>(&config,
            move |data, info| {
                let _timing = CallbackTimer::new(&callback_metrics.playback_callback_ns);
                callback_count.fetch_add(1, Ordering::Relaxed);
                render_f32(data, &mut queue_consumer, &mut returned_producer, &mut current, &mut offset,
                    &mut seen_epoch, &callback_epoch, &callback_outstanding, &callback_metrics, sample_rate, channels, info);
            },
            move |_| { error_metrics.output_failed.store(true, Ordering::Release); error_metrics.output_error_pending.store(true, Ordering::Release); error_metrics.callback_errors.fetch_add(1, Ordering::Relaxed); }, None),
        CpalFormat::I16 => device.build_output_stream::<i16, _, _>(&config,
            move |data, info| {
                let _timing = CallbackTimer::new(&callback_metrics.playback_callback_ns);
                callback_count.fetch_add(1, Ordering::Relaxed);
                render_i16(data, &mut queue_consumer, &mut returned_producer, &mut current, &mut offset,
                    &mut seen_epoch, &callback_epoch, &callback_outstanding, &callback_metrics, sample_rate, channels, info);
            },
            move |_| { error_metrics.output_failed.store(true, Ordering::Release); error_metrics.output_error_pending.store(true, Ordering::Release); error_metrics.callback_errors.fetch_add(1, Ordering::Relaxed); }, None),
        CpalFormat::U16 => device.build_output_stream::<u16, _, _>(&config,
            move |data, info| {
                let _timing = CallbackTimer::new(&callback_metrics.playback_callback_ns);
                callback_count.fetch_add(1, Ordering::Relaxed);
                render_u16(data, &mut queue_consumer, &mut returned_producer, &mut current, &mut offset,
                    &mut seen_epoch, &callback_epoch, &callback_outstanding, &callback_metrics, sample_rate, channels, info);
            },
            move |_| { error_metrics.output_failed.store(true, Ordering::Release); error_metrics.output_error_pending.store(true, Ordering::Release); error_metrics.callback_errors.fetch_add(1, Ordering::Relaxed); }, None),
        other => return Err(AudioError::DeviceFailure(format!("unsupported output sample format: {other:?}"))),
    }.map_err(|e| AudioError::DeviceFailure(format!("speaker: {e}")))?;
    stream.play().map_err(|e| AudioError::DeviceFailure(format!("speaker: {e}")))?;
    let spec = crate::AudioSpec::new(sample_rate, channels, SampleFormat::F32)?;
    let sender = PlaybackSender {
        queue: queue_producer, returned: returned_consumer, outstanding,
        turn_epoch: epoch, capacity: PLAYBACK_CAPACITY, channels,
        metrics: Arc::clone(&metrics),
    };
    Ok((stream, sender, spec, callbacks))
}

fn render_f32(
    data: &mut [f32], queue: &mut SpscConsumer<QueuedPlaybackBuffer>, returned: &mut SpscProducer<AudioBuffer>,
    current: &mut Option<QueuedPlaybackBuffer>, offset: &mut usize, seen_epoch: &mut u64, epoch: &AtomicU64,
    outstanding: &AtomicUsize, metrics: &SharedMetrics, sample_rate: u32, channels: u16, info: &cpal::OutputCallbackInfo,
) {
    let active = epoch.load(Ordering::Acquire);
    if active != *seen_epoch {
        return_stale(current, queue, returned, offset, metrics, active);
        *seen_epoch = active;
        data.fill(0.0);
        metrics.output_level_bits.store(0.0f32.to_bits(), Ordering::Release);
        metrics.played_samples.fetch_add(data.len() as u64, Ordering::Relaxed);
        record_latency(metrics, sample_rate, info);
        record_level_frame(metrics, data.len() / usize::from(channels));
        return;
    }
    if data.is_empty() { return; }
    let mut underrun_recorded = false;
    for sample in data.iter_mut() {
        *sample = next_sample(queue, returned, current, offset, active, outstanding, &mut underrun_recorded, metrics);
    }
    let square_sum = data.iter().map(|sample| sample * sample).sum::<f32>();
    metrics.output_level_bits.store((square_sum / data.len() as f32).sqrt().to_bits(), Ordering::Release);
    metrics.played_samples.fetch_add(data.len() as u64, Ordering::Relaxed);
    record_latency(metrics, sample_rate, info);
    record_level_frame(metrics, data.len() / usize::from(channels));
}

fn render_i16(
    data: &mut [i16], queue: &mut SpscConsumer<QueuedPlaybackBuffer>, returned: &mut SpscProducer<AudioBuffer>,
    current: &mut Option<QueuedPlaybackBuffer>, offset: &mut usize, seen_epoch: &mut u64, epoch: &AtomicU64,
    outstanding: &AtomicUsize, metrics: &SharedMetrics, sample_rate: u32, channels: u16, info: &cpal::OutputCallbackInfo,
) {
    let active = epoch.load(Ordering::Acquire);
    if active != *seen_epoch {
        return_stale(current, queue, returned, offset, metrics, active);
        *seen_epoch = active;
        data.fill(0);
        metrics.output_level_bits.store(0.0f32.to_bits(), Ordering::Release);
        metrics.played_samples.fetch_add(data.len() as u64, Ordering::Relaxed);
        record_latency(metrics, sample_rate, info);
        record_level_frame(metrics, data.len() / usize::from(channels));
        return;
    }
    if data.is_empty() { return; }
    let mut square_sum = 0.0f32;
    let mut underrun_recorded = false;
    for sample in data.iter_mut() {
        let value = next_sample(queue, returned, current, offset, active, outstanding, &mut underrun_recorded, metrics).clamp(-1.0, 1.0);
        *sample = (value * f32::from(i16::MAX)) as i16;
        let normalized = f32::from(*sample) / 32768.0;
        square_sum += normalized * normalized;
    }
    metrics.output_level_bits.store((square_sum / data.len() as f32).sqrt().to_bits(), Ordering::Release);
    metrics.played_samples.fetch_add(data.len() as u64, Ordering::Relaxed);
    record_latency(metrics, sample_rate, info);
    record_level_frame(metrics, data.len() / usize::from(channels));
}

fn render_u16(
    data: &mut [u16], queue: &mut SpscConsumer<QueuedPlaybackBuffer>, returned: &mut SpscProducer<AudioBuffer>,
    current: &mut Option<QueuedPlaybackBuffer>, offset: &mut usize, seen_epoch: &mut u64, epoch: &AtomicU64,
    outstanding: &AtomicUsize, metrics: &SharedMetrics, sample_rate: u32, channels: u16, info: &cpal::OutputCallbackInfo,
) {
    let active = epoch.load(Ordering::Acquire);
    if active != *seen_epoch {
        return_stale(current, queue, returned, offset, metrics, active);
        *seen_epoch = active;
        data.fill(32768);
        metrics.output_level_bits.store(0.0f32.to_bits(), Ordering::Release);
        metrics.played_samples.fetch_add(data.len() as u64, Ordering::Relaxed);
        record_latency(metrics, sample_rate, info);
        record_level_frame(metrics, data.len() / usize::from(channels));
        return;
    }
    if data.is_empty() { return; }
    let mut square_sum = 0.0f32;
    let mut underrun_recorded = false;
    for sample in data.iter_mut() {
        let value = next_sample(queue, returned, current, offset, active, outstanding, &mut underrun_recorded, metrics).clamp(-1.0, 1.0);
        *sample = ((value * 32767.0) + 32768.0).clamp(0.0, 65535.0) as u16;
        let normalized = (f32::from(*sample) - 32768.0) / 32768.0;
        square_sum += normalized * normalized;
    }
    metrics.output_level_bits.store((square_sum / data.len() as f32).sqrt().to_bits(), Ordering::Release);
    metrics.played_samples.fetch_add(data.len() as u64, Ordering::Relaxed);
    record_latency(metrics, sample_rate, info);
    record_level_frame(metrics, data.len() / usize::from(channels));
}

fn next_sample(
    queue: &mut SpscConsumer<QueuedPlaybackBuffer>, returned: &mut SpscProducer<AudioBuffer>,
    current: &mut Option<QueuedPlaybackBuffer>, offset: &mut usize, epoch: u64,
    _outstanding: &AtomicUsize, underrun_recorded: &mut bool, metrics: &SharedMetrics,
) -> f32 {
    loop {
        // BUG-057: audio of another turn epoch is never played, even if it was enqueued after the flush.
        if current.as_ref().is_some_and(|entry| entry.epoch != epoch) {
            return_buffer(current, returned, metrics);
            *offset = 0;
        }
        if let Some(entry) = current.as_ref() {
            let buffer = &entry.buffer;
            if *offset < buffer.valid_samples() {
                let value = buffer.f32().ok().and_then(|samples| samples.get(*offset)).copied().unwrap_or(0.0);
                *offset += 1;
                return value;
            }
            return_buffer(current, returned, metrics);
            *offset = 0;
        }
        match queue.try_pop() {
            Some(entry) if entry.epoch != epoch => {
                *current = Some(entry);
                *offset = 0;
            }
            Some(entry) => {
                let dequeued_at = Instant::now();
                metrics.playback_queue_age_ns.record_ns(
                    dequeued_at.duration_since(entry.enqueued_at).as_nanos().min(u128::from(u64::MAX)) as u64,
                );
                if let Some(request_started_at) = entry.request_started_at {
                    metrics.first_audio_latency_ns.record_ns(
                        dequeued_at.duration_since(request_started_at).as_nanos().min(u128::from(u64::MAX)) as u64,
                    );
                }
                update_queue_depth(&metrics.playback_queue_depth, &metrics.playback_queue_high_water, queue.metrics().queued);
                *current = Some(entry);
            }
            None => {
                if !*underrun_recorded {
                    metrics.playback_underruns.fetch_add(1, Ordering::Relaxed);
                    *underrun_recorded = true;
                }
                return 0.0;
            }
        }
    }
}

fn return_stale(
    current: &mut Option<QueuedPlaybackBuffer>, queue: &mut SpscConsumer<QueuedPlaybackBuffer>,
    returned: &mut SpscProducer<AudioBuffer>, offset: &mut usize, metrics: &SharedMetrics,
    active_epoch: u64,
) {
    if current.as_ref().is_some_and(|entry| entry.epoch != active_epoch) {
        return_buffer(current, returned, metrics);
        *offset = 0;
    }
    // FIFO order: stale entries precede any buffer already submitted for the
    // new epoch, so stop at the first current-epoch entry and keep it.
    while current.is_none() {
        let Some(entry) = queue.try_pop() else { break; };
        if entry.epoch == active_epoch {
            *offset = 0;
            *current = Some(entry);
            break;
        }
        if let Err(buffer) = returned.try_push(entry.buffer) {
            std::mem::forget(buffer);
            metrics.callback_errors.fetch_add(1, Ordering::Relaxed);
        }
    }
    update_queue_depth(&metrics.playback_queue_depth, &metrics.playback_queue_high_water, queue.metrics().queued);
    let interrupt_started = metrics.barge_in_started_ns.swap(0, Ordering::AcqRel);
    if interrupt_started > 0 {
        metrics.barge_in_latency_ns.record_ns(monotonic_now_ns().saturating_sub(interrupt_started));
    }
}

fn return_buffer(current: &mut Option<QueuedPlaybackBuffer>, returned: &mut SpscProducer<AudioBuffer>, metrics: &SharedMetrics) {
    if let Some(entry) = current.take() {
        if let Err(buffer) = returned.try_push(entry.buffer) {
            // Prevent a real-time deallocation if the bounded in-flight invariant is violated.
            std::mem::forget(buffer);
            metrics.callback_errors.fetch_add(1, Ordering::Relaxed);
        }
    }
}


fn record_level_frame(metrics: &SharedMetrics, frames: usize) {
    let end = metrics.played_frames.fetch_add(frames as u64, Ordering::AcqRel).saturating_add(frames as u64);
    let audible_frame = end.saturating_add(metrics.output_latency_frames.load(Ordering::Acquire));
    metrics.output_level_frame_index.store(audible_frame, Ordering::Release);
}

fn record_latency(metrics: &SharedMetrics, sample_rate: u32, info: &cpal::OutputCallbackInfo) {
    let timestamp = info.timestamp();
    let latency = timestamp.playback.duration_since(&timestamp.callback).map_or(Duration::ZERO, |d| d);
    let frames = (latency.as_secs_f64() * f64::from(sample_rate)).max(0.0) as u64;
    metrics.output_latency_frames.store(frames, Ordering::Release);
}

fn wait_for_callback(callbacks: &AtomicU64) -> bool {
    let deadline = Instant::now() + FIRST_CALLBACK_TIMEOUT;
    while Instant::now() < deadline {
        if callbacks.load(Ordering::Acquire) > 0 { return true; }
        thread::sleep(Duration::from_millis(10));
    }
    callbacks.load(Ordering::Acquire) > 0
}

fn default_id_eq(left: &EndpointId, right: &EndpointId) -> bool {
    left.host_api == right.host_api && left.name == right.name
}


#[cfg(test)]
mod allocation_guard {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    thread_local! {
        static TRACKING: Cell<bool> = const { Cell::new(false) };
        static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    }
    struct CountingAllocator;
    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let _ = TRACKING.try_with(|tracking| {
                if tracking.get() {
                    let _ = ALLOCATIONS.try_with(|count| count.set(count.get().saturating_add(1)));
                }
            });
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe { System.dealloc(pointer, layout) }
        }
    }
    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;
    pub fn count_allocations(operation: impl FnOnce()) -> usize {
        let _ = ALLOCATIONS.try_with(|count| count.set(0));
        let _ = TRACKING.try_with(|tracking| tracking.set(true));
        operation();
        let _ = TRACKING.try_with(|tracking| tracking.set(false));
        ALLOCATIONS.try_with(Cell::get).unwrap_or(usize::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_endpoint_matches_by_name_without_forcing_host_or_index() {
        let legacy = EndpointId::legacy("USB Headset");
        let concrete = EndpointId { host_api: "Windows WASAPI".into(), name: "USB Headset".into(), index: Some(3) };
        assert!(legacy.host_api.is_empty());
        assert_eq!(legacy.name, concrete.name);
        assert_eq!(legacy.index, None);
        assert!(!legacy.stable_key().is_empty());
    }
    #[test]
    fn endpoint_identity_includes_host_and_index_when_available() {
        let first = EndpointId { host_api: "Windows WASAPI".into(), name: "Headset".into(), index: Some(0) };
        let second = EndpointId { host_api: "Windows WASAPI".into(), name: "Headset".into(), index: Some(1) };
        let other_host = EndpointId { host_api: "Windows ASIO".into(), name: "Headset".into(), index: Some(0) };
        assert_ne!(first, second);
        assert_ne!(first, other_host);
        assert_ne!(first.stable_key(), second.stable_key());
    }
    #[test]
    fn default_retry_identity_ignores_index_but_not_endpoint_name_or_host() {
        let selected = EndpointId { host_api: "Windows WASAPI".into(), name: "Speakers".into(), index: Some(2) };
        let default = EndpointId { host_api: "Windows WASAPI".into(), name: "Speakers".into(), index: None };
        let other = EndpointId { host_api: "Windows WASAPI".into(), name: "Headphones".into(), index: None };
        assert!(default_id_eq(&selected, &default));
        assert!(!default_id_eq(&selected, &other));
    }

    #[test]
    fn capture_sample_handoff_stamps_the_active_turn_without_allocating() {
        let spec = crate::AudioSpec::new(16000, 1, SampleFormat::F32).expect("audio spec");
        let mut buffer = AudioBuffer::new(SampleFormat::F32, 8);
        buffer.f32_capacity_mut().expect("F32 buffer")[..4].copy_from_slice(&[0.1, 0.2, 0.3, 0.4]);
        let (mut producer, mut consumer) = SpscQueue::new::<AudioFrame>(2).expect("frame queue");
        let mut clock = SampleClock::new();
        let epoch = AtomicU64::new(42);
        let metrics = SharedMetrics::default();
        let allocations = allocation_guard::count_allocations(|| {
            publish_capture(buffer, 4, spec, &mut clock, &epoch, &mut producer, &metrics);
        });
        assert_eq!(allocations, 0);
        let frame = consumer.try_pop().expect("captured frame");
        assert_eq!(frame.metadata.turn_epoch, 42);
        assert_eq!(frame.frame_count(), 4);
    }

    #[test]
    fn only_one_runtime_can_claim_the_device_owner_guard() {
        let first = DeviceOwnerGuard::acquire().expect("first owner");
        assert!(DeviceOwnerGuard::acquire().is_err());
        drop(first);
        assert!(DeviceOwnerGuard::acquire().is_ok());
        // Fault containment: a worker that panics while holding the lease must release it
        // (RAII), otherwise one failed stream start would lock out audio until restart.
        // Kept in this test because the lease is process-global.
        let panicked = std::panic::catch_unwind(|| {
            let _lease = DeviceOwnerGuard::acquire().expect("owner before fault");
            panic!("injected device fault");
        });
        assert!(panicked.is_err());
        assert!(DeviceOwnerGuard::acquire().is_ok(), "lease must be free after a panic");
    }

    #[test]
    fn level_tap_frame_clock_advances_for_each_output_quantum() {
        let metrics = SharedMetrics::default();
        metrics.output_latency_frames.store(96, Ordering::Release);
        record_level_frame(&metrics, 64);
        assert_eq!(metrics.played_frames.load(Ordering::Acquire), 64);
        assert_eq!(metrics.output_level_frame_index.load(Ordering::Acquire), 160);
        record_level_frame(&metrics, 32);
        assert_eq!(metrics.played_frames.load(Ordering::Acquire), 96);
        assert_eq!(metrics.output_level_frame_index.load(Ordering::Acquire), 192);
    }

    #[test]
    fn playback_sample_handoff_allocates_nothing_after_stream_setup() {
        let (mut input, mut queued) = SpscQueue::new(2).expect("queue");
        let (mut returned, _returned_consumer) = SpscQueue::new(2).expect("return queue");
        let mut buffer = AudioBuffer::new(SampleFormat::F32, 8);
        buffer.f32_capacity_mut().expect("F32 buffer")[..4].copy_from_slice(&[0.1, 0.2, 0.3, 0.4]);
        buffer.set_valid_samples(4).expect("valid sample count");
        let entry = QueuedPlaybackBuffer { buffer, epoch: 0, enqueued_at: Instant::now(), request_started_at: None };
        assert!(input.try_push(entry).is_ok());
        let mut current = None;
        let mut offset = 0;
        let metrics = SharedMetrics::default();
        let outstanding = AtomicUsize::new(1);
        let allocations = allocation_guard::count_allocations(|| {
            let mut underrun_recorded = false;
            for _ in 0..5 {
                let _ = next_sample(&mut queued, &mut returned, &mut current, &mut offset, 0, &outstanding, &mut underrun_recorded, &metrics);
            }
        });
        assert_eq!(allocations, 0);
    }

    #[test]
    fn stale_epoch_buffers_are_never_played_even_when_enqueued_after_the_flush() {
        let (mut input, mut queued) = SpscQueue::new(4).expect("queue");
        let (mut returned, mut returned_consumer) = SpscQueue::new(4).expect("return queue");
        let make = |value: f32, epoch: u64| {
            let mut buffer = AudioBuffer::new(SampleFormat::F32, 4);
            buffer.f32_capacity_mut().expect("F32 buffer")[..2].copy_from_slice(&[value, value]);
            buffer.set_valid_samples(2).expect("valid sample count");
            QueuedPlaybackBuffer { buffer, epoch, enqueued_at: Instant::now(), request_started_at: None }
        };
        // Old-turn buffer lands after the epoch moved to 2, followed by a legitimate epoch-2 buffer.
        assert!(input.try_push(make(0.9, 1)).is_ok());
        assert!(input.try_push(make(0.5, 2)).is_ok());
        let (mut current, mut offset) = (None, 0);
        let metrics = SharedMetrics::default();
        let outstanding = AtomicUsize::new(2);
        let mut underrun = false;
        let played: Vec<f32> = (0..3)
            .map(|_| next_sample(&mut queued, &mut returned, &mut current, &mut offset, 2, &outstanding, &mut underrun, &metrics))
            .collect();
        assert_eq!(played, vec![0.5, 0.5, 0.0], "old-turn audio must be skipped, FIFO kept for the new turn");
        assert!(returned_consumer.try_pop().is_some(), "the stale buffer is reclaimed, not leaked");
    }
}
