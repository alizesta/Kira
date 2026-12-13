//! Privacy-preserving, bounded Rust panic evidence capture.
//! Panic payloads, source paths and line contents are intentionally never recorded.

use crate::Service;
use kira_core::boundary::IntoEnvelope;
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{
    channel, sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError,
};
use std::sync::{Arc, Mutex, OnceLock, TryLockError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static NEXT_CRASH_ID: AtomicU64 = AtomicU64::new(1);
static PANIC_HOOK_INSTALLED: OnceLock<()> = OnceLock::new();

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanicPayloadKind {
    String,
    NonString,
    None,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashEvidenceKind {
    #[default]
    Panic,
    NativeWorkerExit,
    ChildProcessExit,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CrashEvidence {
    #[serde(default)]
    pub kind: CrashEvidenceKind,
    pub sequence: u64,
    pub captured_at_unix_ms: u64,
    pub thread_name: String,
    /// Present only for child-process exit evidence; never overloads the reporting thread name.
    #[serde(default)]
    pub process_name: Option<String>,
    /// Present only for native worker exit evidence.
    #[serde(default)]
    pub worker_name: Option<String>,
    pub payload_kind: PanicPayloadKind,
    pub source_location_present: bool,
    #[serde(default)]
    pub exit_code: Option<i32>,
}

impl CrashEvidence {
    fn from_panic(payload: &(dyn Any + Send), source_location_present: bool) -> Self {
        let payload_kind = if payload.is::<String>() || payload.is::<&str>() {
            PanicPayloadKind::String
        } else {
            PanicPayloadKind::NonString
        };
        let thread_name = thread::current()
            .name()
            .map(sanitize_thread_name)
            .unwrap_or_else(|| "unnamed".to_owned());
        Self {
            kind: CrashEvidenceKind::Panic,
            sequence: NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed),
            captured_at_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_millis().min(u128::from(u64::MAX)) as u64)
                .unwrap_or(0),
            thread_name,
            process_name: None,
            worker_name: None,
            payload_kind,
            source_location_present,
            exit_code: None,
        }
    }

    fn from_worker_exit(worker_name: &str, exit_code: Option<i32>) -> Self {
        Self::from_exit(CrashEvidenceKind::NativeWorkerExit, worker_name, exit_code)
    }

    fn from_process_exit(process_name: &str, exit_code: Option<i32>) -> Self {
        Self::from_exit(CrashEvidenceKind::ChildProcessExit, process_name, exit_code)
    }

    fn from_exit(kind: CrashEvidenceKind, name: &str, exit_code: Option<i32>) -> Self {
        Self {
            kind,
            sequence: NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed),
            captured_at_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_millis().min(u128::from(u64::MAX)) as u64)
                .unwrap_or(0),
            thread_name: thread::current().name()
                .map(sanitize_thread_name)
                .unwrap_or_else(|| "unnamed".to_owned()),
            process_name: if kind == CrashEvidenceKind::ChildProcessExit {
                Some(sanitize_thread_name(name))
            } else {
                None
            },
            worker_name: if kind == CrashEvidenceKind::NativeWorkerExit {
                Some(sanitize_thread_name(name))
            } else {
                None
            },
            payload_kind: PanicPayloadKind::None,
            source_location_present: false,
            exit_code,
        }
    }
}

fn sanitize_thread_name(value: &str) -> String {
    let lower: String = value.chars().take(256).map(|character| character.to_ascii_lowercase()).collect();
    let looks_like_path = value.contains('/') || value.contains('\\')
        || (value.as_bytes().len() >= 2
            && value.as_bytes()[0].is_ascii_alphabetic()
            && value.as_bytes()[1] == b':');
    let contains_credential_marker = [
        "sk-", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_",
        "xox", "aiza", "tvly-", "token", "secret", "password", "credential",
        "apikey", "api_key",
    ].iter().any(|marker| lower.contains(marker));
    if looks_like_path || contains_credential_marker {
        return "worker".to_owned();
    }

    let sanitized: String = value.chars()
        .take(64)
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() { "worker".to_owned() } else { sanitized }
}

fn sanitize_crash_evidence(mut evidence: CrashEvidence) -> CrashEvidence {
    evidence.thread_name = sanitize_thread_name(&evidence.thread_name);
    evidence.process_name = evidence.process_name.map(|name| sanitize_thread_name(&name));
    evidence.worker_name = evidence.worker_name.map(|name| sanitize_thread_name(&name));

    match evidence.kind {
        CrashEvidenceKind::Panic => {
            evidence.process_name = None;
            evidence.worker_name = None;
            evidence.exit_code = None;
            if evidence.payload_kind == PanicPayloadKind::None {
                evidence.payload_kind = PanicPayloadKind::NonString;
            }
        }
        CrashEvidenceKind::NativeWorkerExit => {
            evidence.process_name = None;
            evidence.payload_kind = PanicPayloadKind::None;
            evidence.source_location_present = false;
        }
        CrashEvidenceKind::ChildProcessExit => {
            evidence.worker_name = None;
            evidence.payload_kind = PanicPayloadKind::None;
            evidence.source_location_present = false;
        }
    }
    evidence
}

pub trait CrashEvidenceSink: Send + Sync + 'static {
    /// Implementations must be bounded; they run on the evidence worker, never in the panic hook.
    fn record(&self, evidence: &CrashEvidence) -> Result<(), ()>;
}

/// Hard ceiling for the append-only JSONL crash evidence file.
pub const MAX_CRASH_EVIDENCE_FILE_BYTES: u64 = 16 * 1024 * 1024;

struct CrashEvidenceFileState {
    file: File,
    bytes_written: u64,
    failed: bool,
}

/// Durable, bounded JSONL persistence for metadata-only crash evidence.
///
/// The caller must open the file for read/append inside the application's ACL-restricted
/// data directory and transfer exclusive ownership of the handle to this sink. Existing
/// non-empty JSONL files must end at a complete newline boundary.
pub struct JsonlCrashEvidenceFileSink {
    state: Mutex<CrashEvidenceFileState>,
    max_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrashEvidenceFileSinkError {
    InvalidLimit,
    FileUnavailable,
    ExistingFileTooLarge,
    IncompleteLastRecord,
    MalformedRecord,
}

impl std::fmt::Display for CrashEvidenceFileSinkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidLimit => "crash evidence file size limit is invalid",
            Self::FileUnavailable => "crash evidence file is unavailable",
            Self::ExistingFileTooLarge => "existing crash evidence file exceeds its size limit",
            Self::IncompleteLastRecord => "existing crash evidence file ends with an incomplete JSONL record",
            Self::MalformedRecord => "existing crash evidence file contains a malformed JSONL record",
        })
    }
}

