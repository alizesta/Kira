//! Process-isolated Shenava CTC integration. All process I/O and decoding run
//! on a dedicated worker thread; capture/DSP callbacks never wait for ASR.
use crate::{AudioError, AudioFrame, AudioResult, AudioSpec, DiagnosticRing, MetricQuantiles, RuntimeEvent, SampleFormat};
use aone_voice_asr_protocol::{MAX_PROTOCOL_LINE_BYTES, MAX_UTTERANCE_SAMPLES, SHENAVA_SAMPLE_RATE};
use serde_json::{json, Value};
use std::{
    env,
    io::{self, BufRead, Write},
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError}},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
    collections::VecDeque,
};

const MAX_SAMPLE_COUNT: usize = MAX_UTTERANCE_SAMPLES;
const READY_TIMEOUT: Duration = Duration::from_secs(120);
const DEFAULT_INFERENCE_TIMEOUT: Duration = Duration::from_secs(30);
const SPECULATIVE_ASR_TIMEOUT: Duration = Duration::from_millis(900);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AsrExitKind {
    NativeWorker,
    ChildProcess,
}

pub type AsrExitObserver =
    Arc<dyn Fn(AsrExitKind, &str, Option<i32>) + Send + Sync + 'static>;

fn report_exit(observer: &AsrExitObserver, kind: AsrExitKind, name: &'static str, code: Option<i32>) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        observer(kind, name, code);
    }));
}

struct AsrWorkerExitGuard {
    observer: AsrExitObserver,
    worker_name: &'static str,
}

impl Drop for AsrWorkerExitGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            report_exit(
                &self.observer,
                AsrExitKind::NativeWorker,
                self.worker_name,
                Some(1),
            );
        }
    }
}

#[derive(Debug, Clone)]
pub struct SherpaAsrConfig {
    pub host_path: PathBuf,
    pub model_path: PathBuf,
    pub tokens_path: PathBuf,
    pub threads: u8,
    pub inference_timeout: Duration,
}

impl SherpaAsrConfig {
    pub fn new(
        host_path: impl Into<PathBuf>,
        model_path: impl Into<PathBuf>,
        tokens_path: impl Into<PathBuf>,
        threads: u8,
        inference_timeout: Duration,
    ) -> AudioResult<Self> {
        if !(1..=8).contains(&threads) {
            return Err(AudioError::InvalidConfiguration("ASR threads must be between 1 and 8"));
        }
        if !(Duration::from_secs(5)..=Duration::from_secs(120)).contains(&inference_timeout) {
            return Err(AudioError::InvalidConfiguration("ASR inference timeout must be between 5 and 120 seconds"));
        }
        let config = Self {
            host_path: host_path.into(),
            model_path: model_path.into(),
            tokens_path: tokens_path.into(),
            threads,
            inference_timeout,
        };
        for (label, path) in [
            ("ASR host executable", config.host_path.as_path()),
            ("Shenava model", config.model_path.as_path()),
            ("Shenava tokens", config.tokens_path.as_path()),
        ] {
            if !path.is_file() {
                return Err(AudioError::EngineFailure(format!("{label} is missing: {}", path.display())));
            }
        }
        Ok(config)
    }

    /// Resolve explicit deployment paths. No model download or cache mutation occurs here.
    pub fn from_environment() -> AudioResult<Self> {
        let host = env::var_os("AONE_ASR_RUST_HOST")
            .map(PathBuf::from)
            .ok_or(AudioError::InvalidConfiguration("AONE_ASR_RUST_HOST is not configured"))?;
        let model = env::var_os("AONE_ASR_MODEL")
            .map(PathBuf::from)
            .ok_or(AudioError::InvalidConfiguration("AONE_ASR_MODEL is not configured"))?;
        let tokens = env::var_os("AONE_ASR_TOKENS")
            .map(PathBuf::from)
            .ok_or(AudioError::InvalidConfiguration("AONE_ASR_TOKENS is not configured"))?;
        let threads = env::var("AONE_ASR_THREADS")
            .ok()
            .and_then(|value| value.parse::<u8>().ok())
            .unwrap_or(4)
            .clamp(1, 8);
        let timeout_seconds = env::var("AONE_ASR_TIMEOUT_SECONDS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(DEFAULT_INFERENCE_TIMEOUT.as_secs())
            .clamp(5, 120);
        Self::new(host, model, tokens, threads, Duration::from_secs(timeout_seconds))
    }
}

#[derive(Clone, Copy)]
enum WorkerCancellation { Turn(u64), Draft(u64) }

enum WorkerCommand {
    Warmup,
    Transcribe { job_id: u64, turn_epoch: u64, samples: Vec<f32>, draft_id: Option<u64> },
    Shutdown,
}

/// `Receiver` is `Send` but not `Sync`. The engine only touches it through
/// `&mut self`, so exclusive access is already guaranteed; this wrapper lets
/// the engine live inside a PyO3 `#[pyclass]`, which requires `Sync`.
struct SyncReceiver<T>(Receiver<T>);
impl<T> SyncReceiver<T> {
    fn get(&mut self) -> &mut Receiver<T> { &mut self.0 }
}
// SAFETY: the inner receiver is only reachable through `get(&mut self)`.
unsafe impl<T: Send> Sync for SyncReceiver<T> {}

pub struct SherpaAsrEngine {
    commands: SyncSender<WorkerCommand>,
    cancellations: SyncSender<WorkerCancellation>,
    control_gate: Arc<Mutex<()>>,
    events: SyncReceiver<RuntimeEvent>,
    worker: Option<JoinHandle<()>>,
    active_turn: Option<u64>,
    samples: Vec<f32>,
    next_job_id: u64,
    inference_duration_ns: Arc<DiagnosticRing>,
}

impl SherpaAsrEngine {
    /// Load the isolated recognizer and wait for its readiness handshake.
    /// This runs during ASR initialization, never on a device callback.
    pub fn warmup(&mut self) -> AudioResult<()> {
        {
            let _control_guard = self.control_gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            self.commands.try_send(WorkerCommand::Warmup)
                .map_err(|error| match error {
                    TrySendError::Full(_) => AudioError::QueueFull,
                    TrySendError::Disconnected(_) => AudioError::EngineFailure("ASR worker has stopped".to_owned()),
                })?;
        }
        match self.events.get().recv_timeout(READY_TIMEOUT + Duration::from_secs(5)) {
            Ok(RuntimeEvent::AsrReady) => Ok(()),
            Ok(RuntimeEvent::AsrError { code, message, .. }) => {
                Err(AudioError::EngineFailure(format!("{code}: {message}")))
            }
            Ok(_) => Err(AudioError::EngineFailure("ASR worker returned an unexpected readiness event".to_owned())),
            Err(RecvTimeoutError::Timeout) => Err(AudioError::EngineFailure("ASR recognizer readiness timed out".to_owned())),
            Err(RecvTimeoutError::Disconnected) => Err(AudioError::EngineFailure("ASR worker stopped during initialization".to_owned())),
        }
    }

