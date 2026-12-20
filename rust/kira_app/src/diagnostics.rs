//! Bounded application health and fault diagnostics (KRP-026).
//!
//! Probes are explicit read-only callbacks. Each component gets exactly one worker and
//! a one-item request queue; a timed-out probe remains occupied until it really exits.
//! Missing, late, invalid and panicking evidence is UNKNOWN, never HEALTHY.

mod faults;
mod handle;
mod probe_worker;
mod service;

use faults::*;
pub use service::*;

use crate::crash_evidence::CrashEvidenceHandle;
use crate::Service;
use kira_core::boundary::IntoEnvelope;
use kira_core::kernel::CorrelationId;
use kira_core::telemetry::{self, RuntimeEvent};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, TryLockError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_PROBES: usize = 64;
const MAX_HISTORY: usize = 256;
const MAX_METRICS: usize = 64;
const PROBE_WORKER_STOP_GRACE: Duration = Duration::from_millis(100);
const REPEAT_EVENT_INTERVAL: Duration = Duration::from_secs(60);
const NO_DIAGNOSTICS_DEPENDENCIES: &[&str] = &[];
const CRASH_EVIDENCE_DEPENDENCIES: &[&str] = &["crash_evidence"];
static NEXT_DIAGNOSTIC_ID: AtomicU64 = AtomicU64::new(1);

fn unix_millis() -> u64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(value) => value.as_millis().min(u128::from(u64::MAX)) as u64,
        Err(_) => 0,
    }
}

fn next_id(prefix: &str) -> String {
    let sequence = NEXT_DIAGNOSTIC_ID.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{sequence}", unix_millis())
}

fn contains_secret_canary_marker(value: &str) -> bool {
    let normalized = value.to_ascii_lowercase();
    [
        "canary",
        "api_key",
        "api-key",
        "access_token",
        "refresh_token",
        "client_secret",
        "private_key",
        "password",
    ]
    .iter()
    .any(|marker| normalized.contains(marker))
        || normalized.starts_with("sk-")
        || normalized.starts_with("ghp_")
        || normalized.starts_with("gho_")
        || normalized.starts_with("xoxb-")
        || normalized.starts_with("xoxp-")
        || normalized.starts_with("aiza")
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !contains_secret_canary_marker(value)
        && value.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_alphanumeric()
                || (index > 0 && matches!(byte, b'_' | b'-' | b'.' | b':'))
        })
}

