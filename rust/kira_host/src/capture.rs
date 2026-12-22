//! Rust-owned, consent-gated one-shot screen capture worker.
//! Windows captures only the foreground window after the shared privacy policy approves it.
use kira_app::Service;
use kira_app::telemetry_runtime as telemetry;
use kira_app::crash_evidence::CrashEvidenceHandle;
use kira_vision::consent::{Consent, Purpose};
use kira_vision::gate::policy_for;
use kira_vision::orchestrator::{Budget, FrameJob, Orchestrator, Route, MAX_PAYLOAD_BYTES};
use kira_vision::privacy::{RuleKind, Verdict, WindowInfo, WindowPolicy};
use kira_desktop::dpi::{FrameTransform, ScreenRect};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use flate2::write::ZlibEncoder;
use flate2::Compression;

const CAPTURE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CAPTURE_PIXELS: usize = 16_777_216;
const WORKER_STOP_TIMEOUT: Duration = Duration::from_millis(2_000);

#[derive(Clone, Debug)]
pub struct CaptureResult {
    pub image: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// A validated one-shot frame plus the foreground-window identity that was checked
/// immediately before and after capture. Window metadata stays inside the Host.
#[derive(Clone, Debug)]
pub struct CaptureFrame {
    pub image: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub window: Option<WindowInfo>,
    /// Unique Vision frame identity shared by every consumer of this capture.
    pub observation_id: String,
    /// Monotonic capture timestamp in milliseconds since the capture worker started.
    pub captured_at_ms: u64,
    /// Display device selected for this observation (empty only for legacy adapters).
    pub monitor_id: String,
    /// Reversible mapping from absolute physical screen coordinates to this exact frame.
    pub transform: Option<FrameTransform>,
}

impl CaptureFrame {
    fn into_result(self) -> CaptureResult {
        CaptureResult { image: self.image, width: self.width, height: self.height }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureError {
    Unavailable,
    Busy,
    Timeout,
    PrivacyDenied,
    MonitorMismatch,
    ForegroundWindowBlocked,
    OtherWindowBlocked,
    ForegroundChanged,
    WindowIdentityUnavailable,
    CaptureFailed,
    InvalidFrame,
    FrameBudget,
}

impl CaptureError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "vision.capture_unavailable",
            Self::Busy => "vision.capture_busy",
            Self::Timeout => "vision.capture_timeout",
            Self::PrivacyDenied => "vision.privacy_denied",
            Self::MonitorMismatch => "vision.capture_monitor_mismatch",
            Self::ForegroundWindowBlocked => "vision.foreground_window_blocked",
            Self::OtherWindowBlocked => "vision.other_window_blocked",
            Self::ForegroundChanged => "vision.capture_focus_changed",
            Self::WindowIdentityUnavailable => "vision.window_identity_unavailable",
            Self::CaptureFailed => "vision.capture_failed",
            Self::InvalidFrame => "vision.invalid_frame",
            Self::FrameBudget => "vision.frame_budget_exhausted",
        }
    }

    pub fn safe_message(self) -> &'static str {
        match self {
            Self::Unavailable => "Screen capture is unavailable on this platform.",
            Self::Busy => "A screen capture is already in progress.",
            Self::Timeout => "Screen capture did not finish in time.",
            Self::PrivacyDenied => "Screen capture was denied by the privacy policy.",
            Self::MonitorMismatch => "The selected monitor does not match the foreground window's monitor.",
            Self::ForegroundWindowBlocked => "The foreground window is blocked by the privacy policy.",
            Self::OtherWindowBlocked => "A protected window is present on this monitor. Close or minimize it before a full-screen screenshot.",
            Self::ForegroundChanged => "The foreground window changed during capture. Try the screenshot again.",
            Self::WindowIdentityUnavailable => "The foreground window could not be identified safely.",
            Self::CaptureFailed => "The approved foreground window could not be captured.",
            Self::InvalidFrame => "The captured frame is invalid or exceeds the size limit.",
            Self::FrameBudget => "Screen capture rate limit reached; wait before capturing another frame.",
        }
    }
}

fn capture_and_route(
    orchestrator: &mut Orchestrator,
    request: &CaptureRequest,
    adapter: &dyn CaptureAdapter,
    stopped: &AtomicBool,
    clock: &std::time::Instant,
) -> Result<CaptureFrame, CaptureError> {
    let result = telemetry::measure_result("vision", "capture", None, Vec::new(), || {
        capture_and_route_inner(orchestrator, request, adapter, stopped, clock)
    });
    if let Err(error) = result.as_ref() {
        // The duration event above intentionally stays generic. Record only the stable
        // error code and safe message so capture failures are diagnosable without frames
        // or foreground-window content entering telemetry.
        telemetry::record(kira_core::telemetry::RuntimeEvent {
            component: "vision".to_owned(),
            operation: "capture_failure".to_owned(),
            status: "error".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: vec![
                ("error_code".to_owned(), error.code().to_owned()),
                ("reason".to_owned(), error.safe_message().to_owned()),
            ],
        });
    }
    result
}

