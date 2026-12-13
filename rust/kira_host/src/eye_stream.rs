//! Continuous Eye streaming on top of the one capture owner.
//!
//! The stream never touches the OS itself: every frame goes through `CaptureHandle::capture`, so the
//! privacy policy, per-character budget, freshness window and bounded worker all still apply. Only the
//! newest frame is kept (a one-slot mailbox), so a slow consumer can never build a backlog. `stop` is
//! instant for callers and the thread exits within one tick.
use crate::capture::{CaptureError, CaptureHandle, CaptureResult};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(20);
const MAX_BACKOFF: Duration = Duration::from_secs(8);
/// Privacy or consent refusals end the stream: retrying a refusal would only probe the policy.
const MAX_CONSECUTIVE_FAULTS: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamState {
    Running,
    Stopped,
    /// Ended by a privacy refusal or repeated capture faults; carries the stable error code.
    Ended(&'static str),
}

pub struct StreamConfig {
    pub session_id: String,
    pub profile: String,
    pub monitor_id: String,
    pub allowlist: Vec<String>,
    pub blocklist: Vec<String>,
    pub max_frames_per_minute: usize,
    pub interval: Duration,
}

struct Shared {
    stop: AtomicBool,
    latest: Mutex<Option<CaptureResult>>,
    state: Mutex<StreamState>,
}

pub struct EyeStream {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl EyeStream {
    pub fn start(capture: CaptureHandle, config: StreamConfig) -> Result<Self, CaptureError> {
        if !capture.available() {
            return Err(CaptureError::Unavailable);
        }
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            latest: Mutex::new(None),
            state: Mutex::new(StreamState::Running),
        });
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("kira-eye-stream".to_owned())
            .spawn(move || run(capture, config, worker_shared))
            .map_err(|_| CaptureError::Unavailable)?;
        Ok(Self { shared, worker: Some(worker) })
    }

    /// Takes the newest frame, if any. Each frame is delivered at most once.
    pub fn take_frame(&self) -> Option<CaptureResult> {
        lock(&self.shared.latest).take()
    }

    pub fn state(&self) -> StreamState {
        lock(&self.shared.state).clone()
    }

    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let mut state = lock(&self.shared.state);
        if *state == StreamState::Running {
            *state = StreamState::Stopped;
        }
        lock(&self.shared.latest).take();
    }
}

impl Drop for EyeStream {
    fn drop(&mut self) {
        self.stop();
    }
}

fn sleep_unless_stopped(shared: &Shared, total: Duration) {
    let until = Instant::now() + total;
    while !shared.stop.load(Ordering::Acquire) && Instant::now() < until {
        thread::sleep(TICK.min(until.saturating_duration_since(Instant::now())));
    }
}

fn run(capture: CaptureHandle, config: StreamConfig, shared: Arc<Shared>) {
    let interval = config.interval.max(Duration::from_millis(250));
    let mut faults = 0u32;
    let mut backoff = interval;
    while !shared.stop.load(Ordering::Acquire) {
        let result = capture.capture(
            config.session_id.clone(),
            config.profile.clone(),
            config.monitor_id.clone(),
            config.allowlist.clone(),
            config.blocklist.clone(),
            config.max_frames_per_minute,
            interval,
        );
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        match result {
            Ok(frame) => {
                faults = 0;
                backoff = interval;
                *lock(&shared.latest) = Some(frame);
                sleep_unless_stopped(&shared, interval);
            }
            // The budget or a busy worker only means "too soon": wait and try again.
            Err(CaptureError::FrameBudget | CaptureError::Busy) => sleep_unless_stopped(&shared, interval),
            Err(CaptureError::Unavailable) => return end(&shared, CaptureError::Unavailable.code()),
            Err(error) => {
                faults += 1;
                if faults >= MAX_CONSECUTIVE_FAULTS || error == CaptureError::PrivacyDenied {
                    return end(&shared, error.code());
                }
                sleep_unless_stopped(&shared, backoff);
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
        }
    }
}

fn end(shared: &Shared, code: &'static str) {
    *lock(&shared.state) = StreamState::Ended(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{CaptureAdapter, CaptureWorkerService};
    use kira_app::Service;
    use std::sync::atomic::AtomicUsize;

    struct Adapter {
        calls: AtomicUsize,
        deny: bool,
    }
    impl CaptureAdapter for Adapter {
        fn available(&self) -> bool {
            true
        }
        fn capture(&self, _p: &str, _m: &str, _a: &[String], _b: &[String]) -> Result<CaptureResult, CaptureError> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            if self.deny {
                return Err(CaptureError::PrivacyDenied);
            }
            Ok(CaptureResult { image: vec![1, 2, 3], width: 4, height: 4 })
        }
    }

    fn config(interval_ms: u64) -> StreamConfig {
        StreamConfig {
            session_id: "s".into(),
            profile: "economic".into(),
            monitor_id: String::new(),
            allowlist: vec![],
            blocklist: vec![],
            max_frames_per_minute: 120,
            interval: Duration::from_millis(interval_ms),
        }
    }

    fn started(deny: bool) -> (CaptureWorkerService, Arc<Adapter>) {
        let adapter = Arc::new(Adapter { calls: AtomicUsize::new(0), deny });
        let mut service = CaptureWorkerService::with_adapter(adapter.clone());
        assert!(Service::start(&mut service).is_ok());
        (service, adapter)
    }

    #[test]
    fn streams_latest_frame_only_and_stops_instantly() {
        let (mut service, adapter) = started(false);
        let mut stream = EyeStream::start(service.handle(), config(250)).expect("stream starts");
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut frame = None;
        while frame.is_none() && Instant::now() < deadline {
            frame = stream.take_frame();
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(frame.map(|f| f.width), Some(4));
        assert!(stream.take_frame().is_none(), "a frame is delivered once");
        stream.stop();
        assert_eq!(stream.state(), StreamState::Stopped);
        let calls = adapter.calls.load(Ordering::Relaxed);
        thread::sleep(Duration::from_millis(600));
        assert_eq!(adapter.calls.load(Ordering::Relaxed), calls, "no capture after stop");
        Service::stop(&mut service);
    }

    #[test]
    fn privacy_refusal_ends_the_stream_without_retrying() {
        let (mut service, adapter) = started(true);
        let stream = EyeStream::start(service.handle(), config(250)).expect("stream starts");
        let deadline = Instant::now() + Duration::from_secs(3);
        while stream.state() == StreamState::Running && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(stream.state(), StreamState::Ended(_)));
        assert_eq!(adapter.calls.load(Ordering::Relaxed), 1);
        Service::stop(&mut service);
    }

    #[test]
    fn refuses_to_start_when_capture_is_unavailable() {
        let (mut service, _adapter) = started(false);
        let handle = service.handle();
        Service::stop(&mut service);
        assert!(EyeStream::start(handle, config(250)).is_err());
    }
}
