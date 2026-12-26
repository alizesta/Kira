//! Service recovery, start/stop lifecycles and single-owner workers for Emotion and Memory.
#[allow(unused_imports)]
use super::*;

pub(super) const EMOTION_PROFILE_DEPENDENCIES: &[&str] = &["character_profiles"];

impl Service for EmotionService {
    fn name(&self) -> &'static str {
        "emotion"
    }

    fn depends_on(&self) -> &'static [&'static str] {
        if self.profile_provider.is_some() {
            EMOTION_PROFILE_DEPENDENCIES
        } else {
            &[]
        }
    }

    fn recover(&mut self) -> Result<(), String> {
        if let Some(provider) = &self.profile_provider {
            let resolved = provider(&self.profiles)?;
            let expected = self
                .profiles
                .iter()
                .map(|profile| profile.id.clone())
                .collect::<HashSet<_>>();
            let mut seen = HashSet::new();
            if resolved.len() != expected.len()
                || resolved.iter().any(|profile| {
                    profile.validate().is_err()
                        || !expected.contains(&profile.id)
                        || !seen.insert(profile.id.clone())
                })
                || seen != expected
            {
                return Err(
                    "Emotion profile provider returned an invalid or mismatched character set"
                        .to_owned(),
                );
            }
            self.profiles = resolved;
        }
        let now = self.handle.clock.unix_seconds();
        if now < 0 {
            return Err("Emotion recovery received a negative clock value".to_owned());
        }
        let now = now as f64;
        let directory = self.handle.directory.as_path();
        let mut recovered = HashMap::new();

        for profile in &self.profiles {
            let id = &profile.id;
            let mut candidate = SelfAwarenessRuntime::new();

            if self.checkpoint_store.has_database(id) {
                let (captured_at, payload) = self.checkpoint_store.load_checkpoint(id)?
                    .ok_or_else(|| {
                        format!(
                            "Emotion database for '{}' exists without a recoverable checkpoint; data was preserved",
                            id.as_str()
                        )
                    })?;
                if captured_at > now {
                    return Err(format!(
                        "Emotion checkpoint for '{}' is newer than the injected clock",
                        id.as_str()
                    ));
                }
                candidate
                    .register(profile.clone(), now)
                    .map_err(|error| format!("Emotion registration failed: {error}"))?;
                candidate
                    .restore_aggregate_json(id, &payload, now)
                    .map_err(|error| format!("Emotion restore failed: {error}"))?;
            } else {
                let legacy = self.legacy_files.get(id);
                let mut sidecar_directories = vec![directory];
                if let Some(files) = legacy {
                    sidecar_directories.push(files.sidecar_directory.as_path());
                }
                let restored_sidecar = Self::restore_sidecar(
                    &mut candidate,
                    id,
                    &sidecar_directories,
                    now,
                    legacy.and_then(|files| files.runtime_config_json.as_deref()),
                )
                .map_err(|error| {
                    format!("Emotion sidecar recovery for '{}': {error}", id.as_str())
                })?;
                if !restored_sidecar {
                    if let Some(files) = legacy {
                        Self::import_legacy_files(&mut candidate, profile, files, now).map_err(
                            |error| format!("Emotion legacy import for '{}': {error}", id.as_str()),
                        )?;
                    } else {
                        candidate
                            .register(profile.clone(), now)
                            .map_err(|error| format!("Emotion registration failed: {error}"))?;
                    }
                }

                // The injected checkpoint store becomes authoritative only after a validated
                // sidecar or legacy-file import has been applied completely in Rust. Sources stay retained.
                persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), id, now)
                    .map_err(|error| format!("Emotion initial checkpoint failed: {error}"))?;
            }

            recovered.insert(id.clone(), Arc::new(Mutex::new(Arc::new(candidate))));
        }

        let mut state = self
            .handle
            .state
            .lock()
            .map_err(|_| "Emotion runtime registry lock is poisoned".to_owned())?;
        if state.phase == DomainPhase::Ready || state.active_calls != 0 {
            return Err("Emotion runtime cannot recover while active".to_owned());
        }
        state.runtimes = recovered;
        state.phase = DomainPhase::Recovered;
        state.last_error = None;
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        let mut state = self
            .handle
            .state
            .lock()
            .map_err(|_| "Emotion runtime registry lock is poisoned".to_owned())?;
        if state.phase != DomainPhase::Recovered {
            return Err("Emotion runtime has not completed recovery".to_owned());
        }
        state.phase = DomainPhase::Ready;
        Ok(())
    }

    fn stop(&mut self) {
        // Close admission and drain in-flight per-character transitions within a finite budget.
        // On timeout, skip the final checkpoint instead of snapshotting a partially active state.
        const SHUTDOWN_BUDGET: Duration = Duration::from_secs(10);
        let shutdown_deadline = std::time::Instant::now() + SHUTDOWN_BUDGET;
        let runtimes = match self.handle.state.lock() {
            Ok(mut state) => {
                state.phase = DomainPhase::Stopped;
                while state.active_calls > 0 {
                    let remaining =
                        shutdown_deadline.saturating_duration_since(std::time::Instant::now());
                    if remaining.is_zero() {
                        state.last_error = Some(
                            "Emotion operations exceeded the 10-second shutdown budget; final checkpoint was skipped".to_owned(),
                        );
                        return;
                    }
                    match self.handle.drained.wait_timeout(state, remaining) {
                        Ok((next, timeout)) => {
                            state = next;
                            if timeout.timed_out() && state.active_calls > 0 {
                                state.last_error = Some(
                                    "Emotion operations did not drain before shutdown; final checkpoint was skipped".to_owned(),
                                );
                                return;
                            }
                        }
                        Err(poisoned) => {
                            let (mut poisoned_state, _) = poisoned.into_inner();
                            poisoned_state.last_error = Some(
                                "Emotion shutdown could not drain in-flight calls because its state lock was poisoned".to_owned()
                            );
                            return;
                        }
                    }
                }
                state
                    .runtimes
                    .iter()
                    .map(|(id, runtime)| (id.clone(), Arc::clone(runtime)))
                    .collect::<Vec<_>>()
            }
            Err(_) => return,
        };

        let now = self.handle.clock.unix_seconds();
        let mut failures = Vec::new();
        if now < 0 {
            failures.push("Emotion shutdown clock was invalid".to_owned());
        } else {
            for (id, runtime) in runtimes {
                match runtime.lock() {
                    Ok(runtime) => {
                        // The live runtime is an Arc-backed immutable snapshot. Shutdown waits
                        // for active calls, then persists a private clone rather than trying to
                        // mutably borrow through Arc<SelfAwarenessRuntime>.
                        let mut snapshot = runtime.as_ref().clone();
                        let timestamp = match snapshot.effective_timestamp(&id, now as f64) {
                            Ok(value) => (now as f64).max(value),
                            Err(error) => {
                                failures.push(format!(
                                    "could not resolve final Emotion timestamp for '{}': {error}",
                                    id.as_str()
                                ));
                                continue;
                            }
                        };
                        if let Err(error) = persist_emotion(
                            &mut snapshot,
                            self.checkpoint_store.as_ref(),
                            &id,
                            timestamp,
                        ) {
                            failures.push(format!("{}: {error}", id.as_str()));
                        }
                    }
                    Err(_) => failures.push(format!(
                        "could not acquire Emotion state lock for '{}'",
                        id.as_str()
                    )),
                }
            }
        }

        if !crate::telemetry_runtime::flush(std::time::Duration::from_millis(1500)) {
            failures.push("Rust Emotion telemetry did not drain before shutdown".to_owned());
        }

        if let Ok(mut state) = self.handle.state.lock() {
            state.last_error = if failures.is_empty() {
                None
            } else {
                Some(failures.join("; "))
            };
        }
    }
}

