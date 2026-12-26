//! Runtime `Service` lifecycle for Diagnostics (start, stop, probe registration).

#[allow(unused_imports)]
use super::*;

pub struct DiagnosticsRuntimeService {
    shared: Arc<SharedDiagnostics>,
}

impl DiagnosticsRuntimeService {
    pub fn new() -> Self {
        Self::build(None)
    }

    /// Attach the Runtime-owned Crash Evidence queue to native Diagnostics worker exits.
    /// Runtime dependency ordering guarantees Diagnostics stops before Crash Evidence.
    pub fn with_crash_evidence(crash_evidence: CrashEvidenceHandle) -> Self {
        Self::build(Some(crash_evidence))
    }

    fn build(crash_evidence: Option<CrashEvidenceHandle>) -> Self {
        Self {
            shared: Arc::new(SharedDiagnostics {
                state: Mutex::new(DiagnosticsState {
                    phase: DiagnosticsPhase::Built,
                    last_run: None,
                    records: VecDeque::with_capacity(MAX_HISTORY),
                    events: VecDeque::with_capacity(MAX_HISTORY),
                    metrics: BTreeMap::new(),
                }),
                probes: Mutex::new(BTreeMap::new()),
                check_gate: Mutex::new(()),
                crash_evidence,
            }),
        }
    }

    pub fn handle(&self) -> DiagnosticsHandle {
        DiagnosticsHandle { shared: Arc::clone(&self.shared) }
    }
}

impl Default for DiagnosticsRuntimeService {
    fn default() -> Self { Self::new() }
}

impl Service for DiagnosticsRuntimeService {
    fn name(&self) -> &'static str { "diagnostics" }

    fn depends_on(&self) -> &'static [&'static str] {
        if self.shared.crash_evidence.is_some() {
            CRASH_EVIDENCE_DEPENDENCIES
        } else {
            NO_DIAGNOSTICS_DEPENDENCIES
        }
    }

    fn recover(&mut self) -> Result<(), String> {
        let mut state = self.shared.state.lock().map_err(|_| "Diagnostics state lock is poisoned".to_owned())?;
        match state.phase {
            DiagnosticsPhase::Built => { state.phase = DiagnosticsPhase::Recovered; Ok(()) }
            DiagnosticsPhase::Recovered => Ok(()),
            _ => Err("Diagnostics cannot recover from its current lifecycle phase".to_owned()),
        }
    }

    fn start(&mut self) -> Result<(), String> {
        let mut state = self.shared.state.lock().map_err(|_| "Diagnostics state lock is poisoned".to_owned())?;
        match state.phase {
            DiagnosticsPhase::Recovered => { state.phase = DiagnosticsPhase::Ready; Ok(()) }
            DiagnosticsPhase::Ready => Ok(()),
            _ => Err("Diagnostics service must recover before start".to_owned()),
        }
    }

    fn stop(&mut self) {
        {
            let mut state = match self.shared.state.lock() {
                Ok(state) => state,
                Err(poisoned) => poisoned.into_inner(),
            };
            state.phase = DiagnosticsPhase::Stopping;
        }
        let probes = match self.shared.probes.lock() {
            Ok(mut probes) => std::mem::take(&mut *probes),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        for worker in probes.values() {
            worker.request_stop();
        }
        let stop_started = Instant::now();
        while probes.values().any(|worker| worker.alive.load(Ordering::Acquire))
            && stop_started.elapsed() < PROBE_WORKER_STOP_GRACE
        {
            thread::sleep(Duration::from_millis(1));
        }
        drop(probes);
        let mut state = match self.shared.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        state.phase = DiagnosticsPhase::Stopped;
    }
}
