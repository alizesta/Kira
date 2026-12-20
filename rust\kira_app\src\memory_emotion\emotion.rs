//! Emotion handle, runtime lease, character-scoped state and legacy sidecar handling.
#[allow(unused_imports)]
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DomainPhase {
    Built,
    Recovered,
    Ready,
    Stopped,
}

pub(super) struct EmotionState {
    pub(super) runtimes: HashMap<CharacterId, Arc<Mutex<Arc<SelfAwarenessRuntime>>>>,
    pub(super) phase: DomainPhase,
    pub(super) active_calls: usize,
    pub(super) last_error: Option<String>,
}

#[derive(Clone)]
pub struct EmotionHandle {
    pub(super) state: Arc<Mutex<EmotionState>>,
    pub(super) drained: Arc<Condvar>,
    pub(super) directory: Arc<PathBuf>,
    pub(super) checkpoint_store: Arc<dyn EmotionCheckpointStore>,
    pub(super) clock: Arc<dyn Clock>,
}

pub(super) struct EmotionRuntimeLease {
    pub(super) state: Arc<Mutex<EmotionState>>,
    pub(super) drained: Arc<Condvar>,
    pub(super) runtime: Arc<Mutex<Arc<SelfAwarenessRuntime>>>,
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
    pub(super) fn runtime_for(
        &self,
        character_id: &CharacterId,
    ) -> Result<EmotionRuntimeLease, MemoryEmotionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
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
            persist_emotion(
                &mut candidate,
                self.checkpoint_store.as_ref(),
                character_id,
                now,
            )?;
            *current = Arc::new(candidate);
        }
        Ok(published)
    }

    pub(super) fn timestamp(&self) -> Result<f64, MemoryEmotionError> {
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let signals = candidate
            .process_user_message(character_id, text, now, event_id)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(
            &mut candidate,
            self.checkpoint_store.as_ref(),
            character_id,
            now,
        )?;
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        candidate
            .observe_user_turn(character_id, turn, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(
            &mut candidate,
            self.checkpoint_store.as_ref(),
            character_id,
            now,
        )?;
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let result = candidate
            .process_reply(character_id, emotions, intensity, text, now, event_id)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(
            &mut candidate,
            self.checkpoint_store.as_ref(),
            character_id,
            now,
        )?;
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
            let current = lease
                .runtime
                .lock()
                .map_err(|_| MemoryEmotionError::LockPoisoned)?;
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let accepted = candidate
            .process_model_signals(character_id, signals, now, event_id)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(
            &mut candidate,
            self.checkpoint_store.as_ref(),
            character_id,
            now,
        )?;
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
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
            persist_emotion(
                &mut candidate,
                self.checkpoint_store.as_ref(),
                character_id,
                now,
            )?;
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let applied = candidate
            .observe_memory_event(character_id, kind, text, impact, now, signal, event_id)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        if applied {
            persist_emotion(
                &mut candidate,
                self.checkpoint_store.as_ref(),
                character_id,
                now,
            )?;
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let outcome = candidate
            .observe_tool_evidence_json(character_id, tools_json, hint_json, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(
            &mut candidate,
            self.checkpoint_store.as_ref(),
            character_id,
            now,
        )?;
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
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
        persist_emotion(
            &mut candidate,
            self.checkpoint_store.as_ref(),
            character_id,
            now,
        )?;
        *current = Arc::new(candidate);
        Ok(outcome)
    }

    pub fn advance(&self, character_id: &CharacterId) -> Result<(), MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        candidate
            .advance(character_id, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(
            &mut candidate,
            self.checkpoint_store.as_ref(),
            character_id,
            now,
        )?;
        *current = Arc::new(candidate);
        Ok(())
    }

    pub fn baseline_traits(
        &self,
        character_id: &CharacterId,
    ) -> Result<BTreeMap<String, f64>, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let runtime = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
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
        let runtime = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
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
        let runtime = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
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
        let runtime = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let now = self.timestamp()?.floor() as i64;
        runtime
            .recall_memories(character_id, query, now, limit.clamp(1, 128))
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))
    }

    pub fn memories_json(&self, character_id: &CharacterId) -> Result<String, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let runtime = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let now = self.timestamp()?.floor() as i64;
        runtime
            .memories_json(character_id, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))
    }

    /// Export the complete validated aggregate snapshot after advancing it to the shared clock.
    pub fn snapshot_json(&self, character_id: &CharacterId) -> Result<String, MemoryEmotionError> {
        let lease = self.runtime_for(character_id)?;
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        let snapshot = candidate
            .snapshot_json(character_id, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(
            &mut candidate,
            self.checkpoint_store.as_ref(),
            character_id,
            now,
        )?;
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
        let mut current = lease
            .runtime
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        let requested = self.timestamp()?;
        let mut candidate = current.as_ref().clone();
        let now = candidate
            .effective_timestamp(character_id, requested)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        candidate
            .restore_snapshot_json(character_id, payload, now)
            .map_err(|error| MemoryEmotionError::Emotion(error.to_string()))?;
        persist_emotion(
            &mut candidate,
            self.checkpoint_store.as_ref(),
            character_id,
            now,
        )?;
        *current = Arc::new(candidate);
        Ok(())
    }

    pub fn is_ready(&self) -> Result<bool, MemoryEmotionError> {
        let state = self
            .state
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        Ok(state.phase == DomainPhase::Ready)
    }

    /// Shutdown persistence failures are retained for the diagnostics owner to report.
    pub fn last_error(&self) -> Result<Option<String>, MemoryEmotionError> {
        let state = self
            .state
            .lock()
            .map_err(|_| MemoryEmotionError::LockPoisoned)?;
        Ok(state.last_error.clone())
    }
}

pub(super) fn persist_emotion(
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
    pub(super) handle: EmotionHandle,
    pub(super) checkpoint_store: Arc<dyn EmotionCheckpointStore>,
    pub(super) profiles: Vec<CharacterProfile>,
    pub(super) legacy_files: HashMap<CharacterId, LegacyEmotionFiles>,
    pub(super) profile_provider: Option<EmotionProfileProvider>,
}

impl EmotionService {
    pub(super) fn new(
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

    pub(super) fn restore_sidecar(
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
                directory, id, 0.0, now,
            )?);
        }
        candidates.sort_by(|left, right| right.captured_at.total_cmp(&left.captured_at));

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
            match restore_stored_envelope(runtime, id, &candidate, now, runtime_config_json) {
                Ok(()) => return Ok(true),
                Err(error) => {
                    failures.push(format!("generation {}: {error}", candidate.captured_at))
                }
            }
        }
        Err(format!(
            "no verified legacy Emotion generation for '{}' could be restored ({})",
            id.as_str(),
            failures.join("; ")
        ))
    }

    pub(super) fn import_legacy_files(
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
        let default_engine = EmotionalEngine::new(now).map_err(|error| error.to_string())?;
        let default_config = default_engine.to_runtime_config_json()?;
        let config = files
            .runtime_config_json
            .as_deref()
            .unwrap_or(default_config.as_str());
        let engine =
            EmotionalEngine::from_snapshot_parts(&imported.emotional_state_json, config, now)?;
        runtime
            .register_with_engine(profile.clone(), engine)
            .map_err(|error| error.to_string())?;
        runtime
            .restore_memories(&profile.id, &imported.memories_json, now.floor() as i64)
            .map_err(|error| error.to_string())?;
        runtime
            .restore_learning_json(&profile.id, &imported.learning_json, now)
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}