    pub fn inference_metrics(&self) -> MetricQuantiles {
        self.inference_duration_ns.quantiles()
    }

    pub fn inference_samples_ns(&self) -> Vec<u64> {
        self.inference_duration_ns.samples()
    }

    pub fn new(config: SherpaAsrConfig) -> AudioResult<Self> {
        Self::new_with_exit_observer(config, Arc::new(|_, _, _| {}))
    }

    pub fn new_with_exit_observer(
        config: SherpaAsrConfig,
        exit_observer: AsrExitObserver,
    ) -> AudioResult<Self> {
        let (command_tx, command_rx) = mpsc::sync_channel(2);
        let (cancel_tx, cancel_rx) = mpsc::sync_channel(16);
        let (event_tx, event_rx) = mpsc::channel();
        let control_gate = Arc::new(Mutex::new(()));
        let worker_control_gate = Arc::clone(&control_gate);
        let inference_duration_ns = Arc::new(DiagnosticRing::default());
        let worker_metrics = Arc::clone(&inference_duration_ns);
        let worker_exit_observer = Arc::clone(&exit_observer);
        let worker = thread::Builder::new()
            .name("AOne-Sherpa-ASR".to_owned())
            .spawn(move || asr_worker(config, command_rx, cancel_rx, worker_control_gate, event_tx, worker_metrics, worker_exit_observer))
            .map_err(|error| AudioError::EngineFailure(format!("could not start ASR worker: {error}")))?;
        Ok(Self {
            commands: command_tx,
            cancellations: cancel_tx,
            control_gate,
            events: SyncReceiver(event_rx),
            worker: Some(worker),
            active_turn: None,
            samples: Vec::with_capacity(MAX_SAMPLE_COUNT),
            next_job_id: 1,
            inference_duration_ns,
        })
    }


}

impl crate::AsrEngine for SherpaAsrEngine {
    fn start_turn(&mut self, turn_epoch: u64, input_spec: AudioSpec) -> AudioResult<()> {
        if self.active_turn.is_some() {
            return Err(AudioError::InvalidState("an ASR turn is already active"));
        }
        if input_spec.sample_rate_hz() != SHENAVA_SAMPLE_RATE
            || input_spec.channels() != 1
            || input_spec.format() != SampleFormat::F32
        {
            return Err(AudioError::UnsupportedFormat("Shenava requires mono F32 audio at 16 kHz"));
        }
        self.samples.clear();
        self.active_turn = Some(turn_epoch);
        Ok(())
    }

    fn submit(&mut self, frame: AudioFrame) -> AudioResult<()> {
        let active_epoch = self.active_turn.ok_or(AudioError::InvalidState("no active ASR turn"))?;
        if frame.metadata.turn_epoch != active_epoch {
            return Err(AudioError::Cancelled { turn_epoch: frame.metadata.turn_epoch });
        }
        if frame.spec.sample_rate_hz() != SHENAVA_SAMPLE_RATE
            || frame.spec.channels() != 1
            || frame.spec.format() != SampleFormat::F32
        {
            return Err(AudioError::UnsupportedFormat("Shenava accepts only mono F32 frames at 16 kHz"));
        }
        let input = frame.buffer.f32()?;
        let new_len = self.samples.len().checked_add(input.len())
            .ok_or(AudioError::InvalidBuffer("ASR utterance sample count overflow"))?;
        if new_len > MAX_SAMPLE_COUNT {
            return Err(AudioError::InvalidBuffer("ASR utterance exceeds the 25-second limit"));
        }
        if input.iter().any(|sample| !sample.is_finite()) {
            return Err(AudioError::InvalidBuffer("ASR input contains a non-finite sample"));
        }
        self.samples.extend_from_slice(input);
        Ok(())
    }