fn capture_and_route_inner(
    orchestrator: &mut Orchestrator,
    request: &CaptureRequest,
    adapter: &dyn CaptureAdapter,
    stopped: &AtomicBool,
    clock: &std::time::Instant,
) -> Result<CaptureFrame, CaptureError> {
    orchestrator.set_budget(Budget {
        per_minute: request.max_frames_per_minute,
        min_interval: request.min_interval,
    });
    let captured_at = clock.elapsed();
    let context = orchestrator.context(&request.session_id, captured_at);
    match orchestrator.decide(&context, false, true, captured_at) {
        Route::Analysis => {
            if stopped.load(Ordering::Acquire) {
                orchestrator.abandon(&context.frame_id);
                return Err(CaptureError::Unavailable);
            }
            let mut frame = match adapter.capture_frame(
                &request.profile,
                &request.monitor_id,
                &request.allowlist,
                &request.blocklist,
            ) {
                Ok(frame) => frame,
                Err(error) => {
                    orchestrator.abandon(&context.frame_id);
                    return Err(error);
                }
            };
            if stopped.load(Ordering::Acquire) {
                orchestrator.abandon(&context.frame_id);
                return Err(CaptureError::Unavailable);
            }
            frame.observation_id = context.frame_id.clone();
            frame.captured_at_ms = clock.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
            if frame.monitor_id.is_empty() {
                frame.monitor_id = request.monitor_id.clone();
            }
            if !orchestrator.is_fresh(&context, clock.elapsed()) {
                orchestrator.abandon(&context.frame_id);
                return Err(CaptureError::Timeout);
            }
            let width = frame.width;
            let height = frame.height;
            let window = frame.window;
            let transform = frame.transform;
            if !orchestrator.enqueue(FrameJob {
                context: context.clone(),
                payload: frame.image,
            }) {
                orchestrator.abandon(&context.frame_id);
                return Err(CaptureError::Busy);
            }
            let job = match orchestrator.take() {
                Some(job) => job,
                None => {
                    orchestrator.abandon(&context.frame_id);
                    return Err(CaptureError::Busy);
                }
            };
            orchestrator.finish(&job.context.frame_id);
            Ok(CaptureFrame {
                image: job.payload,
                width,
                height,
                window,
                observation_id: frame.observation_id,
                captured_at_ms: frame.captured_at_ms,
                monitor_id: frame.monitor_id,
                transform,
            })
        }
        Route::Drop("frame_budget_exhausted") => Err(CaptureError::FrameBudget),
        Route::Drop("stale_frame") => Err(CaptureError::Timeout),
        Route::Drop(_) | Route::Live => Err(CaptureError::Busy),
    }
}

pub trait CaptureAdapter: Send + Sync + 'static {
    fn available(&self) -> bool;
    fn capture(
        &self,
        profile: &str,
        monitor_id: &str,
        allowlist: &[String],
        blocklist: &[String],
    ) -> Result<CaptureResult, CaptureError>;

    /// Capture with trusted foreground identity when the platform adapter can provide it.
    /// Test and alternate adapters remain source-compatible and fail closed for live Vision.
    fn capture_frame(
        &self,
        profile: &str,
        monitor_id: &str,
        allowlist: &[String],
        blocklist: &[String],
    ) -> Result<CaptureFrame, CaptureError> {
        self.capture(profile, monitor_id, allowlist, blocklist).map(|frame| CaptureFrame {
            image: frame.image,
            width: frame.width,
            height: frame.height,
            window: None,
            observation_id: String::new(),
            captured_at_ms: 0,
            monitor_id: String::new(),
            transform: None,
        })
    }
}

struct WindowsCaptureAdapter;

impl CaptureAdapter for WindowsCaptureAdapter {
    fn available(&self) -> bool {
        cfg!(windows)
    }

    fn capture(
        &self,
        profile: &str,
        monitor_id: &str,
        allowlist: &[String],
        blocklist: &[String],
    ) -> Result<CaptureResult, CaptureError> {
        #[cfg(windows)]
        {
            capture_approved_foreground_window(profile, monitor_id, allowlist, blocklist)
                .map(CaptureFrame::into_result)
        }
        #[cfg(not(windows))]
        {
            let _ = (profile, monitor_id, allowlist, blocklist);
            Err(CaptureError::Unavailable)
        }
    }

    fn capture_frame(
        &self,
        profile: &str,
        monitor_id: &str,
        allowlist: &[String],
        blocklist: &[String],
    ) -> Result<CaptureFrame, CaptureError> {
        #[cfg(windows)]
        {
            capture_approved_foreground_window(profile, monitor_id, allowlist, blocklist)
        }
        #[cfg(not(windows))]
        {
            let _ = (profile, monitor_id, allowlist, blocklist);
            Err(CaptureError::Unavailable)
        }
    }
}

struct CaptureRequest {
    session_id: String,
    profile: String,
    monitor_id: String,
    allowlist: Vec<String>,
    blocklist: Vec<String>,
    max_frames_per_minute: usize,
    min_interval: Duration,
    response: SyncSender<Result<CaptureFrame, CaptureError>>,
}

enum CaptureMessage {
    Request(CaptureRequest),
    Shutdown,
}

struct SharedCapture {
    sender: Mutex<Option<SyncSender<CaptureMessage>>>,
    available: AtomicBool,
    stopped: AtomicBool,
}

#[derive(Clone)]
pub struct CaptureHandle {
    shared: Arc<SharedCapture>,
}

impl CaptureHandle {
    pub fn available(&self) -> bool {
        self.shared.available.load(Ordering::Acquire)
            && !self.shared.stopped.load(Ordering::Acquire)
    }