pub(super) const MEMORY_CRASH_EVIDENCE_DEPENDENCIES: &[&str] = &["crash_evidence"];

pub(super) fn record_memory_worker_join(
    result: std::thread::Result<()>,
    crash_evidence: Option<&CrashEvidenceHandle>,
) -> bool {
    if result.is_ok() {
        return false;
    }
    if let Some(handle) = crash_evidence {
        let _ = handle.try_record_worker_exit("memory_worker", Some(1));
    }
    true
}

impl Service for MemoryService {
    fn name(&self) -> &'static str {
        "memory"
    }

    fn depends_on(&self) -> &'static [&'static str] {
        if self.crash_evidence.is_some() {
            MEMORY_CRASH_EVIDENCE_DEPENDENCIES
        } else {
            &[]
        }
    }

    fn recover(&mut self) -> Result<(), String> {
        let mut stores = HashMap::new();
        for profile in &self.profiles {
            let store = MemoryStore::open(&self.data_directory, &profile.id).map_err(|error| {
                format!(
                    "Memory recovery failed for '{}': {error}",
                    profile.id.as_str()
                )
            })?;
            stores.insert(profile.id.clone(), Arc::new(store));
        }
        let mut state = self
            .handle
            .state
            .lock()
            .map_err(|_| "Memory runtime lock is poisoned".to_owned())?;
        if state.phase == DomainPhase::Ready {
            return Err("Memory runtime is already ready".to_owned());
        }
        state.stores = stores;
        state.phase = DomainPhase::Recovered;
        state.last_error = None;
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        {
            let mut state = self
                .handle
                .state
                .lock()
                .map_err(|_| "Memory runtime lock is poisoned".to_owned())?;
            if state.phase != DomainPhase::Recovered {
                return Err("Memory runtime has not completed recovery".to_owned());
            }
            state.phase = DomainPhase::Ready;
        }

        for profile in &self.profiles {
            if !self.handle.embeddings.contains_key(&profile.id) {
                continue;
            }
            self.handle
                .queue
                .request_vector_index(profile.id.clone())
                .map_err(|error| {
                    if let Ok(mut state) = self.handle.state.lock() {
                        state.phase = DomainPhase::Recovered;
                    }
                    format!("Memory vector queue initialization failed: {error}")
                })?;
        }

        let handle = self.handle.clone();
        let queue = Arc::clone(&self.handle.queue);
        let (done_sender, done_receiver) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("aone-memory-worker".to_owned())
            .spawn(move || {
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    while let Some(job) = queue.next_job() {
                    match job {
                        MemoryWorkerJob::Item(MemoryWorkItem::Observe(row)) => {
                            if let Err(error) = handle.observe_committed_message_at(
                                &row.character_id,
                                &row.message_id,
                                &row.role,
                                &row.content,
                                row.timestamp,
                                &row.flags,
                            ) {
                                queue.record_diagnostic(format!(
                                    "observation {} for {}: {error}",
                                    row.message_id,
                                    row.character_id.as_str(),
                                ));
                            }
                        }
                        MemoryWorkerJob::Item(MemoryWorkItem::Backfill {
                            character_id,
                            rows,
                            limit,
                            reply,
                        }) => {
                            let result = handle.backfill_history_batch_now(
                                &character_id,
                                &rows,
                                limit,
                            );
                            if let Err(error) = &result {
                                queue.record_diagnostic(format!(
                                    "history backfill for {}: {error}",
                                    character_id.as_str(),
                                ));
                            }
                            let _ = reply.send(result);
                        }
                        MemoryWorkerJob::Item(MemoryWorkItem::Flush(reply)) => {
                            let _ = reply.send(queue.take_diagnostics());
                        }
                        MemoryWorkerJob::Vector(character_id) => {
                            while !queue.is_stopping() {
                                let Some(binding) = handle.embeddings.get(&character_id) else {
                                    break;
                                };
                                let deadline = Deadline::after(
                                    binding.monotonic_clock.as_ref(),
                                    Duration::from_secs(3),
                                );
                                match handle.process_vector_batch(&character_id, &deadline) {
                                    Ok(saved) if saved > 0 => {
                                        let _ = queue.request_vector_index(character_id.clone());
                                        break;
                                    }
                                    Ok(_) => break,
                                    Err(error) => {
                                        queue.record_diagnostic(format!(
                                            "vector indexing for {}: {error}",
                                            character_id.as_str(),
                                        ));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    }
                }));
                if outcome.is_err() {
                    let (abandoned_jobs, abandoned_bytes) = queue.abandon_pending();
                    let diagnostic = format!(
                        "Memory worker panicked; abandoned {abandoned_jobs} queued jobs ({abandoned_bytes} bytes); durable Chat history remains the recovery source"
                    );
                    queue.record_diagnostic(diagnostic.clone());
                    if let Ok(mut state) = handle.state.lock() {
                        state.last_error = Some(diagnostic);
                    }
                }
                let _ = done_sender.send(());
            })
            .map_err(|error| {
                if let Ok(mut state) = self.handle.state.lock() {
                    state.phase = DomainPhase::Recovered;
                }
                format!("Memory worker could not start: {error}")
            })?;
        self.vector_worker = Some(worker);
        self.worker_done = Some(done_receiver);
        Ok(())
    }

    fn stop(&mut self) {
        // Close queue admission first and drain accepted observations/backfill within one finite
        // shutdown budget. On timeout, deliberately skip checkpoint/backup rather than snapshot
        // a store while a native worker may still be mutating it.
        const SHUTDOWN_BUDGET: Duration = Duration::from_secs(10);
        let shutdown_deadline = std::time::Instant::now() + SHUTDOWN_BUDGET;
        self.handle.queue.stop();
        let mut failures = Vec::new();

        if let Some(done) = self.worker_done.take() {
            let remaining = shutdown_deadline.saturating_duration_since(std::time::Instant::now());
            match done.recv_timeout(remaining) {
                Ok(()) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let (abandoned_jobs, abandoned_bytes) = self.handle.queue.abandon_pending();
                    if let Ok(mut state) = self.handle.state.lock() {
                        state.phase = DomainPhase::Stopped;
                        state.last_error = Some(format!(
                            "Memory worker exceeded the 10-second shutdown budget; checkpoint and backup were skipped; abandoned {abandoned_jobs} queued jobs ({abandoned_bytes} bytes). Chat history remains the replay source"
                        ));
                    }
                    // Dropping the JoinHandle detaches only the single in-flight job. It retains
                    // its own store Arc; queued RAM payloads are released and no backup races it.
                    self.vector_worker.take();
                    return;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    failures
                        .push("Memory worker terminated without acknowledging shutdown".to_owned());
                }
            }
        }

        if let Some(worker) = self.vector_worker.take() {
            if record_memory_worker_join(worker.join(), self.crash_evidence.as_ref()) {
                failures.push("Memory worker panicked during shutdown".to_owned());
            }
        }

        // All queued work has drained. Close direct-operation admission and wait for outstanding
        // synchronous handles before checkpointing any per-character store.
        if let Ok(mut state) = self.handle.state.lock() {
            state.phase = DomainPhase::Stopped;
        } else {
            return;
        }

        let stores = match self.handle.state.lock() {
            Ok(mut state) => {
                while state.active_calls > 0 {
                    let remaining =
                        shutdown_deadline.saturating_duration_since(std::time::Instant::now());
                    if remaining.is_zero() {
                        state.last_error = Some(
                            "Memory operations exceeded the 10-second shutdown budget; checkpoint and backup were skipped".to_owned(),
                        );
                        return;
                    }
                    match self.handle.drained.wait_timeout(state, remaining) {
                        Ok((next, timeout)) => {
                            state = next;
                            if timeout.timed_out() && state.active_calls > 0 {
                                state.last_error = Some(
                                    "Memory operations did not drain before shutdown; checkpoint and backup were skipped".to_owned(),
                                );
                                return;
                            }
                        }
                        Err(poisoned) => {
                            let (mut poisoned_state, _) = poisoned.into_inner();
                            poisoned_state.last_error = Some(
                                "Memory shutdown could not drain in-flight calls because its state lock was poisoned".to_owned()
                            );
                            return;
                        }
                    }
                }
                state
                    .stores
                    .iter()
                    .map(|(id, store)| (id.clone(), Arc::clone(store)))
                    .collect::<Vec<_>>()
            }
            Err(_) => return,
        };
        failures.extend(
            self.handle
                .queue
                .take_diagnostics()
                .into_iter()
                .map(|diagnostic| format!("worker: {diagnostic}")),
        );
        for (id, store) in stores {
            if let Err(error) = store.checkpoint_and_backup(&id) {
                failures.push(format!("{}: {error}", id.as_str()));
            }
        }
        if let Ok(mut state) = self.handle.state.lock() {
            state.last_error = if failures.is_empty() {
                None
            } else {
                Some(failures.join("; "))
            };
        }
    }
}
