//! Single-Runtime application adapters for the existing Rust-owned Memory and Emotion domains.
//!
//! The domain engines and their on-disk schemas remain separate. This module owns only
//! composition, lifecycle, explicit character scope and the handoff of committed observations.
//! Memory owns one bounded observation/backfill/vector worker; Chat still owns the transcript
//! and explicitly submits committed messages and history pages through typed, character-scoped APIs.

use crate::{
    crash_evidence::CrashEvidenceHandle,
    memory_embedding::{
        EmbeddingPurpose, MemoryEmbeddingBinding,
    },
    RuntimeBuilder, Service,
};
#[cfg(test)]
use crate::memory_embedding::{MemoryEmbeddingContract, MemoryEmbeddingPort};
use kira_core::{
    boundary::IntoEnvelope,
    kernel::{Clock, Deadline},
    CharacterId,
};
use kira_emotional_engine::{
    legacy_import, persistence as emotion_legacy_store, CharacterProfile, EmotionalEngine,
    EmotionalMemory, EmotionCheckpointStore, EmotionEvent, EmotionEventPayload, EventProvenance,
    FeedbackCategory, SelfAwarenessRuntime, SelfAwarenessView, UserSignal, UserTurn,
    restore_stored_envelope,
};
use kira_memory_engine::{
    ingest::{self, ModelIngestReport, ModelSource, ObservationFlags, ObservationReport},
    lifecycle::{self, HistoryMessage, MemoryItem, MemoryStats, SweepReport},
    prompt::{self, OlderMessage},
    retrieve::DEFAULT_TERM_DF_CAP,
    FactId, FactRecord, MemoryError, MemoryStore,
};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fmt,
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    ops::Deref,
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Arc, Condvar, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Debug)]
pub enum MemoryEmotionError {
    InvalidConfiguration,
    InvalidInput,
    WorkerQueueFull,
    WorkerTimedOut,
    DuplicateCharacter,
    UnsupportedCharacter,
    UnknownCharacter,
    NotReady,
    AlreadyReady,
    LockPoisoned,
    Emotion(String),
    Memory(String),
    Persistence(String),
}

impl fmt::Display for MemoryEmotionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfiguration => f.write_str("character domain configuration is invalid"),
            Self::InvalidInput => f.write_str("character domain operation arguments are invalid"),
            Self::WorkerQueueFull => f.write_str("the bounded Memory work queue is full"),
            Self::WorkerTimedOut => f.write_str("the Memory worker did not finish before its deadline"),
            Self::DuplicateCharacter => f.write_str("character domain was registered more than once"),
            Self::UnsupportedCharacter => f.write_str("the character is not supported by the current Memory store"),
            Self::UnknownCharacter => f.write_str("the character is not registered"),
            Self::NotReady => f.write_str("character domains are not ready"),
            Self::AlreadyReady => f.write_str("character domains have already been started"),
            Self::LockPoisoned => f.write_str("a character domain lock is unavailable"),
            Self::Emotion(_) => f.write_str("the Emotion domain operation failed"),
            Self::Memory(_) => f.write_str("the Memory domain operation failed"),
            Self::Persistence(_) => f.write_str("character domain recovery or persistence failed"),
        }
    }
}

impl std::error::Error for MemoryEmotionError {}

impl IntoEnvelope for MemoryEmotionError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidConfiguration | Self::DuplicateCharacter | Self::UnsupportedCharacter => {
                "character.configuration"
            }
            Self::InvalidInput => "request.invalid",
            Self::WorkerQueueFull => "memory.queue_full",
            Self::WorkerTimedOut => "memory.timeout",
            Self::UnknownCharacter => "character.not_found",
            Self::NotReady | Self::AlreadyReady => "character.not_ready",
            Self::LockPoisoned => "character.lock",
            Self::Emotion(_) => "emotion.operation",
            Self::Memory(_) => "memory.operation",
            Self::Persistence(_) => "character.persistence",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidConfiguration | Self::DuplicateCharacter | Self::UnsupportedCharacter => {
                "Character domain configuration is invalid."
            }
            Self::InvalidInput => "The character operation arguments are invalid.",
            Self::WorkerQueueFull => "Memory is busy; the operation was not queued.",
            Self::WorkerTimedOut => "Memory is busy; retry the operation.",
            Self::UnknownCharacter => "The requested character is unavailable.",
            Self::NotReady | Self::AlreadyReady => "Character domains are not ready.",
            Self::LockPoisoned => "A character domain is temporarily unavailable.",
            Self::Emotion(_) => "The Emotion operation could not be completed.",
            Self::Memory(_) => "The Memory operation could not be completed.",
            Self::Persistence(_) => "Character data could not be safely recovered or saved.",
        }
    }
}

impl From<MemoryError> for MemoryEmotionError {
    fn from(value: MemoryError) -> Self {
        Self::Memory(value.to_string())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DomainPhase {
    Built,
    Recovered,
    Ready,
    Stopped,
}

struct EmotionState {
    runtimes: HashMap<CharacterId, Arc<Mutex<Arc<SelfAwarenessRuntime>>>>,
    phase: DomainPhase,
    active_calls: usize,
    last_error: Option<String>,
}

#[derive(Clone)]
pub struct EmotionHandle {
    state: Arc<Mutex<EmotionState>>,
    drained: Arc<Condvar>,
    directory: Arc<PathBuf>,
    checkpoint_store: Arc<dyn EmotionCheckpointStore>,
    clock: Arc<dyn Clock>,
}

struct EmotionRuntimeLease {
    state: Arc<Mutex<EmotionState>>,
    drained: Arc<Condvar>,
    runtime: Arc<Mutex<Arc<SelfAwarenessRuntime>>>,
}

impl Drop for EmotionRuntimeLease {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            if state.active_calls > 0 {
                state.active_calls -= 1;
            }
            if state.active_calls == 0 {
                self.drained.notify_all();
            }
        } else {
            self.drained.notify_all();
        }
    }
}

impl EmotionHandle {
    /// Acquire exactly one character's runtime lock. State transitions for other characters can
    /// proceed concurrently; the shared registry lock is released before any Emotion work.
    fn runtime_for(
        &self,
        character_id: &CharacterId,
    ) -> Result<EmotionRuntimeLease, MemoryEmotionError> {
        let mut state = self.state.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        if state.phase != DomainPhase::Ready {
            return Err(MemoryEmotionError::NotReady);
        }
        let runtime = state
            .runtimes
            .get(character_id)
            .cloned()
            .ok_or(MemoryEmotionError::UnknownCharacter)?;
        state.active_calls = state
            .active_calls
            .checked_add(1)
            .ok_or(MemoryEmotionError::LockPoisoned)?;
        Ok(EmotionRuntimeLease {
            state: Arc::clone(&self.state),
            drained: Arc::clone(&self.drained),
            runtime,
        })
    }

    /// The injected clock: the single wall-time authority for work tied to this domain (SELF-09).
    pub fn now_seconds(&self) -> f64 {
        self.clock.unix_seconds().max(0) as f64
    }

    /// Publish an accepted Brain model review as the Self-Model reflection hint (SELF-02/15).
    /// `cancel` belongs to the originating chat request and is re-checked under the character
    /// lock, so a cancelled request cannot commit Emotion state (SELF-06).
    pub fn publish_reflection_hint(
        &self,
        character_id: &CharacterId,
        text: &str,
        cancel: &crate::cancel::CancelToken,
    ) -> Result<bool, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        if cancel.is_cancelled() {
            return Ok(false);
        }
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let published = candidate
            .publish_reflection_from_evidence(character_id, text, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        if published {
            persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
            *current = Arc::new(candidate);
        }
        Ok(published)
    }

    fn timestamp(&self) -> Result<f64, MemoryEmotionError> {
        let now = self.clock.unix_seconds();
        if now < 0 {
            return Err(MemoryEmotionError::Persistence(
                "the injected clock returned a negative Unix timestamp".to_owned(),
            ));
        }
        Ok(now as f64)
    }