    pub fn capture(
        &self,
        session_id: impl Into<String>,
        profile: impl Into<String>,
        monitor_id: impl Into<String>,
        allowlist: Vec<String>,
        blocklist: Vec<String>,
        max_frames_per_minute: usize,
        min_interval: Duration,
    ) -> Result<CaptureResult, CaptureError> {
        self.capture_frame(
            session_id, profile, monitor_id, allowlist, blocklist,
            max_frames_per_minute, min_interval,
        ).map(CaptureFrame::into_result)
    }

    pub fn capture_frame(
        &self,
        session_id: impl Into<String>,
        profile: impl Into<String>,
        monitor_id: impl Into<String>,
        allowlist: Vec<String>,
        blocklist: Vec<String>,
        max_frames_per_minute: usize,
        min_interval: Duration,
    ) -> Result<CaptureFrame, CaptureError> {
        if !self.available() {
            return Err(CaptureError::Unavailable);
        }
        let sender = self.shared.sender.lock()
            .map_err(|_| CaptureError::Unavailable)?
            .clone()
            .ok_or(CaptureError::Unavailable)?;
        let (response_tx, response_rx) = sync_channel(1);
        let request = CaptureRequest {
            session_id: session_id.into(),
            profile: profile.into(),
            monitor_id: monitor_id.into(),
            allowlist,
            blocklist,
            max_frames_per_minute: max_frames_per_minute.min(120),
            min_interval: min_interval.min(Duration::from_secs(60)),
            response: response_tx,
        };
        match sender.try_send(CaptureMessage::Request(request)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => return Err(CaptureError::Busy),
            Err(TrySendError::Disconnected(_)) => return Err(CaptureError::Unavailable),
        }
        response_rx.recv_timeout(CAPTURE_TIMEOUT).map_err(|error| match error {
            std::sync::mpsc::RecvTimeoutError::Timeout => CaptureError::Timeout,
            std::sync::mpsc::RecvTimeoutError::Disconnected => CaptureError::Unavailable,
        })?
    }
}

struct CaptureWorkerExitGuard {
    evidence: Option<CrashEvidenceHandle>,
    exit_code: Option<i32>,
}

impl CaptureWorkerExitGuard {
    fn new(evidence: Option<CrashEvidenceHandle>) -> Self {
        Self { evidence, exit_code: None }
    }

    fn mark_failed(&mut self) {
        self.exit_code = Some(1);
    }
}

impl Drop for CaptureWorkerExitGuard {
    fn drop(&mut self) {
        if let Some(exit_code) = kira_app::crash_evidence::abnormal_worker_exit(std::thread::panicking(), self.exit_code) {
            if let Some(evidence) = &self.evidence {
                let _ = evidence.try_record_worker_exit("screen_capture_worker", Some(exit_code));
            }
        }
    }
}

pub struct CaptureWorkerService {
    shared: Arc<SharedCapture>,
    adapter: Arc<dyn CaptureAdapter>,
    worker: Option<JoinHandle<()>>,
    worker_done: Option<Receiver<()>>,
    /// Per-worker stop flag. Unlike `shared.stopped` it is never reset by a later
    /// `start()`, so a detached worker from a timed-out stop cannot observe a restart as
    /// "running" and keep processing after shutdown.
    worker_stopped: Option<Arc<AtomicBool>>,
    crash_evidence: Option<CrashEvidenceHandle>,
}

impl CaptureWorkerService {
    pub fn new() -> Self {
        Self::with_adapter(Arc::new(WindowsCaptureAdapter))
    }

    pub fn with_adapter(adapter: Arc<dyn CaptureAdapter>) -> Self {
        Self {
            shared: Arc::new(SharedCapture {
                sender: Mutex::new(None),
                available: AtomicBool::new(false),
                stopped: AtomicBool::new(false),
            }),
            adapter,
            worker: None,
            worker_done: None,
            worker_stopped: None,
            crash_evidence: None,
        }
    }

    pub fn with_crash_evidence(mut self, evidence: CrashEvidenceHandle) -> Self {
        self.crash_evidence = Some(evidence);
        self
    }

    pub fn handle(&self) -> CaptureHandle {
        CaptureHandle { shared: Arc::clone(&self.shared) }
    }

    fn stop_worker(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        self.shared.available.store(false, Ordering::Release);
        if let Some(stopped) = self.worker_stopped.take() {
            stopped.store(true, Ordering::Release);
        }
        let sender = match self.shared.sender.lock() {
            Ok(mut sender) => sender.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        if let Some(sender) = sender {
            let _ = sender.try_send(CaptureMessage::Shutdown);
        }
        if let Some(worker) = self.worker.take() {
            let finished = self.worker_done.take()
                .is_some_and(|done| done.recv_timeout(WORKER_STOP_TIMEOUT).is_ok());
            if finished {
                let _ = worker.join();
            } else {
                // Native GDI calls cannot be safely force-cancelled. The worker still owns a
                // per-worker stop flag that only this shutdown sets, so as soon as the OS call
                // returns it answers `Unavailable` and exits without accepting another request;
                // a later `start()` creates a fresh worker/flag and cannot revive this thread.
                drop(worker);
            }
        }
    }
}

impl Default for CaptureWorkerService {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for CaptureWorkerService {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

impl Service for CaptureWorkerService {
    fn name(&self) -> &'static str {
        "screen_capture_worker"
    }

