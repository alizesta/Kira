//! Consent-gated continuous Eye capture routed through the existing Vision and Voice owners.
//!
//! The worker is dormant by default. It starts only after an explicit IPC confirmation,
//! checks the active Gemini Live route on every iteration, and revokes all per-session
//! consent before it exits. Captured frames and window metadata remain in memory.
use crate::capture::{CaptureError, CaptureHandle};
use crate::settings_runtime::SettingsHandle;
use aone_app::settings::SettingsAuthorizer;
use aone_app::voice::{VoiceHandle, VoicePhase};
use aone_core::boundary::IntoEnvelope;
use aone_ipc::dispatch::Dispatcher;
use aone_ipc::envelope::IpcError;
use aone_vision::consent::Purpose;
use aone_vision::orchestrator::{Budget, Route};
use aone_vision::privacy::{RuleKind, WindowPolicy};
use aone_vision::service::{Admission, Mode, VisionService};
use aone_voice_runtime::routing::VoiceRoute;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CAPTURE_RATE_LIMIT: usize = 120;
const CAPTURE_STOP_GRACE: Duration = Duration::from_secs(2);

fn record_vision_live_event(
    operation: &str,
    status: &str,
    details: Vec<(String, String)>,
) {
    aone_app::telemetry_runtime::record(aone_core::telemetry::RuntimeEvent {
        component: "vision".to_owned(),
        operation: operation.to_owned(),
        status: status.to_owned(),
        duration_ms: None,
        trace_id: None,
        details,
    });
}

fn voice_phase_name(phase: VoicePhase) -> &'static str {
    match phase {
        VoicePhase::Built => "built",
        VoicePhase::Recovered => "recovered",
        VoicePhase::Ready => "ready",
        VoicePhase::Stopping => "stopping",
        VoicePhase::Stopped => "stopped",
    }
}

#[derive(Clone)]
pub struct VisionLiveController {
    inner: Arc<Inner>,
}

struct Inner {
    capture: CaptureHandle,
    voice: VoiceHandle,
    running: AtomicBool,
    stop_requested: AtomicBool,
    last_error: Mutex<Option<String>>,
    frames_sent: AtomicU64,
    last_frame_sent_unix_ms: AtomicU64,
    expected_frame_interval_ms: AtomicU64,
    latest_frame: Mutex<Option<CachedLiveFrame>>,
    lifecycle: Mutex<Lifecycle>,
}

#[derive(Clone, Debug)]
pub struct LiveFrameSnapshot {
    pub image: Vec<u8>,
    pub mime_type: &'static str,
    pub accepted_at_unix_ms: u64,
}

#[derive(Clone, Debug)]
struct CachedLiveFrame {
    image: Vec<u8>,
    mime_type: &'static str,
    accepted_at_unix_ms: u64,
}

const MAX_LIVE_FRAME_CACHE_BYTES: usize = 4 * 1024 * 1024;

fn cached_live_frame_is_fresh(accepted_at_unix_ms: u64, now_unix_ms: u64, max_age: Duration) -> bool {
    now_unix_ms.saturating_sub(accepted_at_unix_ms)
        <= max_age.as_millis().min(u128::from(u64::MAX)) as u64
}

fn clear_live_frame_cache(cache: &Mutex<Option<CachedLiveFrame>>) {
    let mut cached = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *cached = None;
}

fn invalidate_live_frame_for_capture_error(error: CaptureError) -> bool {
    !matches!(error, CaptureError::Busy | CaptureError::Timeout | CaptureError::FrameBudget)
}

fn privacy_drop_invalidates_live_frame(reason: &str) -> bool {
    matches!(
        reason,
        "foreground_window_unidentified" | "foreground_window_identity_incomplete"
    ) || reason.starts_with("blocked_")
}

fn live_frame_mime(image: &[u8]) -> Option<&'static str> {
    if image.len() < 8 || image.len() > MAX_LIVE_FRAME_CACHE_BYTES {
        return None;
    }
    if image.starts_with(&[0xff, 0xd8]) && image.ends_with(&[0xff, 0xd9]) {
        Some("image/jpeg")
    } else if image.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
        && image.ends_with(&[b'I', b'E', b'N', b'D', 0xae, b'B', 0x60, 0x82])
    {
        Some("image/png")
    } else {
        None
    }
}

#[derive(Default)]
struct Lifecycle {
    stop: Option<Arc<AtomicBool>>,
    worker: Option<JoinHandle<()>>,
    done: Option<Receiver<()>>,
}

