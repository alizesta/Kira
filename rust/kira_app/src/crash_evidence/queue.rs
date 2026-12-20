//! Bounded evidence queue, producer guard, worker thread and shutdown.

#[allow(unused_imports)]
use super::*;

pub(super) enum CrashMessage {
    Evidence(CrashEvidence),
    Stop,
}

// Sequentially consistent ordering gives shutdown a reliable admission barrier: a producer
// either increments the in-flight count before shutdown checks it, or its second acceptance
// check observes the closed gate and the producer never sends.
pub(super) struct ProducerGuard<'a> {
    active: &'a AtomicUsize,
}

impl<'a> ProducerGuard<'a> {
    pub(super) fn try_acquire(accepting: &AtomicBool, active: &'a AtomicUsize) -> Option<Self> {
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

pub(super) fn capture_panic_or_forward<F>(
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
    pub(super) sender: SyncSender<CrashMessage>,
    pub(super) accepting: Arc<AtomicBool>,
    pub(super) active_producers: Arc<AtomicUsize>,
    pub(super) stop_requested: Arc<AtomicBool>,
    pub(super) done: Receiver<()>,
    pub(super) dropped: Arc<AtomicU64>,
    pub(super) sink_failures: Arc<AtomicU64>,
    pub(super) worker: Option<JoinHandle<()>>,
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
