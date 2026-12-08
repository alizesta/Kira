//! Privacy-preserving, bounded Rust panic evidence capture.
//! Panic payloads, source paths and line contents are intentionally never recorded.

use crate::Service;
use kira_core::boundary::IntoEnvelope;
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_CRASH_ID: AtomicU64 = AtomicU64::new(1);
static PANIC_HOOK_INSTALLED: OnceLock<()> = OnceLock::new();

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanicPayloadKind {
    String,
    NonString,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CrashEvidence {
    pub sequence: u64,
    pub captured_at_unix_ms: u64,
    pub thread_name: String,
    pub payload_kind: PanicPayloadKind,
    pub source_location_present: bool,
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
            sequence: NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed),
            captured_at_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_millis().min(u128::from(u64::MAX)) as u64)
                .unwrap_or(0),
            thread_name,
            payload_kind,
            source_location_present,
        }
    }
}

fn sanitize_thread_name(value: &str) -> String {
    value.chars()
        .take(64)
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

pub trait CrashEvidenceSink: Send + Sync + 'static {
    /// Implementations must be bounded; they run on the evidence worker, never in the panic hook.
    fn record(&self, evidence: &CrashEvidence) -> Result<(), ()>;
}

enum CrashMessage {
    Evidence(CrashEvidence),
    Stop,
}

pub struct CrashEvidenceQueue {
    sender: SyncSender<CrashMessage>,
    dropped: Arc<AtomicU64>,
    sink_failures: Arc<AtomicU64>,
    worker: Option<JoinHandle<()>>,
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
        let worker = thread::Builder::new()
            .name("KiraCrashEvidence".to_owned())
            .spawn(move || {
                while let Ok(message) = receiver.recv() {
                    match message {
                        CrashMessage::Evidence(evidence) => {
                            let result = std::panic::catch_unwind(AssertUnwindSafe(|| sink.record(&evidence)));
                            if !matches!(result, Ok(Ok(()))) {
                                worker_failures.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        CrashMessage::Stop => break,
                    }
                }
            })
            .map_err(|_| CrashEvidenceError::WorkerUnavailable)?;
        Ok(Self {
            sender,
            dropped,
            sink_failures,
            worker: Some(worker),
        })
    }

    /// Non-blocking producer API suitable for panic hooks and native worker callbacks.
    pub fn try_record(&self, evidence: CrashEvidence) -> bool {
        match self.sender.try_send(CrashMessage::Evidence(evidence)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    pub fn dropped_count(&self) -> u64 {
        self.dropped.load(Ordering::Acquire)
    }

    pub fn sink_failure_count(&self) -> u64 {
        self.sink_failures.load(Ordering::Acquire)
    }

    /// Installs one process-wide hook. Raw panic text and source paths are not forwarded.
    pub fn install_panic_hook(&self) -> Result<(), CrashEvidenceError> {
        PANIC_HOOK_INSTALLED
            .set(())
            .map_err(|_| CrashEvidenceError::AlreadyInstalled)?;
        let sender = self.sender.clone();
        let dropped = Arc::clone(&self.dropped);
        std::panic::set_hook(Box::new(move |info| {
            let evidence = CrashEvidence::from_panic(info.payload(), info.location().is_some());
            if sender.try_send(CrashMessage::Evidence(evidence)).is_err() {
                dropped.fetch_add(1, Ordering::Relaxed);
            }
        }));
        Ok(())
    }

    pub fn shutdown(&mut self) {
        if self.worker.is_none() {
            return;
        }
        let _ = self.sender.send(CrashMessage::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for CrashEvidenceQueue {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Clone)]
pub struct CrashEvidenceHandle {
    queue: Arc<Mutex<Option<CrashEvidenceQueue>>>,
}

impl CrashEvidenceHandle {
    pub fn try_record(&self, evidence: CrashEvidence) -> Result<bool, CrashEvidenceError> {
        let guard = self.queue.lock().map_err(|_| CrashEvidenceError::LockPoisoned)?;
        let queue = guard.as_ref().ok_or(CrashEvidenceError::NotReady)?;
        Ok(queue.try_record(evidence))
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
    queue: Arc<Mutex<Option<CrashEvidenceQueue>>>,
}

impl CrashEvidenceRuntimeService {
    pub fn new(capacity: usize, sink: Arc<dyn CrashEvidenceSink>) -> Self {
        Self {
            capacity,
            sink,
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
        let mut guard = self.queue.lock().map_err(|_| "crash evidence lock is poisoned".to_owned())?;
        if guard.is_some() {
            return Ok(());
        }
        let queue = CrashEvidenceQueue::new(self.capacity, Arc::clone(&self.sink))
            .map_err(|error| error.to_string())?;
        queue.install_panic_hook().map_err(|error| error.to_string())?;
        *guard = Some(queue);
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.queue.lock().map_err(|_| "crash evidence lock is poisoned".to_owned())?
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "crash evidence recovery did not initialize its queue".to_owned())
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
    LockPoisoned,
    WorkerUnavailable,
    AlreadyInstalled,
}

impl std::fmt::Display for CrashEvidenceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidCapacity => "crash evidence queue capacity is invalid",
            Self::NotReady => "crash evidence queue is not ready",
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
            Self::LockPoisoned => "diagnostics.state_unavailable",
            Self::WorkerUnavailable => "diagnostics.worker_unavailable",
            Self::AlreadyInstalled => "diagnostics.panic_hook_installed",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidCapacity => "The crash evidence queue capacity is invalid.",
            Self::NotReady => "The crash evidence queue is not ready.",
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
            sequence,
            captured_at_unix_ms: 1,
            thread_name: "test_worker".into(),
            payload_kind: PanicPayloadKind::String,
            source_location_present: true,
        }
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
        queue.shutdown();
        let records = sink.records.lock().expect("records");
        assert_eq!(records.iter().map(|record| record.sequence).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn thread_names_are_bounded_and_redacted_to_safe_ascii() {
        assert_eq!(sanitize_thread_name("Kira/voice:private"), "Kira_voice_private");
        assert_eq!(sanitize_thread_name(&"x".repeat(100)).len(), 64);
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