#[derive(Clone)]
struct VisionLiveConfig {
    session_id: String,
    capture_profile: String,
    monitor_id: String,
    allowlist: Vec<String>,
    blocklist: Vec<String>,
    cadence: String,
    frames_per_minute: usize,
    min_interval: Duration,
    eye_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
}

#[derive(Clone, Debug)]
pub struct VisionLiveStatus {
    pub running: bool,
    pub last_error: Option<String>,
    /// Number of video frames accepted by the Gemini Live transport in this run.
    pub frames_sent: u64,
    /// Unix timestamp (milliseconds) of the most recently accepted frame.
    pub last_frame_sent_unix_ms: Option<u64>,
    /// Expected upper-bound interval between accepted heartbeat frames, in milliseconds.
    pub expected_frame_interval_ms: u64,
}

impl VisionLiveController {
    pub fn new(capture: CaptureHandle, voice: VoiceHandle) -> Self {
        Self {
            inner: Arc::new(Inner {
                capture,
                voice,
                running: AtomicBool::new(false),
                stop_requested: AtomicBool::new(false),
                last_error: Mutex::new(None),
                frames_sent: AtomicU64::new(0),
                last_frame_sent_unix_ms: AtomicU64::new(0),
                expected_frame_interval_ms: AtomicU64::new(0),
                latest_frame: Mutex::new(None),
                lifecycle: Mutex::new(Lifecycle::default()),
            }),
        }
    }

    pub fn status(&self) -> VisionLiveStatus {
        let last_error = self.inner.last_error.lock()
            .map(|value| value.clone())
            .unwrap_or_else(|poisoned| poisoned.into_inner().clone());
        let last_frame_sent_unix_ms = self.inner.last_frame_sent_unix_ms.load(Ordering::Acquire);
        VisionLiveStatus {
            running: self.inner.running.load(Ordering::Acquire),
            last_error,
            frames_sent: self.inner.frames_sent.load(Ordering::Acquire),
            last_frame_sent_unix_ms: (last_frame_sent_unix_ms != 0).then_some(last_frame_sent_unix_ms),
            expected_frame_interval_ms: self.inner.expected_frame_interval_ms.load(Ordering::Acquire),
        }
    }

    /// Clone the newest image already accepted by the active Eye → Gemini Live transport.
    /// This method never captures a new frame and rejects stale, stopped or oversized data.
    pub fn latest_frame(&self, max_age: Duration) -> Option<LiveFrameSnapshot> {
        if !self.inner.running.load(Ordering::Acquire)
            || self.inner.stop_requested.load(Ordering::Acquire)
        {
            return None;
        }
        let now_ms = unix_now_ms();
        let max_age_ms = max_age.as_millis().min(u128::from(u64::MAX)) as u64;
        let cached = self.inner.latest_frame.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let frame = cached.as_ref()?;
        if !cached_live_frame_is_fresh(frame.accepted_at_unix_ms, now_ms, Duration::from_millis(max_age_ms)) {
            return None;
        }
        Some(LiveFrameSnapshot {
            image: frame.image.clone(),
            mime_type: frame.mime_type,
            accepted_at_unix_ms: frame.accepted_at_unix_ms,
        })
    }