    fn finish_turn(&mut self, turn_epoch: u64) -> AudioResult<()> {
        if self.active_turn != Some(turn_epoch) {
            return Err(AudioError::InvalidState("finish_turn epoch does not match the active ASR turn"));
        }
        if self.samples.is_empty() {
            self.active_turn = None;
            return Err(AudioError::InvalidBuffer("ASR utterance is empty"));
        }
        let job_id = self.next_job_id;
        self.next_job_id = self.next_job_id.checked_add(1)
            .ok_or(AudioError::InvalidState("ASR job identifier exhausted"))?;
        let samples = std::mem::replace(&mut self.samples, Vec::with_capacity(MAX_SAMPLE_COUNT));
        let _control_guard = self.control_gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match self.commands.try_send(WorkerCommand::Transcribe { job_id, turn_epoch, samples, draft_id: None }) {
            Ok(()) => {
                self.active_turn = None;
                Ok(())
            }
            Err(TrySendError::Full(WorkerCommand::Transcribe { samples, .. })) => {
                self.samples = samples;
                Err(AudioError::QueueFull)
            }
            Err(TrySendError::Disconnected(_)) => {
                self.active_turn = None;
                self.samples.clear();
                Err(AudioError::EngineFailure("ASR worker has stopped".to_owned()))
            }
            Err(TrySendError::Full(WorkerCommand::Shutdown | WorkerCommand::Warmup)) => {
                Err(AudioError::QueueFull)
            }
        }
    }

    fn submit_draft(&mut self, turn_epoch: u64, samples: &[f32]) -> AudioResult<u64> {
        if self.active_turn != Some(turn_epoch) {
            return Err(AudioError::InvalidState("speculative ASR draft does not match the active turn"));
        }
        if samples.is_empty() || samples.len() > MAX_SAMPLE_COUNT {
            return Err(AudioError::InvalidBuffer("speculative ASR snapshot is empty or exceeds the 25-second limit"));
        }
        if samples.iter().any(|sample| !sample.is_finite()) {
            return Err(AudioError::InvalidBuffer("speculative ASR snapshot contains a non-finite sample"));
        }
        let draft_id = self.next_job_id;
        self.next_job_id = self.next_job_id.checked_add(1)
            .ok_or(AudioError::InvalidState("ASR job identifier exhausted"))?;
        let _control_guard = self.control_gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match self.commands.try_send(WorkerCommand::Transcribe {
            job_id: draft_id,
            turn_epoch,
            samples: samples.to_vec(),
            draft_id: Some(draft_id),
        }) {
            Ok(()) => Ok(draft_id),
            Err(TrySendError::Full(_)) => Err(AudioError::QueueFull),
            Err(TrySendError::Disconnected(_)) => Err(AudioError::EngineFailure("ASR worker has stopped".to_owned())),
        }
    }

    fn cancel_draft(&mut self, draft_id: u64) -> AudioResult<()> {
        let _control_guard = self.control_gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match self.cancellations.try_send(WorkerCancellation::Draft(draft_id)) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err(AudioError::QueueFull),
            Err(TrySendError::Disconnected(_)) => Err(AudioError::EngineFailure("ASR cancellation channel has stopped".to_owned())),
        }
    }

    fn cancel_turn(&mut self, turn_epoch: u64) -> AudioResult<()> {
        if self.active_turn == Some(turn_epoch) {
            // No final Transcribe command exists yet; drop the recorded samples.
            self.active_turn = None;
            self.samples.clear();
            return Ok(());
        }
        let _control_guard = self.control_gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match self.cancellations.try_send(WorkerCancellation::Turn(turn_epoch)) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err(AudioError::QueueFull),
            Err(TrySendError::Disconnected(_)) => Err(AudioError::EngineFailure("ASR cancellation channel has stopped".to_owned())),
        }
    }

    fn drain_events(&mut self) -> AudioResult<Vec<RuntimeEvent>> {
        let mut drained = Vec::new();
        loop {
            match self.events.get().try_recv() {
                Ok(event) => drained.push(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if drained.is_empty() {
                        return Err(AudioError::EngineFailure("ASR worker event channel disconnected".to_owned()));
                    }
                    break;
                }
            }
        }
        Ok(drained)
    }
}