fn valid_reason(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !contains_secret_canary_marker(value)
        && value.as_bytes()[0].is_ascii_uppercase()
        && value.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HealthStatus {
    Healthy,
    Degraded,
    Unhealthy,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DiagnosticsPhase {
    Built,
    Recovered,
    Ready,
    Stopping,
    Stopped,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProbeResult {
    pub status: HealthStatus,
    pub reason_code: String,
    /// Confidence in thousandths (0..=1000), avoiding non-finite floats in contracts.
    pub confidence_milli: u16,
    pub severity: Option<Severity>,
}

impl ProbeResult {
    pub fn new(
        status: HealthStatus,
        reason_code: impl Into<String>,
        confidence_milli: u16,
        severity: Option<Severity>,
    ) -> Result<Self, DiagnosticsError> {
        let reason_code = reason_code.into();
        if !valid_reason(&reason_code) || confidence_milli > 1000 {
            return Err(DiagnosticsError::InvalidProbeResult);
        }
        Ok(Self {
            status,
            reason_code,
            confidence_milli,
            severity,
        })
    }

    pub fn healthy() -> Self {
        Self {
            status: HealthStatus::Healthy,
            reason_code: "OK".to_owned(),
            confidence_milli: 1000,
            severity: Some(Severity::Info),
        }
    }
}

type ProbeCallback = Arc<dyn Fn() -> ProbeResult + Send + Sync + 'static>;

#[derive(Clone)]
pub struct HealthProbe {
    pub component_id: String,
    pub timeout: Duration,
    pub critical: bool,
    callback: ProbeCallback,
}

impl HealthProbe {
    pub fn new<F>(
        component_id: impl Into<String>,
        timeout: Duration,
        critical: bool,
        callback: F,
    ) -> Result<Self, DiagnosticsError>
    where
        F: Fn() -> ProbeResult + Send + Sync + 'static,
    {
        let component_id = component_id.into();
        if !valid_identifier(&component_id)
            || timeout < Duration::from_millis(50)
            || timeout > Duration::from_secs(60)
        {
            return Err(DiagnosticsError::InvalidProbe);
        }
        Ok(Self {
            component_id,
            timeout,
            critical,
            callback: Arc::new(callback),
        })
    }
}

struct ProbeTask {
    reply: SyncSender<ProbeCompletion>,
}

enum ProbeCommand {
    Run(ProbeTask),
    Stop,
}

#[derive(Debug, PartialEq)]
struct ProbeCompletion {
    result: Option<ProbeResult>,
    error_code: Option<&'static str>,
    duration_ms: u64,
}

struct ProbeWorker {
    probe: HealthProbe,
    sender: SyncSender<ProbeCommand>,
    busy: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
}

struct ProbeWorkerExitGuard {
    busy: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    crash_evidence: Option<CrashEvidenceHandle>,
    worker_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProbeObservation {
    pub component_id: String,
    pub status: HealthStatus,
    pub reason_code: String,
    pub critical: bool,
    pub confidence_milli: u16,
    pub severity: Severity,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HealthMetric {
    pub name: String,
    pub value: Option<i64>,
    pub unit: String,
    pub reason_code: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HealthSnapshot {
    pub schema_version: u32,
    pub snapshot_id: String,
    pub captured_at_unix_ms: u64,
    pub overall: HealthStatus,
    pub correlation_id: CorrelationId,
    pub components: Vec<ProbeObservation>,
    pub complete: bool,
    pub stale: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FaultEventType {
    FaultDetected,
    FaultRepeated,
    FaultReopened,
    FaultRecovered,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HealthEvent {
    pub event_id: String,
    pub event_type: FaultEventType,
    pub fault_id: String,
    pub component_id: String,
    pub reason_code: String,
    pub severity: Severity,
    pub confidence_milli: u16,
    pub occurred_at_unix_ms: u64,
    pub occurrence_count: u64,
    pub suppressed_count: u64,
    pub correlation_id: CorrelationId,
}

#[derive(Clone, Debug)]
pub struct DiagnosticRecord {
    pub fault_id: String,
    pub component_id: String,
    pub reason_code: String,
    pub status: HealthStatus,
    pub severity: Severity,
    pub confidence_milli: u16,
    pub first_seen_unix_ms: u64,
    pub last_seen_unix_ms: u64,
    pub occurrence_count: u64,
    pub suppressed_count: u64,
    pub active: bool,
    last_emitted: Instant,
}

#[derive(Clone, Debug)]
pub struct HealthRun {
    pub snapshot: HealthSnapshot,
    pub observations: Vec<ProbeObservation>,
    pub metrics: Vec<HealthMetric>,
    pub events: Vec<HealthEvent>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiagnosticsStatus {
    pub phase: DiagnosticsPhase,
    pub registered_probes: usize,
    pub running_probes: usize,
    pub last_snapshot_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DiagnosticsError {
    NotReady,
    Closed,
    InvalidProbe,
    InvalidProbeResult,
    InvalidIdentifier,
    InvalidCorrelation,
    DuplicateProbe,
    ProbeLimitReached,
    WorkerUnavailable,
    ProbeStillRunning,
    LockPoisoned,
}

impl std::fmt::Display for DiagnosticsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReady => f.write_str("Diagnostics service is not ready"),
            Self::Closed => f.write_str("Diagnostics service is closed"),
            Self::InvalidProbe => f.write_str("Health probe configuration is invalid"),
            Self::InvalidProbeResult => f.write_str("Health probe result is invalid"),
            Self::InvalidIdentifier => f.write_str("Diagnostic identifier is invalid"),
            Self::InvalidCorrelation => f.write_str("Diagnostic correlation identifier is invalid"),
            Self::DuplicateProbe => f.write_str("Health probe is already registered"),
            Self::ProbeLimitReached => f.write_str("Health probe registry is full"),
            Self::WorkerUnavailable => f.write_str("Health probe worker could not be started"),
            Self::ProbeStillRunning => f.write_str("A health probe is still running"),
            Self::LockPoisoned => f.write_str("Diagnostics state is unavailable"),
        }
    }
}

impl std::error::Error for DiagnosticsError {}

impl IntoEnvelope for DiagnosticsError {
    fn code(&self) -> &'static str {
        match self {
            Self::NotReady => "diagnostics.not_ready",
            Self::Closed => "diagnostics.closed",
            Self::InvalidProbe | Self::InvalidProbeResult => "diagnostics.invalid_probe",
            Self::InvalidIdentifier => "diagnostics.invalid_identifier",
            Self::InvalidCorrelation => "diagnostics.invalid_correlation",
            Self::DuplicateProbe => "diagnostics.duplicate_probe",
            Self::ProbeLimitReached => "diagnostics.probe_limit",
            Self::WorkerUnavailable => "diagnostics.worker_unavailable",
            Self::ProbeStillRunning => "diagnostics.probe_running",
            Self::LockPoisoned => "diagnostics.state_unavailable",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::NotReady => "Diagnostics is not ready.",
            Self::Closed => "Diagnostics is closed.",
            Self::InvalidProbe | Self::InvalidProbeResult => "The health probe is invalid.",
            Self::InvalidIdentifier => "The diagnostic identifier is invalid.",
            Self::InvalidCorrelation => "The diagnostic correlation identifier is invalid.",
            Self::DuplicateProbe => "The health probe is already registered.",
            Self::ProbeLimitReached => "The health probe limit has been reached.",
            Self::WorkerUnavailable => "The health probe worker is unavailable.",
            Self::ProbeStillRunning => "A previous health probe is still running.",
            Self::LockPoisoned => "Diagnostics is temporarily unavailable.",
        }
    }
}

struct DiagnosticsState {
    phase: DiagnosticsPhase,
    last_run: Option<HealthRun>,
    records: VecDeque<DiagnosticRecord>,
    events: VecDeque<HealthEvent>,
    metrics: BTreeMap<String, HealthMetric>,
}

struct SharedDiagnostics {
    state: Mutex<DiagnosticsState>,
    probes: Mutex<BTreeMap<String, Arc<ProbeWorker>>>,
    check_gate: Mutex<()>,
    crash_evidence: Option<CrashEvidenceHandle>,
}

#[derive(Clone)]
pub struct DiagnosticsHandle {
    shared: Arc<SharedDiagnostics>,
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Phase, RuntimeBuilder};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn ready_service() -> (DiagnosticsHandle, crate::Runtime) {
        let service = DiagnosticsRuntimeService::new();
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();
        (handle, runtime)
    }

    struct CrashEvidenceCollector {
        sender: SyncSender<crate::crash_evidence::CrashEvidence>,
    }

    impl crate::crash_evidence::CrashEvidenceSink for CrashEvidenceCollector {
        fn record(&self, evidence: &crate::crash_evidence::CrashEvidence) -> Result<(), ()> {
            self.sender.send(evidence.clone()).map_err(|_| ())
        }
    }

    #[test]
    fn health_probe_worker_exit_is_reported_before_crash_evidence_shutdown() {
        let (evidence_tx, evidence_rx) = sync_channel(4);
        let crash_service = crate::crash_evidence::CrashEvidenceRuntimeService::new_without_panic_hook(
            4,
            Arc::new(CrashEvidenceCollector { sender: evidence_tx }),
        );
        let diagnostics_service =
            DiagnosticsRuntimeService::with_crash_evidence(crash_service.handle());
        let handle = diagnostics_service.handle();
        let mut runtime = RuntimeBuilder::new()
            .register(diagnostics_service)
            .register(crash_service)
            .build()
            .expect("Runtime");
        assert_eq!(runtime.start_order(), vec!["crash_evidence", "diagnostics"]);
        runtime.start().expect("Runtime start");

        handle.register_probe(
            "storage",
            Duration::from_secs(1),
            false,
            ProbeResult::healthy,
        ).expect("register probe");
        assert!(handle.unregister_probe("storage").expect("unregister probe"));

        // Normal unregister is managed lifecycle, not crash evidence.
        assert!(
            matches!(
                evidence_rx.recv_timeout(Duration::from_millis(100)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ),
            "normal worker stop must not emit crash evidence"
        );

        handle.register_probe(
            "shutdown_probe",
            Duration::from_secs(1),
            false,
            ProbeResult::healthy,
        ).expect("register shutdown probe");
        runtime.shutdown();
        assert!(
            matches!(
                evidence_rx.recv_timeout(Duration::from_millis(100)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ),
            "runtime shutdown must not emit crash evidence"
        );
    }

    #[test]
    fn worker_exit_guard_records_unwinding_as_abnormal_but_not_normal_drop() {
        let (evidence_tx, evidence_rx) = sync_channel(4);
        let crash_service = crate::crash_evidence::CrashEvidenceRuntimeService::new_without_panic_hook(
            4,
            Arc::new(CrashEvidenceCollector { sender: evidence_tx }),
        );
        let evidence = crash_service.handle();
        let mut runtime = RuntimeBuilder::new().register(crash_service).build().unwrap();
        runtime.start().unwrap();

        {
            let _guard = ProbeWorkerExitGuard {
                busy: Arc::new(AtomicBool::new(false)),
                alive: Arc::new(AtomicBool::new(true)),
                crash_evidence: Some(evidence.clone()),
                worker_name: "normal_worker".to_owned(),
            };
        }
        assert!(
            matches!(
                evidence_rx.recv_timeout(Duration::from_millis(100)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ),
            "normal drop must not emit crash evidence"
        );

        let result = catch_unwind(AssertUnwindSafe(|| {
            let _guard = ProbeWorkerExitGuard {
                busy: Arc::new(AtomicBool::new(false)),
                alive: Arc::new(AtomicBool::new(true)),
                crash_evidence: Some(evidence.clone()),
                worker_name: "panic_worker".to_owned(),
            };
            panic!("simulated worker panic");
        }));
        assert!(result.is_err());
        let record = evidence_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("unwinding worker crash evidence");
        assert_eq!(record.kind, crate::crash_evidence::CrashEvidenceKind::NativeWorkerExit);
        assert_eq!(record.worker_name.as_deref(), Some("panic_worker"));
        assert_eq!(record.process_name, None);
        assert_eq!(record.exit_code, Some(1));
        runtime.shutdown();
    }

    #[test]
    fn cancellable_health_check_returns_partial_evidence_without_dispatching_more_probes() {
        let (handle, mut runtime) = ready_service();
        let (started_tx, started_rx) = sync_channel(1);
        let (release_tx, release_rx) = sync_channel(1);
        let release_rx = Mutex::new(release_rx);
        let later_probe_runs = Arc::new(AtomicUsize::new(0));

        handle.register_probe(
            "blocked",
            Duration::from_secs(5),
            false,
            move || {
                let _ = started_tx.send(());
                let _ = release_rx.lock().ok().and_then(|receiver| receiver.recv().ok());
                ProbeResult::healthy()
            },
        ).expect("register blocked probe");

        let later_runs = Arc::clone(&later_probe_runs);
        handle.register_probe(
            "later",
            Duration::from_secs(1),
            false,
            move || {
                later_runs.fetch_add(1, Ordering::SeqCst);
                ProbeResult::healthy()
            },
        ).expect("register later probe");

        let cancel = Arc::new(AtomicBool::new(false));
        let checking = handle.clone();
        let checking_cancel = Arc::clone(&cancel);
        let (result_tx, result_rx) = sync_channel(1);
        let checker = thread::spawn(move || {
            let result = checking.check_health_cancellable(None, &checking_cancel);
            let _ = result_tx.send(result);
        });

        started_rx.recv_timeout(Duration::from_secs(1)).expect("blocked probe started");
        let cancelled_at = Instant::now();
        cancel.store(true, Ordering::Release);
        let run = result_rx.recv_timeout(Duration::from_millis(500))
            .expect("cancellation should release the health caller")
            .expect("partial health evidence should be returned");

        assert!(cancelled_at.elapsed() < Duration::from_millis(500));
        assert!(!run.snapshot.complete);
        assert!(run.observations.iter().all(|observation| {
            observation.reason_code == "PROBE_CANCELLED"
                || observation.status == HealthStatus::Healthy
        }));
        assert_eq!(later_probe_runs.load(Ordering::SeqCst), 0);

        release_tx.send(()).expect("release blocked probe");
        checker.join().expect("health checker thread");
        runtime.shutdown();
    }

    #[test]
    fn diagnostics_shutdown_is_bounded_when_probe_callback_ignores_stop() {
        let (handle, mut runtime) = ready_service();
        let (started_tx, started_rx) = sync_channel(1);
        let (release_tx, release_rx) = sync_channel(1);
        let release_rx = Mutex::new(release_rx);
        handle.register_probe(
            "blocked",
            Duration::from_secs(2),
            false,
            move || {
                let _ = started_tx.send(());
                let _ = release_rx.lock().ok().and_then(|receiver| receiver.recv().ok());
                ProbeResult::healthy()
            },
        ).expect("register blocked probe");

        let checking = handle.clone();
        let (result_tx, result_rx) = sync_channel(1);
        let checker = thread::spawn(move || {
            let _ = result_tx.send(checking.check_health(None));
        });
        started_rx.recv_timeout(Duration::from_secs(1)).expect("probe callback started");

        let shutdown_started = Instant::now();
        runtime.shutdown();
        let shutdown_elapsed = shutdown_started.elapsed();

        release_tx.send(()).expect("release blocked callback");
        let result = result_rx.recv_timeout(Duration::from_secs(1)).expect("health check result");
        assert!(matches!(result, Err(DiagnosticsError::NotReady)));
        checker.join().expect("health checker thread");
        assert!(shutdown_elapsed < Duration::from_millis(500));
    }

    #[test]
    fn probe_configuration_and_results_fail_closed_at_input_boundaries() {
        assert!(matches!(
            HealthProbe::new("../private", Duration::from_secs(1), false, ProbeResult::healthy),
            Err(DiagnosticsError::InvalidProbe)
        ));
        assert!(matches!(
            HealthProbe::new("storage", Duration::from_millis(49), false, ProbeResult::healthy),
            Err(DiagnosticsError::InvalidProbe)
        ));
        assert!(matches!(
            HealthProbe::new("storage", Duration::from_secs(61), false, ProbeResult::healthy),
            Err(DiagnosticsError::InvalidProbe)
        ));
        assert!(HealthProbe::new(
            "storage.core-1",
            Duration::from_millis(50),
            false,
            ProbeResult::healthy
        ).is_ok());
        assert!(HealthProbe::new(
            "a".repeat(128),
            Duration::from_millis(50),
            false,
            ProbeResult::healthy
        ).is_ok());
        assert!(matches!(
            HealthProbe::new(
                "a".repeat(129),
                Duration::from_millis(50),
                false,
                ProbeResult::healthy
            ),
            Err(DiagnosticsError::InvalidProbe)
        ));

        assert!(matches!(
            ProbeResult::new(HealthStatus::Healthy, "lowercase", 1000, None),
            Err(DiagnosticsError::InvalidProbeResult)
        ));
        assert!(matches!(
            ProbeResult::new(HealthStatus::Healthy, "API_KEY_CANARY", 1000, None),
            Err(DiagnosticsError::InvalidProbeResult)
        ));
        assert!(matches!(
            ProbeResult::new(HealthStatus::Healthy, "OK", 1001, None),
            Err(DiagnosticsError::InvalidProbeResult)
        ));
        assert!(ProbeResult::new(HealthStatus::Healthy, "OK", 1000, None).is_ok());
        assert!(ProbeResult::new(HealthStatus::Healthy, "A".repeat(64), 1000, None).is_ok());
        assert!(matches!(
            ProbeResult::new(HealthStatus::Healthy, "A".repeat(65), 1000, None),
            Err(DiagnosticsError::InvalidProbeResult)
        ));

        let (handle, mut runtime) = ready_service();
        assert!(handle.set_queue_depth("worker.queue_1", 1_000_000).is_ok());
        assert_eq!(
            handle.set_queue_depth("worker.queue_1", 1_000_001),
            Err(DiagnosticsError::InvalidIdentifier)
        );
        assert_eq!(
            handle.set_queue_depth("../private", 1),
            Err(DiagnosticsError::InvalidIdentifier)
        );
        assert!(handle.set_external_metric(&"m".repeat(128), 1, &"u".repeat(32)).is_ok());
        assert_eq!(
            handle.set_external_metric(&"m".repeat(129), 1, "items"),
            Err(DiagnosticsError::InvalidIdentifier)
        );
        assert_eq!(
            handle.set_external_metric("memory_usage", 1, &"u".repeat(33)),
            Err(DiagnosticsError::InvalidIdentifier)
        );
        assert_eq!(
            handle.set_external_metric("memory_usage", 1, "items per second"),
            Err(DiagnosticsError::InvalidIdentifier)
        );
        runtime.shutdown();
    }

    #[test]
    fn diagnostic_probe_rejects_secret_canary_reason_text_and_emits_only_safe_codes() {
        const CANARY: &str = "OPENAI_API_KEY_CANARY_SECRET-private";
        assert!(matches!(
            HealthProbe::new(CANARY, Duration::from_secs(1), false, ProbeResult::healthy),
            Err(DiagnosticsError::InvalidProbe)
        ));
        let (handle, mut runtime) = ready_service();
        assert_eq!(
            handle.set_external_metric(CANARY, 1, "items"),
            Err(DiagnosticsError::InvalidIdentifier)
        );
        assert_eq!(
            handle.set_external_metric("memory_usage", 1, CANARY),
            Err(DiagnosticsError::InvalidIdentifier)
        );
        assert_eq!(
            handle.set_queue_depth(CANARY, 1),
            Err(DiagnosticsError::InvalidIdentifier)
        );
        assert_eq!(
            handle.check_health(Some(CANARY)).err(),
            Some(DiagnosticsError::InvalidCorrelation)
        );
        handle.register_probe("provider", Duration::from_secs(1), true, || ProbeResult {
            status: HealthStatus::Unhealthy,
            reason_code: CANARY.to_owned(),
            confidence_milli: 1000,
            severity: Some(Severity::High),
        }).expect("register probe");
        let run = handle.check_health(None).expect("health run");
        let history = handle.event_history().expect("event history");
        let serialized = format!("{run:?}{history:?}");
        assert!(!serialized.contains(CANARY));
        assert_eq!(run.observations[0].reason_code, "INVALID_PROBE_RESULT");
        assert!(history.iter().all(|event| event.reason_code != CANARY));
        runtime.shutdown();
    }

    #[test]
    fn registered_probe_is_not_executed_until_health_check() {
        let (handle, mut runtime) = ready_service();
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        handle.register_probe("storage", Duration::from_secs(1), true, move || {
            observed.fetch_add(1, Ordering::SeqCst);
            ProbeResult::healthy()
        }).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let run = handle.check_health(None).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(run.snapshot.overall, HealthStatus::Healthy);
        assert!(run.snapshot.complete);
        runtime.shutdown();
    }

    #[test]
    fn worker_exit_clears_busy_and_is_reported_explicitly() {
        let probe = HealthProbe::new(
            "worker-exit",
            Duration::from_millis(50),
            false,
            ProbeResult::healthy,
        )
        .expect("probe");
        let worker = ProbeWorker::new(probe, None).expect("worker");
        worker.busy.store(true, Ordering::Release);
        worker.alive.store(false, Ordering::Release);
        assert_eq!(worker.run(), Err("PROBE_WORKER_EXITED"));
        assert!(!worker.is_busy());
    }

    #[test]
    fn disconnected_probe_worker_is_reported_not_marked_busy() {
        let probe = HealthProbe::new(
            "disconnected-worker",
            Duration::from_millis(50),
            false,
            ProbeResult::healthy,
        )
        .expect("probe");
        let (sender, receiver) = sync_channel::<ProbeCommand>(1);
        drop(receiver);
        let worker = ProbeWorker {
            probe,
            sender,
            busy: Arc::new(AtomicBool::new(false)),
            alive: Arc::new(AtomicBool::new(true)),
            stopping: Arc::new(AtomicBool::new(false)),
        };

        assert_eq!(worker.run(), Err("PROBE_WORKER_EXITED"));
        assert!(!worker.is_busy());
        assert!(!worker.busy.load(Ordering::Acquire));
    }

    #[test]
    fn worker_exit_guard_clears_state_during_unwind() {
        let busy = Arc::new(AtomicBool::new(true));
        let alive = Arc::new(AtomicBool::new(true));
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _guard = ProbeWorkerExitGuard {
                busy: Arc::clone(&busy),
                alive: Arc::clone(&alive),
                crash_evidence: None,
                worker_name: "unwind-test".to_owned(),
            };
            panic!("simulated worker panic");
        }));
        assert!(result.is_err());
        assert!(!busy.load(Ordering::Acquire));
        assert!(!alive.load(Ordering::Acquire));
    }

    #[test]
    fn timed_out_probe_is_unknown_and_cannot_spawn_replacement_workers() {
        let (handle, mut runtime) = ready_service();
        handle.register_probe("slow", Duration::from_millis(50), true, || {
            thread::sleep(Duration::from_millis(150));
            ProbeResult::healthy()
        }).unwrap();
        let run = handle.check_health(None).unwrap();
        assert_eq!(run.snapshot.overall, HealthStatus::Unknown);
        assert_eq!(run.observations[0].reason_code, "PROBE_TIMEOUT");
        assert_eq!(run.observations[0].duration_ms, 50);
        assert_eq!(handle.unregister_probe("slow"), Err(DiagnosticsError::ProbeStillRunning));
        runtime.shutdown();
    }

    #[test]
    fn shutdown_during_health_check_prevents_later_probe_dispatch() {
        let (handle, mut runtime) = ready_service();
        let (started_tx, started_rx) = sync_channel(1);
        let (release_tx, release_rx) = sync_channel(1);
        let release_rx = Mutex::new(release_rx);
        handle.register_probe("a_blocking", Duration::from_secs(1), false, move || {
            let _ = started_tx.send(());
            let _ = release_rx.lock().ok().and_then(|receiver| receiver.recv().ok());
            ProbeResult::healthy()
        }).unwrap();

        let later_calls = Arc::new(AtomicUsize::new(0));
        let observed_calls = Arc::clone(&later_calls);
        handle.register_probe("b_later", Duration::from_secs(1), false, move || {
            observed_calls.fetch_add(1, Ordering::SeqCst);
            ProbeResult::healthy()
        }).unwrap();

        let checking = handle.clone();
        let (result_tx, result_rx) = sync_channel(1);
        let checker = thread::spawn(move || {
            let _ = result_tx.send(checking.check_health(None));
        });
        started_rx.recv_timeout(Duration::from_secs(1)).expect("first probe started");

        runtime.shutdown();
        release_tx.send(()).expect("release first probe");
        let result = result_rx.recv_timeout(Duration::from_secs(1)).expect("health result");
        assert!(matches!(result, Err(DiagnosticsError::NotReady)));
        assert_eq!(later_calls.load(Ordering::SeqCst), 0);
        checker.join().expect("health checker thread");
    }

    #[test]
    fn concurrent_health_check_does_not_return_stale_snapshot_after_shutdown() {
        let (handle, mut runtime) = ready_service();
        handle.register_probe("z_healthy", Duration::from_secs(1), false, ProbeResult::healthy).unwrap();
        assert_eq!(handle.check_health(None).unwrap().snapshot.overall, HealthStatus::Healthy);

        let (started_tx, started_rx) = sync_channel(1);
        let (release_tx, release_rx) = sync_channel(1);
        let release_rx = Mutex::new(release_rx);
        handle.register_probe("a_blocking", Duration::from_secs(1), false, move || {
            let _ = started_tx.send(());
            let _ = release_rx.lock().ok().and_then(|receiver| receiver.recv().ok());
            ProbeResult::healthy()
        }).unwrap();

        let checking = handle.clone();
        let (first_tx, first_rx) = sync_channel(1);
        let first_thread = thread::spawn(move || {
            let _ = first_tx.send(checking.check_health(None));
        });
        started_rx.recv_timeout(Duration::from_secs(1)).expect("blocking probe started");

        runtime.shutdown();
        assert!(matches!(handle.check_health(None), Err(DiagnosticsError::NotReady)));
        release_tx.send(()).expect("release blocked probe");
        assert!(matches!(first_rx.recv_timeout(Duration::from_secs(1)).expect("first health result"), Err(DiagnosticsError::NotReady)));
        first_thread.join().expect("first health thread");
    }

    #[test]
    fn a_critical_unhealthy_probe_makes_the_whole_runtime_unhealthy() {
        let (handle, mut runtime) = ready_service();
        handle.register_probe("core", Duration::from_secs(1), true, || {
            ProbeResult::new(HealthStatus::Unhealthy, "CORE_FAILED", 1000, None).unwrap()
        }).unwrap();
        assert_eq!(handle.check_health(None).unwrap().snapshot.overall, HealthStatus::Unhealthy);
        runtime.shutdown();
    }

    #[test]
    fn missing_evidence_never_becomes_healthy() {
        let (handle, mut runtime) = ready_service();
        let run = handle.check_health(None).unwrap();
        assert_eq!(run.snapshot.overall, HealthStatus::Unknown);
        assert!(!run.snapshot.complete);
        runtime.shutdown();
    }

    #[test]
    fn panic_isolated_probe_becomes_unknown_and_other_probes_still_run() {
        let (handle, mut runtime) = ready_service();
        handle.register_probe("a_panics", Duration::from_secs(1), true, || panic!("private data")).unwrap();
        handle.register_probe("b_healthy", Duration::from_secs(1), false, ProbeResult::healthy).unwrap();
        let run = handle.check_health(None).unwrap();
        assert_eq!(run.snapshot.overall, HealthStatus::Unknown);
        assert_eq!(run.observations[0].reason_code, "PROBE_PANICKED");
        assert_eq!(run.observations[1].status, HealthStatus::Healthy);
        runtime.shutdown();
    }

    #[test]
    fn repeated_faults_are_deduplicated_and_recovery_is_a_separate_event() {
        let (handle, mut runtime) = ready_service();
        let status = Arc::new(AtomicBool::new(false));
        let shared = Arc::clone(&status);
        handle.register_probe("provider", Duration::from_secs(1), false, move || {
            if shared.load(Ordering::SeqCst) {
                ProbeResult::healthy()
            } else {
                ProbeResult::new(HealthStatus::Degraded, "PROVIDER_BUSY", 700, None).unwrap()
            }
        }).unwrap();
        handle.check_health(None).unwrap();
        handle.check_health(None).unwrap();
        let before = handle.event_history().unwrap();
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].event_type, FaultEventType::FaultDetected);
        status.store(true, Ordering::SeqCst);
        handle.check_health(None).unwrap();
        let after = handle.event_history().unwrap();
        assert_eq!(after.len(), 2);
        assert_eq!(after[1].event_type, FaultEventType::FaultRecovered);
        runtime.shutdown();
    }

    #[test]
    fn unregister_cannot_race_a_health_snapshot_before_the_probe_starts() {
        let (handle, mut runtime) = ready_service();
        let (started_tx, started_rx) = sync_channel(1);
        let (release_tx, release_rx) = sync_channel(1);
        let release_rx = Mutex::new(release_rx);
        handle.register_probe("blocking", Duration::from_secs(2), true, move || {
            let _ = started_tx.send(());
            let _ = release_rx.lock().map(|r| r.recv());
            ProbeResult::healthy()
        }).unwrap();
        let checking = handle.clone();
        let worker = thread::spawn(move || checking.check_health(None));
        started_rx.recv_timeout(Duration::from_secs(1)).expect("probe started");
        assert_eq!(
            handle.unregister_probe("blocking"),
            Err(DiagnosticsError::ProbeStillRunning)
        );
        release_tx.send(()).expect("release probe");
        assert_eq!(worker.join().unwrap().unwrap().snapshot.overall, HealthStatus::Healthy);
        assert!(handle.unregister_probe("blocking").unwrap());
        runtime.shutdown();
    }

    #[test]
    fn duplicate_probe_registration_is_rejected() {
        let (handle, mut runtime) = ready_service();
        handle.register_probe("storage", Duration::from_secs(1), true, ProbeResult::healthy).unwrap();
        assert_eq!(
            handle.register_probe("storage", Duration::from_secs(1), true, ProbeResult::healthy),
            Err(DiagnosticsError::DuplicateProbe)
        );
        runtime.shutdown();
    }

    #[test]
    fn runtime_lifecycle_is_single_and_diagnostics_close_on_shutdown() {
        let (handle, mut runtime) = ready_service();
        assert_eq!(runtime.phase(), Phase::Ready);
        assert_eq!(handle.status().unwrap().phase, DiagnosticsPhase::Ready);
        runtime.shutdown();
        assert_eq!(handle.status().unwrap().phase, DiagnosticsPhase::Stopped);
        assert!(matches!(handle.check_health(None), Err(DiagnosticsError::NotReady)));
    }
}