    fn start(&self, config: VisionLiveConfig) -> Result<(), String> {
        if !self.inner.capture.available() {
            record_vision_live_event(
                "live_start",
                "error",
                vec![("error_code".to_owned(), "screen_capture_unavailable".to_owned())],
            );
            return Err("screen_capture_unavailable".into());
        }
        let voice = match self.inner.voice.status() {
            Ok(status) => status,
            Err(error) => {
                record_vision_live_event(
                    "live_start",
                    "error",
                    vec![
                        ("error_code".to_owned(), error.code().to_owned()),
                        ("reason".to_owned(), error.safe_message().to_owned()),
                    ],
                );
                return Err("voice_status_unavailable".to_owned());
            }
        };
        if voice.phase != VoicePhase::Ready || voice.active_route != Some(VoiceRoute::GeminiLive) {
            record_vision_live_event(
                "live_start",
                "rejected",
                vec![
                    ("reason".to_owned(), "gemini_live_voice_session_required".to_owned()),
                    ("voice_phase".to_owned(), voice_phase_name(voice.phase).to_owned()),
                    (
                        "active_route".to_owned(),
                        voice.active_route.map(VoiceRoute::as_str).unwrap_or("none").to_owned(),
                    ),
                    ("opening".to_owned(), voice.opening.to_string()),
                    (
                        "last_error_code".to_owned(),
                        voice.last_error_code.unwrap_or("none").to_owned(),
                    ),
                ],
            );
            return Err("gemini_live_voice_session_required".into());
        }
        if config.session_id.is_empty() || config.session_id.len() > 80 {
            return Err("invalid_vision_session".into());
        }
        // Serialize start and stop under the lifecycle lock. This prevents a concurrent
        // stop from racing between worker creation and publication of its stop handle.
        let mut lifecycle = self.inner.lifecycle.lock()
            .map_err(|_| "vision_live_state_unavailable".to_owned())?;
        if self.inner.running.load(Ordering::Acquire) {
            return Err("vision_live_already_running".into());
        }

        // A previous worker sets running=false only after leaving capture and transport.
        if let Some(worker) = lifecycle.worker.take() {
            if let Some(done) = lifecycle.done.take() {
                let _ = done.recv_timeout(Duration::from_millis(100));
            }
            let _ = worker.join();
        } else {
            lifecycle.done.take();
        }
        lifecycle.stop.take();

        self.inner.frames_sent.store(0, Ordering::Release);
        self.inner.last_frame_sent_unix_ms.store(0, Ordering::Release);
        self.inner.stop_requested.store(false, Ordering::Release);
        clear_live_frame_cache(&self.inner.latest_frame);
        let policy = aone_vision::gate::policy_for(&config.cadence);
        let expected_interval = policy.heartbeat.max(policy.interval.max(config.min_interval));
        self.inner.expected_frame_interval_ms.store(
            expected_interval.as_millis().min(u128::from(u64::MAX)) as u64,
            Ordering::Release,
        );
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let worker_inner = Arc::clone(&self.inner);
        let (done_tx, done_rx) = sync_channel(1);
        self.inner.running.store(true, Ordering::Release);
        if let Ok(mut error) = self.inner.last_error.lock() {
            *error = None;
        }
        let worker = match thread::Builder::new()
            .name("aone-vision-live".to_owned())
            .spawn(move || {
                let result = run_live_worker(
                    &worker_inner.capture,
                    &worker_inner.voice,
                    &config,
                    &worker_stop,
                    &worker_inner.frames_sent,
                    &worker_inner.last_frame_sent_unix_ms,
                    &worker_inner.latest_frame,
                );
                if let Err(error) = result {
                    if let Ok(mut last_error) = worker_inner.last_error.lock() {
                        *last_error = Some(error);
                    }
                }
                let _ = worker_inner.voice.clear_live_video_frame();
                clear_live_frame_cache(&worker_inner.latest_frame);
                worker_inner.stop_requested.store(true, Ordering::Release);
                worker_inner.running.store(false, Ordering::Release);
                let _ = done_tx.send(());
            })
        {
            Ok(worker) => worker,
            Err(_) => {
                self.inner.running.store(false, Ordering::Release);
                return Err("vision_live_worker_start_failed".into());
            }
        };
        lifecycle.stop = Some(stop);
        lifecycle.worker = Some(worker);
        lifecycle.done = Some(done_rx);
        record_vision_live_event(
            "live_start",
            "started",
            vec![
                ("voice_phase".to_owned(), "ready".to_owned()),
                ("active_route".to_owned(), "gemini_live".to_owned()),
            ],
        );
        Ok(())
    }

    pub fn stop(&self) -> bool {
        let (stop, worker, done) = {
            let mut lifecycle = match self.inner.lifecycle.lock() {
                Ok(lifecycle) => lifecycle,
                Err(poisoned) => poisoned.into_inner(),
            };
            (
                lifecycle.stop.take(),
                lifecycle.worker.take(),
                lifecycle.done.take(),
            )
        };
        self.inner.stop_requested.store(true, Ordering::Release);
        if let Some(stop) = stop {
            stop.store(true, Ordering::Release);
        }
        clear_live_frame_cache(&self.inner.latest_frame);
        let _ = self.inner.voice.clear_live_video_frame();
        if let Some(worker) = worker {
            let finished = done.is_some_and(|receiver| {
                receiver.recv_timeout(CAPTURE_STOP_GRACE).is_ok()
            });
            if finished {
                let _ = worker.join();
            } else {
                // Capture may be inside a native GDI call. Detach after a bounded grace;
                // the worker checks the stop flag immediately after that call returns.
                drop(worker);
            }
        }
        !self.inner.running.load(Ordering::Acquire)
    }

    pub fn is_running(&self) -> bool {
        self.inner.running.load(Ordering::Acquire)
    }
}