    /// Apply a committed user message to a staged generation and publish it only after
    /// the character's durable checkpoint succeeds.
    pub fn observe_user_message(
        &self,
        character_id: &CharacterId,
        text: &str,
        event_id: &str,
    ) -> Result<Vec<UserSignal>, MemoryEmotionError> {
        if event_id.trim().is_empty() {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let signals = candidate
            .process_user_message(character_id, text, now, event_id)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
        *current = Arc::new(candidate);
        Ok(signals)
    }

    /// Apply a completed user turn to the character's Self-Model (SELF-03/04). Classified and
    /// model-inferred signals are recorded through the same staged, checkpointed transition as
    /// every other emotion mutation.
    pub fn observe_user_turn(
        &self,
        character_id: &CharacterId,
        turn: &UserTurn,
        event_id: &str,
    ) -> Result<(), MemoryEmotionError> {
        if event_id.trim().is_empty() {
            return Err(MemoryEmotionError::InvalidInput);
        }
        if !turn.model_weight.is_finite() || turn.model_weight < 0.0 {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        candidate
            .observe_user_turn(character_id, turn, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
        *current = Arc::new(candidate);
        Ok(())
    }

    /// Apply a committed assistant reply using the same Rust-owned transition and memory policy.
    pub fn observe_reply(
        &self,
        character_id: &CharacterId,
        emotions: &[String],
        intensity: f64,
        text: &str,
        event_id: &str,
    ) -> Result<(Vec<String>, f64), MemoryEmotionError> {
        if event_id.trim().is_empty() {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let result = candidate
            .process_reply(character_id, emotions, intensity, text, now, event_id)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
        *current = Arc::new(candidate);
        Ok(result)
    }

    /// Build a point-in-time projection without mutating or checkpointing the live runtime.
    ///
    /// This path is polled by UI surfaces (including the floating companion). It must remain
    /// read-only: SQLite integrity checks, journal writes and rotating backups belong to
    /// committed emotion transitions, never to a status read.
    pub fn view(
        &self,
        character_id: &CharacterId,
    ) -> Result<SelfAwarenessView, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        // Publish each committed generation behind an Arc. A read clones only the
        // Arc while holding the character lock, then performs the expensive deep clone
        // after releasing it; the returned projection remains an isolated read snapshot.
        let snapshot = {
            let current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
            Arc::clone(&*current)
        };
        let mut candidate = snapshot.as_ref().clone();
        let requested = self.timestamp()?;
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        candidate
            .view(character_id, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))
    }

    /// Filter and apply model-proposed signals through the existing Rust transition policy.
    pub fn process_model_signals(
        &self,
        character_id: &CharacterId,
        signals: &[String],
        event_id: &str,
    ) -> Result<Vec<UserSignal>, MemoryEmotionError> {
        if event_id.trim().is_empty() {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let accepted = candidate
            .process_model_signals(character_id, signals, now, event_id)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
        *current = Arc::new(candidate);
        Ok(accepted)
    }

    /// Apply classifier feedback as a typed, replay-safe event with explicit confidence.
    pub fn observe_feedback(
        &self,
        character_id: &CharacterId,
        category: FeedbackCategory,
        evidence_confidence: f64,
        event_id: &str,
    ) -> Result<bool, MemoryEmotionError> {
        if event_id.trim().is_empty() {
            return Err(MemoryEmotionError::InvalidInput);
        }
        if !evidence_confidence.is_finite() || !(0.0..=1.0).contains(&evidence_confidence) {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let event = EmotionEvent {
            event_id: event_id.to_owned(),
            character_id: character_id.as_str().to_owned(),
            occurred_at: now,
            confidence: 1.0,
            provenance: EventProvenance::Classifier,
            payload: EmotionEventPayload::Feedback {
                category,
                evidence_confidence,
            },
        };
        let applied = candidate
            .apply_event(&event)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        if applied {
            persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
            *current = Arc::new(candidate);
        }
        Ok(applied)
    }

    /// Add/reinforce emotional memory using the native policy and a caller-supplied stable event ID.
    pub fn observe_memory_event(
        &self,
        character_id: &CharacterId,
        kind: &str,
        text: &str,
        impact: f64,
        signal: Option<&str>,
        event_id: &str,
    ) -> Result<bool, MemoryEmotionError> {
        if event_id.trim().is_empty() {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let applied = candidate
            .observe_memory_event(character_id, kind, text, impact, now, signal, event_id)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        if applied {
            persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
            *current = Arc::new(candidate);
        }
        Ok(applied)
    }

    /// Record tool-outcome evidence in the character's Self-Model through the same staged,
    /// checkpointed generation path as every other emotion transition (SELF-01/08/13).
    /// `tools_json` is a JSON array of `{status, tool, capability, ...}` observations.
    pub fn observe_tool_evidence(
        &self,
        character_id: &CharacterId,
        tools_json: &str,
        hint_json: Option<&str>,
    ) -> Result<String, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let outcome = candidate
            .observe_tool_evidence_json(character_id, tools_json, hint_json, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
        *current = Arc::new(candidate);
        Ok(outcome)
    }

    /// Record a capability the user explicitly confirmed or corrected (SELF-14). Only an
    /// explicit user action may call this; model output never reaches it.
    #[allow(clippy::too_many_arguments)]
    pub fn record_user_confirmed_capability(
        &self,
        character_id: &CharacterId,
        capability: &str,
        evidence_id: &str,
        confidence: f64,
        limit: Option<&str>,
        correction: bool,
    ) -> Result<String, MemoryEmotionError> {
        if evidence_id.trim().is_empty() || !confidence.is_finite() {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let outcome = candidate
            .record_user_confirmed_capability(
                character_id,
                capability,
                evidence_id,
                now,
                confidence,
                limit,
                correction,
            )
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
        *current = Arc::new(candidate);
        Ok(outcome)
    }

    pub fn advance(&self, character_id: &CharacterId) -> Result<(), MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        candidate
            .advance(character_id, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
        *current = Arc::new(candidate);
        Ok(())
    }

    pub fn baseline_traits(
        &self,
        character_id: &CharacterId,
    ) -> Result<BTreeMap<String, f64>, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let runtime = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        runtime
            .baseline_traits(character_id)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))
    }

    pub fn unseen_model_signals(
        &self,
        character_id: &CharacterId,
        signals: &[UserSignal],
    ) -> Result<Vec<UserSignal>, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let runtime = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        runtime
            .unseen_model_signals(character_id, signals)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))
    }

    pub fn memories(
        &self,
        character_id: &CharacterId,
        limit: usize,
    ) -> Result<Vec<EmotionalMemory>, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let runtime = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let now = self.timestamp()?.floor() as i64;
        runtime
            .recall_memories(character_id, None, now, limit.clamp(1, 128))
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))
    }

    pub fn recall_memories(
        &self,
        character_id: &CharacterId,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<EmotionalMemory>, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let runtime = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let now = self.timestamp()?.floor() as i64;
        runtime
            .recall_memories(character_id, query, now, limit.clamp(1, 128))
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))
    }

    pub fn memories_json(
        &self,
        character_id: &CharacterId,
    ) -> Result<String, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let runtime = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let now = self.timestamp()?.floor() as i64;
        runtime
            .memories_json(character_id, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))
    }

    /// Export the complete validated aggregate snapshot after advancing it to the shared clock.
    pub fn snapshot_json(
        &self,
        character_id: &CharacterId,
    ) -> Result<String, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let snapshot = candidate
            .snapshot_json(character_id, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
        *current = Arc::new(candidate);
        Ok(snapshot)
    }

    /// Restore a caller-supplied, Rust-validated snapshot transactionally and checkpoint the
    /// accepted generation before it becomes visible to subsequent requests.
    pub fn restore_snapshot_json(
        &self,
        character_id: &CharacterId,
        payload: &str,
    ) -> Result<(), MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let mut current = lease.runtime.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        candidate
            .restore_snapshot_json(character_id, payload, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(&mut candidate, self.checkpoint_store.as_ref(), character_id, now)?;
        *current = Arc::new(candidate);
        Ok(())
    }

    pub fn is_ready(&self) -> Result<bool, MemoryEmotionError> {
        let state = self.state.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        Ok(state.phase == DomainPhase::Ready)
    }

    /// Shutdown persistence failures are retained for the diagnostics owner to report.
    pub fn last_error(&self) -> Result<Option<String>, MemoryEmotionError> {
        let state = self.state.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        Ok(state.last_error.clone())
    }
}

fn persist_emotion(
    runtime: &mut SelfAwarenessRuntime,
    checkpoint_store: &dyn EmotionCheckpointStore,
    character_id: &CharacterId,
    now: f64,
) -> Result<(), MemoryEmotionError> {
    let aggregate = runtime
        .aggregate_snapshot_json(character_id, now)
        .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
    checkpoint_store
        .save_checkpoint(character_id, now, &aggregate)
        .map_err(MemoryEmotionError::Persistence)?;
    Ok(())
}

/// Explicit source paths for the one-time import of the previous Python/Rust emotion runtime.
/// Original files are read-only migration inputs and are never deleted or rewritten.
#[derive(Clone, Debug)]
pub struct LegacyEmotionFiles {
    pub runtime_state_path: PathBuf,
    pub legacy_mood_path: PathBuf,
    pub sidecar_directory: PathBuf,
    /// Optional per-character runtime policy supplied by the Settings owner.
    pub runtime_config_json: Option<String>,
}

impl LegacyEmotionFiles {
    pub fn new(
        runtime_state_path: impl Into<PathBuf>,
        legacy_mood_path: impl Into<PathBuf>,
        sidecar_directory: impl Into<PathBuf>,
    ) -> Self {
        Self {
            runtime_state_path: runtime_state_path.into(),
            legacy_mood_path: legacy_mood_path.into(),
            sidecar_directory: sidecar_directory.into(),
            runtime_config_json: None,
        }
    }
}

type EmotionProfileProvider =
    Arc<dyn Fn(&[CharacterProfile]) -> Result<Vec<CharacterProfile>, String> + Send + Sync>;

pub struct EmotionService {
    handle: EmotionHandle,
    checkpoint_store: Arc<dyn EmotionCheckpointStore>,
    profiles: Vec<CharacterProfile>,
    legacy_files: HashMap<CharacterId, LegacyEmotionFiles>,
    profile_provider: Option<EmotionProfileProvider>,
}

