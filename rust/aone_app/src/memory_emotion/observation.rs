//! Bounded observation queue, vector-index coalescing and committed-message observation.
#[allow(unused_imports)]
use super::*;

pub(super) const MEMORY_WORK_QUEUE_CAPACITY: usize = 5_000;
pub(super) const MEMORY_WORK_QUEUE_BYTE_BUDGET: usize = 24 * 1024 * 1024;
pub(super) const MEMORY_MAX_OBSERVATION_BYTES: usize = 32 * 1024;
pub(super) const MEMORY_MAX_MESSAGE_ID_BYTES: usize = 128;
pub(super) const MEMORY_WORK_DIAGNOSTICS_CAPACITY: usize = 64;
pub(super) const MEMORY_BACKFILL_BATCH_LIMIT: usize = 500;

#[derive(Clone, Debug)]
pub(super) struct MemoryObservation {
    pub(super) character_id: CharacterId,
    pub(super) message_id: String,
    pub(super) role: String,
    pub(super) content: String,
    pub(super) timestamp: i64,
    pub(super) flags: ObservationFlags,
}

pub(super) enum MemoryWorkItem {
    Observe(MemoryObservation),
    Backfill {
        character_id: CharacterId,
        rows: Vec<BackfillMessage>,
        limit: usize,
        reply: SyncSender<Result<BackfillReport, MemoryEmotionError>>,
    },
    Flush(SyncSender<Vec<String>>),
}

impl MemoryWorkItem {
    pub(super) fn estimated_bytes(&self) -> usize {
        match self {
            Self::Observe(row) => row
                .message_id
                .len()
                .saturating_add(row.role.len())
                .saturating_add(row.content.len())
                .saturating_add(row.flags.local_date.len())
                .saturating_add(128),
            Self::Backfill { rows, .. } => rows.iter().fold(128usize, |total, row| {
                total
                    .saturating_add(row.message_id.len())
                    .saturating_add(row.role.len())
                    .saturating_add(row.content.len())
                    .saturating_add(row.flags.local_date.len())
                    .saturating_add(96)
            }),
            Self::Flush(_) => 0,
        }
    }
}

pub(super) enum MemoryWorkerJob {
    Item(MemoryWorkItem),
    Vector(CharacterId),
}

#[derive(Default)]
pub(super) struct MemoryWorkState {
    pub(super) pending: VecDeque<MemoryWorkItem>,
    pub(super) pending_bytes: usize,
    pub(super) pending_vector_characters: HashSet<CharacterId>,
    pub(super) diagnostics: VecDeque<String>,
    pub(super) stopping: bool,
}

/// One coalescing, Runtime-owned worker queue. Chat submits committed observations and history
/// pages; the worker serializes those durable ingest transactions and vector-index batches.
/// There is no second Memory scheduler or thread per request.
#[derive(Default)]
pub(super) struct MemoryWorkerQueue {
    pub(super) state: Mutex<MemoryWorkState>,
    pub(super) wake: Condvar,
}

impl MemoryWorkerQueue {
    pub(super) fn push(&self, item: MemoryWorkItem) -> Result<(), MemoryEmotionError> {
        let item_bytes = item.estimated_bytes();
        let mut state = self
            .state
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        if state.stopping {
            return Err(MemoryEmotionError::NotReady);
        }
        if item_bytes > MEMORY_WORK_QUEUE_BYTE_BUDGET
            || state.pending.len() >= MEMORY_WORK_QUEUE_CAPACITY
            || state.pending_bytes.saturating_add(item_bytes) > MEMORY_WORK_QUEUE_BYTE_BUDGET
        {
            return Err(MemoryEmotionError::WorkerQueueFull);
        }
        state.pending_bytes += item_bytes;
        state.pending.push_back(item);
        self.wake.notify_one();
        Ok(())
    }

