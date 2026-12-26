//! `CrashEvidenceHandle` and the runtime service that owns the one panic hook.

#[allow(unused_imports)]
use super::*;

#[derive(Clone)]
pub struct CrashEvidenceHandle {
    pub(super) queue: Arc<Mutex<Option<CrashEvidenceQueue>>>,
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
    pub(super) queue: Arc<Mutex<Option<CrashEvidenceQueue>>>,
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

    pub(super) fn with_panic_hook(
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