impl Drop for VisionLiveController {
    fn drop(&mut self) {
        if Arc::strong_count(&self.inner) == 1 {
            let _ = self.stop();
        }
    }
}

fn run_live_worker(
    capture: &CaptureHandle,
    voice: &VoiceHandle,
    config: &VisionLiveConfig,
    stop: &AtomicBool,
    frames_sent: &AtomicU64,
    last_frame_sent_unix_ms: &AtomicU64,
    latest_frame: &Mutex<Option<CachedLiveFrame>>,
) -> Result<(), String> {
    let extra_block = parse_window_rules(&config.blocklist);
    let mut windows = WindowPolicy::new(&extra_block);
    for (kind, value) in parse_window_rules(&config.allowlist) {
        let _ = windows.allow(kind, &value);
    }
    let mut vision = VisionService::new(
        windows,
        Duration::from_secs(5),
        Budget {
            per_minute: config.frames_per_minute,
            min_interval: config.min_interval,
        },
    );
    vision.set_cadence(&config.cadence);
    // These grants exist only in this worker's memory and only after the IPC
    // confirmation gate passed. No purpose implicitly grants another one.
    vision.consent_mut().grant(&config.session_id, Purpose::ContinuousDesktop);
    vision.consent_mut().grant(&config.session_id, Purpose::LiveStream);
    vision.consent_mut().grant(&config.session_id, Purpose::CloudUpload);
    vision.set_mode(&config.session_id, Mode::Eye)?;

    let started = Instant::now();
    let mut last_capture_error: Option<CaptureError> = None;
    let cadence = aone_vision::gate::policy_for(&config.cadence)
        .interval
        .max(config.min_interval);
    while !stop.load(Ordering::Acquire) {
        if !(config.eye_enabled)() {
            break;
        }
        let voice_status = match voice.status() {
            Ok(status) => status,
            Err(error) => {
                record_vision_live_event(
                    "voice_status",
                    "error",
                    vec![
                        ("error_code".to_owned(), error.code().to_owned()),
                        ("reason".to_owned(), error.safe_message().to_owned()),
                    ],
                );
                return Err("voice_status_unavailable".to_owned());
            }
        };
        if voice_status.phase != VoicePhase::Ready
            || voice_status.active_route != Some(VoiceRoute::GeminiLive)
        {
            record_vision_live_event(
                "voice_session",
                "lost",
                vec![
                    ("voice_phase".to_owned(), voice_phase_name(voice_status.phase).to_owned()),
                    (
                        "active_route".to_owned(),
                        voice_status.active_route.map(VoiceRoute::as_str).unwrap_or("none").to_owned(),
                    ),
                    ("last_error_code".to_owned(), voice_status.last_error_code.unwrap_or("none").to_owned()),
                ],
            );
            return Err(match voice_status.last_error_detail {
                Some(reason) => format!("gemini_live_voice_session_lost: {reason}"),
                None => "gemini_live_voice_session_lost".to_owned(),
            });
        }

        let frame = match capture.capture_frame(
            &config.session_id,
            &config.capture_profile,
            &config.monitor_id,
            config.allowlist.clone(),
            config.blocklist.clone(),
            CAPTURE_RATE_LIMIT,
            Duration::ZERO,
        ) {
            Ok(frame) => {
                if let Some(previous) = last_capture_error.take() {
                    record_vision_live_event(
                        "capture",
                        "recovered",
                        vec![("previous_error_code".to_owned(), previous.code().to_owned())],
                    );
                }
                frame
            }
            Err(CaptureError::Unavailable) if stop.load(Ordering::Acquire) => break,
            Err(error) => {
                if last_capture_error != Some(error) {
                    record_vision_live_event(
                        "capture",
                        "error",
                        vec![
                            ("error_code".to_owned(), error.code().to_owned()),
                            ("reason".to_owned(), error.safe_message().to_owned()),
                        ],
                    );
                }
                last_capture_error = Some(error);
                if invalidate_live_frame_for_capture_error(error) {
                    clear_live_frame_cache(latest_frame);
                }
                if error == CaptureError::Unavailable {
                    return Err("screen_capture_unavailable".into());
                }
                wait_or_stop(stop, cadence);
                continue;
            }
        };
        if stop.load(Ordering::Acquire) || !(config.eye_enabled)() {
            break;
        }
        let sample_stride = (frame.image.len() / 512).max(1);
        let sample = frame.image.iter().step_by(sample_stride).take(512).copied().collect::<Vec<_>>();
        let now = started.elapsed();
        match vision.submit(
            &config.session_id,
            // A briefly unidentifiable window (task switch, lock screen) drops this frame at the
            // privacy gate; it must not end the whole session.
            frame.window.as_ref(),
            frame.image,
            &sample,
            true,
            true,
            now,
        ) {
            Admission::Accepted { frame_id, route: Route::Live } => {
                let job = vision.take().ok_or_else(|| "vision_frame_queue_empty".to_owned())?;
                if !vision.route_for(&frame_id).is_some_and(|route| *route == Route::Live) {
                    vision.finish(&job.context.frame_id);
                    continue;
                }
                let latest_voice = voice.status().map_err(|_| "voice_status_unavailable".to_owned())?;
                if stop.load(Ordering::Acquire)
                    || !(config.eye_enabled)()
                    || latest_voice.phase != VoicePhase::Ready
                    || latest_voice.active_route != Some(VoiceRoute::GeminiLive)
                {
                    vision.finish(&job.context.frame_id);
                    break;
                }
                let sent = match voice.send_live_video_frame(&job.payload) {
                    Ok(sent) => sent,
                    Err(error) => {
                        vision.finish(&job.context.frame_id);
                        record_vision_live_event(
                            "live_video_send",
                            "error",
                            vec![
                                ("error_code".to_owned(), error.code().to_owned()),
                                ("reason".to_owned(), error.safe_message().to_owned()),
                            ],
                        );
                        return Err(format!(
                            "gemini_live_video_send_failed: {} ({})",
                            error.safe_message(),
                            error.code(),
                        ));
                    }
                };
                if !sent {
                    vision.finish(&job.context.frame_id);
                    record_vision_live_event(
                        "live_video_send",
                        "rejected",
                        vec![("reason".to_owned(), "transport_rejected_frame".to_owned())],
                    );
                    return Err(match voice.reap_stopped_live() {
                        Some(reason) => format!("gemini_live_video_rejected_frame: {reason}"),
                        None => "gemini_live_video_rejected_frame".to_owned(),
                    });
                }
                let accepted_at_unix_ms = unix_now_ms();
                last_frame_sent_unix_ms.store(accepted_at_unix_ms, Ordering::Release);
                frames_sent.fetch_add(1, Ordering::AcqRel);
                if !stop.load(Ordering::Acquire) {
                    if let Some(mime_type) = live_frame_mime(&job.payload) {
                        if let Ok(mut cached) = latest_frame.lock() {
                            if !stop.load(Ordering::Acquire) {
                                *cached = Some(CachedLiveFrame {
                                    image: job.payload.clone(),
                                    mime_type,
                                    accepted_at_unix_ms,
                                });
                            }
                        }
                    }
                }
                vision.finish(&job.context.frame_id);
            }
            Admission::Accepted { frame_id, route } => {
                let _ = route;
                vision.finish(&frame_id);
            }
            Admission::Dropped(reason) => {
                if privacy_drop_invalidates_live_frame(&reason) {
                    clear_live_frame_cache(latest_frame);
                }
                if reason == "vision_mode_off"
                    || reason == "capture_consent_missing"
                    || reason == "cloud_consent_missing"
                    || reason == "live_consent_missing"
                {
                    return Err(reason);
                }
            }
        }
        wait_or_stop(stop, cadence);
    }
    vision.revoke(&config.session_id);
    Ok(())
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0)
}