    fn recover(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        if self.worker.is_some() {
            return Ok(());
        }
        if !self.adapter.available() {
            self.shared.available.store(false, Ordering::Release);
            return Ok(());
        }
        self.shared.stopped.store(false, Ordering::Release);
        let (sender, receiver) = sync_channel::<CaptureMessage>(1);
        let adapter = Arc::clone(&self.adapter);
        let shared = Arc::clone(&self.shared);
        let worker_stopped = Arc::new(AtomicBool::new(false));
        let worker_stopped_in = Arc::clone(&worker_stopped);
        let crash_evidence = self.crash_evidence.clone();
        let (done_tx, done_rx) = sync_channel(1);
        let worker = thread::Builder::new()
            .name("kira-screen-capture".to_owned())
            .spawn(move || {
                let mut exit_guard = CaptureWorkerExitGuard::new(crash_evidence);
                let worker_shared = Arc::clone(&shared);
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    let mut orchestrator = Orchestrator::new(
                        1,
                        Duration::from_secs(4),
                        Budget { per_minute: 10, min_interval: Duration::from_secs(1) },
                    );
                    let clock = std::time::Instant::now();
                    let mut adapter_panicked = false;
                    loop {
                        if worker_stopped_in.load(Ordering::Acquire) {
                            break;
                        }
                        match receiver.recv_timeout(Duration::from_millis(100)) {
                            Ok(CaptureMessage::Shutdown) => break,
                            Ok(CaptureMessage::Request(request)) => {
                                let result = if worker_stopped_in.load(Ordering::Acquire) {
                                    Err(CaptureError::Unavailable)
                                } else {
                                    let mut consent = Consent::default();
                                    const SESSION: &str = "explicit-one-shot-snapshot";
                                    consent.grant(SESSION, Purpose::Snapshot);
                                    let captured = if consent.has(SESSION, Purpose::Snapshot) {
                                        // Publish "unavailable" before the caller is unblocked: a panic in the
                                        // native adapter must never leave a window where availability is true.
                                        match catch_unwind(AssertUnwindSafe(|| {
                                            capture_and_route(&mut orchestrator, &request, adapter.as_ref(), &worker_stopped_in, &clock)
                                        })) {
                                            Ok(routed) => routed,
                                            Err(_) => {
                                                worker_shared.available.store(false, Ordering::Release);
                                                worker_shared.stopped.store(true, Ordering::Release);
                                                adapter_panicked = true;
                                                Err(CaptureError::Unavailable)
                                            }
                                        }
                                    } else {
                                        Err(CaptureError::PrivacyDenied)
                                    };
                                    consent.revoke_all(SESSION);
                                    captured
                                };
                                let _ = request.response.send(result);
                                if adapter_panicked {
                                    break;
                                }
                            }
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    adapter_panicked
                }));
                if outcome.is_err() || matches!(outcome, Ok(true)) {
                    exit_guard.mark_failed();
                    worker_shared.available.store(false, Ordering::Release);
                    worker_shared.stopped.store(true, Ordering::Release);
                }
                let _ = done_tx.send(());
            })
            .map_err(|_| "screen capture worker could not start".to_owned())?;
        match self.shared.sender.lock() {
            Ok(mut slot) => *slot = Some(sender),
            Err(_) => {
                worker_stopped.store(true, Ordering::Release);
                self.shared.stopped.store(true, Ordering::Release);
                return Err("screen capture sender lock is poisoned".to_owned());
            }
        }
        self.shared.available.store(true, Ordering::Release);
        self.worker = Some(worker);
        self.worker_done = Some(done_rx);
        self.worker_stopped = Some(worker_stopped);
        Ok(())
    }

    fn stop(&mut self) {
        self.stop_worker();
    }
}

/// Prefix on the requested monitor id that asks for the front window only. Without it the whole
/// monitor is captured.
pub const WINDOW_ONLY_PREFIX: &str = "window:";

#[cfg(windows)]
fn capture_approved_foreground_window(
    profile: &str,
    monitor_id: &str,
    allowlist: &[String],
    blocklist: &[String],
) -> Result<CaptureFrame, CaptureError> {
    let (window_only, monitor_id) = match monitor_id.strip_prefix(WINDOW_ONLY_PREFIX) {
        Some(rest) => (true, rest),
        None => (false, monitor_id),
    };
    let (mut window, hwnd) = foreground_window_info()?;
    let actual_monitor = monitor_device_name(hwnd)?;
    if !monitor_id.trim().is_empty() {
        let normalize = |value: &str| {
            value.trim().trim_start_matches(r"\\.\").to_ascii_lowercase()
        };
        if normalize(&actual_monitor) != normalize(monitor_id) {
            return Err(CaptureError::MonitorMismatch);
        }
    }
    let mut extra_block = Vec::new();
    for entry in blocklist {
        let Some((kind, value)) = entry.split_once(':') else { continue; };
        let kind = match kind {
            "exe" => RuleKind::Exe,
            "title" => RuleKind::Title,
            "path" => RuleKind::Path,
            _ => continue,
        };
        extra_block.push((kind, value.to_owned()));
    }
    let mut policy = WindowPolicy::new(&extra_block);
    for entry in allowlist {
        let Some((kind, value)) = entry.split_once(':') else { continue; };
        let kind = match kind {
            "exe" => RuleKind::Exe,
            "title" => RuleKind::Title,
            "path" => RuleKind::Path,
            _ => continue,
        };
        let _ = policy.allow(kind, value);
    }
    match policy.evaluate(Some(&window)) {
        Verdict::Allowed | Verdict::AllowedByException => {}
        Verdict::Denied(_) => return Err(CaptureError::ForegroundWindowBlocked),
    }
    if !window_only {
        // the whole monitor shows other windows too, so none of them may be a blocked one
        if other_windows_on_monitor(hwnd)
            .iter()
            .any(|other| matches!(policy.evaluate(Some(other)), Verdict::Denied(_)))
        {
            return Err(CaptureError::OtherWindowBlocked);
        }
        window.rect = Some(monitor_rect(hwnd)?);
    }
    let rect = window.rect.ok_or(CaptureError::WindowIdentityUnavailable)?;
    let captured = capture_window_rect(rect, profile)?;
    // Abort if focus changed while the frame was being copied from the desktop DC.
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: `GetForegroundWindow` takes no arguments and returns either null or a valid
    // window handle for comparison; no pointer is dereferenced here.
    if unsafe { GetForegroundWindow() } != hwnd {
        return Err(CaptureError::ForegroundChanged);
    }
    Ok(CaptureFrame {
        image: captured.image,
        width: captured.width,
        height: captured.height,
        transform: window.rect.and_then(|(left, top, right, bottom)| {
            FrameTransform::new(ScreenRect { left, top, right, bottom }, captured.width, captured.height)
        }),
        window: Some(window),
        observation_id: String::new(),
        captured_at_ms: 0,
        monitor_id: actual_monitor,
    })
}

#[cfg(windows)]
fn foreground_window_info() -> Result<(WindowInfo, windows_sys::Win32::Foundation::HWND), CaptureError> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindowVisible};

