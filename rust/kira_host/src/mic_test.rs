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

struct Running {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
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
        if let Some(evidence) = &self.0 {
            let _ = evidence.try_record_worker_exit("microphone_test_worker", None);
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
        let mut slot = self.running.lock()
            .map_err(|_| IpcError::new("internal_error", "microphone test state is unavailable", true))?;
        if self.is_active() {
            return Err(IpcError::new("voice.busy", "A microphone test is already running.", false));
        }
        if let Some(old) = slot.take() {
            let _ = old.handle.join();
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let (factory, events, levels, active) =
            (self.factory.clone(), self.events.clone(), self.levels.clone(), self.active.clone());
        let worker_stop = stop.clone();
        let crash_evidence = self.crash_evidence.clone();
        let loopback = request.loopback;
        self.active.store(true, Ordering::Release);
        let spawned = std::thread::Builder::new().name("kira-mic-test".into()).spawn(move || {
            let _exit_guard = MicTestExitGuard(crash_evidence);
            let _active_guard = MicTestActiveGuard(Arc::clone(&active));
            let mut session = match factory(&request) {
                Ok(s) => { let _ = tx.send(Ok(())); s }
                Err(m) => { let _ = tx.send(Err(m)); return; }
            };
            events.push("Started", json!({"source": "mic_test", "loopback": loopback}));
            let mut last_event = Instant::now().checked_sub(Duration::from_millis(300)).unwrap_or_else(Instant::now);
            let mut failure: Option<String> = None;
            while !worker_stop.load(Ordering::Acquire) {
                match session.poll() {
                    Ok((i, o)) => {
                        if let Ok(mut l) = levels.lock() { *l = (i, o); }
                        if last_event.elapsed() >= Duration::from_millis(250) {
                            last_event = Instant::now();
                            events.push("MicTestLevel", json!({"source": "mic_test", "input": i, "output": o}));
                        }
                    }
                    Err(m) => { failure = Some(m); break; }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            drop(session);
            if let Ok(mut l) = levels.lock() { *l = (0.0, 0.0); }
            if let Some(m) = failure {
                events.push("MicTestFailed", json!({"source": "mic_test", "message": m}));
            }
            events.push("Stopped", json!({"source": "mic_test"}));
        });
        let handle = match spawned {
            Ok(h) => h,
            Err(_) => {
                self.active.store(false, Ordering::Release);
                return Err(IpcError::new("internal_error", "microphone test worker could not start", true));
            }
        };
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => {
                *slot = Some(Running { stop, handle });
                Ok(())
            }
            Ok(Err(message)) => {
                let _ = handle.join();
                self.active.store(false, Ordering::Release);
                Err(IpcError::new("voice.mic_test_open", &message, false))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = handle.join();
                self.active.store(false, Ordering::Release);
                Err(IpcError::new(
                    "voice.mic_test_worker_exit",
                    "microphone test worker exited before reporting startup",
                    true,
                ))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Keep the handle owned so a slow factory cannot race a second microphone open.
                // The worker observes stop as soon as device initialization returns.
                stop.store(true, Ordering::Release);
                *slot = Some(Running { stop, handle });
                Err(IpcError::new(
                    "voice.mic_test_open",
                    "microphone test startup deadline elapsed; cleanup was requested",
                    true,
                ))
            }
        }
    }

    /// Idempotent; returns whether a test was running.
    pub fn stop(&self) -> bool {
        let running = match self.running.lock() { Ok(mut s) => s.take(), Err(_) => None };
        match running {
            Some(r) => {
                r.stop.store(true, Ordering::Release);
                let _ = r.handle.join();
                true
            }
            None => false,
        }
    }
}