fn wait_or_stop(stop: &AtomicBool, duration: Duration) {
    let deadline = Instant::now() + duration;
    while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20).min(deadline.saturating_duration_since(Instant::now())));
    }
}

fn parse_window_rules(entries: &[String]) -> Vec<(RuleKind, String)> {
    entries.iter().filter_map(|entry| {
        let (kind, value) = entry.split_once(':')?;
        let kind = match kind {
            "exe" => RuleKind::Exe,
            "title" => RuleKind::Title,
            "path" => RuleKind::Path,
            _ => return None,
        };
        let value = value.trim();
        if value.is_empty() { None } else { Some((kind, value.to_owned())) }
    }).collect()
}

const MAX_LIBRARY_SCREENSHOT_BYTES: u64 = 5 * 1024 * 1024;

fn valid_library_screenshot_id(id: &str) -> bool {
    id.len() <= 128 && id.starts_with("screenshot-") && id.ends_with(".png")
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn list_screenshots(directory: &Path) -> Result<Value, IpcError> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(json!({"items": []})),
        Err(_) => return Err(IpcError::new("library.unavailable", "Screenshot Library is unavailable.", false)),
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(id) = path.file_name().and_then(|name| name.to_str()) else { continue };
        if !valid_library_screenshot_id(id) { continue; }
        let Ok(metadata) = entry.metadata() else { continue };
        if !entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) || metadata.len() == 0 || metadata.len() > MAX_LIBRARY_SCREENSHOT_BYTES { continue; }
        // List only real PNGs, matching what `read_library_screenshot` accepts.
        let mut header = [0u8; 8];
        if std::fs::File::open(&path).and_then(|mut file| std::io::Read::read_exact(&mut file, &mut header)).is_err()
            || header != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] { continue; }
        let captured_at_ms = id.strip_prefix("screenshot-").and_then(|v| v.split_once('-'))
            .and_then(|(stamp, _)| stamp.parse::<u64>().ok()).unwrap_or(0);
        items.push(json!({"id": id, "captured_at_ms": captured_at_ms, "size_bytes": metadata.len()}));
    }
    items.sort_by(|a, b| b["captured_at_ms"].as_u64().cmp(&a["captured_at_ms"].as_u64()));
    Ok(json!({"items": items}))
}