    // SAFETY: the handle is checked before use.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() || unsafe { IsWindowVisible(hwnd) } == 0 {
        return Err(CaptureError::WindowIdentityUnavailable);
    }
    Ok((window_info(hwnd)?, hwnd))
}

#[cfg(windows)]
fn window_info(hwnd: windows_sys::Win32::Foundation::HWND) -> Result<WindowInfo, CaptureError> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    };

    // SAFETY: all buffers (`rect`, UTF-16 title/path vectors) are valid for the duration of
    // the calls, the foreground/process HANDLEs are checked before use, and `CloseHandle` is
    // called only on the process handle returned by `OpenProcess`.
    unsafe {
        let mut rect = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return Err(CaptureError::WindowIdentityUnavailable);
        }
        let width = rect.right.saturating_sub(rect.left);
        let height = rect.bottom.saturating_sub(rect.top);
        if width <= 0 || height <= 0 || width > 8192 || height > 8192 {
            return Err(CaptureError::WindowIdentityUnavailable);
        }
        let mut pid = 0u32;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == 0 {
            return Err(CaptureError::WindowIdentityUnavailable);
        }
        let mut title_buffer = vec![0u16; 1024];
        let title_len = GetWindowTextW(hwnd, title_buffer.as_mut_ptr(), title_buffer.len() as i32);
        let title = String::from_utf16_lossy(&title_buffer[..title_len.max(0) as usize]);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err(CaptureError::WindowIdentityUnavailable);
        }
        let mut path_buffer = vec![0u16; 32768];
        let mut path_len = path_buffer.len() as u32;
        let path_ok = QueryFullProcessImageNameW(
            process,
            0,
            path_buffer.as_mut_ptr(),
            &mut path_len,
        ) != 0;
        let _ = CloseHandle(process);
        if !path_ok || path_len == 0 {
            return Err(CaptureError::WindowIdentityUnavailable);
        }
        let path = String::from_utf16_lossy(&path_buffer[..path_len as usize]);
        Ok(WindowInfo {
            hwnd: hwnd as usize as u64,
            pid,
            rect: Some((rect.left, rect.top, rect.right, rect.bottom)),
            exe: path.clone(),
            title,
            path,
        })
    }
}

#[cfg(windows)]
fn monitor_rect(
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> Result<(i32, i32, i32, i32), CaptureError> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    // SAFETY: `info` is a correctly sized, writable MONITORINFO for the duration of the call.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err(CaptureError::CaptureFailed);
        }
        let r = info.rcMonitor;
        Ok((r.left, r.top, r.right, r.bottom))
    }
}

/// Visible, titled, non-minimized top-level windows on the same monitor as `front`.
#[cfg(windows)]
fn other_windows_on_monitor(front: windows_sys::Win32::Foundation::HWND) -> Vec<WindowInfo> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, IsIconic, IsWindowVisible};

    unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> i32 {
        // SAFETY: `out` is the address of the Vec that outlives the synchronous EnumWindows call.
        let out = unsafe { &mut *(out as *mut Vec<HWND>) };
        out.push(hwnd);
        1
    }

    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only runs during this call and receives the Vec's address.
    unsafe { EnumWindows(Some(collect), &mut handles as *mut Vec<HWND> as LPARAM) };
    // SAFETY: read-only queries; a window that vanished simply fails them.
    let monitor = unsafe { MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY) };
    handles
        .into_iter()
        .filter(|&hwnd| unsafe {
            hwnd != front
                && IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
                && !is_cloaked(hwnd)
                && MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) == monitor
        })
        .filter_map(|hwnd| window_info(hwnd).ok())
        .filter(|window| !window.title.is_empty())
        .collect()
}

