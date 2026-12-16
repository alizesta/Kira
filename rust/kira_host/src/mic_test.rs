//! Host-owned microphone test / loopback. The audio stream lives on one worker thread
//! (CPAL streams are not `Send`); callers only see start/stop, levels and queued events.
use crate::model_install::VoiceTaskEvents;
use kira_ipc::envelope::IpcError;
use kira_voice_runtime::{AudioBuffer, AudioDeviceRuntime, EndpointId, SampleFormat};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use kira_app::crash_evidence::CrashEvidenceHandle;

/// One open microphone test; dropping it releases the devices.
pub trait MicTestSession {
    /// Drains pending capture and returns the current (input, output) levels in 0..=1.
    fn poll(&mut self) -> Result<(f32, f32), String>;
}

pub struct MicTestRequest {
    pub input: Option<EndpointId>,
    pub output: Option<EndpointId>,
    pub loopback: bool,
}

pub type MicSessionFactory =
    Arc<dyn Fn(&MicTestRequest) -> Result<Box<dyn MicTestSession>, String> + Send + Sync>;

/// Clonable, Debug-able holder so `HostConfig` can carry an injected backend.
#[derive(Clone)]
pub struct MicFactoryHandle(pub MicSessionFactory);
impl std::fmt::Debug for MicFactoryHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MicFactoryHandle")
    }
}

pub fn parse_endpoint(selection: &str) -> Option<EndpointId> {
    let s = selection.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("default") {
        return None;
    }
    if let Some(token) = s.strip_prefix("kira-pa-v1:") {
        let v: serde_json::Value = serde_json::from_str(token).ok()?;
        let name = v.get("name")?.as_str()?.trim().to_owned();
        let host = v.get("hostapi").and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let index = v.get("index").and_then(|x| x.as_u64()).and_then(|x| usize::try_from(x).ok());
        return Some(EndpointId::host_aware(host, name, index));
    }
    let parts: Vec<&str> = s.split('|').collect();
    if parts.len() >= 2 {
        let index = parts.get(2).and_then(|x| x.trim().parse::<usize>().ok());
        return Some(EndpointId::host_aware(parts[0].trim(), parts[1].trim(), index));
    }
    Some(EndpointId::legacy(s))
}

fn level_of(frame: &kira_voice_runtime::AudioFrame) -> f32 {
    let sum_sq = |it: &mut dyn Iterator<Item = f32>| {
        let (mut s, mut n) = (0.0f64, 0usize);
        for v in it { s += f64::from(v) * f64::from(v); n += 1; }
        if n == 0 { 0.0 } else { (s / n as f64).sqrt().clamp(0.0, 1.0) as f32 }
    };
    let valid = frame.buffer.valid_samples();
    if let Ok(s) = frame.buffer.f32() {
        return sum_sq(&mut s.iter().take(valid).copied());
    }
    if let Ok(s) = frame.buffer.i16() {
        return sum_sq(&mut s.iter().take(valid).map(|v| f32::from(*v) / 32768.0));
    }
    0.0
}

struct RealSession {
    rt: AudioDeviceRuntime,
    loopback: bool,
}

impl MicTestSession for RealSession {
    fn poll(&mut self) -> Result<(f32, f32), String> {
        if self.rt.input_failed() || self.rt.output_failed() {
            return Err("audio device was lost".to_owned());
        }
        let mut input = 0.0f32;
        while let Some(frame) = self.rt.capture.try_read() {
            input = input.max(level_of(&frame));
            if self.loopback {
                let same = frame.spec.sample_rate_hz() == self.rt.output_spec.sample_rate_hz()
                    && frame.spec.channels() == self.rt.output_spec.channels();
                if !same {
                    let _ = self.rt.capture.recycle(frame);
                    return Err("loopback needs matching input and output formats".to_owned());
                }
                let valid = frame.buffer.valid_samples();
                let fmt = self.rt.output_spec.format();
                let mut out = AudioBuffer::new(fmt, valid);
                let copied = match fmt {
                    SampleFormat::F32 => frame.buffer.f32().ok().and_then(|src| {
                        out.f32_capacity_mut().ok().map(|dst| {
                            for (d, s) in dst.iter_mut().zip(src.iter().take(valid)) { *d = *s; }
                        })
                    }),
                    SampleFormat::I16 => frame.buffer.i16().ok().and_then(|src| {
                        out.i16_capacity_mut().ok().map(|dst| {
                            for (d, s) in dst.iter_mut().zip(src.iter().take(valid)) { *d = *s; }
                        })
                    }),
                };
                if copied.is_some() && out.set_valid_samples(valid).is_ok() {
                    let _ = self.rt.playback.submit(out);
                }
            }
            let _ = self.rt.capture.recycle(frame);
        }
        Ok((input, self.rt.output_level()))
    }
}

/// Production factory backed by the CPAL device runtime.
pub fn real_factory() -> MicSessionFactory {
    Arc::new(|req: &MicTestRequest| {
        let rt = AudioDeviceRuntime::open(req.input.clone(), req.output.clone(), 0)
            .map_err(|_| "microphone could not be opened".to_owned())?;
        Ok(Box::new(RealSession { rt, loopback: req.loopback }) as Box<dyn MicTestSession>)
    })
}