fn read_library_screenshot(directory: &Path, id: &str) -> Result<Value, IpcError> {
    if !valid_library_screenshot_id(id) {
        return Err(IpcError::new("invalid_argument", "Invalid screenshot identifier.", false));
    }
    let path = directory.join(id);
    let metadata = std::fs::symlink_metadata(&path)
        .map_err(|_| IpcError::new("not_found", "Screenshot was not found in Library.", false))?;
    if !metadata.file_type().is_file() || metadata.len() == 0 || metadata.len() > MAX_LIBRARY_SCREENSHOT_BYTES {
        return Err(IpcError::new("invalid_image", "Screenshot file is not a supported size.", false));
    }
    let bytes = std::fs::read(&path)
        .map_err(|_| IpcError::new("library.unavailable", "Screenshot could not be read.", false))?;
    if !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Err(IpcError::new("invalid_image", "Screenshot is not a valid PNG image.", false));
    }
    use base64::Engine;
    Ok(json!({"id": id, "mime": "image/png", "b64": base64::engine::general_purpose::STANDARD.encode(bytes)}))
}

#[cfg(test)]
mod screenshot_library_tests {
    use super::*;

    #[test]
    fn screenshot_library_lists_newest_first_and_reads_only_safe_png_ids() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let first = "screenshot-1000-frame_a.png";
        let second = "screenshot-2000-frame_b.png";
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
        std::fs::write(temp.path().join(first), png).expect("write first PNG");
        std::fs::write(temp.path().join(second), png).expect("write second PNG");
        let listed = list_screenshots(temp.path()).expect("list screenshots");
        let items = listed["items"].as_array().expect("items array");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["id"], second);
        assert!(!valid_library_screenshot_id("../escape.png"));
        assert!(!valid_library_screenshot_id("screenshot-1000-frame.txt"));
        let loaded = read_library_screenshot(temp.path(), first).expect("load screenshot");
        assert_eq!(loaded["mime"], "image/png");
        assert!(loaded["b64"].as_str().is_some());
        assert!(read_library_screenshot(temp.path(), "../escape.png").is_err());
    }

    #[test]
    fn screenshot_library_returns_empty_when_missing_and_rejects_non_png() {
        let temp = tempfile::tempdir().expect("temporary directory");
        assert_eq!(list_screenshots(&temp.path().join("missing")).expect("empty library")["items"], json!([]));
        let id = "screenshot-1000-not_png.png";
        std::fs::write(temp.path().join(id), b"not a png").expect("write invalid file");
        assert!(read_library_screenshot(temp.path(), id).is_err());
        assert_eq!(list_screenshots(temp.path()).expect("list")["items"], json!([]));
    }
}

fn read_cadence(data_dir: &Path) -> String {
    std::fs::read_to_string(data_dir.join("vision_mode.txt"))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| matches!(value.as_str(), "economic" | "smart" | "fast"))
        .unwrap_or_else(|| "smart".to_owned())
}

fn setting_string(values: &BTreeMap<String, Value>, key: &str, fallback: &str) -> String {
    values.get(key).and_then(Value::as_str)
        .map(str::trim).filter(|value| !value.is_empty())
        .unwrap_or(fallback).to_owned()
}