/// Windows keeps suspended Store apps (Settings, for one) and other virtual desktops' windows
/// "visible" but cloaked: they are not on screen, so they cannot leak into a screenshot.
#[cfg(windows)]
fn is_cloaked(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` is a valid u32 buffer of the size passed; a failed query leaves it 0.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    result == 0 && cloaked != 0
}

#[cfg(windows)]
fn monitor_device_name(
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> Result<String, CaptureError> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITORINFOEXW,
        MONITOR_DEFAULTTONEAREST,
    };
    // SAFETY: `hwnd` is a live window handle; `info` is initialized with the required
    // `cbSize` and valid for writes by `GetMonitorInfoW`, whose result is checked before reading.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return Err(CaptureError::CaptureFailed);
        }
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, (&mut info as *mut MONITORINFOEXW).cast::<MONITORINFO>()) == 0 {
            return Err(CaptureError::CaptureFailed);
        }
        let length = info.szDevice.iter().position(|value| *value == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..length]);
        if name.is_empty() { Err(CaptureError::CaptureFailed) } else { Ok(name) }
    }
}

fn append_png_chunk(
    output: &mut Vec<u8>,
    kind: &[u8; 4],
    data: &[u8],
) -> Result<(), CaptureError> {
    let length = u32::try_from(data.len()).map_err(|_| CaptureError::InvalidFrame)?;
    output.extend_from_slice(&length.to_be_bytes());
    output.extend_from_slice(kind);
    output.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(kind);
    crc_data.extend_from_slice(data);
    output.extend_from_slice(&crc32fast::hash(&crc_data).to_be_bytes());
    Ok(())
}

fn encode_png_bgra(
    source_width: u32,
    source_height: u32,
    bgra: &[u8],
    max_width: u32,
    max_height: u32,
) -> Result<CaptureResult, CaptureError> {
    if source_width == 0 || source_height == 0 || max_width == 0 || max_height == 0 {
        return Err(CaptureError::InvalidFrame);
    }
    let expected = (source_width as usize)
        .checked_mul(source_height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(CaptureError::InvalidFrame)?;
    if bgra.len() != expected {
        return Err(CaptureError::InvalidFrame);
    }
    let scale = (max_width as f64 / source_width as f64)
        .min(max_height as f64 / source_height as f64)
        .min(1.0);
    let width = ((source_width as f64 * scale).round() as u32).max(1);
    let height = ((source_height as f64 * scale).round() as u32).max(1);
    let mut compressor = ZlibEncoder::new(Vec::new(), Compression::fast());
    let mut row = Vec::with_capacity(1 + width as usize * 3);
    for y in 0..height {
        row.clear();
        row.push(0); // PNG filter: None
        let source_y = ((y as f64 + 0.5) * source_height as f64 / height as f64 - 0.5)
            .clamp(0.0, source_height.saturating_sub(1) as f64);
        let y0 = source_y.floor() as usize;
        let y1 = (y0 + 1).min(source_height as usize - 1);
        let fy = source_y - y0 as f64;
        for x in 0..width {
            let source_x = ((x as f64 + 0.5) * source_width as f64 / width as f64 - 0.5)
                .clamp(0.0, source_width.saturating_sub(1) as f64);
            let x0 = source_x.floor() as usize;
            let x1 = (x0 + 1).min(source_width as usize - 1);
            let fx = source_x - x0 as f64;
            for channel in [2usize, 1, 0] { // BGRA source -> RGB output
                let sample = |sx: usize, sy: usize| -> f64 {
                    bgra[(sy * source_width as usize + sx) * 4 + channel] as f64
                };
                let top = sample(x0, y0) * (1.0 - fx) + sample(x1, y0) * fx;
                let bottom = sample(x0, y1) * (1.0 - fx) + sample(x1, y1) * fx;
                row.push((top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8);
            }
        }
        compressor.write_all(&row).map_err(|_| CaptureError::CaptureFailed)?;
    }
    let compressed = compressor.finish().map_err(|_| CaptureError::CaptureFailed)?;
    let mut png = Vec::with_capacity(57 + compressed.len());
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB, standard compression/filter, no interlace
    append_png_chunk(&mut png, b"IHDR", &header)?;
    append_png_chunk(&mut png, b"IDAT", &compressed)?;
    append_png_chunk(&mut png, b"IEND", &[])?;
    if png.is_empty() || png.len() > MAX_PAYLOAD_BYTES {
        return Err(CaptureError::InvalidFrame);
    }
    Ok(CaptureResult { image: png, width, height })
}

#[cfg(windows)]
fn capture_window_rect(
    rect: (i32, i32, i32, i32),
    profile: &str,
) -> Result<CaptureResult, CaptureError> {
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits,
        GetDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, RGBQUAD, SRCCOPY,
    };

    let (left, top, right, bottom) = rect;
    let width = right.saturating_sub(left);
    let height = bottom.saturating_sub(top);
    if width <= 0 || height <= 0 || width > 8192 || height > 8192 {
        return Err(CaptureError::InvalidFrame);
    }
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .filter(|pixels| *pixels <= MAX_CAPTURE_PIXELS)
        .ok_or(CaptureError::InvalidFrame)?;
    let byte_len = pixel_count.checked_mul(4).ok_or(CaptureError::InvalidFrame)?;
    // SAFETY: all GDI objects (screen DC, memory DC, bitmap) are checked for null before
    // use, `pixels` has exactly `width * height * 4` initialized bytes for `GetDIBits`, the
    // selected bitmap is restored before deletion, and every owned GDI handle is released on
    // every success/error path.
    unsafe {
        let screen_dc = GetDC(std::ptr::null_mut());
        if screen_dc.is_null() {
            return Err(CaptureError::CaptureFailed);
        }
        let memory_dc = CreateCompatibleDC(screen_dc);
        if memory_dc.is_null() {
            let _ = windows_sys::Win32::Graphics::Gdi::ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err(CaptureError::CaptureFailed);
        }
        let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
        if bitmap.is_null() {
            let _ = DeleteDC(memory_dc);
            let _ = windows_sys::Win32::Graphics::Gdi::ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err(CaptureError::CaptureFailed);
        }
        let old = SelectObject(memory_dc, bitmap);
        if old.is_null() || old as isize == -1 {
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(memory_dc);
            let _ = windows_sys::Win32::Graphics::Gdi::ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err(CaptureError::CaptureFailed);
        }
        let copied = BitBlt(memory_dc, 0, 0, width, height, screen_dc, left, top, SRCCOPY) != 0;
        let _ = SelectObject(memory_dc, old);
        if !copied {
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(memory_dc);
            let _ = windows_sys::Win32::Graphics::Gdi::ReleaseDC(std::ptr::null_mut(), screen_dc);
            return Err(CaptureError::CaptureFailed);
        }
        let mut pixels = vec![0u8; byte_len];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: byte_len as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        let lines = GetDIBits(
            screen_dc,
            bitmap,
            0,
            height as u32,
            pixels.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(memory_dc);
        let _ = windows_sys::Win32::Graphics::Gdi::ReleaseDC(std::ptr::null_mut(), screen_dc);
        if lines != height {
            return Err(CaptureError::CaptureFailed);
        }
        let policy = policy_for(profile);
        encode_png_bgra(
            width as u32,
            height as u32,
            &pixels,
            policy.max_width,
            policy.max_height,
        )
    }
}

#[cfg(not(windows))]
fn capture_approved_foreground_window(
    _profile: &str,
    _monitor_id: &str,
    _allowlist: &[String],
    _blocklist: &[String],
) -> Result<CaptureFrame, CaptureError> {
    Err(CaptureError::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct FakeCaptureAdapter {
        calls: AtomicUsize,
    }

    impl CaptureAdapter for FakeCaptureAdapter {
        fn available(&self) -> bool { true }
        fn capture(&self, profile: &str, _monitor_id: &str, _allowlist: &[String], _blocklist: &[String]) -> Result<CaptureResult, CaptureError> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            // CaptureFrame timestamps have millisecond resolution from worker startup.
            // Give the fake adapter a realistic capture duration so the test does not
            // depend on whether the runner schedules this call within the first millisecond.
            std::thread::sleep(std::time::Duration::from_millis(2));
            Ok(CaptureResult {
                image: b"\x89PNG\r\n\x1a\n".to_vec(),
                width: if profile == "fast" { 960 } else { 768 },
                height: 432,
            })
        }
    }

    #[test]
    fn capture_denials_identify_the_safe_failure_class() {
        assert_eq!(
            CaptureError::MonitorMismatch.safe_message(),
            "The selected monitor does not match the foreground window's monitor."
        );
        assert_eq!(
            CaptureError::ForegroundWindowBlocked.code(),
            "vision.foreground_window_blocked"
        );
        assert!(CaptureError::OtherWindowBlocked
            .safe_message()
            .contains("protected window is present on this monitor"));
        assert!(CaptureError::ForegroundChanged
            .safe_message()
            .contains("changed during capture"));
        assert_eq!(
            CaptureError::WindowIdentityUnavailable.code(),
            "vision.window_identity_unavailable"
        );
        assert_eq!(
            CaptureError::PrivacyDenied.safe_message(),
            "Screen capture was denied by the privacy policy."
        );
    }

    #[test]
    fn png_encoder_writes_valid_rgb_scanlines_and_chunk_crc() {
        use flate2::read::ZlibDecoder;
        use std::io::Read;

        let bgra = [
            0, 0, 255, 255, // red
            0, 255, 0, 255, // green
        ];
        let result = encode_png_bgra(2, 1, &bgra, 2, 1).unwrap();
        assert_eq!(&result.image[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(result.width, 2);
        assert_eq!(result.height, 1);

        let mut offset = 8usize;
        let ihdr_len = u32::from_be_bytes(result.image[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4;
        assert_eq!(&result.image[offset..offset + 4], b"IHDR");
        let ihdr = &result.image[offset + 4..offset + 4 + ihdr_len];
        assert_eq!(u32::from_be_bytes(ihdr[0..4].try_into().unwrap()), 2);
        assert_eq!(u32::from_be_bytes(ihdr[4..8].try_into().unwrap()), 1);
        assert_eq!(ihdr[9], 2); // RGB color type
        let ihdr_crc = crc32fast::hash(&result.image[offset..offset + 4 + ihdr_len]);
        assert_eq!(
            u32::from_be_bytes(result.image[offset + 4 + ihdr_len..offset + 8 + ihdr_len].try_into().unwrap()),
            ihdr_crc
        );
        offset += 8 + ihdr_len;

        let idat_len = u32::from_be_bytes(result.image[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4;
        assert_eq!(&result.image[offset..offset + 4], b"IDAT");
        let compressed = &result.image[offset + 4..offset + 4 + idat_len];
        let mut decoder = ZlibDecoder::new(compressed);
        let mut scanlines = Vec::new();
        decoder.read_to_end(&mut scanlines).unwrap();
        assert_eq!(scanlines, vec![0, 255, 0, 0, 0, 255, 0]);
    }

    #[test]
    fn capture_requests_run_on_the_owned_worker_and_return_bounded_results() {
        let adapter = Arc::new(FakeCaptureAdapter { calls: AtomicUsize::new(0) });
        let mut service = CaptureWorkerService::with_adapter(adapter.clone());
        let handle = service.handle();
        assert!(Service::recover(&mut service).is_ok());
        assert!(Service::start(&mut service).is_ok());
        assert!(handle.available());
        // The worker clock is monotonic from worker startup; let its millisecond
        // resolution advance before asserting a non-zero timestamp on fast fakes.
        std::thread::sleep(Duration::from_millis(2));
        let result = handle.capture_frame("kira", "fast", "DISPLAY-TEST", vec![], vec![], 10, Duration::from_secs(60)).unwrap();
        assert_eq!(result.width, 960);
        assert_eq!(result.image, b"\x89PNG\r\n\x1a\n".to_vec());
        assert!(!result.observation_id.is_empty(), "every capture must carry its Vision frame identity");
        assert!(result.captured_at_ms > 0, "capture must carry a monotonic timestamp");
        assert_eq!(result.monitor_id, "DISPLAY-TEST");
        assert_eq!(adapter.calls.load(Ordering::Relaxed), 1);
        assert!(matches!(
            handle.capture("kira", "fast", "", vec![], vec![], 10, Duration::from_secs(60)),
            Err(CaptureError::FrameBudget)
        ));
        assert_eq!(adapter.calls.load(Ordering::Relaxed), 1, "budget rejection must happen before OS capture");
        Service::stop(&mut service);
        assert!(!handle.available());
    }

    #[test]
    fn capture_worker_stop_is_bounded_when_an_adapter_stalls() {
        struct BlockingAdapter {
            started: SyncSender<()>,
            release: Mutex<Receiver<()>>,
        }
        impl CaptureAdapter for BlockingAdapter {
            fn available(&self) -> bool { true }
            fn capture(&self, _profile: &str, _monitor_id: &str, _allowlist: &[String], _blocklist: &[String]) -> Result<CaptureResult, CaptureError> {
                let _ = self.started.send(());
                self.release.lock().map_err(|_| CaptureError::CaptureFailed)?
                    .recv().map_err(|_| CaptureError::CaptureFailed)?;
                Ok(CaptureResult { image: b"\x89PNG\r\n\x1a\n".to_vec(), width: 1, height: 1 })
            }
        }
        let (started_tx, started_rx) = sync_channel(1);
        let (release_tx, release_rx) = sync_channel(1);
        let adapter = Arc::new(BlockingAdapter {
            started: started_tx,
            release: Mutex::new(release_rx),
        });
        let mut service = CaptureWorkerService::with_adapter(adapter);
        let handle = service.handle();
        assert!(Service::recover(&mut service).is_ok());
        assert!(Service::start(&mut service).is_ok());
        let capture_handle = handle.clone();
        let request = thread::spawn(move || capture_handle.capture("kira", "economic", "", vec![], vec![], 10, Duration::from_secs(1)));
        assert!(started_rx.recv_timeout(Duration::from_secs(1)).is_ok());
        let began = std::time::Instant::now();
        Service::stop(&mut service);
        assert!(began.elapsed() < Duration::from_secs(3), "shutdown must remain bounded after its 2s native-worker grace");
        // Restart before the stalled old worker returns: the old worker's own stop flag must
        // remain set, so its in-flight capture fails Unavailable instead of being mistaken for
        // an active worker of the new generation.
        assert!(Service::start(&mut service).is_ok());
        let _ = release_tx.send(());
        let outcome = request.join().expect("capture caller thread");
        assert!(
            matches!(outcome, Err(CaptureError::Unavailable)),
            "a worker detached from a timed-out stop must not return a frame after restart: {outcome:?}"
        );
        Service::stop(&mut service);
        assert!(!handle.available());
    }
}


#[cfg(test)]
mod panic_supervision_tests {
    use super::*;
    use std::sync::Arc;

    struct PanicAdapter {
        entered: std::sync::mpsc::SyncSender<()>,
    }

    impl CaptureAdapter for PanicAdapter {
        fn available(&self) -> bool { true }

        fn capture(
            &self,
            _profile: &str,
            _monitor_id: &str,
            _allowlist: &[String],
            _blocklist: &[String],
        ) -> Result<CaptureResult, CaptureError> {
            let _ = self.entered.send(());
            panic!("simulated native capture panic");
        }
    }

    #[test]
    fn capture_worker_panic_marks_service_unavailable_and_unblocks_callers() {
        let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(1);
        let mut service = CaptureWorkerService::with_adapter(Arc::new(PanicAdapter {
            entered: entered_tx,
        }));
        Service::start(&mut service).expect("capture worker starts");
        let observer = service.handle();
        let request_handle = service.handle();
        let request = std::thread::spawn(move || {
            request_handle.capture(
                "session-1",
                "story",
                "",
                Vec::new(),
                Vec::new(),
                10,
                Duration::from_secs(5),
            )
        });

        entered_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("worker entered the native capture adapter");
        let result = request.join().expect("capture caller thread");
        assert!(matches!(result, Err(CaptureError::Unavailable)));
        assert!(!observer.available(), "a panicked worker must not advertise availability");
        Service::stop(&mut service);
    }
}