impl EmotionService {
    fn new(
        directory: PathBuf,
        checkpoint_store: Arc<dyn EmotionCheckpointStore>,
        profiles: Vec<CharacterProfile>,
        legacy_files: HashMap<CharacterId, LegacyEmotionFiles>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            handle: EmotionHandle {
                state: Arc::new(Mutex::new(EmotionState {
                    runtimes: HashMap::new(),
                    phase: DomainPhase::Built,
                    active_calls: 0,
                    last_error: None,
                })),
                drained: Arc::new(Condvar::new()),
                directory: Arc::new(directory),
                checkpoint_store: Arc::clone(&checkpoint_store),
                clock,
            },
            profiles,
            legacy_files,
            checkpoint_store,
            profile_provider: None,
        }
    }

    pub fn handle(&self) -> EmotionHandle {
        self.handle.clone()
    }

    fn restore_sidecar(
        runtime: &mut SelfAwarenessRuntime,
        id: &CharacterId,
        directories: &[&Path],
        now: f64,
        runtime_config_json: Option<&str>,
    ) -> Result<bool, String> {
        let mut candidates = Vec::new();
        let mut sidecar_exists = false;
        for directory in directories {
            sidecar_exists |= emotion_legacy_store::has_sidecar_files(directory, id);
            candidates.extend(emotion_legacy_store::load_sidecar_candidates(
                directory,
                id,
                0.0,
                now,
            )?);
        }
        candidates.sort_by(|left, right| {
            right
                .captured_at
                .total_cmp(&left.captured_at)
        });

        if candidates.is_empty() {
            if sidecar_exists {
                return Err(format!(
                    "Emotion sidecar files for '{}' exist but none passed native validation; preserving originals",
                    id.as_str()
                ));
            }
            return Ok(false);
        }

        let mut failures = Vec::new();
        for candidate in candidates {
            match restore_stored_envelope(
                runtime,
                id,
                &candidate,
                now,
                runtime_config_json,
            ) {
                Ok(()) => return Ok(true),
                Err(error) => failures.push(format!("generation {}: {error}", candidate.captured_at)),
            }
        }
        Err(format!(
            "no verified legacy Emotion generation for '{}' could be restored ({})",
            id.as_str(),
            failures.join("; ")
        ))
    }

    fn import_legacy_files(
        runtime: &mut SelfAwarenessRuntime,
        profile: &CharacterProfile,
        files: &LegacyEmotionFiles,
        now: f64,
    ) -> Result<(), String> {
        let runtime_state_path = files.runtime_state_path.to_string_lossy();
        let legacy_mood_path = files.legacy_mood_path.to_string_lossy();
        let imported = legacy_import::convert_files(
            profile,
            runtime_state_path.as_ref(),
            legacy_mood_path.as_ref(),
            now,
        )?;
        let default_engine =
            EmotionalEngine::new(now).map_err(|error| error.to_string())?;
        let default_config = default_engine.to_runtime_config_json()?;
        let config = files
            .runtime_config_json
            .as_deref()
            .unwrap_or(default_config.as_str());
        let engine = EmotionalEngine::from_snapshot_parts(
            &imported.emotional_state_json,
            config,
            now,
        )?;
        runtime
            .register_with_engine(profile.clone(), engine)
            .map_err(|error| error.to_string())?;
        runtime
            .restore_memories(
                &profile.id,
                &imported.memories_json,
                now.floor() as i64,
            )
            .map_err(|error| error.to_string())?;
        runtime
            .restore_learning_json(&profile.id, &imported.learning_json, now)
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

const EMOTION_PROFILE_DEPENDENCIES: &[&str] = &["character_profiles"];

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
                return Err("Emotion profile provider returned an invalid or mismatched character set".to_owned());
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
                        if let Err(error) =
                            persist_emotion(&mut snapshot, self.checkpoint_store.as_ref(), &id, timestamp)
                        {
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
/// A committed Chat row mapped to the host-local observation metadata used by Memory.
/// Chat retains ownership of history and supplies these rows in monotonically increasing ID order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackfillMessage {
    pub message_id: String,
    pub role: String,
    pub content: String,
    pub timestamp: i64,
    pub flags: ObservationFlags,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BackfillReport {
    pub processed: usize,
    pub newly_observed: usize,
    pub duplicates: usize,
    pub last_message_id: Option<String>,
}

struct MemoryState {
    stores: HashMap<CharacterId, Arc<MemoryStore>>,
    phase: DomainPhase,
    active_calls: usize,
    last_error: Option<String>,
}

const MEMORY_WORK_QUEUE_CAPACITY: usize = 5_000;
const MEMORY_WORK_QUEUE_BYTE_BUDGET: usize = 24 * 1024 * 1024;
const MEMORY_MAX_OBSERVATION_BYTES: usize = 32 * 1024;
const MEMORY_MAX_MESSAGE_ID_BYTES: usize = 128;
const MEMORY_WORK_DIAGNOSTICS_CAPACITY: usize = 64;
const MEMORY_BACKFILL_BATCH_LIMIT: usize = 500;

#[derive(Clone, Debug)]
struct MemoryObservation {
    character_id: CharacterId,
    message_id: String,
    role: String,
    content: String,
    timestamp: i64,
    flags: ObservationFlags,
}

enum MemoryWorkItem {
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
    fn estimated_bytes(&self) -> usize {
        match self {
            Self::Observe(row) => {
                row.message_id.len()
                    .saturating_add(row.role.len())
                    .saturating_add(row.content.len())
                    .saturating_add(row.flags.local_date.len())
                    .saturating_add(128)
            }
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

enum MemoryWorkerJob {
    Item(MemoryWorkItem),
    Vector(CharacterId),
}

#[derive(Default)]
struct MemoryWorkState {
    pending: VecDeque<MemoryWorkItem>,
    pending_bytes: usize,
    pending_vector_characters: HashSet<CharacterId>,
    diagnostics: VecDeque<String>,
    stopping: bool,
}

/// One coalescing, Runtime-owned worker queue. Chat submits committed observations and history
/// pages; the worker serializes those durable ingest transactions and vector-index batches.
/// There is no second Memory scheduler or thread per request.
#[derive(Default)]
struct MemoryWorkerQueue {
    state: Mutex<MemoryWorkState>,
    wake: Condvar,
}

impl MemoryWorkerQueue {
    fn push(&self, item: MemoryWorkItem) -> Result<(), MemoryEmotionError> {
        let item_bytes = item.estimated_bytes();
        let mut state = self.state.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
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

    fn request_vector_index(&self, character_id: CharacterId) -> Result<(), MemoryEmotionError> {
        let mut state = self.state.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        if state.stopping {
            return Err(MemoryEmotionError::NotReady);
        }
        state.pending_vector_characters.insert(character_id);
        self.wake.notify_one();
        Ok(())
    }

    fn next_job(&self) -> Option<MemoryWorkerJob> {
        let mut state = self.state.lock().ok()?;
        loop {
            if let Some(item) = state.pending.pop_front() {
                state.pending_bytes = state.pending_bytes.saturating_sub(item.estimated_bytes());
                return Some(MemoryWorkerJob::Item(item));
            }
            if !state.stopping {
                if let Some(character_id) =
                    state.pending_vector_characters.iter().next().cloned()
                {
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

    fn record_diagnostic(&self, error: String) {
        if let Ok(mut state) = self.state.lock() {
            if state.diagnostics.len() >= MEMORY_WORK_DIAGNOSTICS_CAPACITY {
                state.diagnostics.pop_front();
            }
            let bounded = error.chars().take(512).collect::<String>();
            state.diagnostics.push_back(bounded);
        }
    }

    fn take_diagnostics(&self) -> Vec<String> {
        self.state
            .lock()
            .map(|mut state| state.diagnostics.drain(..).collect())
            .unwrap_or_else(|_| vec!["Memory worker diagnostic lock was poisoned".to_owned()])
    }

    fn flush(&self) -> Result<Vec<String>, MemoryEmotionError> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.push(MemoryWorkItem::Flush(reply))?;
        receiver.recv_timeout(Duration::from_secs(5)).map_err(|error| {
            match error {
                mpsc::RecvTimeoutError::Timeout => MemoryEmotionError::WorkerTimedOut,
                mpsc::RecvTimeoutError::Disconnected => MemoryEmotionError::NotReady,
            }
        })
    }

    fn stop(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.stopping = true;
            // Vector rows remain durable in SQLite for a later run; do not extend shutdown
            // indefinitely trying to embed a possibly large pending index.
            state.pending_vector_characters.clear();
            self.wake.notify_all();
        }
    }

    fn abandon_pending(&self) -> (usize, usize) {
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

    fn is_stopping(&self) -> bool {
        self.state.lock().map_or(true, |state| state.stopping)
    }

}

#[derive(Clone)]
pub struct MemoryHandle {
    state: Arc<Mutex<MemoryState>>,
    drained: Arc<Condvar>,
    queue: Arc<MemoryWorkerQueue>,
    clock: Arc<dyn Clock>,
    embeddings: HashMap<CharacterId, Arc<MemoryEmbeddingBinding>>,
}

struct MemoryStoreLease {
    state: Arc<Mutex<MemoryState>>,
    drained: Arc<Condvar>,
    store: Arc<MemoryStore>,
}

impl Deref for MemoryStoreLease {
    type Target = MemoryStore;

    fn deref(&self) -> &Self::Target {
        &self.store
    }
}

impl Drop for MemoryStoreLease {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            if state.active_calls > 0 {
                state.active_calls -= 1;
            }
            if state.active_calls == 0 {
                self.drained.notify_all();
            }
        } else {
            // Poisoning already makes shutdown/reporting fail closed; still wake any waiter.
            self.drained.notify_all();
        }
    }
}

fn validate_backfill_rows(rows: &[BackfillMessage]) -> Result<(), MemoryEmotionError> {
    let mut previous_id = None;
    for row in rows {
        if row.message_id.trim().is_empty()
            || row.message_id.len() > MEMORY_MAX_MESSAGE_ID_BYTES
            || !matches!(row.role.as_str(), "user" | "assistant" | "system" | "tool")
            || row.content.len() > MEMORY_MAX_OBSERVATION_BYTES
            || row.flags.local_date.len() > 16
            || row.flags.local_hour > 23
            || row.timestamp < 0
        {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let numeric_id = row
            .message_id
            .parse::<i64>()
            .map_err(|_| MemoryEmotionError::InvalidInput)?;
        if numeric_id < 0 || previous_id.is_some_and(|previous| numeric_id <= previous) {
            return Err(MemoryEmotionError::InvalidInput);
        }
        previous_id = Some(numeric_id);
    }
    Ok(())
}

impl MemoryHandle {
    /// Clone the one character-owned store handle, then release the registry lock before I/O.
    /// MemoryStore owns its own SQLite writer/read pools, so unrelated characters do not serialize
    /// behind a global application mutex.
    fn store_for(
        &self,
        character_id: &CharacterId,
    ) -> Result<MemoryStoreLease, MemoryEmotionError> {
        let mut state = self.state.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        if state.phase != DomainPhase::Ready {
            return Err(MemoryEmotionError::NotReady);
        }
        let store = state
            .stores
            .get(character_id)
            .cloned()
            .ok_or(MemoryEmotionError::UnknownCharacter)?;
        state.active_calls = state
            .active_calls
            .checked_add(1)
            .ok_or(MemoryEmotionError::LockPoisoned)?;
        Ok(MemoryStoreLease {
            state: Arc::clone(&self.state),
            drained: Arc::clone(&self.drained),
            store,
        })
    }

    fn timestamp(&self) -> Result<i64, MemoryEmotionError> {
        let now = self.clock.unix_seconds();
        if now < 0 {
            return Err(MemoryEmotionError::Persistence(
                "the injected clock returned a negative Unix timestamp".to_owned(),
            ));
        }
        Ok(now)
    }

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
            let state = self.state.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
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
    fn observe_committed_message_at(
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

    /// Build a bounded memory context from this character's own persistent store. Older chat
    /// history is supplied by the Chat owner; it is never imported or copied here implicitly.
    pub fn build_context(
        &self,
        character_id: &CharacterId,
        older: &[OlderMessage],
        include_voice_samples: bool,
        query: Option<&str>,
        budget: usize,
    ) -> Result<String, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        prompt::build_block(
            &store,
            character_id,
            older,
            include_voice_samples,
            now,
            query,
            budget.min(prompt::DEFAULT_BLOCK_BUDGET),
        )
        .map_err(Into::into)
    }

    /// Candidate-only lexical retrieval. Embedding providers remain an explicit external port;
    /// absent vector input never blocks or changes the lexical result.
    pub fn retrieve(
        &self,
        character_id: &CharacterId,
        query: &str,
        limit: usize,
    ) -> Result<Vec<kira_memory_engine::retrieve::RetrievedFact>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        store
            .retrieve(character_id, query, limit.clamp(1, 32), now, DEFAULT_TERM_DF_CAP)
            .map_err(Into::into)
    }

    /// Bounded hybrid retrieval. An absent, failed, malformed or expired query embedding always
    /// falls back to the existing lexical ranking and never blocks on a provider beyond its parent deadline.
    pub fn retrieve_with_embedding(
        &self,
        character_id: &CharacterId,
        query: &str,
        limit: usize,
        deadline: &Deadline,
    ) -> Result<Vec<kira_memory_engine::retrieve::RetrievedFact>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let limit = limit.clamp(1, 100);

        let Some(binding) = self.embeddings.get(character_id) else {
            return store
                .retrieve_hybrid(
                    character_id,
                    query,
                    None,
                    None,
                    1,
                    limit,
                    now,
                    DEFAULT_TERM_DF_CAP,
                    4096,
                )
                .map_err(Into::into);
        };

        let query_text = query.to_owned();
        let vector = if deadline.expired(binding.monotonic_clock.as_ref()) {
            None
        } else {
            match binding.embed_bounded(
                std::slice::from_ref(&query_text),
                EmbeddingPurpose::Query,
                deadline,
            ) {
                Ok(Some(vectors)) => vectors.into_iter().next(),
                Ok(None) | Err(_) => None,
            }
        };

        let (query_vector, model_tag, index_version, flat_index_cap) = match vector {
            Some(vector) => (
                Some(vector),
                Some(binding.contract.model_tag.as_str()),
                binding.contract.index_version,
                binding.contract.flat_index_cap,
            ),
            None => (None, None, 1, 4096),
        };
        store
            .retrieve_hybrid(
                character_id,
                query,
                query_vector.as_deref(),
                model_tag,
                index_version,
                limit,
                now,
                DEFAULT_TERM_DF_CAP,
                flat_index_cap,
            )
            .map_err(Into::into)
    }

    /// Index a bounded batch of pending facts via the explicit provider port. Provider failures,
    /// malformed vectors and expired deadlines leave the queue untouched for a later retry.
    fn schedule_vector_index_after_write(
        &self,
        character_id: &CharacterId,
    ) -> Result<(), MemoryEmotionError> {
        if self.embeddings.contains_key(character_id) {
            match self.queue.request_vector_index(character_id.clone()) {
                Ok(()) => {}
                Err(MemoryEmotionError::NotReady) if self.queue.is_stopping() => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// Schedule one coalesced character-scoped vector-index drain in the Runtime-owned worker.
    /// No provider is called on the Chat thread. New requests during a drain produce one follow-up
    /// turn rather than one worker per request.
    pub fn request_vector_index(
        &self,
        character_id: &CharacterId,
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        drop(store);
        self.queue.request_vector_index(character_id.clone())
    }

    pub fn process_vector_batch(
        &self,
        character_id: &CharacterId,
        deadline: &Deadline,
    ) -> Result<usize, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let Some(binding) = self.embeddings.get(character_id) else {
            return Ok(0);
        };
        if deadline.expired(binding.monotonic_clock.as_ref()) {
            return Ok(0);
        }
        let batch = store
            .pending_vector_batch(character_id, binding.contract.batch_size)
            .map_err(MemoryEmotionError::from)?;
        if batch.is_empty() {
            return Ok(0);
        }
        let texts = batch
            .iter()
            .map(|item| item.text.clone())
            .collect::<Vec<_>>();
        let vectors = match binding.embed_bounded(&texts, EmbeddingPurpose::Index, deadline) {
            Ok(Some(vectors)) => vectors,
            Ok(None) | Err(_) => return Ok(0),
        };

        let now = self.timestamp()?;
        let mut saved = 0;
        for (item, vector) in batch.iter().zip(vectors.iter()) {
            let fact_id = FactId::parse(character_id, item.fact_id.clone())
                .map_err(MemoryEmotionError::from)?;
            store
                .save_vector(
                    character_id,
                    &fact_id,
                    &binding.contract.model_tag,
                    binding.contract.index_version,
                    vector,
                    now,
                )
                .map_err(MemoryEmotionError::from)?;
            saved += 1;
        }
        Ok(saved)
    }

    /// Diagnostic count of persisted vectors for this character's active embedding contract.
    pub fn vector_count(&self, character_id: &CharacterId) -> Result<usize, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let value = store
            .get_meta(character_id, "vector_count")
            .map_err(MemoryEmotionError::from)?
            .unwrap_or_else(|| "0".to_owned());
        value
            .parse::<usize>()
            .map_err(|_| MemoryEmotionError::Persistence(
                "the stored Memory vector count is invalid".to_owned(),
            ))
    }

    pub fn stats(&self, character_id: &CharacterId) -> Result<MemoryStats, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::stats(&store, character_id).map_err(Into::into)
    }

    pub fn archive_expired(
        &self,
        character_id: &CharacterId,
    ) -> Result<SweepReport, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        lifecycle::archive_expired(&store, character_id, now).map_err(Into::into)
    }

    /// Return the same bounded Memory window used by the legacy UI's memory list.
    pub fn list_items(
        &self,
        character_id: &CharacterId,
        include_archived: bool,
        limit: usize,
    ) -> Result<Vec<MemoryItem>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        lifecycle::list_items(&store, character_id, include_archived, limit.clamp(1, 512), now)
            .map_err(Into::into)
    }

    pub fn add_note(
        &self,
        character_id: &CharacterId,
        text: &str,
        quote: Option<&str>,
    ) -> Result<FactRecord, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let note = lifecycle::add_note(&store, character_id, text, quote, now)
            .map_err(MemoryEmotionError::from)?;
        self.schedule_vector_index_after_write(character_id)?;
        Ok(note)
    }

    pub fn update_item(
        &self,
        character_id: &CharacterId,
        item_id: &str,
        text: &str,
    ) -> Result<bool, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let updated = lifecycle::update_item(&store, character_id, item_id, text, now)
            .map_err(MemoryEmotionError::from)?;
        if updated {
            self.schedule_vector_index_after_write(character_id)?;
        }
        Ok(updated)
    }

    pub fn delete_item(
        &self,
        character_id: &CharacterId,
        item_id: &str,
    ) -> Result<bool, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::delete_item(&store, character_id, item_id).map_err(Into::into)
    }

    /// Chat messages were deleted (Edit/Regenerate). Drops the facts learned only from them and
    /// their evidence/processed markers. Queued observations are drained first so a message that
    /// was still waiting in the queue cannot re-create memory after the invalidation.
    pub fn invalidate_messages(
        &self,
        character_id: &CharacterId,
        message_ids: &[String],
    ) -> Result<usize, MemoryEmotionError> {
        // Do not invalidate while an older queued observation may still be running.
        // A timeout or unavailable worker must fail closed so stale work cannot repopulate Memory.
        let _diagnostics = self.flush_observations()?;
        let store = self.store_for(character_id)?;
        store
            .invalidate_message_sources(character_id, message_ids)
            .map_err(Into::into)
    }

    /// User-triggered forget-all is atomic and sets the chat-history watermark before backfill.
    pub fn forget_all(
        &self,
        character_id: &CharacterId,
        history_watermark: &str,
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::forget_all(&store, character_id, history_watermark).map_err(Into::into)
    }

    /// Forget the current conversation's voice samples and summaries, not durable facts/habits.
    pub fn forget_conversation(
        &self,
        character_id: &CharacterId,
    ) -> Result<usize, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::forget_conversation(&store, character_id).map_err(Into::into)
    }

    pub fn needs_summary(
        &self,
        character_id: &CharacterId,
        total_messages: usize,
        chat_window: usize,
    ) -> Result<bool, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        lifecycle::needs_summary(&store, character_id, total_messages, chat_window)
            .map_err(Into::into)
    }

    /// Summarize only the rows supplied by the Chat owner; this service never owns Chat history.
    pub fn maintain(
        &self,
        character_id: &CharacterId,
        rows: &[HistoryMessage],
        chat_window: usize,
    ) -> Result<bool, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let changed = lifecycle::maintain(&store, character_id, rows, chat_window, now)
            .map_err(MemoryEmotionError::from)?;
        if changed {
            self.schedule_vector_index_after_write(character_id)?;
        }
        Ok(changed)
    }

    pub fn initiative_candidates(
        &self,
        character_id: &CharacterId,
    ) -> Result<Vec<kira_core::MemoryCandidate>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        lifecycle::initiative_candidates(&store, character_id, now).map_err(Into::into)
    }

    /// Import model-proposed facts through the Memory engine's validated, idempotent transaction.
    pub fn ingest_model_facts(
        &self,
        character_id: &CharacterId,
        batch_id: &str,
        raw_json: &str,
        sources: &[ModelSource],
    ) -> Result<Option<ModelIngestReport>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        let result = ingest::ingest_model_facts(
            &store,
            character_id,
            batch_id,
            raw_json,
            sources,
            now,
        )
        .map_err(MemoryEmotionError::from)?;
        if result.is_some() {
            self.schedule_vector_index_after_write(character_id)?;
        }
        Ok(result)
    }

    /// Return the durable per-character history backfill cursor.
    /// Chat remains the source of truth; this watermark only records the last committed import.
    pub fn history_backfill_watermark(
        &self,
        character_id: &CharacterId,
    ) -> Result<u64, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let value = store
            .get_meta(character_id, "history_watermark")
            .map_err(MemoryEmotionError::from)?
            .unwrap_or_else(|| "0".to_owned());
        value.parse::<u64>().map_err(|_| {
            MemoryEmotionError::Persistence(
                "the stored Memory history watermark is invalid".to_owned(),
            )
        })
    }

    /// Backfill a bounded page of durable Chat rows. The caller supplies host-local date/hour
    /// and timestamps, while Memory owns only observation results and its per-character watermark.
    /// Each row commits idempotently before the watermark advances; a crash between those writes
    /// simply replays a row that the processed-message transaction recognizes as already applied.
    /// Queue a bounded page of Chat history without blocking the Chat owner. The caller
    /// keeps Chat storage ownership and may request subsequent pages after reading the watermark.
    pub fn request_history_backfill(
        &self,
        character_id: &CharacterId,
        rows: &[BackfillMessage],
        limit: usize,
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        drop(store);
        let selected = rows
            .iter()
            .take(limit.clamp(1, MEMORY_BACKFILL_BATCH_LIMIT))
            .cloned()
            .collect::<Vec<_>>();
        validate_backfill_rows(&selected)?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.queue.push(MemoryWorkItem::Backfill {
            character_id: character_id.clone(),
            rows: selected,
            limit: limit.clamp(1, MEMORY_BACKFILL_BATCH_LIMIT),
            reply,
        })?;
        drop(receiver);
        Ok(())
    }

    pub fn backfill_history_batch(
        &self,
        character_id: &CharacterId,
        rows: &[BackfillMessage],
        limit: usize,
    ) -> Result<BackfillReport, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        drop(store);
        let selected = rows
            .iter()
            .take(limit.clamp(1, MEMORY_BACKFILL_BATCH_LIMIT))
            .cloned()
            .collect::<Vec<_>>();
        validate_backfill_rows(&selected)?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.queue.push(MemoryWorkItem::Backfill {
            character_id: character_id.clone(),
            rows: selected,
            limit: limit.clamp(1, MEMORY_BACKFILL_BATCH_LIMIT),
            reply,
        })?;
        receiver
            .recv_timeout(Duration::from_secs(8))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => MemoryEmotionError::WorkerTimedOut,
                mpsc::RecvTimeoutError::Disconnected => MemoryEmotionError::NotReady,
            })?
    }

    fn backfill_history_batch_now(
        &self,
        character_id: &CharacterId,
        rows: &[BackfillMessage],
        limit: usize,
    ) -> Result<BackfillReport, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let current_watermark = store
            .get_meta(character_id, "history_watermark")
            .map_err(MemoryEmotionError::from)?
            .unwrap_or_else(|| "0".to_owned())
            .parse::<i64>()
            .map_err(|_| MemoryEmotionError::Persistence(
                "the stored Memory history watermark is invalid".to_owned(),
            ))?;
        if current_watermark < 0 {
            return Err(MemoryEmotionError::Persistence(
                "the stored Memory history watermark is negative".to_owned(),
            ));
        }

        let mut report = BackfillReport::default();
        let mut previous_id = None;
        for row in rows.iter().take(limit.clamp(1, 500)) {
            let message_id = row.message_id.trim();
            let numeric_id = message_id.parse::<i64>().map_err(|_| {
                MemoryEmotionError::Persistence(
                    "a Chat history row has a non-numeric message ID".to_owned(),
                )
            })?;
            if previous_id.is_some_and(|previous| numeric_id <= previous) {
                return Err(MemoryEmotionError::Persistence(
                    "Chat backfill rows are not in strictly increasing message-ID order".to_owned(),
                ));
            }
            previous_id = Some(numeric_id);
            if row.timestamp < 0 {
                return Err(MemoryEmotionError::Persistence(
                    "a Chat backfill row has a negative timestamp".to_owned(),
                ));
            }

            if numeric_id <= current_watermark {
                report.duplicates += 1;
                report.processed += 1;
                report.last_message_id = Some(message_id.to_owned());
                continue;
            }

            let result = ingest::observe_message(
                &store,
                character_id,
                message_id,
                &row.role,
                &row.content,
                row.timestamp,
                &row.flags,
            )
            .map_err(MemoryEmotionError::from)?;
            if result.is_some() {
                report.newly_observed += 1;
            } else {
                report.duplicates += 1;
            }
            store
                .set_meta(character_id, "history_watermark", message_id)
                .map_err(MemoryEmotionError::from)?;
            report.processed += 1;
            report.last_message_id = Some(message_id.to_owned());
        }
        if report.newly_observed > 0 {
            self.schedule_vector_index_after_write(character_id)?;
        }
        Ok(report)
    }

    /// The Chat writer cursor belongs to the Memory store and is always character-scoped.
    pub fn writer_cursor(
        &self,
        character_id: &CharacterId,
    ) -> Result<u64, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let value = store
            .get_meta(character_id, "writer_cursor")
            .map_err(MemoryEmotionError::from)?
            .unwrap_or_else(|| "0".to_owned());
        value
            .parse::<u64>()
            .map_err(|_| MemoryEmotionError::Persistence(
                "the stored Memory writer cursor is invalid".to_owned(),
            ))
    }

    pub fn set_writer_cursor(
        &self,
        character_id: &CharacterId,
        message_id: u64,
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        store
            .set_meta(character_id, "writer_cursor", &message_id.to_string())
            .map_err(Into::into)
    }

    pub fn current_value(
        &self,
        character_id: &CharacterId,
        subject: &str,
        predicate: &str,
    ) -> Result<Option<String>, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let now = self.timestamp()?;
        store
            .current_value(character_id, subject, predicate, now)
            .map_err(Into::into)
    }

    pub fn is_ready(&self) -> Result<bool, MemoryEmotionError> {
        let state = self.state.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        Ok(state.phase == DomainPhase::Ready)
    }

    pub fn last_error(&self) -> Result<Option<String>, MemoryEmotionError> {
        let state = self.state.lock().map_err(|_| MemoryEmotionError::LockPoisoned)?;
        Ok(state.last_error.clone())
    }
}