    pub(super) fn request_vector_index(
        &self,
        character_id: CharacterId,
    ) -> Result<(), MemoryEmotionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        if state.stopping {
            return Err(MemoryEmotionError::NotReady);
        }
        state.pending_vector_characters.insert(character_id);
        self.wake.notify_one();
        Ok(())
    }

    pub(super) fn next_job(&self) -> Option<MemoryWorkerJob> {
        let mut state = self.state.lock().ok()?;
        loop {
            if let Some(item) = state.pending.pop_front() {
                state.pending_bytes = state.pending_bytes.saturating_sub(item.estimated_bytes());
                return Some(MemoryWorkerJob::Item(item));
            }
            if !state.stopping {
                if let Some(character_id) = state.pending_vector_characters.iter().next().cloned() {
                    state.pending_vector_characters.remove(&character_id);
                    return Some(MemoryWorkerJob::Vector(character_id));
                }
            }
            if state.stopping {
                return None;
            }
            state = self.wake.wait(state).ok()?;
        }
    }

    pub(super) fn record_diagnostic(&self, error: String) {
        if let Ok(mut state) = self.state.lock() {
            if state.diagnostics.len() >= MEMORY_WORK_DIAGNOSTICS_CAPACITY {
                state.diagnostics.pop_front();
            }
            let bounded = error.chars().take(512).collect::<String>();
            state.diagnostics.push_back(bounded);
        }
    }

    pub(super) fn take_diagnostics(&self) -> Vec<String> {
        self.state
            .lock()
            .map(|mut state| state.diagnostics.drain(..).collect())
            .unwrap_or_else(|_| vec!["Memory worker diagnostic lock was poisoned".to_owned()])
    }

    pub(super) fn flush(&self) -> Result<Vec<String>, MemoryEmotionError> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.push(MemoryWorkItem::Flush(reply))?;
        receiver
            .recv_timeout(Duration::from_secs(5))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => MemoryEmotionError::WorkerTimedOut,
                mpsc::RecvTimeoutError::Disconnected => MemoryEmotionError::NotReady,
            })
    }

    pub(super) fn stop(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.stopping = true;
            // Vector rows remain durable in SQLite for a later run; do not extend shutdown
            // indefinitely trying to embed a possibly large pending index.
            state.pending_vector_characters.clear();
            self.wake.notify_all();
        }
    }

    pub(super) fn abandon_pending(&self) -> (usize, usize) {
        match self.state.lock() {
            Ok(mut state) => {
                let jobs = state.pending.len();
                let bytes = state.pending_bytes;
                state.pending.clear();
                state.pending_bytes = 0;
                state.pending_vector_characters.clear();
                state.stopping = true;
                self.wake.notify_all();
                (jobs, bytes)
            }
            Err(_) => (0, 0),
        }
    }

    pub(super) fn is_stopping(&self) -> bool {
        self.state.lock().map_or(true, |state| state.stopping)
    }
}

impl MemoryHandle {
    /// Enqueue one committed Chat message for the bounded Memory observation worker.
    /// Queue overflow is explicit; the Chat owner can then request durable history backfill.
    pub fn enqueue_observation(
        &self,
        character_id: &CharacterId,
        message_id: &str,
        role: &str,
        content: &str,
        timestamp: i64,
        flags: &ObservationFlags,
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        drop(store);
        if message_id.trim().is_empty()
            || message_id.len() > MEMORY_MAX_MESSAGE_ID_BYTES
            || !matches!(role, "user" | "assistant" | "system" | "tool")
            || content.len() > MEMORY_MAX_OBSERVATION_BYTES
            || flags.local_date.len() > 16
            || flags.local_hour > 23
            || timestamp < 0
        {
            return Err(MemoryEmotionError::InvalidInput);
        }
        self.queue.push(MemoryWorkItem::Observe(MemoryObservation {
            character_id: character_id.clone(),
            message_id: message_id.to_owned(),
            role: role.to_owned(),
            content: content.to_owned(),
            timestamp,
            flags: flags.clone(),
        }))
    }

    /// Record a best-effort Chat observation that could not be queued. This path must never
    /// propagate into the Chat transaction; diagnostics remain bounded and can be drained later.
    pub fn report_observation_failure(
        &self,
        character_id: &CharacterId,
        message_id: &str,
        error: &MemoryEmotionError,
    ) {
        let diagnostic = format!(
            "chat observation {} for {} was not queued: {}",
            message_id,
            character_id.as_str(),
            error,
        )
        .chars()
        .take(512)
        .collect::<String>();
        self.queue.record_diagnostic(diagnostic.clone());
        if let Ok(mut state) = self.state.lock() {
            state.last_error = Some(diagnostic);
        }
    }

    /// Wait for all previously enqueued Memory observations/backfill jobs and collect diagnostics.
    pub fn flush_observations(&self) -> Result<Vec<String>, MemoryEmotionError> {
        {
            let state = self
                .state
                .lock()
                .map_err(|_| MemoryEmotionError::LockPoisoned)?;
            if state.phase != DomainPhase::Ready {
                return Err(MemoryEmotionError::NotReady);
            }
        }
        self.queue.flush()
    }

    /// Observe only a committed message synchronously. The Memory engine's processed-message
    /// transaction makes retries idempotent; use enqueue_observation for latency-sensitive Chat.
    pub fn observe_committed_message(
        &self,
        character_id: &CharacterId,
        message_id: &str,
        role: &str,
        content: &str,
        flags: &ObservationFlags,
    ) -> Result<Option<ObservationReport>, MemoryEmotionError> {
        self.observe_committed_message_at(
            character_id,
            message_id,
            role,
            content,
            self.timestamp()?,
            flags,
        )
    }

    /// Observe a committed Chat row using its persisted Unix timestamp. This is used by the
    /// asynchronous worker so delayed queue execution never rewrites message age as "now".
    pub(super) fn observe_committed_message_at(
        &self,
        character_id: &CharacterId,
        message_id: &str,
        role: &str,
        content: &str,
        timestamp: i64,
        flags: &ObservationFlags,
    ) -> Result<Option<ObservationReport>, MemoryEmotionError> {
        if timestamp < 0 {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let store = self.store_for(character_id)?;
        let report = ingest::observe_message(
            &store,
            character_id,
            message_id,
            role,
            content,
            timestamp,
            flags,
        )
        .map_err(MemoryEmotionError::from)?;
        if report.is_some() {
            self.schedule_vector_index_after_write(character_id)?;
        }
        Ok(report)
    }
}