impl Drop for SherpaAsrEngine {
    fn drop(&mut self) {
        let _ = self.commands.send(WorkerCommand::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct HostProcess {
    child: Child,
    stdin: ChildStdin,
    responses: Receiver<Result<String, String>>,
    exit_observer: AsrExitObserver,
    ipc_reader: Option<JoinHandle<()>>,
}

impl Drop for HostProcess {
    fn drop(&mut self) {
        terminate_unmanaged_child(&mut self.child, &self.exit_observer);
        if let Some(reader) = self.ipc_reader.take() {
            let _ = reader.join();
        }
    }
}

fn terminate_unmanaged_child(child: &mut Child, observer: &AsrExitObserver) {
    let status = match child.try_wait() {
        Ok(Some(status)) => Some(status),
        Ok(None) | Err(_) => {
            let _ = child.kill();
            child.wait().ok()
        }
    };
    report_exit(
        observer,
        AsrExitKind::ChildProcess,
        "sherpa_asr_host",
        status.and_then(|status| status.code()),
    );
}

fn read_bounded_line(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut bytes = Vec::with_capacity(256);
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        let count = available.iter().position(|byte| *byte == b'\n')
            .map(|index| index + 1)
            .unwrap_or(available.len());
        if bytes.len().saturating_add(count) > MAX_PROTOCOL_LINE_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "ASR host response exceeds protocol line limit"));
        }
        let finished = available.get(count.saturating_sub(1)) == Some(&b'\n');
        bytes.extend_from_slice(&available[..count]);
        reader.consume(count);
        if finished {
            break;
        }
    }
    if bytes.last() == Some(&b'\n') { bytes.pop(); }
    if bytes.last() == Some(&b'\r') { bytes.pop(); }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Variables the Sherpa host child may inherit. Everything else (API keys, tokens) is dropped.
const ASR_ENV_ALLOW: &[&str] = &[
    "PATH", "PATHEXT", "SystemRoot", "SYSTEMROOT", "windir", "COMSPEC", "TEMP", "TMP", "TMPDIR",
    "LANG", "LC_ALL", "LD_LIBRARY_PATH",
];

fn asr_environment(
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    ASR_ENV_ALLOW
        .iter()
        .filter_map(|key| lookup(key).map(|value| (std::ffi::OsString::from(key), value)))
        .collect()
}

fn spawn_host(config: &SherpaAsrConfig, exit_observer: AsrExitObserver) -> Result<HostProcess, String> {
    for (label, path) in [
        ("host", config.host_path.as_path()),
        ("model", config.model_path.as_path()),
        ("tokens", config.tokens_path.as_path()),
    ] {
        if !path.is_file() {
            let code = if label == "host" { "runtime_missing" } else { "model_missing" };
            return Err(format!("{code}: ASR {label} file is missing: {}", path.display()));
        }
    }
    let mut child = Command::new(&config.host_path)
        .env_clear()
        .envs(asr_environment(|key| env::var_os(key)))
        .arg("--model").arg(&config.model_path)
        .arg("--tokens").arg(&config.tokens_path)
        .arg("--threads").arg(config.threads.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("runtime_missing: could not start Sherpa host: {error}"))?;
    let Some(stdin) = child.stdin.take() else {
        terminate_unmanaged_child(&mut child, &exit_observer);
        return Err("runtime_incompatible: Sherpa host stdin is unavailable".to_owned());
    };
    let Some(stdout) = child.stdout.take() else {
        terminate_unmanaged_child(&mut child, &exit_observer);
        return Err("runtime_incompatible: Sherpa host stdout is unavailable".to_owned());
    };
    // Keep child output bounded even if a faulty host emits more than one response per job.
    let (response_tx, response_rx) = mpsc::sync_channel(2);
    let ipc_exit_observer = Arc::clone(&exit_observer);
    let ipc_reader = match thread::Builder::new()
        .name("AOne-Sherpa-ASR-IPC".to_owned())
        .spawn(move || {
            let _exit_guard = AsrWorkerExitGuard {
                observer: ipc_exit_observer,
                worker_name: "sherpa_asr_ipc_reader",
            };
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let mut reader = io::BufReader::new(stdout);
                loop {
                    match read_bounded_line(&mut reader) {
                        Ok(Some(line)) => {
                            match response_tx.try_send(Ok(line)) {
                                Ok(()) => {}
                                Err(TrySendError::Disconnected(_)) | Err(TrySendError::Full(_)) => break,
                            }
                        }
                        Ok(None) => {
                            let _ = response_tx.try_send(Err("Sherpa host closed stdout".to_owned()));
                            break;
                        }
                        Err(error) => {
                            let _ = response_tx.try_send(Err(format!("protocol_error: {error}")));
                            break;
                        }
                    }
                }
            }));
            if outcome.is_err() {
                let _ = response_tx.send(Err("Sherpa IPC reader failed unexpectedly".to_owned()));
            }
        }) {
        Ok(reader) => reader,
        Err(error) => {
            terminate_unmanaged_child(&mut child, &exit_observer);
            return Err(format!("runtime_missing: could not start Sherpa IPC reader: {error}"));
        }
    };
    let mut host = HostProcess {
        child,
        stdin,
        responses: response_rx,
        exit_observer,
        ipc_reader: Some(ipc_reader),
    };
    let ready_line = match host.responses.recv_timeout(READY_TIMEOUT) {
        Ok(Ok(line)) => line,
        Ok(Err(error)) => {
            drop(host);
            return Err(format!("runtime_incompatible: {error}"));
        }
        Err(error) => {
            drop(host);
            return Err(format!("initialization_failed: Sherpa host readiness failed: {error}"));
        }
    };
    let ready: Value = match serde_json::from_str(&ready_line) {
        Ok(value) => value,
        Err(error) => {
            drop(host);
            return Err(format!("protocol_error: invalid Sherpa ready response: {error}"));
        }
    };
    if ready.get("kind").and_then(Value::as_str) != Some("ready")
        || ready.get("ok").and_then(Value::as_bool) != Some(true)
    {
        let code = ready.get("error_code").and_then(Value::as_str).unwrap_or("initialization_failed");
        let message = ready.get("error").and_then(Value::as_str).unwrap_or("Sherpa host initialization failed");
        drop(host);
        return Err(format!("{code}: {message}"));
    }
    Ok(host)
}

