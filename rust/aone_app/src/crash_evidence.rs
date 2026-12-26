//! Privacy-preserving, bounded Rust panic evidence capture.
//! Panic payloads, source paths and line contents are intentionally never recorded.

use crate::Service;
use aone_core::boundary::IntoEnvelope;
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{
    channel, sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError,
};
use std::sync::{Arc, Mutex, OnceLock, TryLockError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod queue;
mod sanitizer;
mod worker;

pub use queue::*;
pub use sanitizer::*;
pub use worker::*;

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


pub trait CrashEvidenceSink: Send + Sync + 'static {
    /// Implementations must be bounded; they run on the evidence worker, never in the panic hook.
    fn record(&self, evidence: &CrashEvidence) -> Result<(), ()>;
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
            handle.try_record_process_exit("AOneUpdater", Some(1)),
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
    fn worker_exit_policy_ignores_normal_shutdown_and_marks_unwinding_abnormal() {
        assert_eq!(abnormal_worker_exit(false, None), None);
        assert_eq!(abnormal_worker_exit(false, Some(0)), None);
        assert_eq!(abnormal_worker_exit(false, Some(23)), Some(23));
        assert_eq!(abnormal_worker_exit(true, None), Some(1));
        assert_eq!(abnormal_worker_exit(true, Some(0)), Some(1));
        assert_eq!(abnormal_worker_exit(true, Some(7)), Some(7));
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
        child.process_name = Some("AOneUpdater".to_owned());
        child.worker_name = Some("not-a-process-worker".to_owned());
        child.exit_code = Some(17);
        child.payload_kind = PanicPayloadKind::String;
        child.source_location_present = true;
        let child = sanitize_crash_evidence(child);
        assert_eq!(child.process_name.as_deref(), Some("AOneUpdater"));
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
        assert!(queue.try_record_process_exit("AOneUpdater", Some(0)));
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
        assert_eq!(records[1].process_name.as_deref(), Some("AOneUpdater"));
        assert_ne!(records[1].thread_name, "AOneUpdater");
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
        assert_eq!(sanitize_thread_name("AOne/voice:private"), "worker");
        assert_eq!(sanitize_thread_name(r#"C:\Users\Alize\AOne"#), "worker");
        assert_eq!(sanitize_thread_name("thread-secret-token"), "worker");
        assert_eq!(sanitize_thread_name("worker-api\u{200b}_key-value"), "worker");
        assert_eq!(sanitize_thread_name("worker-se\u{200b}cret-value"), "worker");
        assert_eq!(sanitize_thread_name("worker-auth\u{200b}orization-value"), "worker");
        assert_eq!(sanitize_thread_name("worker-bearer-value"), "worker");
        assert_eq!(sanitize_thread_name("AOneCrashEvidence"), "AOneCrashEvidence");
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