const MIC_TEST_STOP_GRACE: Duration = Duration::from_secs(1);

struct Running {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
    done: mpsc::Receiver<()>,
}

struct MicTestCompletionGuard(mpsc::SyncSender<()>);

impl Drop for MicTestCompletionGuard {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

struct MicTestActiveGuard(Arc<AtomicBool>);

impl Drop for MicTestActiveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Clone)]
struct MicTestExitGuard(Option<CrashEvidenceHandle>);

impl Drop for MicTestExitGuard {
    fn drop(&mut self) {
        if let Some(exit_code) = kira_app::crash_evidence::abnormal_worker_exit(std::thread::panicking(), None) {
            if let Some(evidence) = &self.0 {
                let _ = evidence.try_record_worker_exit("microphone_test_worker", Some(exit_code));
            }
        }
    }
}

#[derive(Clone)]
pub struct MicTestService {
    factory: MicSessionFactory,
    events: VoiceTaskEvents,
    levels: Arc<Mutex<(f32, f32)>>,
    active: Arc<AtomicBool>,
    running: Arc<Mutex<Option<Running>>>,
    crash_evidence: Option<CrashEvidenceHandle>,
}

impl MicTestService {
    pub fn new(factory: MicSessionFactory, events: VoiceTaskEvents) -> Self {
        Self {
            factory,
            events,
            levels: Arc::new(Mutex::new((0.0, 0.0))),
            active: Arc::new(AtomicBool::new(false)),
            running: Arc::new(Mutex::new(None)),
            crash_evidence: None,
        }
    }