fn terminate_host(host: &mut Option<HostProcess>) {
    drop(host.take());
}

fn send_event(events: &mpsc::Sender<RuntimeEvent>, event: RuntimeEvent) {
    let _ = events.send(event);
}

fn send_job_error(
    events: &mpsc::Sender<RuntimeEvent>,
    turn_epoch: u64,
    draft_id: Option<u64>,
    code: impl Into<String>,
    message: impl Into<String>,
) {
    let code = code.into();
    let message = message.into();
    let event = match draft_id {
        Some(draft_id) => RuntimeEvent::AsrDraftError { draft_id, turn_epoch, code, message },
        None => RuntimeEvent::AsrError { turn_epoch, code, message },
    };
    send_event(events, event);
}

fn asr_worker(
    config: SherpaAsrConfig,
    commands: Receiver<WorkerCommand>,
    cancellations: Receiver<WorkerCancellation>,
    control_gate: Arc<Mutex<()>>,
    events: mpsc::Sender<RuntimeEvent>,
    inference_duration_ns: Arc<DiagnosticRing>,
    exit_observer: AsrExitObserver,
) {
    let _exit_guard = AsrWorkerExitGuard {
        observer: Arc::clone(&exit_observer),
        worker_name: "sherpa_asr_worker",
    };
    let mut host: Option<HostProcess> = None;
    let mut pending_jobs = VecDeque::with_capacity(2);
    loop {
        let command = if let Some(queued) = pending_jobs.pop_front() {
            queued
        } else {
            match commands.recv() {
                Ok(command) => command,
                Err(_) => break,
            }
        };
        match command {
            WorkerCommand::Shutdown => break,
            WorkerCommand::Warmup => {
                let stale = match host.as_mut() {
                    Some(process) => match process.child.try_wait() {
                        Ok(Some(_)) => true,
                        Ok(None) => false,
                        Err(_) => true,
                    },
                    None => false,
                };
                if stale {
                    terminate_host(&mut host);
                }
                if host.is_none() {
                    match spawn_host(&config, Arc::clone(&exit_observer)) {
                        Ok(process) => host = Some(process),
                        Err(error) => {
                            let (code, message) = split_error_code(&error);
                            send_event(&events, RuntimeEvent::AsrError {
                                turn_epoch: 0, code, message,
                            });
                            continue;
                        }
                    }
                }
                send_event(&events, RuntimeEvent::AsrReady);
            }
            WorkerCommand::Transcribe { job_id, turn_epoch, samples, draft_id } => {
                // Commands are drained before cancellations because both are sent by the same
                // engine handle: every already-submitted job is visible before its cancel signal.
                let (shutting_down, active_cancelled) = poll_worker_controls(
                    &control_gate,
                    &commands,
                    &cancellations,
                    turn_epoch,
                    draft_id,
                    &mut pending_jobs,
                    &events,
                );
                if shutting_down {
                    terminate_host(&mut host);
                    return;
                }
                if active_cancelled {
                    send_job_error(&events, turn_epoch, draft_id, "cancelled",
                        "ASR inference was cancelled before it started");
                    continue;
                }
                if host.is_none() {
                    match spawn_host(&config, Arc::clone(&exit_observer)) {
                        Ok(process) => host = Some(process),
                        Err(error) => {
                            let (code, message) = split_error_code(&error);
                            send_job_error(&events, turn_epoch, draft_id, code, message);
                            continue;
                        }
                    }
                }
                if host.is_none() { continue; }
                let request = json!({
                    "op": "transcribe",
                    "job_id": job_id,
                    "turn_epoch": turn_epoch,
                    "sample_rate": SHENAVA_SAMPLE_RATE,
                    "samples": samples,
                });
                let serialized = match serde_json::to_string(&request) {
                    Ok(value) if value.len() <= MAX_PROTOCOL_LINE_BYTES => value,
                    Ok(_) => {
                        send_job_error(&events, turn_epoch, draft_id, "validation_failed",
                            "ASR request exceeds protocol size limit");
                        continue;
                    }
                    Err(error) => {
                        send_job_error(&events, turn_epoch, draft_id, "validation_failed", error.to_string());
                        continue;
                    }
                };
                let write_result = match host.as_mut() {
                    Some(process) => writeln!(process.stdin, "{serialized}").and_then(|_| process.stdin.flush()),
                    None => continue,
                };
                if let Err(error) = write_result {
                    send_job_error(&events, turn_epoch, draft_id, "runtime_incompatible",
                        format!("could not send audio to Sherpa host: {error}"));
                    terminate_host(&mut host);
                    continue;
                }

                let inference_started = Instant::now();
                let inference_timeout = job_timeout(config.inference_timeout, draft_id.is_some());
                let deadline = inference_started + inference_timeout;
                let response_line = loop {
                    let (shutting_down, active_cancelled) = poll_worker_controls(
                        &control_gate,
                        &commands,
                        &cancellations,
                        turn_epoch,
                        draft_id,
                        &mut pending_jobs,
                        &events,
                    );
                    if shutting_down {
                        terminate_host(&mut host);
                        return;
                    }
                    if active_cancelled {
                        terminate_host(&mut host);
                        send_job_error(&events, turn_epoch, draft_id, "cancelled",
                            "ASR inference was cancelled");
                        break None;
                    }
                    if host.is_none() {
                        break None;
                    }
                    let response_state = match host.as_ref() {
                        Some(process) => process.responses.try_recv(),
                        None => break None,
                    };
                    match response_state {
                        Ok(Ok(line)) => break Some(Ok(line)),
                        Ok(Err(error)) => break Some(Err(error)),
                        Err(TryRecvError::Disconnected) => break Some(Err("Sherpa response channel disconnected".to_owned())),
                        Err(TryRecvError::Empty) => {}
                    }
                    match commands.recv_timeout(Duration::from_millis(10)) {
                        Ok(WorkerCommand::Shutdown) => {
                            terminate_host(&mut host);
                            return;
                        }
                        Ok(WorkerCommand::Warmup) => {
                            send_event(&events, RuntimeEvent::AsrReady);
                        }
                        Ok(queued @ WorkerCommand::Transcribe { turn_epoch: queued_epoch, draft_id: queued_draft_id, .. }) => {
                            if pending_jobs.len() < 2 {
                                pending_jobs.push_back(queued);
                            } else {
                                send_job_error(&events, queued_epoch, queued_draft_id, "queue_full",
                                    "native ASR pending-job capacity is full");
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => {
                            terminate_host(&mut host);
                            return;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    if Instant::now() >= deadline {
                        terminate_host(&mut host);
                        send_job_error(&events, turn_epoch, draft_id, "inference_timeout",
                            format!("Shenava inference exceeded {} ms", inference_timeout.as_millis()));
                        break None;
                    }
                };
                inference_duration_ns.record_ns(
                    inference_started.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64,
                );
                let Some(response_line) = response_line else { continue; };
                let response_line = match response_line {
                    Ok(line) => line,
                    Err(error) => {
                        send_job_error(&events, turn_epoch, draft_id, "runtime_incompatible", error);
                        terminate_host(&mut host);
                        continue;
                    }
                };
                let response: Value = match serde_json::from_str(&response_line) {
                    Ok(value) => value,
                    Err(error) => {
                        send_job_error(&events, turn_epoch, draft_id, "protocol_error",
                            format!("invalid Sherpa response: {error}"));
                        terminate_host(&mut host);
                        continue;
                    }
                };
                let response_job = response.get("job_id").and_then(Value::as_u64);
                let response_epoch = response.get("turn_epoch").and_then(Value::as_u64);
                if response.get("kind").and_then(Value::as_str) != Some("result")
                    || response_job != Some(job_id) || response_epoch != Some(turn_epoch)
                {
                    send_job_error(&events, turn_epoch, draft_id, "protocol_error",
                        "Sherpa response job or turn identity did not match");
                    terminate_host(&mut host);
                    continue;
                }
                if response.get("ok").and_then(Value::as_bool) == Some(true) {
                    let text = response.get("text").and_then(Value::as_str).unwrap_or("").trim().to_owned();
                    match draft_id {
                        Some(draft_id) => send_event(&events, RuntimeEvent::TranscriptDraft { draft_id, turn_epoch, text }),
                        None => send_event(&events, RuntimeEvent::TranscriptFinal { turn_epoch, text }),
                    }
                } else {
                    let code = response.get("error_code").and_then(Value::as_str).unwrap_or("inference_failed").to_owned();
                    let message = response.get("error").and_then(Value::as_str).unwrap_or("Sherpa inference failed").to_owned();
                    send_job_error(&events, turn_epoch, draft_id, code, message);
                }
            }
        }
    }
    terminate_host(&mut host);
}

fn job_timeout(configured: Duration, speculative: bool) -> Duration {
    if speculative { configured.min(SPECULATIVE_ASR_TIMEOUT) } else { configured }
}

fn split_error_code(error: &str) -> (String, String) {
    match error.split_once(": ") {
        Some((code, message)) if !code.is_empty() && code.len() <= 64 => (code.to_owned(), message.to_owned()),
        _ => ("initialization_failed".to_owned(), error.to_owned()),
    }
}

/// Move commands already accepted by the engine into the bounded local queue before
/// examining cancellation messages. This preserves the send order across the two channels.
fn drain_pending_commands(
    commands: &Receiver<WorkerCommand>,
    pending_jobs: &mut VecDeque<WorkerCommand>,
    events: &mpsc::Sender<RuntimeEvent>,
) -> bool {
    loop {
        match commands.try_recv() {
            Ok(WorkerCommand::Shutdown) => return true,
            Ok(WorkerCommand::Warmup) => send_event(events, RuntimeEvent::AsrReady),
            Ok(queued @ WorkerCommand::Transcribe { turn_epoch, draft_id, .. }) => {
                if pending_jobs.len() < 2 {
                    pending_jobs.push_back(queued);
                } else {
                    send_job_error(events, turn_epoch, draft_id, "queue_full",
                        "native ASR pending-job capacity is full");
                }
            }
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => return true,
        }
    }
}

/// Serialize producer sends with worker drains so a cancellation cannot overtake
/// the Transcribe command that it is intended to cancel.
fn poll_worker_controls(
    control_gate: &Mutex<()>,
    commands: &Receiver<WorkerCommand>,
    cancellations: &Receiver<WorkerCancellation>,
    active_epoch: u64,
    active_draft_id: Option<u64>,
    pending_jobs: &mut VecDeque<WorkerCommand>,
    events: &mpsc::Sender<RuntimeEvent>,
) -> (bool, bool) {
    let _control_guard = control_gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if drain_pending_commands(commands, pending_jobs, events) {
        return (true, false);
    }
    (
        false,
        apply_pending_cancellations(cancellations, active_epoch, active_draft_id, pending_jobs, events),
    )
}

/// Apply cancellations only to an active or queued job. Unknown epochs are stale or belong to
/// a recording that was cancelled before finish_turn; retaining tombstones for them was the
/// reason a bounded set could evict a cancellation for a real queued job.
fn apply_pending_cancellations(
    cancellations: &Receiver<WorkerCancellation>,
    active_epoch: u64,
    active_draft_id: Option<u64>,
    pending_jobs: &mut VecDeque<WorkerCommand>,
    events: &mpsc::Sender<RuntimeEvent>,
) -> bool {
    let mut active_cancelled = false;
    loop {
        match cancellations.try_recv() {
            Ok(cancellation) => {
                let matches_job = |epoch: u64, draft_id: Option<u64>| match cancellation {
                    WorkerCancellation::Turn(cancel_epoch) => epoch == cancel_epoch,
                    WorkerCancellation::Draft(cancel_draft_id) => draft_id == Some(cancel_draft_id),
                };
                if matches_job(active_epoch, active_draft_id) {
                    active_cancelled = true;
                }
                let mut retained = VecDeque::with_capacity(pending_jobs.len());
                while let Some(job) = pending_jobs.pop_front() {
                    match job {
                        WorkerCommand::Transcribe { turn_epoch, draft_id, .. }
                            if matches_job(turn_epoch, draft_id) => {
                                send_job_error(events, turn_epoch, draft_id, "cancelled",
                                    "ASR inference was cancelled before it started");
                            }
                        other => retained.push_back(other),
                    }
                }
                *pending_jobs = retained;
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => return active_cancelled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asr_worker_normal_shutdown_is_not_crash_evidence() {
        let (command_tx, command_rx) = mpsc::sync_channel(1);
        command_tx.send(WorkerCommand::Shutdown).unwrap();
        let (_cancel_tx, cancel_rx) = mpsc::sync_channel(1);
        let (event_tx, _event_rx) = mpsc::channel();
        let records = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = Arc::clone(&records);
        let observer: AsrExitObserver = Arc::new(move |kind, name, code| {
            observed.lock().unwrap().push((kind, name.to_owned(), code));
        });
        let config = SherpaAsrConfig {
            host_path: PathBuf::from("unused-host"),
            model_path: PathBuf::from("unused-model"),
            tokens_path: PathBuf::from("unused-tokens"),
            threads: 1,
            inference_timeout: Duration::from_secs(5),
        };

        asr_worker(
            config,
            command_rx,
            cancel_rx,
            Arc::new(Mutex::new(())),
            event_tx,
            Arc::new(DiagnosticRing::default()),
            observer,
        );

        assert!(
            records.lock().unwrap().is_empty(),
            "normal ASR worker shutdown must not be reported as a crash"
        );
    }

    #[test]
    fn asr_worker_unwind_is_reported_as_an_abnormal_exit() {
        let records = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = Arc::clone(&records);
        let observer: AsrExitObserver = Arc::new(move |kind, name, code| {
            observed.lock().unwrap().push((kind, name.to_owned(), code));
        });
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _guard = AsrWorkerExitGuard { observer, worker_name: "sherpa_asr_worker" };
            panic!("simulated ASR worker panic");
        }));
        assert!(result.is_err());
        assert_eq!(
            records.lock().unwrap().as_slice(),
            &[(AsrExitKind::NativeWorker, "sherpa_asr_worker".to_owned(), Some(1))]
        );
    }

    #[test]
    fn sherpa_child_exit_is_reported_with_its_exit_code() {
        let mut command = if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args(["/C", "exit", "23"]);
            command
        } else {
            let mut command = Command::new("sh");
            command.args(["-c", "exit 23"]);
            command
        };
        let mut child = command.spawn().unwrap();
        let _ = child.wait();

        let records = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = Arc::clone(&records);
        let observer: AsrExitObserver = Arc::new(move |kind, name, code| {
            observed.lock().unwrap().push((kind, name.to_owned(), code));
        });
        terminate_unmanaged_child(&mut child, &observer);

        assert_eq!(
            records.lock().unwrap().as_slice(),
            &[(AsrExitKind::ChildProcess, "sherpa_asr_host".to_owned(), Some(23))]
        );
    }

    #[test]
    fn speculative_inference_timeout_is_strictly_bounded() {
        assert_eq!(job_timeout(Duration::from_secs(30), true), Duration::from_millis(900));
        assert_eq!(job_timeout(Duration::from_millis(250), true), Duration::from_millis(250));
        assert_eq!(job_timeout(Duration::from_secs(30), false), Duration::from_secs(30));
    }

    #[test]
    fn config_rejects_out_of_range_threads_and_timeouts() {
        assert!(SherpaAsrConfig::new("host", "model", "tokens", 0, Duration::from_secs(30)).is_err());
        assert!(SherpaAsrConfig::new("host", "model", "tokens", 9, Duration::from_secs(30)).is_err());
        assert!(SherpaAsrConfig::new("host", "model", "tokens", 4, Duration::from_secs(4)).is_err());
        assert!(SherpaAsrConfig::new("host", "model", "tokens", 4, Duration::from_secs(121)).is_err());
    }

    #[test]
    fn error_code_parser_preserves_existing_ui_codes() {
        assert_eq!(split_error_code("model_missing: weights not found"),
            ("model_missing".to_owned(), "weights not found".to_owned()));
        assert_eq!(split_error_code("plain failure"),
            ("initialization_failed".to_owned(), "plain failure".to_owned()));
    }

    #[test]
    fn cancellation_targets_live_jobs_after_many_unrelated_epochs() {
        let (commands_tx, commands_rx) = mpsc::sync_channel(2);
        let (cancellations_tx, cancellations_rx) = mpsc::sync_channel(128);
        let (events_tx, events_rx) = mpsc::channel();
        commands_tx
            .send(WorkerCommand::Transcribe {
                job_id: 1,
                turn_epoch: 1,
                samples: Vec::new(),
                draft_id: None,
            })
            .unwrap();
        commands_tx
            .send(WorkerCommand::Transcribe {
                job_id: 2,
                turn_epoch: 2,
                samples: Vec::new(),
                draft_id: None,
            })
            .unwrap();

        let mut pending_jobs = VecDeque::with_capacity(2);
        assert!(!drain_pending_commands(
            &commands_rx,
            &mut pending_jobs,
            &events_tx,
        ));
        for epoch in 100..=164 {
            cancellations_tx.send(WorkerCancellation::Turn(epoch)).unwrap();
        }
        cancellations_tx.send(WorkerCancellation::Turn(1)).unwrap();
        cancellations_tx.send(WorkerCancellation::Turn(9)).unwrap();

        assert!(apply_pending_cancellations(
            &cancellations_rx,
            9,
            None,
            &mut pending_jobs,
            &events_tx,
        ));
        assert_eq!(pending_jobs.len(), 1);
        assert!(matches!(
            pending_jobs.front(),
            Some(WorkerCommand::Transcribe { turn_epoch: 2, .. })
        ));
        assert!(matches!(
            events_rx.try_recv().unwrap(),
            RuntimeEvent::AsrError { turn_epoch: 1, code, .. } if code == "cancelled"
        ));
        assert!(events_rx.try_recv().is_err());
    }

    #[test]
    fn draft_cancellation_does_not_cancel_a_final_job_in_the_same_turn() {
        let (cancellations_tx, cancellations_rx) = mpsc::sync_channel(4);
        let (events_tx, events_rx) = mpsc::channel();
        let mut pending_jobs = VecDeque::from([
            WorkerCommand::Transcribe {
                job_id: 11,
                turn_epoch: 7,
                samples: Vec::new(),
                draft_id: Some(11),
            },
            WorkerCommand::Transcribe {
                job_id: 12,
                turn_epoch: 7,
                samples: Vec::new(),
                draft_id: None,
            },
        ]);
        cancellations_tx.send(WorkerCancellation::Draft(11)).unwrap();

        assert!(!apply_pending_cancellations(
            &cancellations_rx,
            7,
            None,
            &mut pending_jobs,
            &events_tx,
        ));
        assert_eq!(pending_jobs.len(), 1);
        assert!(matches!(
            pending_jobs.front(),
            Some(WorkerCommand::Transcribe { job_id: 12, draft_id: None, .. })
        ));
        assert!(matches!(
            events_rx.try_recv().unwrap(),
            RuntimeEvent::AsrDraftError { draft_id: 11, turn_epoch: 7, code, .. } if code == "cancelled"
        ));
        assert!(events_rx.try_recv().is_err());
    }

    #[test]
    fn active_draft_cancellation_is_scoped_to_its_job_id() {
        let (cancellations_tx, cancellations_rx) = mpsc::sync_channel(4);
        let (events_tx, _events_rx) = mpsc::channel();
        let mut pending_jobs = VecDeque::new();
        cancellations_tx.send(WorkerCancellation::Draft(21)).unwrap();

        assert!(apply_pending_cancellations(
            &cancellations_rx,
            7,
            Some(21),
            &mut pending_jobs,
            &events_tx,
        ));
    }

    #[test]
    fn asr_child_environment_is_an_allowlist_that_drops_secrets() {
        let source = [
            ("PATH", "/bin"),
            ("TEMP", "/tmp"),
            ("OPENAI_API_KEY", "sk-canary-1"),
            ("GEMINI_API_KEY", "canary-2"),
            ("AONE_SECRET_TOKEN", "canary-3"),
            ("HTTPS_PROXY", "http://proxy.invalid"),
        ];
        let environment = super::asr_environment(|key| {
            source
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| std::ffi::OsString::from(*value))
        });
        let names: Vec<String> = environment
            .iter()
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["PATH", "TEMP"]);
        let rendered = format!("{environment:?}");
        assert!(!rendered.contains("canary"));
    }
}