fn register<A: SettingsAuthorizer + 'static>(
    dispatcher: &mut Dispatcher,
    settings: SettingsHandle<A>,
    controller: VisionLiveController,
    data_dir: PathBuf,
) -> Result<(), String> {
    let status_controller = controller.clone();
    dispatcher.register("vision.live_status", Box::new(move |_| {
        let status = status_controller.status();
        Ok(json!({
            "running": status.running,
            "last_error": status.last_error,
            "frames_sent": status.frames_sent,
            "last_frame_sent_unix_ms": status.last_frame_sent_unix_ms,
            "expected_frame_interval_ms": status.expected_frame_interval_ms,
        }))
    }))?;

    let list_library_dir = data_dir.join("library").join("screenshots");
    dispatcher.register("library.list_screenshots", Box::new(move |_| list_screenshots(&list_library_dir)))?;

    let get_library_dir = data_dir.join("library").join("screenshots");
    dispatcher.register("library.get_screenshot", Box::new(move |request| {
        let id = request.payload.get("id").and_then(Value::as_str).unwrap_or_default();
        read_library_screenshot(&get_library_dir, id)
    }))?;

    let start_settings = settings.clone();
    let start_controller = controller.clone();
    let start_dir = data_dir.clone();
    dispatcher.register("vision.start_live", Box::new(move |request| {
        if request.payload.get("user_confirmed").and_then(Value::as_bool) != Some(true) {
            return Err(IpcError::new("vision.consent_required", "Explicit screen-sharing confirmation is required.", false));
        }
        let keys = [
            "desktop_vision_enabled",
            "desktop_vision_monitor_id",
            "desktop_vision_allowlist",
            "desktop_vision_blocklist",
            "eye_live_min_interval_seconds",
            "eye_live_max_frames_per_minute",
            "eye_mode_profile",
        ].into_iter().map(str::to_owned).collect::<Vec<_>>();
        let values = start_settings.get_many(&keys, None)
            .map_err(|_| IpcError::new("vision.settings", "Vision settings are unavailable.", false))?;
        if values.get("desktop_vision_enabled").and_then(Value::as_bool) != Some(true) {
            return Err(IpcError::new("vision.eye_disabled", "Enable Eye Mode before starting live screen sharing.", false));
        }
        // The former defaults (one frame every 6 s) stay stored on existing installs.
        let old_defaults = values.get("eye_live_min_interval_seconds").and_then(Value::as_f64) == Some(5.0)
            && values.get("eye_live_max_frames_per_minute").and_then(Value::as_u64) == Some(10);
        let interval_seconds = values.get("eye_live_min_interval_seconds")
            .and_then(Value::as_f64).filter(|value| value.is_finite())
            .unwrap_or(2.0).clamp(0.5, 60.0);
        let frames_per_minute = values.get("eye_live_max_frames_per_minute")
            .and_then(Value::as_u64).unwrap_or(30).clamp(1, 60) as usize;
        let (interval_seconds, frames_per_minute) =
            if old_defaults { (2.0, 30) } else { (interval_seconds, frames_per_minute) };
        let allowlist = crate::device::parse_vision_rules(
            values.get("desktop_vision_allowlist").cloned().unwrap_or(Value::Null)
        );
        let blocklist = crate::device::parse_vision_rules(
            values.get("desktop_vision_blocklist").cloned().unwrap_or(Value::Null)
        );
        let session_id = request.character_id.clone().unwrap_or_else(|| "kira".to_owned());
        let cadence = read_cadence(&start_dir);
        let eye_settings = start_settings.clone();
        let eye_enabled: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(move || {
            eye_settings.get("desktop_vision_enabled", None)
                .ok().and_then(|value| value.as_bool()).unwrap_or(false)
        });
        let response_session_id = session_id.clone();
        let config = VisionLiveConfig {
            session_id,
            capture_profile: setting_string(&values, "eye_mode_profile", "economic"),
            monitor_id: setting_string(&values, "desktop_vision_monitor_id", ""),
            allowlist,
            blocklist,
            cadence,
            frames_per_minute,
            min_interval: Duration::from_secs_f64(interval_seconds),
            eye_enabled,
        };
        start_controller.start(config).map_err(|code| {
            let message = match code.as_str() {
                "screen_capture_unavailable" => "Screen capture is unavailable on this device.",
                "gemini_live_voice_session_required" => "Start a Gemini Live voice session before sharing the screen.",
                "vision_live_already_running" => "Live screen sharing is already active.",
                "foreground_window_identity_unavailable" => "The foreground window could not be verified.",
                _ => "Live screen sharing could not be started.",
            };
            IpcError::new("vision.live_start_failed", &format!("{message} ({code})"), false)
        })?;
        Ok(json!({"running": true, "session_id": response_session_id}))
    }))?;

    let stop_controller = controller;
    dispatcher.register("vision.stop_live", Box::new(move |_| {
        let stopped = stop_controller.stop();
        Ok(json!({"stopped": stopped, "running": stop_controller.is_running()}))
    }))?;
    Ok(())
}