impl std::error::Error for CrashEvidenceFileSinkError {}

impl IntoEnvelope for CrashEvidenceFileSinkError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidLimit => "diagnostics.crash_evidence.invalid_limit",
            Self::FileUnavailable => "diagnostics.crash_evidence.file_unavailable",
            Self::ExistingFileTooLarge => "diagnostics.crash_evidence.file_too_large",
            Self::IncompleteLastRecord => "diagnostics.crash_evidence.incomplete_last_record",
            Self::MalformedRecord => "diagnostics.crash_evidence.malformed_record",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidLimit => "The crash evidence file limit is invalid.",
            Self::FileUnavailable => "The crash evidence file is unavailable.",
            Self::ExistingFileTooLarge => "The existing crash evidence file exceeds its allowed size.",
            Self::IncompleteLastRecord => "The crash evidence file ends with an incomplete record.",
            Self::MalformedRecord => "The crash evidence file contains a malformed record.",
        }
    }
}

impl JsonlCrashEvidenceFileSink {
    pub fn new(file: File, max_bytes: u64) -> Result<Self, CrashEvidenceFileSinkError> {
        if max_bytes == 0 || max_bytes > MAX_CRASH_EVIDENCE_FILE_BYTES {
            return Err(CrashEvidenceFileSinkError::InvalidLimit);
        }
        let bytes_written = file.metadata()
            .map_err(|_| CrashEvidenceFileSinkError::FileUnavailable)?
            .len();
        if bytes_written > max_bytes {
            return Err(CrashEvidenceFileSinkError::ExistingFileTooLarge);
        }
        let mut file = file;
        if bytes_written > 0 {
            file.seek(SeekFrom::Start(0))
                .map_err(|_| CrashEvidenceFileSinkError::FileUnavailable)?;
            let mut contents = Vec::new();
            (&mut file)
                .take(max_bytes.saturating_add(1))
                .read_to_end(&mut contents)
                .map_err(|_| CrashEvidenceFileSinkError::FileUnavailable)?;
            if contents.len() as u64 > max_bytes {
                return Err(CrashEvidenceFileSinkError::ExistingFileTooLarge);
            }
            if contents.len() as u64 != bytes_written {
                return Err(CrashEvidenceFileSinkError::FileUnavailable);
            }
            if contents.last() != Some(&b'\n') {
                return Err(CrashEvidenceFileSinkError::IncompleteLastRecord);
            }
            for line in contents[..contents.len() - 1].split(|byte| *byte == b'\n') {
                if line.is_empty() || serde_json::from_slice::<CrashEvidence>(line).is_err() {
                    return Err(CrashEvidenceFileSinkError::MalformedRecord);
                }
            }
        }
        file.seek(SeekFrom::End(0))
            .map_err(|_| CrashEvidenceFileSinkError::FileUnavailable)?;
        Ok(Self {
            state: Mutex::new(CrashEvidenceFileState {
                file,
                bytes_written,
                failed: false,
            }),
            max_bytes,
        })
    }
}

impl CrashEvidenceSink for JsonlCrashEvidenceFileSink {
    fn record(&self, evidence: &CrashEvidence) -> Result<(), ()> {
        let evidence = sanitize_crash_evidence(evidence.clone());
        let mut line = serde_json::to_vec(&evidence).map_err(|_| ())?;
        line.push(b'\n');
        let record_bytes = u64::try_from(line.len()).map_err(|_| ())?;
        let mut state = self.state.lock().map_err(|_| ())?;
        if state.failed {
            return Err(());
        }
        let current_size = match state.file.seek(SeekFrom::End(0)) {
            Ok(size) => size,
            Err(_) => {
                state.failed = true;
                return Err(());
            }
        };
        if current_size != state.bytes_written {
            state.failed = true;
            return Err(());
        }
        let Some(next_size) = state.bytes_written.checked_add(record_bytes) else {
            state.failed = true;
            return Err(());
        };
        if next_size > self.max_bytes {
            state.failed = true;
            return Err(());
        }
        if state.file.write_all(&line).is_err() {
            state.failed = true;
            return Err(());
        }
        if state.file.sync_data().is_err() {
            state.failed = true;
            return Err(());
        }
        state.bytes_written = next_size;
        Ok(())
    }
}

enum CrashMessage {
    Evidence(CrashEvidence),
    Stop,
}

// Sequentially consistent ordering gives shutdown a reliable admission barrier: a producer
// either increments the in-flight count before shutdown checks it, or its second acceptance
// check observes the closed gate and the producer never sends.
struct ProducerGuard<'a> {
    active: &'a AtomicUsize,
}

impl<'a> ProducerGuard<'a> {
    fn try_acquire(accepting: &AtomicBool, active: &'a AtomicUsize) -> Option<Self> {
        if !accepting.load(Ordering::SeqCst) {
            return None;
        }
        active.fetch_add(1, Ordering::SeqCst);
        if !accepting.load(Ordering::SeqCst) {
            active.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Self { active })
    }
}

impl Drop for ProducerGuard<'_> {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::SeqCst);
    }
}

fn capture_panic_or_forward<F>(
    payload: &(dyn Any + Send),
    source_location_present: bool,
    sender: &SyncSender<CrashMessage>,
    accepting: &AtomicBool,
    active_producers: &AtomicUsize,
    dropped: &AtomicU64,
    forward: F,
)
where
    F: FnOnce(),
{
    let Some(_producer) = ProducerGuard::try_acquire(accepting, active_producers) else {
        dropped.fetch_add(1, Ordering::Relaxed);
        forward();
        return;
    };
    let evidence = CrashEvidence::from_panic(payload, source_location_present);
    if sender.try_send(CrashMessage::Evidence(evidence)).is_err() {
        dropped.fetch_add(1, Ordering::Relaxed);
    }
}


