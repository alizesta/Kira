//! Probe worker thread: one-item request queue, timeout, stop grace and panic isolation.

#[allow(unused_imports)]
use super::*;

impl Drop for ProbeWorkerExitGuard {
    fn drop(&mut self) {
        self.busy.store(false, Ordering::Release);
        if let Some(exit_code) = crate::crash_evidence::abnormal_worker_exit(std::thread::panicking(), None) {
            if let Some(crash_evidence) = &self.crash_evidence {
                let _ = crash_evidence.try_record_worker_exit(&self.worker_name, Some(exit_code));
            }
        }
        // A waiter observing !alive is guaranteed any exit record was already offered.
        self.alive.store(false, Ordering::Release);
    }
}

impl ProbeWorker {
    pub(super) fn new(
        probe: HealthProbe,
        crash_evidence: Option<CrashEvidenceHandle>,
    ) -> Result<Self, DiagnosticsError> {
        let (sender, receiver) = sync_channel::<ProbeCommand>(1);
        let busy = Arc::new(AtomicBool::new(false));
        let worker_busy = Arc::clone(&busy);
        let exit_busy = Arc::clone(&busy);
        let alive = Arc::new(AtomicBool::new(true));
        let worker_alive = Arc::clone(&alive);
        let stopping = Arc::new(AtomicBool::new(false));
        let worker_stopping = Arc::clone(&stopping);
        let callback = Arc::clone(&probe.callback);
        let worker_name = probe.component_id.clone();
        let thread_name = format!("AOneHealth-{worker_name}");
        thread::Builder::new()
            .name(thread_name)
            .spawn(move || {
                let _exit_guard = ProbeWorkerExitGuard {
                    busy: exit_busy,
                    alive: worker_alive,
                    crash_evidence,
                    worker_name,
                };
                Self::worker_loop(receiver, worker_busy, callback, worker_stopping);
            })
            .map_err(|_| DiagnosticsError::WorkerUnavailable)?;
        Ok(Self { probe, sender, busy, alive, stopping })
    }

    pub(super) fn worker_loop(
        receiver: Receiver<ProbeCommand>,
        busy: Arc<AtomicBool>,
        callback: ProbeCallback,
        stopping: Arc<AtomicBool>,
    ) {
        while let Ok(command) = receiver.recv() {
            let task = match command {
                ProbeCommand::Stop => break,
                ProbeCommand::Run(task) => task,
            };
            if stopping.load(Ordering::Acquire) {
                busy.store(false, Ordering::Release);
                let _ = task.reply.send(ProbeCompletion {
                    result: None,
                    error_code: Some("PROBE_WORKER_STOPPING"),
                    duration_ms: 0,
                });
                break;
            }
            let started = Instant::now();
            let result = catch_unwind(AssertUnwindSafe(|| callback()));
            let completion = match result {
                Ok(result) if valid_reason(&result.reason_code) && result.confidence_milli <= 1000 => {
                    ProbeCompletion {
                        result: Some(result),
                        error_code: None,
                        duration_ms: started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
                    }
                }
                Ok(_) => ProbeCompletion {
                    result: None,
                    error_code: Some("INVALID_PROBE_RESULT"),
                    duration_ms: started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
                },
                Err(_) => ProbeCompletion {
                    result: None,
                    error_code: Some("PROBE_PANICKED"),
                    duration_ms: started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
                },
            };
            busy.store(false, Ordering::Release);
            let _ = task.reply.send(completion);
        }
    }

    #[cfg(test)]
    pub(super) fn run(&self) -> Result<ProbeCompletion, &'static str> {
        self.run_with_cancel(None)
    }

    /// Wait for a probe without outliving the caller's cancellation request. A callback already
    /// running is not forcibly killed; its worker remains marked busy until it actually exits.
    pub(super) fn run_with_cancel(
        &self,
        cancel: Option<&AtomicBool>,
    ) -> Result<ProbeCompletion, &'static str> {
        if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            return Err("PROBE_CANCELLED");
        }
        if self.stopping.load(Ordering::Acquire) {
            return Err("PROBE_WORKER_STOPPING");
        }
        if !self.alive.load(Ordering::Acquire) {
            return Err("PROBE_WORKER_EXITED");
        }
        if self.busy.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return if self.alive.load(Ordering::Acquire) {
                Err("PROBE_STILL_RUNNING")
            } else {
                Err("PROBE_WORKER_EXITED")
            };
        }

        let (reply, response) = sync_channel(1);
        match self.sender.try_send(ProbeCommand::Run(ProbeTask { reply })) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                self.busy.store(false, Ordering::Release);
                return Err("PROBE_QUEUE_FULL");
            }
            Err(TrySendError::Disconnected(_)) => {
                self.busy.store(false, Ordering::Release);
                return Err("PROBE_WORKER_EXITED");
            }
        }

        let deadline = Instant::now() + self.probe.timeout;
        loop {
            if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return Err("PROBE_CANCELLED");
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            match response.recv_timeout(remaining.min(Duration::from_millis(20))) {
                Ok(completion) => return Ok(completion),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("PROBE_WORKER_EXITED");
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if remaining.is_zero() => {
                    return Err("PROBE_TIMEOUT");
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    pub(super) fn request_stop(&self) {
        self.stopping.store(true, Ordering::Release);
        let _ = self.sender.try_send(ProbeCommand::Stop);
    }

    pub(super) fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire) && self.alive.load(Ordering::Acquire)
    }
}