pub struct MemoryService {
    handle: MemoryHandle,
    data_directory: PathBuf,
    profiles: Vec<CharacterProfile>,
    vector_worker: Option<JoinHandle<()>>,
    worker_done: Option<Receiver<()>>,
    crash_evidence: Option<CrashEvidenceHandle>,
}

const MEMORY_CRASH_EVIDENCE_DEPENDENCIES: &[&str] = &["crash_evidence"];

fn record_memory_worker_join(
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

impl MemoryService {
    fn new(
        data_directory: PathBuf,
        profiles: Vec<CharacterProfile>,
        clock: Arc<dyn Clock>,
        embeddings: HashMap<CharacterId, MemoryEmbeddingBinding>,
    ) -> Self {
        Self {
            handle: MemoryHandle {
                state: Arc::new(Mutex::new(MemoryState {
                    stores: HashMap::new(),
                    phase: DomainPhase::Built,
                    active_calls: 0,
                    last_error: None,
                })),
                drained: Arc::new(Condvar::new()),
                queue: Arc::new(MemoryWorkerQueue::default()),
                clock,
                embeddings: embeddings
                    .into_iter()
                    .map(|(character, binding)| (character, Arc::new(binding)))
                    .collect(),
            },
            data_directory,
            profiles,
            vector_worker: None,
            worker_done: None,
            crash_evidence: None,
        }
    }

    pub fn handle(&self) -> MemoryHandle {
        self.handle.clone()
    }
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
            let store = MemoryStore::open(&self.data_directory, &profile.id)
                .map_err(|error| format!("Memory recovery failed for '{}': {error}", profile.id.as_str()))?;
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
            .name("kira-memory-worker".to_owned())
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
                    failures.push("Memory worker terminated without acknowledging shutdown".to_owned());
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
pub struct MemoryEmotionServices {
    pub emotion_service: EmotionService,
    pub memory_service: MemoryService,
    pub emotion: EmotionHandle,
    pub memory: MemoryHandle,
}

impl MemoryEmotionServices {
    /// Resolve Emotion's baseline traits from the already-recovered Character Profiles owner.
    /// Runtime dependency ordering guarantees the profile handle is ready before Emotion recovery.
    pub fn with_emotion_profile_provider<F>(mut self, provider: F) -> Self
    where
        F: Fn(&[CharacterProfile]) -> Result<Vec<CharacterProfile>, String>
            + Send
            + Sync
            + 'static,
    {
        self.emotion_service.profile_provider = Some(Arc::new(provider));
        self
    }

    /// Attach the Runtime-owned Crash Evidence queue to the native Memory worker.
    /// Memory then declares its lifecycle dependency so its worker joins before evidence shutdown.
    pub fn with_crash_evidence(mut self, handle: CrashEvidenceHandle) -> Self {
        self.memory_service.crash_evidence = Some(handle);
        self
    }

    /// Build the two domain services that share one injected clock and explicit profile set.
    /// Register these service instances into exactly one application Runtime.
    /// Fresh-install constructor. Existing installations must supply explicit legacy file
    /// paths through `new_with_legacy_files`; this constructor is not a migration shortcut.
    pub fn new(
        checkpoint_store: Arc<dyn EmotionCheckpointStore>,
        emotion_directory: impl Into<PathBuf>,
        memory_data_directory: impl Into<PathBuf>,
        profiles: Vec<CharacterProfile>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, MemoryEmotionError> {
        Self::new_with_legacy_files(
            checkpoint_store,
            emotion_directory,
            memory_data_directory,
            profiles,
            HashMap::new(),
            clock,
        )
    }

    /// Construct the services with explicit previous-runtime input paths for each managed
    /// character. Callers must pass the same paths used by the former RustEmotionRuntime owner.
    pub fn new_with_legacy_files(
        checkpoint_store: Arc<dyn EmotionCheckpointStore>,
        emotion_directory: impl Into<PathBuf>,
        memory_data_directory: impl Into<PathBuf>,
        profiles: Vec<CharacterProfile>,
        legacy_files: HashMap<CharacterId, LegacyEmotionFiles>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, MemoryEmotionError> {
        Self::new_with_legacy_files_and_embedding(
            checkpoint_store,
            emotion_directory,
            memory_data_directory,
            profiles,
            legacy_files,
            None,
            clock,
        )
    }

    /// Construct both Rust owners with an optional, externally-configured embedding port.
    /// The binding contains only a model/index contract and provider interface; Settings and
    /// credentials stay in their own application owner.
    pub fn new_with_legacy_files_and_embedding(
        checkpoint_store: Arc<dyn EmotionCheckpointStore>,
        emotion_directory: impl Into<PathBuf>,
        memory_data_directory: impl Into<PathBuf>,
        profiles: Vec<CharacterProfile>,
        legacy_files: HashMap<CharacterId, LegacyEmotionFiles>,
        embedding: Option<MemoryEmbeddingBinding>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, MemoryEmotionError> {
        let bindings = match embedding {
            Some(binding) => profiles
                .iter()
                .map(|profile| (profile.id.clone(), binding.clone()))
                .collect(),
            None => HashMap::new(),
        };
        Self::new_with_legacy_files_and_embeddings(
            checkpoint_store,
            emotion_directory,
            memory_data_directory,
            profiles,
            legacy_files,
            bindings,
            clock,
        )
    }

    /// Build Memory with independent embedding settings/providers per registered character.
    /// The Settings owner is responsible for producing the validated bindings.
    pub fn new_with_legacy_files_and_embeddings(
        checkpoint_store: Arc<dyn EmotionCheckpointStore>,
        emotion_directory: impl Into<PathBuf>,
        memory_data_directory: impl Into<PathBuf>,
        profiles: Vec<CharacterProfile>,
        legacy_files: HashMap<CharacterId, LegacyEmotionFiles>,
        embeddings: HashMap<CharacterId, MemoryEmbeddingBinding>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, MemoryEmotionError> {
        if profiles.is_empty() {
            return Err(MemoryEmotionError::InvalidConfiguration);
        }
        let mut seen = HashSet::new();
        for profile in &profiles {
            profile
                .validate()
                .map_err(|_| MemoryEmotionError::InvalidConfiguration)?;
            if !matches!(profile.id.as_str(), "kira" | "ren" | "mika") {
                return Err(MemoryEmotionError::UnsupportedCharacter);
            }
            if !seen.insert(profile.id.clone()) {
                return Err(MemoryEmotionError::DuplicateCharacter);
            }
        }
        // An explicitly configured migration is all-or-nothing: every managed character
        // must have its previous runtime state, mood file and sidecar directory accounted for.
        // An empty map is reserved for verified fresh installs via `new`.
        if !legacy_files.is_empty()
            && (legacy_files.len() != seen.len()
                || seen.iter().any(|id| !legacy_files.contains_key(id)))
        {
            return Err(MemoryEmotionError::InvalidConfiguration);
        }
        if legacy_files.keys().any(|id| !seen.contains(id))
            || embeddings.keys().any(|id| !seen.contains(id))
        {
            return Err(MemoryEmotionError::InvalidConfiguration);
        }
        for files in legacy_files.values() {
            if files.runtime_state_path.as_os_str().is_empty()
                || files.legacy_mood_path.as_os_str().is_empty()
                || files.sidecar_directory.as_os_str().is_empty()
            {
                return Err(MemoryEmotionError::InvalidConfiguration);
            }
        }

        let emotion_service = EmotionService::new(
            emotion_directory.into(),
            checkpoint_store,
            profiles.clone(),
            legacy_files,
            clock.clone(),
        );
        let memory_service = MemoryService::new(
            memory_data_directory.into(),
            profiles,
            clock,
            embeddings,
        );
        let emotion = emotion_service.handle();
        let memory = memory_service.handle();
        Ok(Self {
            emotion_service,
            memory_service,
            emotion,
            memory,
        })
    }

    /// Add both owners to the single application composition root. The returned handles are
    /// clones of the exact state registered in Runtime, not second engine instances.
    pub fn register_into(
        self,
        builder: RuntimeBuilder,
    ) -> (RuntimeBuilder, EmotionHandle, MemoryHandle) {
        let emotion = self.emotion;
        let memory = self.memory;
        let builder = builder
            .register(self.emotion_service)
            .register(self.memory_service);
        (builder, emotion, memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira_core::kernel::ManualClock;
    use std::{
        collections::BTreeMap,
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn test_root(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        std::env::temp_dir().join(format!(
            "kira-app-domain-{name}-{}-{stamp}",
            std::process::id()
        ))
    }

    fn canonical_traits() -> BTreeMap<String, f64> {
        kira_emotional_engine::learning::DEFAULT_BASELINE
            .iter()
            .map(|(name, value)| ((*name).to_owned(), *value))
            .collect()
    }

    fn profiles() -> Vec<CharacterProfile> {
        ["kira", "ren", "mika"]
            .into_iter()
            .map(|name| CharacterProfile {
                id: CharacterId::new(name).unwrap(),
                display_name: name.to_owned(),
                identity_version: 1,
                baseline_traits: canonical_traits(),
            })
            .collect()
    }

    #[derive(Default)]
    struct TestEmotionCheckpointStore(Mutex<HashMap<CharacterId, (f64, String)>>);

    impl EmotionCheckpointStore for TestEmotionCheckpointStore {
        fn has_database(&self, character_id: &CharacterId) -> bool {
            self.0
                .lock()
                .map(|records| records.contains_key(character_id))
                .unwrap_or(false)
        }

        fn load_checkpoint(
            &self,
            character_id: &CharacterId,
        ) -> Result<Option<(f64, String)>, String> {
            self.0
                .lock()
                .map(|records| records.get(character_id).cloned())
                .map_err(|_| "test checkpoint lock poisoned".to_owned())
        }

        fn save_checkpoint(
            &self,
            character_id: &CharacterId,
            captured_at: f64,
            aggregate_json: &str,
        ) -> Result<(), String> {
            let mut records = self
                .0
                .lock()
                .map_err(|_| "test checkpoint lock poisoned".to_owned())?;
            if records
                .get(character_id)
                .is_some_and(|(previous, _)| *previous > captured_at)
            {
                return Err("refusing to overwrite a newer test checkpoint".to_owned());
            }
            records.insert(character_id.clone(), (captured_at, aggregate_json.to_owned()));
            Ok(())
        }
    }

    fn test_checkpoint_store() -> Arc<dyn EmotionCheckpointStore> {
        Arc::new(TestEmotionCheckpointStore::default())
    }

    fn flags() -> ObservationFlags {
        ObservationFlags {
            local_date: "2026-12-08".to_owned(),
            local_hour: 12,
            assistant_style_ok: true,
        }
    }

    #[test]
    fn emotion_view_is_read_only_and_does_not_require_store_writes() {
        let root = test_root("emotion-view-read-only");
        fs::create_dir_all(&root).unwrap();
        let held = root.with_extension("held");
        let mut service = EmotionService::new(
            root.clone(),
            test_checkpoint_store(),
            profiles(),
            HashMap::new(),
            Arc::new(ManualClock::new(1_800_000_000)),
        );
        service.recover().unwrap();
        service.start().unwrap();

        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();

        // Make the configured store path unwritable without disturbing the live runtime.
        // A status projection must still succeed because it is a read-only in-memory snapshot.
        fs::rename(&root, &held).unwrap();
        fs::write(&root, b"not a directory").unwrap();
        assert!(handle.view(&kira).is_ok());

        fs::remove_file(&root).unwrap();
        fs::rename(&held, &root).unwrap();
        service.stop();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tool_evidence_and_user_confirmation_reach_the_checkpointed_self_model() {
        let root = test_root("self-model-evidence");
        fs::create_dir_all(&root).unwrap();
        let mut service = EmotionService::new(
            root.clone(),
            test_checkpoint_store(),
            profiles(),
            HashMap::new(),
            Arc::new(ManualClock::new(1_800_000_000)),
        );
        service.recover().unwrap();
        service.start().unwrap();
        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();

        let tools = r#"[{"status":"ok","tool":"desktop_snapshot","capability":"desktop_snapshot","confidence":0.9}]"#;
        let result = handle.observe_tool_evidence(&kira, tools, None).unwrap();
        assert!(result.contains("evidence"));
        // Invalid evidence is rejected whole and leaves the runtime usable.
        assert!(handle.observe_tool_evidence(&kira, "not json", None).is_err());
        assert!(handle.view(&kira).is_ok());

        let confirmed = handle
            .record_user_confirmed_capability(&ren, "desktop_snapshot", "user:1", 0.9, None, false)
            .unwrap();
        assert!(confirmed.contains("\"verified\":true"));
        assert!(handle
            .record_user_confirmed_capability(&ren, "desktop_snapshot", " ", 0.9, None, false)
            .is_err());

        service.stop();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reflection_hint_needs_evidence_and_a_live_request() {
        let root = test_root("self-model-hint");
        fs::create_dir_all(&root).unwrap();
        let mut service = EmotionService::new(
            root.clone(),
            test_checkpoint_store(),
            profiles(),
            HashMap::new(),
            Arc::new(ManualClock::new(1_800_000_000)),
        );
        service.recover().unwrap();
        service.start().unwrap();
        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();
        let live = crate::cancel::CancelToken::new();

        assert!(!handle.publish_reflection_hint(&kira, "check dates", &live).unwrap());
        let tools = r#"[{"status":"ok","tool":"calendar","capability":"calendar","confidence":0.9}]"#;
        handle.observe_tool_evidence(&kira, tools, None).unwrap();
        assert!(handle.view(&kira).unwrap().inferred_capabilities.contains(&"calendar".to_owned()));

        let cancelled = crate::cancel::CancelToken::new();
        let child = cancelled.child();
        cancelled.cancel();
        assert!(!handle.publish_reflection_hint(&kira, "check dates", &child).unwrap());
        assert!(handle.view(&kira).unwrap().active_reflection.is_none());

        assert!(handle.publish_reflection_hint(&kira, "check dates", &live).unwrap());
        assert_eq!(handle.view(&kira).unwrap().active_reflection.unwrap().text, "check dates");
        // Cooldown: a second review right away does not replace the hint.
        assert!(!handle.publish_reflection_hint(&kira, "another", &live).unwrap());
        assert_eq!(handle.view(&kira).unwrap().active_reflection.unwrap().text, "check dates");

        service.stop();
        assert!(handle.publish_reflection_hint(&kira, "late", &live).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    // SELF-11: derived ids are deterministic, so a replayed turn must be a no-op.
    #[test]
    fn replaying_a_turn_with_the_same_event_id_does_not_duplicate_derived_events() {
        let root = test_root("emotion-event-replay");
        fs::create_dir_all(&root).unwrap();
        let mut service = EmotionService::new(
            root.clone(),
            test_checkpoint_store(),
            profiles(),
            HashMap::new(),
            Arc::new(ManualClock::new(1_800_000_000)),
        );
        service.recover().unwrap();
        service.start().unwrap();
        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();
        let text = "thank you so much, that was perfect and really helpful";

        assert!(!handle.observe_user_message(&kira, text, "turn-1").unwrap().is_empty());
        let memories = handle.memories_json(&kira).unwrap();
        let state = handle.view(&kira).unwrap();
        handle.observe_user_message(&kira, text, "turn-1").unwrap();
        assert_eq!(handle.memories_json(&kira).unwrap(), memories);
        assert_eq!(handle.view(&kira).unwrap(), state);

        service.stop();
        fs::remove_dir_all(root).unwrap();
    }

    struct ConstantEmbedding;

    impl MemoryEmbeddingPort for ConstantEmbedding {
        fn embed(
            &self,
            texts: &[String],
            _purpose: EmbeddingPurpose,
            deadline: &kira_core::kernel::Deadline,
            clock: &dyn kira_core::kernel::MonotonicClock,
        ) -> Result<Option<Vec<Vec<f32>>>, String> {
            if deadline.expired(clock) {
                return Ok(None);
            }
            Ok(Some(texts.iter().map(|_| vec![0.1, 0.3, 0.7]).collect()))
        }
    }

    struct MemoryExitEvidenceCollector {
        records: std::sync::Mutex<Vec<crate::crash_evidence::CrashEvidence>>,
    }

    impl crate::crash_evidence::CrashEvidenceSink for MemoryExitEvidenceCollector {
        fn record(&self, evidence: &crate::crash_evidence::CrashEvidence) -> Result<(), ()> {
            self.records.lock().map_err(|_| ())?.push(evidence.clone());
            Ok(())
        }
    }

    #[test]
    fn disconnected_memory_worker_join_records_typed_exit_before_runtime_shutdown() {
        use crate::{
            crash_evidence::{
                CrashEvidenceKind, CrashEvidenceRuntimeService, PanicPayloadKind,
            },
            RuntimeBuilder,
        };

        let sink = Arc::new(MemoryExitEvidenceCollector {
            records: std::sync::Mutex::new(Vec::new()),
        });
        let crash_service = CrashEvidenceRuntimeService::new_without_panic_hook(4, sink.clone());
        let crash_handle = crash_service.handle();
        let mut runtime = RuntimeBuilder::new()
            .register(crash_service)
            .build()
            .expect("Runtime");
        runtime.start().expect("Runtime start");

        let root = test_root("memory-worker-exit");
        let services = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .expect("Memory and Emotion services")
        .with_crash_evidence(crash_handle.clone());
        assert_eq!(services.memory_service.depends_on(), &["crash_evidence"][..]);

        let simulated_panic: std::thread::Result<()> = Err(Box::new("private memory worker panic"));
        assert!(record_memory_worker_join(simulated_panic, Some(&crash_handle)));

        runtime.shutdown();
        let records = sink.records.lock().expect("memory worker evidence");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].kind, CrashEvidenceKind::NativeWorkerExit);
        assert_eq!(records[0].worker_name.as_deref(), Some("memory_worker"));
        assert_eq!(records[0].payload_kind, PanicPayloadKind::None);
        assert_eq!(records[0].exit_code, Some(1));
    }

    struct CharacterProfilesReady;

    impl Service for CharacterProfilesReady {
        fn name(&self) -> &'static str {
            "character_profiles"
        }
        fn start(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn stop(&mut self) {}
    }

    #[test]
    fn emotion_profile_provider_runs_after_profile_service_and_preserves_character_baselines() {
        let root = test_root("emotion-profile-provider");
        let mut resolved = profiles();
        resolved[0]
            .baseline_traits
            .insert("warmth".to_owned(), 0.76);
        let provider_profiles = resolved.clone();
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap()
        .with_emotion_profile_provider(move |defaults| {
            assert_eq!(defaults.len(), provider_profiles.len());
            Ok(provider_profiles.clone())
        });
        let (builder, emotion, _) =
            domains.register_into(RuntimeBuilder::new().register(CharacterProfilesReady));
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        assert_eq!(
            emotion.baseline_traits(&kira).unwrap().get("warmth"),
            Some(&0.76)
        );
        runtime.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn emotion_operations_keep_signals_feedback_memories_and_snapshot_character_scoped() {
        let root = test_root("emotion-operations");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, emotion, _) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        let signal = "praise".to_owned();
        let accepted = emotion
            .process_model_signals(&kira, std::slice::from_ref(&signal), "model-event-1")
            .unwrap();
        assert_eq!(accepted, vec![UserSignal::Praise]);
        assert!(emotion
            .process_model_signals(&kira, std::slice::from_ref(&signal), "model-event-2")
            .unwrap()
            .is_empty());
        assert!(emotion
            .observe_feedback(
                &kira,
                FeedbackCategory::LikedSupport,
                0.9,
                "feedback-event-1",
            )
            .unwrap());
        assert!(emotion
            .observe_memory_event(
                &kira,
                "interaction",
                "The user values supportive conversations",
                12.0,
                Some("down"),
                "emotion-memory-1",
            )
            .unwrap());

        let memories = emotion.memories(&kira, 16).unwrap();
        assert_eq!(memories.len(), 1);
        assert!(emotion.memories(&ren, 16).unwrap().is_empty());

        let snapshot = emotion.snapshot_json(&kira).unwrap();
        emotion.restore_snapshot_json(&kira, &snapshot).unwrap();
        assert_eq!(emotion.view(&kira).unwrap().character_id, kira);
        assert_eq!(emotion.view(&ren).unwrap().character_id, ren);

        runtime.shutdown();
        assert!(emotion.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn emotion_runtime_locks_are_character_local() {
        let root = test_root("emotion-character-locks");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, emotion, _) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        let kira_first = emotion.runtime_for(&kira).unwrap();
        let kira_again = emotion.runtime_for(&kira).unwrap();
        let ren_lease = emotion.runtime_for(&ren).unwrap();

        assert!(Arc::ptr_eq(&kira_first.runtime, &kira_again.runtime));
        assert!(!Arc::ptr_eq(&kira_first.runtime, &ren_lease.runtime));
        let kira_guard = kira_first.runtime.lock().unwrap();
        assert!(ren_lease.runtime.try_lock().is_ok());
        drop(kira_guard);
        drop(kira_first);
        drop(kira_again);
        drop(ren_lease);

        runtime.shutdown();
        assert!(emotion.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn one_runtime_recovers_and_stops_both_character_domain_owners() {
        let root = test_root("lifecycle");
        let emotion_dir = root.join("emotion");
        let memory_dir = root.join("memory");
        let clock = Arc::new(ManualClock::new(1_800_000_000));
        let checkpoint_store = test_checkpoint_store();
        let domains = MemoryEmotionServices::new(
            checkpoint_store.clone(),
            emotion_dir.clone(),
            memory_dir.clone(),
            profiles(),
            clock.clone(),
        )
        .unwrap();
        let (builder, emotion, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        assert_eq!(runtime.start_order(), vec!["emotion", "memory"]);
        runtime.start().unwrap();
        assert!(emotion.is_ready().unwrap());
        assert!(memory.is_ready().unwrap());

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        emotion
            .observe_user_message(&kira, "I really appreciate your help", "turn-1:user")
            .unwrap();
        emotion
            .observe_user_message(&ren, "I am excited about this", "turn-2:user")
            .unwrap();

        let first = memory
            .observe_committed_message(
                &kira,
                "1001",
                "user",
                "I usually work at 8 AM and I enjoy playing guitar",
                &flags(),
            )
            .unwrap();
        let duplicate = memory
            .observe_committed_message(
                &kira,
                "1001",
                "user",
                "I usually work at 8 AM and I enjoy playing guitar",
                &flags(),
            )
            .unwrap();
        assert!(first.is_some());
        assert!(duplicate.is_none());
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);
        assert_eq!(memory.stats(&ren).unwrap().habits_messages, 0);

        runtime.shutdown();
        assert!(!emotion.is_ready().unwrap());
        assert!(!memory.is_ready().unwrap());
        assert!(emotion.last_error().unwrap().is_none());
        assert!(memory.last_error().unwrap().is_none());

        // Reopening reconstructs the same character-scoped owners from the existing stores.
        let domains = MemoryEmotionServices::new(
            checkpoint_store,
            &emotion_dir,
            &memory_dir,
            profiles(),
            clock,
        )
        .unwrap();
        let (builder, emotion, memory) = domains.register_into(RuntimeBuilder::new());
        let mut recovered = builder.build().unwrap();
        recovered.start().unwrap();
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);
        assert_eq!(memory.stats(&ren).unwrap().habits_messages, 0);
        let kira_view = emotion.view(&kira).unwrap();
        let ren_view = emotion.view(&ren).unwrap();
        assert_eq!(kira_view.character_id, kira);
        assert_eq!(ren_view.character_id, ren);
        recovered.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_embedding_provider_indexes_and_query_failure_falls_back_to_lexical() {
        let root = test_root("memory-embedding");
        let monotonic = Arc::new(ManualClock::new(1_800_000_000));
        let binding = MemoryEmbeddingBinding::new(
            MemoryEmbeddingContract::new("test/fixed-embedding", 1, 16, 1024).unwrap(),
            Arc::new(ConstantEmbedding),
            monotonic.clone(),
        );
        let wall = Arc::new(ManualClock::new(1_800_000_000));
        let domains = MemoryEmotionServices::new_with_legacy_files_and_embedding(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            HashMap::new(),
            Some(binding),
            wall,
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        memory
            .add_note(&kira, "My preferred instrument is a classical guitar", None)
            .unwrap();
        let deadline = Deadline::after(monotonic.as_ref(), std::time::Duration::from_secs(2));
        let index_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while memory.vector_count(&kira).unwrap() == 0 {
            assert!(
                std::time::Instant::now() < index_deadline,
                "MemoryService vector worker did not persist the pending embedding"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let hybrid = memory
            .retrieve_with_embedding(&kira, "preferred instrument guitar", 8, &deadline)
            .unwrap();
        assert!(!hybrid.is_empty());
        assert_eq!(memory.vector_count(&kira).unwrap(), 1);

        monotonic.advance(std::time::Duration::from_secs(3));
        let expired = Deadline::after(monotonic.as_ref(), std::time::Duration::ZERO);
        let lexical = memory
            .retrieve_with_embedding(&kira, "preferred instrument guitar", 8, &expired)
            .unwrap();
        assert!(!lexical.is_empty());

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_backfill_uses_monotonic_watermark_and_idempotent_message_transactions() {
        let root = test_root("memory-backfill");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let rows = vec![
            BackfillMessage {
                message_id: "1".to_owned(),
                role: "user".to_owned(),
                content: "I usually work at 8 AM and I enjoy playing guitar".to_owned(),
                timestamp: 1_799_999_900,
                flags: flags(),
            },
            BackfillMessage {
                message_id: "2".to_owned(),
                role: "assistant".to_owned(),
                content: "That sounds like a good routine.".to_owned(),
                timestamp: 1_799_999_950,
                flags: flags(),
            },
        ];
        let first = memory.backfill_history_batch(&kira, &rows, 500).unwrap();
        assert_eq!(first.processed, 2);
        assert_eq!(first.newly_observed, 2);
        assert_eq!(first.duplicates, 0);
        assert_eq!(first.last_message_id.as_deref(), Some("2"));
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);

        let replay = memory.backfill_history_batch(&kira, &rows, 500).unwrap();
        assert_eq!(replay.processed, 2);
        assert_eq!(replay.newly_observed, 0);
        assert_eq!(replay.duplicates, 2);
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);

        assert!(memory
            .backfill_history_batch(
                &kira,
                &[
                    BackfillMessage {
                        message_id: "4".to_owned(),
                        role: "user".to_owned(),
                        content: "More history".to_owned(),
                        timestamp: 1_799_999_960,
                        flags: flags(),
                    },
                    BackfillMessage {
                        message_id: "3".to_owned(),
                        role: "user".to_owned(),
                        content: "Out of order".to_owned(),
                        timestamp: 1_799_999_970,
                        flags: flags(),
                    },
                ],
                500,
            )
            .is_err());

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_writer_cursor_and_model_fact_batches_are_character_scoped_and_idempotent() {
        let root = test_root("memory-writer");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        assert_eq!(memory.writer_cursor(&kira).unwrap(), 0);
        memory.set_writer_cursor(&kira, 42).unwrap();
        assert_eq!(memory.writer_cursor(&kira).unwrap(), 42);
        assert_eq!(memory.writer_cursor(&ren).unwrap(), 0);

        let rejected = memory
            .ingest_model_facts(&kira, "batch-1", "{invalid json", &[])
            .unwrap()
            .unwrap();
        assert_eq!(rejected.rejected.len(), 1);
        assert!(memory
            .ingest_model_facts(&kira, "batch-1", "{invalid json", &[])
            .unwrap()
            .is_none());

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_worker_diagnostics_are_bounded() {
        let queue = MemoryWorkerQueue::default();
        queue.record_diagnostic("x".repeat(2_000));
        let diagnostics = queue.take_diagnostics();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].chars().count(), 512);
    }

    #[test]
    fn memory_observation_queue_flushes_in_order_and_replays_idempotently() {
        let root = test_root("memory-observation-queue");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        memory
            .enqueue_observation(
                &kira,
                "501",
                "user",
                "I usually work at 8 AM and I enjoy playing guitar",
                1_799_999_900,
                &flags(),
            )
            .unwrap();
        memory
            .enqueue_observation(
                &kira,
                "501",
                "user",
                "I usually work at 8 AM and I enjoy playing guitar",
                1_799_999_900,
                &flags(),
            )
            .unwrap();
        assert!(memory.flush_observations().unwrap().is_empty());
        assert_eq!(memory.stats(&kira).unwrap().habits_messages, 1);
        assert!(memory
            .list_items(&kira, false, 32)
            .unwrap()
            .iter()
            .any(|item| item.text.contains("guitar") && item.ts == 1_799_999_900));

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_queue_enforces_job_and_byte_budgets_and_can_abandon_pending_work() {
        let queue = MemoryWorkerQueue::default();
        for index in 0..MEMORY_WORK_QUEUE_CAPACITY {
            queue
                .push(MemoryWorkItem::Observe(MemoryObservation {
                    character_id: CharacterId::new("kira").unwrap(),
                    message_id: index.to_string(),
                    role: "user".to_owned(),
                    content: "x".to_owned(),
                    timestamp: 100,
                    flags: flags(),
                }))
                .unwrap();
        }
        assert!(matches!(
            queue.push(MemoryWorkItem::Observe(MemoryObservation {
                character_id: CharacterId::new("kira").unwrap(),
                message_id: "overflow".to_owned(),
                role: "user".to_owned(),
                content: "x".to_owned(),
                timestamp: 100,
                flags: flags(),
            })),
            Err(MemoryEmotionError::WorkerQueueFull)
        ));
        let (jobs, bytes) = queue.abandon_pending();
        assert_eq!(jobs, MEMORY_WORK_QUEUE_CAPACITY);
        assert!(bytes > 0);
        assert!(queue.next_job().is_none());
    }

    #[test]
    fn memory_queue_enforces_aggregate_byte_budget_for_history_pages() {
        let queue = MemoryWorkerQueue::default();
        let row_content = "x".repeat(MEMORY_MAX_OBSERVATION_BYTES);
        let rows = (1..=MEMORY_BACKFILL_BATCH_LIMIT)
            .map(|index| BackfillMessage {
                message_id: index.to_string(),
                role: "user".to_owned(),
                content: row_content.clone(),
                timestamp: 100,
                flags: flags(),
            })
            .collect::<Vec<_>>();
        let (reply_one, _receiver_one) = mpsc::sync_channel(1);
        let first = MemoryWorkItem::Backfill {
            character_id: CharacterId::new("kira").unwrap(),
            rows: rows.clone(),
            limit: MEMORY_BACKFILL_BATCH_LIMIT,
            reply: reply_one,
        };
        let first_bytes = first.estimated_bytes();
        assert!(first_bytes < MEMORY_WORK_QUEUE_BYTE_BUDGET);
        queue.push(first).unwrap();

        let (reply_two, _receiver_two) = mpsc::sync_channel(1);
        let second = MemoryWorkItem::Backfill {
            character_id: CharacterId::new("kira").unwrap(),
            rows,
            limit: MEMORY_BACKFILL_BATCH_LIMIT,
            reply: reply_two,
        };
        assert!(matches!(
            queue.push(second),
            Err(MemoryEmotionError::WorkerQueueFull)
        ));
        let (jobs, bytes) = queue.abandon_pending();
        assert_eq!(jobs, 1);
        assert_eq!(bytes, first_bytes);
    }

    #[test]
    fn memory_vector_queue_coalesces_character_requests_and_stops_cleanly() {
        let queue = MemoryWorkerQueue::default();
        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        queue.request_vector_index(kira.clone()).unwrap();
        queue.request_vector_index(kira.clone()).unwrap();
        queue.request_vector_index(ren.clone()).unwrap();
        assert_eq!(
            queue
                .state
                .lock()
                .unwrap()
                .pending_vector_characters
                .len(),
            2
        );
        queue.stop();
        assert!(queue.next_job().is_none());

        let root = test_root("memory-vector-queue");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();
        memory.request_vector_index(&kira).unwrap();
        memory.request_vector_index(&ren).unwrap();
        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        assert!(memory.request_vector_index(&kira).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_shutdown_drains_existing_store_leases_before_checkpoint() {
        let root = test_root("memory-drain");
        let mut service = MemoryService::new(
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
            HashMap::new(),
        );
        service.recover().unwrap();
        service.start().unwrap();

        let handle = service.handle();
        let kira = CharacterId::new("kira").unwrap();
        let lease = handle.store_for(&kira).unwrap();
        let shutdown = std::thread::spawn(move || service.stop());

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let state = handle.state.lock().unwrap();
            if state.phase == DomainPhase::Stopped {
                assert_eq!(state.active_calls, 1);
                drop(state);
                break;
            }
            drop(state);
            assert!(
                std::time::Instant::now() < deadline,
                "Memory shutdown did not close admission"
            );
            std::thread::yield_now();
        }

        assert!(!shutdown.is_finished());
        drop(lease);
        shutdown.join().unwrap();
        assert!(handle.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_owner_preserves_scoped_crud_forget_and_history_watermark_operations() {
        let root = test_root("memory-use-cases");
        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, _, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        let note = memory
            .add_note(&kira, "My preferred instrument is an acoustic guitar", None)
            .unwrap();
        let kira_items = memory.list_items(&kira, false, 32).unwrap();
        assert!(kira_items.iter().any(|item| item.id == note.id.to_string()));
        assert!(memory.list_items(&ren, false, 32).unwrap().is_empty());

        assert!(memory
            .update_item(&kira, &note.id.to_string(), "My preferred instrument is a classical guitar")
            .unwrap());
        assert!(memory
            .list_items(&kira, false, 32)
            .unwrap()
            .iter()
            .any(|item| item.id == note.id.to_string()
                && item.text.contains("classical guitar")));
        assert!(memory
            .delete_item(&kira, &note.id.to_string())
            .unwrap());
        assert!(!memory
            .delete_item(&kira, &note.id.to_string())
            .unwrap());

        memory.forget_conversation(&kira).unwrap();
        memory.forget_all(&kira, "500").unwrap();
        assert_eq!(memory.stats(&kira).unwrap().history_watermark, "500");
        assert_eq!(memory.stats(&kira).unwrap().active_facts, 0);
        assert_ne!(memory.stats(&ren).unwrap().history_watermark, "500");

        runtime.shutdown();
        assert!(memory.last_error().unwrap().is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn runtime_never_reports_ready_when_emotion_recovery_finds_unimported_legacy_data() {
        let root = test_root("legacy");
        fs::create_dir_all(root.join("emotion")).unwrap();
        fs::write(
            root.join("emotion").join("kira.emotion.json"),
            r#"{"schema_version":5,"character_id":"kira","captured_at":100}"#,
        )
        .unwrap();

        let domains = MemoryEmotionServices::new(
            test_checkpoint_store(),
            root.join("emotion"),
            root.join("memory"),
            profiles(),
            Arc::new(ManualClock::new(200)),
        )
        .unwrap();
        let (builder, emotion, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        assert!(runtime.start().is_err());
        assert!(!emotion.is_ready().unwrap());
        assert!(!memory.is_ready().unwrap());
        runtime.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn legacy_python_runtime_files_are_imported_once_and_retained() {
        let root = test_root("legacy-runtime-import");
        let emotion_dir = root.join("emotion");
        let memory_dir = root.join("memory");
        let old_dir = root.join("old-python-state");
        let sidecar_dir = root.join("old-sidecars");
        fs::create_dir_all(&old_dir).unwrap();
        let runtime_state = old_dir.join("kira-runtime.json");
        let legacy_mood = old_dir.join("kira-mood.json");
        fs::write(&runtime_state, "{}").unwrap();
        fs::write(&legacy_mood, "{}").unwrap();

        let mut sources = HashMap::new();
        sources.insert(
            CharacterId::new("kira").unwrap(),
            LegacyEmotionFiles::new(&runtime_state, &legacy_mood, &sidecar_dir),
        );
        for name in ["ren", "mika"] {
            sources.insert(
                CharacterId::new(name).unwrap(),
                LegacyEmotionFiles::new(
                    old_dir.join(format!("{name}-runtime.json")),
                    old_dir.join(format!("{name}-mood.json")),
                    sidecar_dir.clone(),
                ),
            );
        }
        let clock = Arc::new(ManualClock::new(1_800_000_100));
        let checkpoint_store = test_checkpoint_store();
        let domains = MemoryEmotionServices::new_with_legacy_files(
            checkpoint_store.clone(),
            emotion_dir.clone(),
            memory_dir,
            profiles(),
            sources,
            clock.clone(),
        )
        .unwrap();
        let (builder, emotion, memory) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        assert_eq!(emotion.view(&kira).unwrap().character_id, kira);
        assert!(checkpoint_store.has_database(&kira));
        assert!(runtime_state.is_file());
        assert!(legacy_mood.is_file());

        runtime.shutdown();
        assert!(emotion.last_error().unwrap().is_none());
        assert!(memory.last_error().unwrap().is_none());

        // The second open must use the new SQLite checkpoint, not re-import the retained source.
        let domains = MemoryEmotionServices::new(
            checkpoint_store,
            emotion_dir,
            root.join("memory"),
            profiles(),
            clock,
        )
        .unwrap();
        let (builder, emotion, _) = domains.register_into(RuntimeBuilder::new());
        let mut reopened = builder.build().unwrap();
        reopened.start().unwrap();
        assert_eq!(emotion.view(&kira).unwrap().character_id, kira);
        reopened.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn verified_legacy_emotion_sidecar_is_migrated_to_sqlite_before_ready() {
        let root = test_root("legacy-sidecar-import");
        let emotion_dir = root.join("emotion");
        let memory_dir = root.join("memory");
        let sidecar_dir = root.join("old-sidecars");
        fs::create_dir_all(&sidecar_dir).unwrap();

        let kira_profile = CharacterProfile {
            id: CharacterId::new("kira").unwrap(),
            display_name: "Kira".to_owned(),
            identity_version: 1,
            baseline_traits: canonical_traits(),
        };
        let mut old_runtime = SelfAwarenessRuntime::new();
        old_runtime.register(kira_profile.clone(), 100.0).unwrap();
        assert!(old_runtime
            .observe_memory_event(
                &kira_profile.id,
                "interaction",
                "Legacy memory survives the one-time migration",
                12.0,
                101.0,
                Some("down"),
                "legacy-memory-event",
            )
            .unwrap());
        let aggregate = old_runtime
            .aggregate_snapshot_json(&kira_profile.id, 101.0)
            .unwrap();
        let sidecar_path = sidecar_dir.join("kira.emotion.json");
        fs::write(&sidecar_path, aggregate).unwrap();

        let mut sources = HashMap::new();
        sources.insert(
            kira_profile.id.clone(),
            LegacyEmotionFiles::new(
                root.join("missing-runtime.json"),
                root.join("missing-mood.json"),
                &sidecar_dir,
            ),
        );
        for name in ["ren", "mika"] {
            sources.insert(
                CharacterId::new(name).unwrap(),
                LegacyEmotionFiles::new(
                    root.join(format!("{name}-runtime.json")),
                    root.join(format!("{name}-mood.json")),
                    sidecar_dir.clone(),
                ),
            );
        }
        let checkpoint_store = test_checkpoint_store();
        let domains = MemoryEmotionServices::new_with_legacy_files(
            checkpoint_store.clone(),
            emotion_dir.clone(),
            memory_dir,
            profiles(),
            sources,
            Arc::new(ManualClock::new(200)),
        )
        .unwrap();
        let (builder, emotion, _) = domains.register_into(RuntimeBuilder::new());
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();

        let view = emotion.view(&kira_profile.id).unwrap();
        assert_eq!(view.character_id, kira_profile.id);
        assert_eq!(view.memory_count, 1);
        assert!(checkpoint_store.has_database(&kira_profile.id));
        assert!(sidecar_path.is_file());

        runtime.shutdown();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn configuration_rejects_duplicate_and_unmanaged_custom_characters() {
        let mut values = profiles();
        values.push(values[0].clone());
        assert!(matches!(
            MemoryEmotionServices::new(
                test_checkpoint_store(),
                test_root("duplicates"),
                test_root("duplicates-memory"),
                values,
                Arc::new(ManualClock::new(100)),
            ),
            Err(MemoryEmotionError::DuplicateCharacter)
        ));

        let custom = vec![CharacterProfile {
            id: CharacterId::new("custom_profile_123").unwrap(),
            display_name: "Custom".to_owned(),
            identity_version: 1,
            baseline_traits: canonical_traits(),
        }];
        assert!(matches!(
            MemoryEmotionServices::new(
            test_checkpoint_store(),
                test_root("custom"),
                test_root("custom-memory"),
                custom,
                Arc::new(ManualClock::new(100)),
            ),
            Err(MemoryEmotionError::UnsupportedCharacter)
        ));
    }
}