pub struct CrashEvidenceQueue {
    sender: SyncSender<CrashMessage>,
    accepting: Arc<AtomicBool>,
    active_producers: Arc<AtomicUsize>,
    stop_requested: Arc<AtomicBool>,
    done: Receiver<()>,
    dropped: Arc<AtomicU64>,
    sink_failures: Arc<AtomicU64>,
    worker: Option<JoinHandle<()>>,
}

/// Normal shutdown gives the worker a bounded window to flush queued evidence.
pub const CRASH_EVIDENCE_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrashEvidenceShutdown {
    Stopped,
    TimedOut,
}

impl CrashEvidenceQueue {
    pub fn new(
        capacity: usize,
        sink: Arc<dyn CrashEvidenceSink>,
    ) -> Result<Self, CrashEvidenceError> {
        if !(1..=1024).contains(&capacity) {
            return Err(CrashEvidenceError::InvalidCapacity);
        }
        let (sender, receiver) = sync_channel::<CrashMessage>(capacity);
        let dropped = Arc::new(AtomicU64::new(0));
        let sink_failures = Arc::new(AtomicU64::new(0));
        let worker_failures = Arc::clone(&sink_failures);
        let accepting = Arc::new(AtomicBool::new(true));
        let active_producers = Arc::new(AtomicUsize::new(0));
        let stop_requested = Arc::new(AtomicBool::new(false));
        let worker_stop_requested = Arc::clone(&stop_requested);
        let (done_tx, done) = channel();
        let worker = thread::Builder::new()
            .name("KiraCrashEvidence".to_owned())
            .spawn(move || {
                loop {
                    if worker_stop_requested.load(Ordering::Acquire) {
                        break;
                    }
                    match receiver.recv_timeout(Duration::from_millis(25)) {
                        Ok(CrashMessage::Evidence(evidence)) => {
                            let result = std::panic::catch_unwind(AssertUnwindSafe(|| sink.record(&evidence)));
                            if !matches!(result, Ok(Ok(()))) {
                                worker_failures.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        Ok(CrashMessage::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                }
                let _ = done_tx.send(());
            })
            .map_err(|_| CrashEvidenceError::WorkerUnavailable)?;
        Ok(Self {
            sender,
            accepting,
            active_producers,
            stop_requested,
            done,
            dropped,
            sink_failures,
            worker: Some(worker),
        })
    }

    /// Non-blocking producer API suitable for panic hooks and native worker callbacks.
    pub fn try_record(&self, evidence: CrashEvidence) -> bool {
        let Some(_producer) =
            ProducerGuard::try_acquire(&self.accepting, &self.active_producers)
        else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        };
        let evidence = sanitize_crash_evidence(evidence);
        match self.sender.try_send(CrashMessage::Evidence(evidence)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    /// Record a native worker exit without blocking the worker's termination path.
    pub fn try_record_worker_exit(&self, worker_name: &str, exit_code: Option<i32>) -> bool {
        self.try_record(CrashEvidence::from_worker_exit(worker_name, exit_code))
    }

    /// Record a supervised child-process exit without forwarding command lines or paths.
    pub fn try_record_process_exit(&self, process_name: &str, exit_code: Option<i32>) -> bool {
        self.try_record(CrashEvidence::from_process_exit(process_name, exit_code))
    }

    pub fn dropped_count(&self) -> u64 {
        self.dropped.load(Ordering::Acquire)
    }

    pub fn sink_failure_count(&self) -> u64 {
        self.sink_failures.load(Ordering::Acquire)
    }

    /// Installs one process-wide hook. Crash Evidence stores only payload kind and source-location presence;
    /// after queue shutdown, panics are forwarded to the hook that was installed previously.
    pub fn install_panic_hook(&self) -> Result<(), CrashEvidenceError> {
        PANIC_HOOK_INSTALLED
            .set(())
            .map_err(|_| CrashEvidenceError::AlreadyInstalled)?;
        let sender = self.sender.clone();
        let accepting = Arc::clone(&self.accepting);
        let active_producers = Arc::clone(&self.active_producers);
        let dropped = Arc::clone(&self.dropped);
        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            capture_panic_or_forward(
                info.payload(),
                info.location().is_some(),
                &sender,
                &accepting,
                &active_producers,
                &dropped,
                || previous_hook(info),
            );
        }));
        Ok(())
    }

    /// Stop accepting new evidence, enqueue the drain marker, and wait only until the deadline.
    ///
    /// Rust cannot forcibly stop a sink callback that blocks forever. On timeout the worker handle
    /// is detached and a stop flag makes the worker exit as soon as that callback returns; queued
    /// evidence not yet delivered is abandoned rather than blocking application shutdown.
    pub fn shutdown(&mut self) -> CrashEvidenceShutdown {
        self.shutdown_timeout(CRASH_EVIDENCE_SHUTDOWN_TIMEOUT)
    }

    pub fn shutdown_timeout(&mut self, timeout: Duration) -> CrashEvidenceShutdown {
        if self.worker.is_none() {
            return CrashEvidenceShutdown::Stopped;
        }

        self.accepting.store(false, Ordering::SeqCst);
        let started = Instant::now();
        while self.active_producers.load(Ordering::SeqCst) != 0 {
            let remaining = timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                self.stop_requested.store(true, Ordering::Release);
                drop(self.worker.take());
                return CrashEvidenceShutdown::TimedOut;
            }
            thread::sleep(remaining.min(Duration::from_millis(1)));
        }
        loop {
            match self.sender.try_send(CrashMessage::Stop) {
                Ok(()) | Err(TrySendError::Disconnected(_)) => break,
                Err(TrySendError::Full(_)) => {
                    let remaining = timeout.saturating_sub(started.elapsed());
                    if remaining.is_zero() {
                        self.stop_requested.store(true, Ordering::Release);
                        drop(self.worker.take()); // dropping JoinHandle detaches the unresponsive worker
                        return CrashEvidenceShutdown::TimedOut;
                    }
                    thread::sleep(remaining.min(Duration::from_millis(5)));
                }
            }
        }

        loop {
            let remaining = timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                self.stop_requested.store(true, Ordering::Release);
                drop(self.worker.take()); // dropping JoinHandle detaches the unresponsive worker
                return CrashEvidenceShutdown::TimedOut;
            }
            match self.done.recv_timeout(remaining.min(Duration::from_millis(10))) {
                Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                    drop(self.worker.take()); // completion is signalled before the handle is discarded
                    return CrashEvidenceShutdown::Stopped;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

impl Drop for CrashEvidenceQueue {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[derive(Clone)]
pub struct CrashEvidenceHandle {
    queue: Arc<Mutex<Option<CrashEvidenceQueue>>>,
}

impl CrashEvidenceHandle {
    /// Installs the process-wide panic hook after the owning Runtime has started.
    /// Hosts may set a redacting fallback hook before calling this method.
    pub fn install_panic_hook(&self) -> Result<(), CrashEvidenceError> {
        let guard = self.queue.lock().map_err(|_| CrashEvidenceError::LockPoisoned)?;
        let queue = guard.as_ref().ok_or(CrashEvidenceError::NotReady)?;
        queue.install_panic_hook()
    }

    pub fn try_record(&self, evidence: CrashEvidence) -> Result<bool, CrashEvidenceError> {
        let guard = match self.queue.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => return Err(CrashEvidenceError::QueueBusy),
            Err(TryLockError::Poisoned(_)) => return Err(CrashEvidenceError::LockPoisoned),
        };
        let queue = guard.as_ref().ok_or(CrashEvidenceError::NotReady)?;
        Ok(queue.try_record(evidence))
    }

    pub fn try_record_worker_exit(
        &self,
        worker_name: &str,
        exit_code: Option<i32>,
    ) -> Result<bool, CrashEvidenceError> {
        let guard = match self.queue.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => return Err(CrashEvidenceError::QueueBusy),
            Err(TryLockError::Poisoned(_)) => return Err(CrashEvidenceError::LockPoisoned),
        };
        let queue = guard.as_ref().ok_or(CrashEvidenceError::NotReady)?;
        Ok(queue.try_record_worker_exit(worker_name, exit_code))
    }

    /// Records a worker exit from a terminating thread. A busy queue lock or a momentarily
    /// full queue is retried for a short bounded time (never blocking indefinitely), so the
    /// exit evidence is not lost to a transient race with another recorder.
    pub fn record_worker_exit_bounded(&self, worker_name: &str, exit_code: Option<i32>) -> bool {
        for _ in 0..100 {
            match self.try_record_worker_exit(worker_name, exit_code) {
                Ok(true) => return true,
                Ok(false) | Err(CrashEvidenceError::QueueBusy) => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return false,
            }
        }
        false
    }

    pub fn try_record_process_exit(
        &self,
        process_name: &str,
        exit_code: Option<i32>,
    ) -> Result<bool, CrashEvidenceError> {
        let guard = match self.queue.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => return Err(CrashEvidenceError::QueueBusy),
            Err(TryLockError::Poisoned(_)) => return Err(CrashEvidenceError::LockPoisoned),
        };
        let queue = guard.as_ref().ok_or(CrashEvidenceError::NotReady)?;
        Ok(queue.try_record_process_exit(process_name, exit_code))
    }

    pub fn dropped_count(&self) -> Result<u64, CrashEvidenceError> {
        let guard = self.queue.lock().map_err(|_| CrashEvidenceError::LockPoisoned)?;
        Ok(guard.as_ref().ok_or(CrashEvidenceError::NotReady)?.dropped_count())
    }

    pub fn sink_failure_count(&self) -> Result<u64, CrashEvidenceError> {
        let guard = self.queue.lock().map_err(|_| CrashEvidenceError::LockPoisoned)?;
        Ok(guard.as_ref().ok_or(CrashEvidenceError::NotReady)?.sink_failure_count())
    }
}

pub struct CrashEvidenceRuntimeService {
    capacity: usize,
    sink: Arc<dyn CrashEvidenceSink>,
    install_panic_hook: bool,
    queue: Arc<Mutex<Option<CrashEvidenceQueue>>>,
}

impl CrashEvidenceRuntimeService {
    pub fn new(capacity: usize, sink: Arc<dyn CrashEvidenceSink>) -> Self {
        Self::with_panic_hook(capacity, sink, true)
    }

    /// Creates a queue service for hosts that already own the process-wide panic hook.
    /// Worker/process exit evidence remains enabled; only global hook installation is skipped.
    pub fn new_without_panic_hook(capacity: usize, sink: Arc<dyn CrashEvidenceSink>) -> Self {
        Self::with_panic_hook(capacity, sink, false)
    }

    fn with_panic_hook(
        capacity: usize,
        sink: Arc<dyn CrashEvidenceSink>,
        install_panic_hook: bool,
    ) -> Self {
        Self {
            capacity,
            sink,
            install_panic_hook,
            queue: Arc::new(Mutex::new(None)),
        }
    }

    pub fn handle(&self) -> CrashEvidenceHandle {
        CrashEvidenceHandle { queue: Arc::clone(&self.queue) }
    }
}

impl Service for CrashEvidenceRuntimeService {
    fn name(&self) -> &'static str { "crash_evidence" }

    fn recover(&mut self) -> Result<(), String> {
        // Recovery must remain side-effect free: Runtime has not begun the
        // start phase yet and will not stop services if another recover fails.
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        let mut guard = self.queue.lock()
            .map_err(|_| "crash evidence lock is poisoned".to_owned())?;
        if guard.is_some() {
            return Ok(());
        }
        let queue = CrashEvidenceQueue::new(self.capacity, Arc::clone(&self.sink))
            .map_err(|error| error.to_string())?;
        if self.install_panic_hook {
            queue.install_panic_hook().map_err(|error| error.to_string())?;
        }
        *guard = Some(queue);
        Ok(())
    }

    fn stop(&mut self) {
        let mut queue = {
            let mut guard = self.queue.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.take()
        };
        if let Some(queue) = queue.as_mut() {
            queue.shutdown();
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrashEvidenceError {
    InvalidCapacity,
    NotReady,
    QueueBusy,
    LockPoisoned,
    WorkerUnavailable,
    AlreadyInstalled,
}

impl std::fmt::Display for CrashEvidenceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidCapacity => "crash evidence queue capacity is invalid",
            Self::NotReady => "crash evidence queue is not ready",
            Self::QueueBusy => "crash evidence queue state is busy",
            Self::LockPoisoned => "crash evidence queue state is unavailable",
            Self::WorkerUnavailable => "crash evidence worker could not be started",
            Self::AlreadyInstalled => "the process panic hook is already installed",
        })
    }
}

impl std::error::Error for CrashEvidenceError {}

impl IntoEnvelope for CrashEvidenceError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidCapacity => "diagnostics.invalid_capacity",
            Self::NotReady => "diagnostics.not_ready",
            Self::QueueBusy => "diagnostics.queue_busy",
            Self::LockPoisoned => "diagnostics.state_unavailable",
            Self::WorkerUnavailable => "diagnostics.worker_unavailable",
            Self::AlreadyInstalled => "diagnostics.panic_hook_installed",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidCapacity => "The crash evidence queue capacity is invalid.",
            Self::NotReady => "The crash evidence queue is not ready.",
            Self::QueueBusy => "Crash evidence is temporarily busy.",
            Self::LockPoisoned => "Crash evidence is temporarily unavailable.",
            Self::WorkerUnavailable => "The crash evidence worker is unavailable.",
            Self::AlreadyInstalled => "The process panic hook is already installed.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, SyncSender};
    use std::sync::Mutex;
    use std::time::Duration;