    pub fn with_crash_evidence(mut self, evidence: Option<CrashEvidenceHandle>) -> Self {
        self.crash_evidence = evidence;
        self
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    pub fn levels(&self) -> (f32, f32) {
        self.levels.lock().map(|l| *l).unwrap_or((0.0, 0.0))
    }

    pub fn start(&self, request: MicTestRequest) -> Result<(), IpcError> {
        // Hold the registry lock only while reserving/publishing the worker. Waiting for
        // device initialization must not prevent stop() from acquiring this lock.
        let mut slot = self.running.lock()
            .map_err(|_| IpcError::new("internal_error", "microphone test state is unavailable", true))?;
        if self.is_active() {
            return Err(IpcError::new("voice.busy", "A microphone test is already running.", false));
        }
        if let Some(old) = slot.take() {
            // active=false is published by the worker's RAII guard just before completion.
            // Joining this already-finished generation cannot wait on device initialization.
            let _ = old.handle.join();
        }

        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let (done_tx, done_rx) = mpsc::sync_channel(1);
        let (factory, events, levels, active) =
            (self.factory.clone(), self.events.clone(), self.levels.clone(), self.active.clone());
        let worker_stop = Arc::clone(&stop);
        let crash_evidence = self.crash_evidence.clone();
        let loopback = request.loopback;
        self.active.store(true, Ordering::Release);

        let spawned = std::thread::Builder::new().name("kira-mic-test".into()).spawn(move || {
            // Drop order is intentional: active becomes false before done is signalled.
            let _completion_guard = MicTestCompletionGuard(done_tx);
            let _exit_guard = MicTestExitGuard(crash_evidence);
            let _active_guard = MicTestActiveGuard(Arc::clone(&active));
            let mut session = match factory(&request) {
                Ok(session) => {
                    let _ = tx.send(Ok(()));
                    session
                }
                Err(message) => {
                    let _ = tx.send(Err(message));
                    return;
                }
            };
            if worker_stop.load(Ordering::Acquire) {
                // A late device-open success after cancellation is cleanup, not a started test.
                drop(session);
                if let Ok(mut current) = levels.lock() {
                    *current = (0.0, 0.0);
                }
                return;
            }
            events.push("Started", json!({"source": "mic_test", "loopback": loopback}));
            let mut last_event = Instant::now()
                .checked_sub(Duration::from_millis(300))
                .unwrap_or_else(Instant::now);
            let mut failure: Option<String> = None;
            while !worker_stop.load(Ordering::Acquire) {
                match session.poll() {
                    Ok((input, output)) => {
                        if let Ok(mut current) = levels.lock() {
                            *current = (input, output);
                        }
                        if last_event.elapsed() >= Duration::from_millis(250) {
                            last_event = Instant::now();
                            events.push("MicTestLevel", json!({
                                "source": "mic_test",
                                "input": input,
                                "output": output
                            }));
                        }
                    }
                    Err(message) => {
                        failure = Some(message);
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            drop(session);
            if let Ok(mut current) = levels.lock() {
                *current = (0.0, 0.0);
            }
            if let Some(message) = failure {
                events.push("MicTestFailed", json!({"source": "mic_test", "message": message}));
            }
            events.push("Stopped", json!({"source": "mic_test"}));
        });

        let handle = match spawned {
            Ok(handle) => handle,
            Err(_) => {
                self.active.store(false, Ordering::Release);
                return Err(IpcError::new("internal_error", "microphone test worker could not start", true));
            }
        };

        // Publish the handle before waiting so a concurrent stop request can cancel startup.
        *slot = Some(Running {
            stop: Arc::clone(&stop),
            handle,
            done: done_rx,
        });
        drop(slot);

        let startup_deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if stop.load(Ordering::Acquire) {
                let _ = self.stop();
                return Err(IpcError::new(
                    "voice.mic_test_open",
                    "microphone test startup was cancelled",
                    true,
                ));
            }

            let remaining = startup_deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                // Request cancellation, wait only for a bounded cleanup grace, then detach
                // if the native open call is still blocked. The active RAII guard keeps future
                // starts rejected until that call returns and the worker actually exits.
                stop.store(true, Ordering::Release);
                let _ = self.stop();
                return Err(IpcError::new(
                    "voice.mic_test_open",
                    "microphone test startup timed out; cancellation was requested",
                    true,
                ));
            }

            match rx.recv_timeout(remaining.min(Duration::from_millis(50))) {
                Ok(Ok(())) if !stop.load(Ordering::Acquire) && self.is_active() => return Ok(()),
                Ok(Ok(())) => {
                    let _ = self.stop();
                    return Err(IpcError::new(
                        "voice.mic_test_open",
                        "microphone test startup was cancelled before becoming active",
                        true,
                    ));
                }
                Ok(Err(message)) => {
                    let _ = self.stop();
                    return Err(IpcError::new("voice.mic_test_open", &message, false));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = self.stop();
                    return Err(IpcError::new(
                        "voice.mic_test_worker_exit",
                        "microphone test worker exited before reporting startup",
                        true,
                    ));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
            }
        }
    }

    /// Idempotent; returns whether a test was running.
    pub fn stop(&self) -> bool {
        let running = match self.running.lock() {
            Ok(mut slot) => slot.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        match running {
            Some(running) => {
                running.stop.store(true, Ordering::Release);
                match running.done.recv_timeout(MIC_TEST_STOP_GRACE) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                        let _ = running.handle.join();
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // A native device-open call cannot be force-killed safely. Detach it;
                        // active remains true until MicTestActiveGuard observes the real exit.
                        drop(running.handle);
                    }
                }
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::AssertUnwindSafe;

    #[test]
    fn startup_worker_guards_clear_active_before_signalling_completion_on_panic() {
        let active = Arc::new(AtomicBool::new(true));
        let (done_tx, done_rx) = mpsc::sync_channel(1);

        let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let _completion_guard = MicTestCompletionGuard(done_tx);
            let _active_guard = MicTestActiveGuard(Arc::clone(&active));
            panic!("simulated microphone startup panic");
        }));

        assert!(outcome.is_err());
        assert!(!active.load(Ordering::Acquire));
        assert!(
            matches!(done_rx.recv_timeout(Duration::from_secs(1)), Ok(())),
            "worker completion must be observable even during unwinding"
        );
    }

    #[test]
    fn stop_does_not_block_on_a_stuck_device_open_and_prevents_a_second_open() {
        struct FakeSession;
        impl MicTestSession for FakeSession {
            fn poll(&mut self) -> Result<(f32, f32), String> {
                Ok((0.0, 0.0))
            }
        }

        let (entered_tx, entered_rx) = mpsc::sync_channel(1);
        let (release_tx, release_rx) = mpsc::sync_channel(1);
        let release_rx = Arc::new(Mutex::new(release_rx));
        let factory: MicSessionFactory = Arc::new(move |_request| {
            let _ = entered_tx.send(());
            release_rx
                .lock()
                .map_err(|_| "device-open gate poisoned".to_owned())?
                .recv()
                .map_err(|_| "device-open gate disconnected".to_owned())?;
            Ok(Box::new(FakeSession) as Box<dyn MicTestSession>)
        });

        let events = VoiceTaskEvents::default();
        let observed_events = events.clone();
        let service = MicTestService::new(factory, events);
        let starter = service.clone();
        let start_thread = std::thread::spawn(move || starter.start(MicTestRequest {
            input: None,
            output: None,
            loopback: false,
        }));
        entered_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("factory entered its simulated blocking device open");

        let began = Instant::now();
        assert!(service.stop());
        assert!(
            began.elapsed() < Duration::from_secs(2),
            "stop must detach a native open that outlives its cleanup grace"
        );
        assert!(
            start_thread.join().expect("start caller thread").is_err(),
            "a concurrent stop must cancel the pending start request"
        );

        assert!(
            service.start(MicTestRequest { input: None, output: None, loopback: false }).is_err(),
            "a detached old worker must keep its active guard set until it really exits"
        );
        let _ = release_tx.send(());
        let deadline = Instant::now() + Duration::from_secs(1);
        while service.is_active() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!service.is_active(), "the detached worker must clear active after cleanup");
        assert!(
            observed_events.drain(16).is_empty(),
            "a device open completed after cancellation must not emit a false Started event"
        );
    }

    #[test]
    fn mic_test_shutdown_grace_is_bounded() {
        assert!(MIC_TEST_STOP_GRACE <= Duration::from_secs(1));
    }
}