pub fn register_commands<A: SettingsAuthorizer + 'static>(
    dispatcher: &mut Dispatcher,
    settings: SettingsHandle<A>,
    controller: VisionLiveController,
    data_dir: PathBuf,
) -> Result<(), String> {
    register(dispatcher, settings, controller, data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_and_invalid_capture_failures_invalidate_cached_live_frames() {
        assert!(invalidate_live_frame_for_capture_error(CaptureError::PrivacyDenied));
        assert!(invalidate_live_frame_for_capture_error(CaptureError::ForegroundWindowBlocked));
        assert!(invalidate_live_frame_for_capture_error(CaptureError::ForegroundChanged));
        assert!(invalidate_live_frame_for_capture_error(CaptureError::WindowIdentityUnavailable));
        assert!(invalidate_live_frame_for_capture_error(CaptureError::InvalidFrame));
        assert!(!invalidate_live_frame_for_capture_error(CaptureError::Busy));
        assert!(!invalidate_live_frame_for_capture_error(CaptureError::Timeout));
        assert!(!invalidate_live_frame_for_capture_error(CaptureError::FrameBudget));

        assert!(privacy_drop_invalidates_live_frame("blocked_exe"));
        assert!(privacy_drop_invalidates_live_frame("foreground_window_unidentified"));
        assert!(!privacy_drop_invalidates_live_frame("cadence_or_unchanged"));
        assert!(!privacy_drop_invalidates_live_frame("frame_budget_exhausted"));
    }

    #[test]
    fn cached_live_frame_requires_fresh_transport_acceptance_and_clears_on_stop() {
        let max_age = Duration::from_secs(2);
        assert!(cached_live_frame_is_fresh(1_000, 3_000, max_age));
        assert!(!cached_live_frame_is_fresh(1_000, 3_001, max_age));

        let cache = Mutex::new(Some(CachedLiveFrame {
            image: vec![1, 2, 3],
            mime_type: "image/png",
            accepted_at_unix_ms: 1_000,
        }));
        clear_live_frame_cache(&cache);
        assert!(cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).is_none());
    }

    #[test]
    fn live_frame_cache_accepts_only_bounded_jpeg_or_complete_png_images() {
        let png = [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a,
            b'I', b'E', b'N', b'D', 0xae, b'B', 0x60, 0x82,
        ];
        let jpeg = [0xff, 0xd8, 1, 2, 3, 4, 0xff, 0xd9];
        assert_eq!(live_frame_mime(&png), Some("image/png"));
        assert_eq!(live_frame_mime(&jpeg), Some("image/jpeg"));
        assert_eq!(live_frame_mime(b"not-image"), None);
        assert_eq!(live_frame_mime(&vec![0; MAX_LIVE_FRAME_CACHE_BYTES + 1]), None);
    }

    #[test]
    fn live_window_rules_preserve_kind_and_reject_unknown_entries() {
        let rules = parse_window_rules(&[
            "exe:password.exe".to_owned(),
            "title:*private*".to_owned(),
            "path:*\\secure\\*".to_owned(),
            "unknown:ignored".to_owned(),
            "exe:   ".to_owned(),
        ]);
        assert_eq!(rules.len(), 3);
        assert_eq!(rules[0], (RuleKind::Exe, "password.exe".to_owned()));
        assert_eq!(rules[1], (RuleKind::Title, "*private*".to_owned()));
    }

    #[test]
    fn settings_lookup_reads_the_host_snapshot_map_and_uses_safe_defaults() {
        let values = BTreeMap::from([
            ("monitor".to_owned(), Value::String("  DISPLAY1  ".to_owned())),
        ]);
        assert_eq!(setting_string(&values, "monitor", "auto"), "DISPLAY1");
        assert_eq!(setting_string(&values, "missing", "auto"), "auto");
    }

    #[test]
    fn cadence_reader_is_closed_to_unknown_profiles() {
        // The helper always returns a value accepted by policy_for; the file-level
        // behavior is exercised by its default branch where a user has no saved mode.
        assert_eq!(read_cadence(Path::new("/path/that/does/not/exist")), "smart");
    }
}