    struct BlockingSink {
        started: SyncSender<()>,
        release: Mutex<Receiver<()>>,
        records: Mutex<Vec<CrashEvidence>>,
    }

    impl CrashEvidenceSink for BlockingSink {
        fn record(&self, evidence: &CrashEvidence) -> Result<(), ()> {
            let _ = self.started.send(());
            self.release.lock().map_err(|_| ())?
                .recv_timeout(Duration::from_secs(2))
                .map_err(|_| ())?;
            self.records.lock().map_err(|_| ())?.push(evidence.clone());
            Ok(())
        }
    }

    fn evidence(sequence: u64) -> CrashEvidence {
        CrashEvidence {
            kind: CrashEvidenceKind::Panic,
            sequence,
            captured_at_unix_ms: 1,
            thread_name: "test_worker".into(),
            process_name: None,
            worker_name: None,
            payload_kind: PanicPayloadKind::String,
            source_location_present: true,
            exit_code: None,
        }
    }

    #[test]
    fn panic_after_queue_shutdown_is_forwarded_to_previous_hook() {
        let (sender, _receiver) = sync_channel(1);
        let accepting = AtomicBool::new(false);
        let active = AtomicUsize::new(0);
        let dropped = AtomicU64::new(0);
        let forwarded = AtomicUsize::new(0);
        let payload = String::from("do-not-store");

        capture_panic_or_forward(
            &payload as &(dyn Any + Send),
            true,
            &sender,
            &accepting,
            &active,
            &dropped,
            || {
                forwarded.fetch_add(1, Ordering::SeqCst);
            },
        );

        assert_eq!(forwarded.load(Ordering::SeqCst), 1);
        assert_eq!(dropped.load(Ordering::Relaxed), 1);
        assert_eq!(active.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn crash_evidence_recover_does_not_start_worker_or_install_panic_hook() {
        let sink = Arc::new(ExitEvidenceCollector { records: Mutex::new(Vec::new()) });
        let service = CrashEvidenceRuntimeService::new(4, sink);
        let handle = service.handle();
        let mut service = service;

        Service::recover(&mut service).expect("side-effect-free recovery");
        assert_eq!(
            handle.try_record_worker_exit("worker", None),
            Err(CrashEvidenceError::NotReady)
        );
    }

    #[test]
    fn crash_queue_is_bounded_nonblocking_and_flushes_in_order() {
        let (started_tx, started_rx) = sync_channel(2);
        let (release_tx, release_rx) = channel();
        let sink = Arc::new(BlockingSink {
            started: started_tx,
            release: Mutex::new(release_rx),
            records: Mutex::new(Vec::new()),
        });
        let mut queue = CrashEvidenceQueue::new(1, sink.clone()).expect("queue");
        assert!(queue.try_record(evidence(1)));
        started_rx.recv_timeout(Duration::from_secs(1)).expect("sink started");
        assert!(queue.try_record(evidence(2)));
        assert!(!queue.try_record(evidence(3)));
        assert_eq!(queue.dropped_count(), 1);
        release_tx.send(()).expect("release first");
        started_rx.recv_timeout(Duration::from_secs(1)).expect("second sink started");
        release_tx.send(()).expect("release second");
        assert_eq!(queue.shutdown(), CrashEvidenceShutdown::Stopped);
        assert_eq!(queue.shutdown(), CrashEvidenceShutdown::Stopped); // repeated shutdown is harmless
        let records = sink.records.lock().expect("records");
        assert_eq!(records.iter().map(|record| record.sequence).collect::<Vec<_>>(), vec![1, 2]);
    }

    struct UnresponsiveSink {
        started: SyncSender<()>,
        release: Mutex<Receiver<()>>,
        finished: SyncSender<()>,
        calls: std::sync::atomic::AtomicUsize,
    }

    impl CrashEvidenceSink for UnresponsiveSink {
        fn record(&self, _evidence: &CrashEvidence) -> Result<(), ()> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let _ = self.started.try_send(());
            self.release.lock().map_err(|_| ())?
                .recv()
                .map_err(|_| ())?;
            let _ = self.finished.send(());
            Ok(())
        }
    }

    struct ImmediateSink {
        records: Mutex<Vec<u64>>,
    }

    impl CrashEvidenceSink for ImmediateSink {
        fn record(&self, evidence: &CrashEvidence) -> Result<(), ()> {
            self.records.lock().map_err(|_| ())?.push(evidence.sequence);
            Ok(())
        }
    }

    #[test]
    fn shutdown_waits_for_admitted_producers_before_sending_stop() {
        let sink = Arc::new(ImmediateSink { records: Mutex::new(Vec::new()) });
        let mut queue = CrashEvidenceQueue::new(2, sink.clone()).expect("queue");
        let sender = queue.sender.clone();
        let accepting = Arc::clone(&queue.accepting);
        let active_producers = Arc::clone(&queue.active_producers);
        let producer = ProducerGuard::try_acquire(&accepting, &active_producers)
            .expect("producer admission");
        let (shutdown_tx, shutdown_rx) = sync_channel(1);

        let shutdown_thread = thread::spawn(move || {
            let outcome = queue.shutdown_timeout(Duration::from_secs(1));
            let _ = shutdown_tx.send(outcome);
        });

        let gate_deadline = Instant::now() + Duration::from_secs(1);
        while accepting.load(Ordering::SeqCst) && Instant::now() < gate_deadline {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(!accepting.load(Ordering::SeqCst), "shutdown should close producer admission");
        assert!(matches!(
            shutdown_rx.recv_timeout(Duration::from_millis(50)),
            Err(RecvTimeoutError::Timeout)
        ));
        assert!(sender.try_send(CrashMessage::Evidence(evidence(99))).is_ok());
        drop(producer);

        assert_eq!(
            shutdown_rx.recv_timeout(Duration::from_secs(1)).expect("shutdown result"),
            CrashEvidenceShutdown::Stopped
        );
        shutdown_thread.join().expect("shutdown thread");
        assert_eq!(*sink.records.lock().expect("records"), vec![99]);
    }

    struct ExitEvidenceCollector {
        records: Mutex<Vec<CrashEvidence>>,
    }

    impl CrashEvidenceSink for ExitEvidenceCollector {
        fn record(&self, evidence: &CrashEvidence) -> Result<(), ()> {
            self.records.lock().map_err(|_| ())?.push(evidence.clone());
            Ok(())
        }
    }

    #[test]
    fn crash_evidence_handle_cannot_install_panic_hook_before_runtime_start() {
        let handle = CrashEvidenceHandle {
            queue: Arc::new(Mutex::new(None)),
        };
        assert_eq!(handle.install_panic_hook(), Err(CrashEvidenceError::NotReady));
    }

    #[test]
    fn crash_evidence_handle_producers_do_not_wait_for_runtime_state_lock() {
        let queue = Arc::new(Mutex::new(None));
        let handle = CrashEvidenceHandle { queue: Arc::clone(&queue) };
        let guard = queue.lock().expect("queue lock");

        assert_eq!(handle.try_record(evidence(1)), Err(CrashEvidenceError::QueueBusy));
        assert_eq!(
            handle.try_record_worker_exit("worker", Some(1)),
            Err(CrashEvidenceError::QueueBusy)
        );
        assert_eq!(
            handle.try_record_process_exit("KiraUpdater", Some(1)),
            Err(CrashEvidenceError::QueueBusy)
        );
        assert_eq!(
            CrashEvidenceError::QueueBusy.code(),
            "diagnostics.queue_busy"
        );
        assert_eq!(
            CrashEvidenceError::QueueBusy.safe_message(),
            "Crash evidence is temporarily busy."
        );

        drop(guard);
    }

    #[test]
    fn caller_supplied_crash_evidence_is_canonicalized_to_its_kind() {
        let mut panic = evidence(55);
        panic.process_name = Some("unexpected-process".to_owned());
        panic.worker_name = Some("unexpected-worker".to_owned());
        panic.exit_code = Some(9);
        let panic = sanitize_crash_evidence(panic);
        assert_eq!(panic.kind, CrashEvidenceKind::Panic);
        assert_eq!(panic.process_name, None);
        assert_eq!(panic.worker_name, None);
        assert_eq!(panic.exit_code, None);
        assert_eq!(panic.payload_kind, PanicPayloadKind::String);
        assert!(panic.source_location_present);

        let mut child = evidence(56);
        child.kind = CrashEvidenceKind::ChildProcessExit;
        child.process_name = Some("KiraUpdater".to_owned());
        child.worker_name = Some("not-a-process-worker".to_owned());
        child.exit_code = Some(17);
        child.payload_kind = PanicPayloadKind::String;
        child.source_location_present = true;
        let child = sanitize_crash_evidence(child);
        assert_eq!(child.process_name.as_deref(), Some("KiraUpdater"));
        assert_eq!(child.worker_name, None);
        assert_eq!(child.exit_code, Some(17));
        assert_eq!(child.payload_kind, PanicPayloadKind::None);
        assert!(!child.source_location_present);
    }

    #[test]
    fn worker_and_child_process_exit_evidence_is_typed_nonblocking_and_redacted() {
        let sink = Arc::new(ExitEvidenceCollector { records: Mutex::new(Vec::new()) });
        let mut queue = CrashEvidenceQueue::new(4, sink.clone()).expect("queue");

        assert!(queue.try_record_worker_exit(r#"C:\Users\Alize\private\worker"#, Some(17)));
        assert!(queue.try_record_process_exit("KiraUpdater", Some(0)));
        assert!(queue.try_record_process_exit(r#"C:\Users\Alize\private\worker.exe"#, Some(1)));
        assert_eq!(queue.shutdown(), CrashEvidenceShutdown::Stopped);

        let records = sink.records.lock().expect("records");
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].kind, CrashEvidenceKind::NativeWorkerExit);
        assert_eq!(records[0].payload_kind, PanicPayloadKind::None);
        assert_eq!(records[0].exit_code, Some(17));
        assert_eq!(records[0].worker_name.as_deref(), Some("worker"));
        assert_ne!(records[0].thread_name, "worker");
        assert!(!records[0].source_location_present);
        assert_eq!(records[1].kind, CrashEvidenceKind::ChildProcessExit);
        assert_eq!(records[1].payload_kind, PanicPayloadKind::None);
        assert_eq!(records[1].exit_code, Some(0));
        assert_eq!(records[1].process_name.as_deref(), Some("KiraUpdater"));
        assert_ne!(records[1].thread_name, "KiraUpdater");
        assert_eq!(records[2].kind, CrashEvidenceKind::ChildProcessExit);
        assert_eq!(records[2].exit_code, Some(1));
        assert_eq!(records[2].process_name.as_deref(), Some("worker"));
    }

    struct PanicOnceSink {
        calls: AtomicUsize,
        delivered: SyncSender<u64>,
    }

    impl CrashEvidenceSink for PanicOnceSink {
        fn record(&self, evidence: &CrashEvidence) -> Result<(), ()> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("simulated crash evidence sink failure");
            }
            self.delivered.send(evidence.sequence).map_err(|_| ())
        }
    }

    #[test]
    fn sink_panic_isolated_and_worker_processes_later_evidence() {
        let (delivered_tx, delivered_rx) = sync_channel(1);
        let sink = Arc::new(PanicOnceSink {
            calls: AtomicUsize::new(0),
            delivered: delivered_tx,
        });
        let mut queue = CrashEvidenceQueue::new(2, sink).expect("queue");

        assert!(queue.try_record(evidence(1)));
        assert!(queue.try_record(evidence(2)));
        assert_eq!(
            delivered_rx.recv_timeout(Duration::from_secs(1)).expect("second record delivered"),
            2
        );
        assert_eq!(queue.sink_failure_count(), 1);
        assert_eq!(queue.shutdown(), CrashEvidenceShutdown::Stopped);
    }

    #[test]
    fn shutdown_timeout_accepts_maximum_duration_without_overflow() {
        let sink = Arc::new(BlockingSink {
            started: sync_channel(1).0,
            release: Mutex::new(channel().1),
            records: Mutex::new(Vec::new()),
        });
        let mut queue = CrashEvidenceQueue::new(1, sink).expect("queue");
        assert_eq!(
            queue.shutdown_timeout(Duration::MAX),
            CrashEvidenceShutdown::Stopped
        );
    }

    #[test]
    fn shutdown_returns_by_deadline_when_a_sink_never_returns() {
        let (started_tx, started_rx) = sync_channel(1);
        let (release_tx, release_rx) = channel();
        let (finished_tx, finished_rx) = sync_channel(1);
        let sink = Arc::new(UnresponsiveSink {
            started: started_tx,
            release: Mutex::new(release_rx),
            finished: finished_tx,
            calls: std::sync::atomic::AtomicUsize::new(0),
        });
        let mut queue = CrashEvidenceQueue::new(1, sink.clone()).expect("queue");
        assert!(queue.try_record(evidence(1)));
        started_rx.recv_timeout(Duration::from_secs(1)).expect("sink started");
        assert!(queue.try_record(evidence(2))); // fill the bounded queue behind the blocked callback

        let started_at = Instant::now();
        let outcome = queue.shutdown_timeout(Duration::from_millis(50));
        assert_eq!(outcome, CrashEvidenceShutdown::TimedOut);
        assert!(started_at.elapsed() < Duration::from_secs(1));

        release_tx.send(()).expect("release blocked sink");
        finished_rx.recv_timeout(Duration::from_secs(1)).expect("sink returned");
        thread::sleep(Duration::from_millis(30));
        assert_eq!(sink.calls.load(Ordering::Acquire), 1); // queued evidence is abandoned after timeout
        assert!(!queue.try_record(evidence(3))); // shutdown closes admission
    }

    #[test]
    fn crash_evidence_file_sink_errors_have_typed_safe_envelopes() {
        let cases = [
            (
                CrashEvidenceFileSinkError::InvalidLimit,
                "diagnostics.crash_evidence.invalid_limit",
            ),
            (
                CrashEvidenceFileSinkError::FileUnavailable,
                "diagnostics.crash_evidence.file_unavailable",
            ),
            (
                CrashEvidenceFileSinkError::ExistingFileTooLarge,
                "diagnostics.crash_evidence.file_too_large",
            ),
            (
                CrashEvidenceFileSinkError::IncompleteLastRecord,
                "diagnostics.crash_evidence.incomplete_last_record",
            ),
            (
                CrashEvidenceFileSinkError::MalformedRecord,
                "diagnostics.crash_evidence.malformed_record",
            ),
        ];

        for (error, expected_code) in cases {
            assert_eq!(error.code(), expected_code);
            assert!(!error.safe_message().contains("A:"));
            assert!(!error.safe_message().contains("/"));
        }
    }

    #[test]
    fn jsonl_crash_evidence_sink_rejects_invalid_limits_and_oversized_files() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-limit-{}-{}.jsonl",
            std::process::id(),
            NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"existing-data").expect("write oversized fixture");
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .expect("open oversized fixture");

        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, 0),
            Err(CrashEvidenceFileSinkError::InvalidLimit)
        ));

        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .expect("reopen oversized fixture for maximum limit");
        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, MAX_CRASH_EVIDENCE_FILE_BYTES + 1),
            Err(CrashEvidenceFileSinkError::InvalidLimit)
        ));

        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(&path)
            .expect("reopen oversized fixture");
        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, 4),
            Err(CrashEvidenceFileSinkError::ExistingFileTooLarge)
        ));

        fs::remove_file(path).expect("remove oversized fixture");
    }

    #[test]
    fn jsonl_crash_evidence_sink_rejects_malformed_existing_records() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-malformed-{}-{}.jsonl",
            std::process::id(),
            NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"{not-json}\n").expect("write malformed JSONL");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open malformed JSONL");
        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, 1024),
            Err(CrashEvidenceFileSinkError::MalformedRecord)
        ));
        fs::remove_file(path).expect("remove malformed JSONL");
    }

    #[test]
    fn jsonl_crash_evidence_sink_rejects_incomplete_trailing_record() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-incomplete-{}-{}.jsonl",
            std::process::id(),
            NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"{\"sequence\":42").expect("write incomplete JSONL tail");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open incomplete JSONL file");
        assert!(matches!(
            JsonlCrashEvidenceFileSink::new(file, 1024),
            Err(CrashEvidenceFileSinkError::IncompleteLastRecord)
        ));
        fs::remove_file(path).expect("remove incomplete JSONL file");
    }

    #[test]
    fn jsonl_crash_evidence_file_sink_persists_with_a_hard_size_limit() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-{}-{}.jsonl",
            std::process::id(),
            NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create crash evidence file");
        let mut record = evidence(42);
        record.kind = CrashEvidenceKind::ChildProcessExit;
        record.thread_name = r#"C:\Users\Alize\private"#.to_owned();
        record.process_name = Some("KiraUpdater".to_owned());
        record.exit_code = Some(17);
        let safe_record = sanitize_crash_evidence(record.clone());

        let mut worker_record = evidence(43);
        worker_record.kind = CrashEvidenceKind::NativeWorkerExit;
        worker_record.thread_name = "KiraMemory".to_owned();
        worker_record.worker_name = Some("vector-indexer".to_owned());
        worker_record.payload_kind = PanicPayloadKind::None;
        worker_record.source_location_present = false;
        worker_record.exit_code = Some(0);
        let safe_worker_record = sanitize_crash_evidence(worker_record.clone());

        let child_bytes = serde_json::to_vec(&safe_record).expect("serialize process record").len() as u64;
        let worker_bytes = serde_json::to_vec(&safe_worker_record).expect("serialize worker record").len() as u64;
        let max_bytes = child_bytes + worker_bytes + 2;
        let sink = JsonlCrashEvidenceFileSink::new(file, max_bytes).expect("bounded file sink");

        assert!(sink.record(&record).is_ok());
        assert!(sink.record(&worker_record).is_ok());
        assert!(sink.record(&record).is_err()); // capacity exhaustion closes the sink
        assert!(sink.record(&record).is_err()); // a closed sink rejects all later records
        drop(sink);

        let contents = fs::read_to_string(&path).expect("read persisted evidence");
        let mut lines = contents.lines();
        assert_eq!(lines.clone().count(), 2);
        let restored: CrashEvidence = serde_json::from_str(lines.next().expect("process record"))
            .expect("JSONL process record");
        let restored_worker: CrashEvidence = serde_json::from_str(lines.next().expect("worker record"))
            .expect("JSONL worker record");
        assert!(lines.next().is_none());
        assert_eq!(restored, safe_record);
        assert_eq!(restored.thread_name, "worker");
        assert_eq!(restored.kind, CrashEvidenceKind::ChildProcessExit);
        assert_eq!(restored.process_name.as_deref(), Some("KiraUpdater"));
        assert_eq!(restored.worker_name, None);
        assert_eq!(restored.exit_code, Some(17));
        assert_eq!(restored_worker, safe_worker_record);
        assert_eq!(restored_worker.thread_name, "KiraMemory");
        assert_eq!(restored_worker.worker_name.as_deref(), Some("vector-indexer"));
        assert_eq!(restored_worker.process_name, None);
        assert_eq!(restored_worker.kind, CrashEvidenceKind::NativeWorkerExit);
        assert_eq!(restored_worker.payload_kind, PanicPayloadKind::None);
        assert_eq!(restored_worker.exit_code, Some(0));
        fs::remove_file(path).expect("remove test evidence file");
    }

    #[test]
    fn crash_evidence_jsonl_sink_reopens_valid_file_and_appends_next_record() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-reopen-{}-{}.jsonl",
            std::process::id(),
            NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create crash evidence file");
        let sink = JsonlCrashEvidenceFileSink::new(file, 4096).expect("initial sink");
        assert!(sink.record(&evidence(41)).is_ok());
        drop(sink);

        let mut file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("reopen crash evidence file");
        file.seek(SeekFrom::End(0)).expect("position crash evidence handle at EOF");
        let reopened = JsonlCrashEvidenceFileSink::new(file, 4096).expect("reopened sink");
        assert!(reopened.record(&evidence(42)).is_ok());
        drop(reopened);

        let contents = fs::read_to_string(&path).expect("read JSONL");
        let records = contents.lines()
            .map(|line| serde_json::from_str::<CrashEvidence>(line).expect("valid JSONL record"))
            .collect::<Vec<_>>();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].sequence, 41);
        assert_eq!(records[1].sequence, 42);
        fs::remove_file(path).expect("remove JSONL");
    }

    #[test]
    fn crash_evidence_jsonl_sink_fails_closed_when_file_changes_externally() {
        use std::fs::{self, OpenOptions};
        use std::io::Write;

        let path = std::env::temp_dir().join(format!(
            "kira-crash-evidence-external-{}-{}.jsonl",
            std::process::id(),
            NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create crash evidence file");
        let sink = JsonlCrashEvidenceFileSink::new(file, 1024).expect("file sink");

        let mut external = OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open external writer");
        external.write_all(b"external append\\n").expect("append externally");
        drop(external);
        let external_size = fs::metadata(&path).expect("metadata").len();

        assert!(sink.record(&evidence(1)).is_err());
        assert!(sink.record(&evidence(2)).is_err()); // the first mismatch latches the sink closed
        drop(sink);
        assert_eq!(fs::metadata(&path).expect("metadata").len(), external_size);
        fs::remove_file(path).expect("remove test evidence file");
    }

    #[test]
    fn panic_payload_text_is_never_serialized_into_crash_evidence() {
        let secret = String::from("PRIVATE_PANIC_PAYLOAD_MUST_NOT_BE_STORED");
        let evidence = CrashEvidence::from_panic(&secret as &(dyn Any + Send), true);
        let json = serde_json::to_string(&evidence).expect("serialize metadata-only evidence");

        assert_eq!(evidence.kind, CrashEvidenceKind::Panic);
        assert_eq!(evidence.payload_kind, PanicPayloadKind::String);
        assert!(evidence.source_location_present);
        assert_eq!(evidence.process_name, None);
        assert!(!json.contains(&secret));
        assert!(!json.contains("PRIVATE_PANIC_PAYLOAD_MUST_NOT_BE_STORED"));
    }

    #[test]
    fn legacy_crash_evidence_json_defaults_to_panic_without_exit_code() {
        let legacy = r#"{"sequence":7,"captured_at_unix_ms":123,"thread_name":"worker","payload_kind":"string","source_location_present":false}"#;
        let restored: CrashEvidence =
            serde_json::from_str(legacy).expect("legacy crash evidence remains readable");
        assert_eq!(restored.kind, CrashEvidenceKind::Panic);
        assert_eq!(restored.process_name, None);
        assert_eq!(restored.worker_name, None);
        assert_eq!(restored.exit_code, None);
        assert_eq!(restored.sequence, 7);
    }

    #[test]
    fn thread_names_are_bounded_and_redacted_to_safe_ascii() {
        assert_eq!(sanitize_thread_name("Kira/voice:private"), "worker");
        assert_eq!(sanitize_thread_name(r#"C:\Users\Alize\Kira"#), "worker");
        assert_eq!(sanitize_thread_name("thread-secret-token"), "worker");
        assert_eq!(sanitize_thread_name("KiraCrashEvidence"), "KiraCrashEvidence");
        assert_eq!(sanitize_thread_name(&"x".repeat(100)).len(), 64);
        assert_eq!(sanitize_thread_name(&format!("token{}", "x".repeat(100_000))), "worker");
        assert_eq!(sanitize_thread_name(&"x".repeat(100_000)).len(), 64);
    }

    #[test]
    fn invalid_queue_capacities_are_rejected() {
        let sink = Arc::new(BlockingSink {
            started: sync_channel(1).0,
            release: Mutex::new(channel().1),
            records: Mutex::new(Vec::new()),
        });
        assert!(matches!(
            CrashEvidenceQueue::new(0, sink),
            Err(CrashEvidenceError::InvalidCapacity)
        ));
    }
}
