//! PyO3 adapters for the pure-Rust per-character runtime and snapshot contracts.
use crate::behavior;
use crate::events::{EmotionEvent, EventApplyOutcome, FeedbackCategory, UserSignal};
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::{ReflectionHint, SelfModel};
use crate::memory::{EmotionalMemory, MemoryCreateOutcome};
use crate::runtime::CharacterState;
use crate::self_awareness::{ReplyObservation, SelfAwarenessRuntime, UserTurn};
use crate::EmotionalEngine;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use std::collections::BTreeMap;

#[pyclass(name = "CharacterState")]
pub struct PyCharacterState {
    character_id: CharacterId,
    state: CharacterState,
}

#[pymethods]
impl PyCharacterState {
    #[new]
    #[pyo3(signature = (character_id, display_name, identity_version=1, baseline_traits_json="{}", runtime_config_json=None))]
    pub fn new(
        character_id: &str,
        display_name: &str,
        identity_version: u32,
        baseline_traits_json: &str,
        runtime_config_json: Option<&str>,
    ) -> PyResult<Self> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let baseline_traits: BTreeMap<String, f64> = serde_json::from_str(baseline_traits_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let profile = CharacterProfile {
            id: id.clone(),
            display_name: display_name.to_owned(),
            identity_version,
            baseline_traits,
        };
        profile
            .validate()
            .map_err(|error| PyValueError::new_err(error.to_string()))?;

        let engine = match runtime_config_json {
            Some(config) => {
                let default_engine = EmotionalEngine::new(0.0).map_err(PyValueError::new_err)?;
                let state_json = default_engine
                    .to_state_json()
                    .map_err(PyValueError::new_err)?;
                EmotionalEngine::from_snapshot_parts(&state_json, config, 0.0)
                    .map_err(PyValueError::new_err)?
            }
            None => EmotionalEngine::new(0.0).map_err(PyValueError::new_err)?,
        };
        let state = CharacterState::new_with_engine(profile, engine)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        Ok(Self {
            character_id: id,
            state,
        })
    }

    #[getter]
    pub fn character_id(&self) -> String {
        self.character_id.as_str().to_owned()
    }

    pub fn advance(&mut self, now: f64) -> PyResult<()> {
        self.state
            .advance(&self.character_id, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn snapshot_json(&mut self, now: f64) -> PyResult<String> {
        self.state
            .snapshot_json(&self.character_id, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn restore_snapshot_json(&mut self, payload: &str, now: f64) -> PyResult<()> {
        self.state
            .restore_snapshot_json(&self.character_id, payload, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn observe_user_signals_json(&mut self, payload: &str, now: f64) -> PyResult<()> {
        let signals: Vec<UserSignal> = serde_json::from_str(payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        self.state
            .emotional_engine_mut(&self.character_id)
            .map_err(|error| PyValueError::new_err(error.to_string()))?
            .observe_typed_user_message(&signals, now)
            .map_err(PyValueError::new_err)
    }

    /// Apply one validated canonical event through the per-character aggregate.
    pub fn apply_event_json(&mut self, payload: &str) -> PyResult<String> {
        let envelope: EmotionEvent = serde_json::from_str(payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let outcome = self
            .state
            .apply_event(&self.character_id, envelope)
            .map_err(PyValueError::new_err)?;
        Ok(match outcome {
            EventApplyOutcome::Applied => "applied",
            EventApplyOutcome::Duplicate => "duplicate",
        }
        .to_owned())
    }

    pub fn emotional_state_json(&self) -> PyResult<String> {
        self.state
            .emotional_engine(&self.character_id)
            .map_err(|error| PyValueError::new_err(error.to_string()))?
            .to_state_json()
            .map_err(PyValueError::new_err)
    }

    pub fn self_model_json(&self) -> PyResult<String> {
        let model = self
            .state
            .self_model(&self.character_id)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        serde_json::to_string(model).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn replace_self_model_json(&mut self, payload: &str, now: i64) -> PyResult<()> {
        if now < 0 {
            return Err(PyValueError::new_err("now must be non-negative"));
        }
        let model: SelfModel = serde_json::from_str(payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        self.state
            .replace_self_model(&self.character_id, model, now as f64)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn record_uncertainty(&mut self) -> PyResult<u64> {
        self.state
            .record_uncertainty(&self.character_id)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn record_error_json(&mut self, evidence_ids_json: &str, now: i64) -> PyResult<u64> {
        let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        self.state
            .record_error(&self.character_id, &evidence_ids, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn record_verified_correction_json(
        &mut self,
        evidence_ids_json: &str,
        now: i64,
    ) -> PyResult<u64> {
        let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        self.state
            .record_verified_correction(&self.character_id, &evidence_ids, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn publish_reflection_json(&mut self, payload: &str, now: i64) -> PyResult<()> {
        let hint: ReflectionHint = serde_json::from_str(payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        self.state
            .publish_reflection(&self.character_id, hint, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn create_emotional_memory_json(&mut self, payload: &str, now: i64) -> PyResult<String> {
        let memory: EmotionalMemory = serde_json::from_str(payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let outcome = self
            .state
            .create_emotional_memory(&self.character_id, memory, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        Ok(match outcome {
            MemoryCreateOutcome::Created => "created".to_owned(),
            MemoryCreateOutcome::Reinforced => "reinforced".to_owned(),
        })
    }

    pub fn restore_emotional_memories_json(&mut self, payload: &str, now: i64) -> PyResult<()> {
        self.state
            .restore_emotional_memories(&self.character_id, payload, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn recall_emotional_memories_json(
        &self,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> PyResult<String> {
        let records = self
            .state
            .recall_emotional_memories(&self.character_id, query, now, limit)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        serde_json::to_string(&records).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn emotional_memories_json(&self, now: i64) -> PyResult<String> {
        self.state
            .serialize_emotional_memories(&self.character_id, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn runtime_config_json(&self) -> PyResult<String> {
        self.state
            .emotional_engine(&self.character_id)
            .map_err(|error| PyValueError::new_err(error.to_string()))?
            .to_runtime_config_json()
            .map_err(PyValueError::new_err)
    }
}

/// Parse signal names, rejecting any unknown name. Used wherever the caller owns the vocabulary.
fn parse_signals_strict(names: Vec<String>) -> PyResult<Vec<UserSignal>> {
    names
        .into_iter()
        .map(|name| {
            UserSignal::parse(&name)
                .ok_or_else(|| PyValueError::new_err(format!("unknown signal: {name}")))
        })
        .collect()
}

/// Parse signal names, skipping unsupported ones. Language-model tags are untrusted, and Python
/// parity requires unsupported model tags to be ignored; everything that survives this filter is
/// then validated strictly by `parse_signals_strict` on the way into the engine.
fn parse_supported_model_signals(names: &[String]) -> Vec<UserSignal> {
    names
        .iter()
        .filter_map(|name| UserSignal::parse(name))
        .collect()
}

#[pyclass(name = "SelfAwarenessRuntime")]
pub struct PySelfAwarenessRuntime {
    runtime: SelfAwarenessRuntime,
}

#[pymethods]
impl PySelfAwarenessRuntime {
    /// Return only model-proposed signals not already accepted for this character.
    /// Unsupported model tags are skipped on purpose (see `parse_supported_model_signals`).
    pub fn unseen_model_signals_json(&self, id: &str, signals_json: &str) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let names: Vec<String> = serde_json::from_str(signals_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let signals = parse_supported_model_signals(&names);
        let unseen = self
            .runtime
            .unseen_model_signals(&id, &signals)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let names: Vec<&str> = unseen.iter().map(|signal| signal.as_str()).collect();
        serde_json::to_string(&names).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Return the canonical model-signal evidence weight owned by Rust.
    pub fn default_model_signal_weight(&self) -> f64 {
        crate::DEFAULT_MODEL_SIGNAL_WEIGHT
    }

    /// Read one character's immutable baseline traits without mutating runtime time.
    pub fn baseline_traits_json(&self, id: &str) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let traits = self
            .runtime
            .baseline_traits(&id)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        serde_json::to_string(&traits).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Classify raw user text into typed emotion inputs in Rust.
    pub fn classify_user_message_json(&self, text: &str) -> PyResult<String> {
        let signals: Vec<&str> = crate::classifier::classify_user_message(text)
            .iter()
            .map(|signal| signal.as_str())
            .collect();
        serde_json::to_string(&signals).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Classify explicit character-style feedback in Rust.
    pub fn classify_feedback(&self, text: &str) -> Option<String> {
        crate::classifier::classify_feedback(text).map(|category| category.as_str().to_owned())
    }

    /// Select high-signal interaction memories using the native memory policy.
    pub fn interaction_memory_candidates_json(&self, signals_json: &str) -> PyResult<String> {
        let names: Vec<String> = serde_json::from_str(signals_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let signals = parse_signals_strict(names)?;
        let candidates = crate::memory::interaction_memory_candidates(&signals);
        serde_json::to_string(&candidates).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Calculate the native impact for a qualifying reply memory.
    pub fn reply_memory_impact_json(
        &self,
        emotions_json: &str,
        intensity: f64,
        text: &str,
    ) -> PyResult<String> {
        let emotions: Vec<String> = serde_json::from_str(emotions_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let impact = crate::memory::reply_memory_impact(&emotions, intensity, text);
        serde_json::to_string(&impact).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Normalize model reply metadata using the Rust-owned reply vocabulary and bounds.
    pub fn normalize_reply_emotions_json(
        &self,
        emotions_json: &str,
        intensity: f64,
    ) -> PyResult<String> {
        let emotions: Vec<String> = serde_json::from_str(emotions_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let normalized = crate::events::normalize_reply_emotions(emotions, intensity)
            .map_err(PyValueError::new_err)?;
        serde_json::to_string(&normalized).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Classify weak reply-text emotion hints using the supplied validated library projection.
    pub fn classify_reply_emotion_json(
        &self,
        text: &str,
        emotions_json: &str,
        config_json: &str,
    ) -> PyResult<String> {
        let emotions: serde_json::Value = serde_json::from_str(emotions_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let config: serde_json::Value = serde_json::from_str(config_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        if !emotions.is_array() || !config.is_object() {
            return Err(PyValueError::new_err(
                "reply emotion classifier payload has invalid shape",
            ));
        }
        let result = crate::classifier::classify_reply_emotion(text, &emotions, &config);
        serde_json::to_string(&result).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    #[new]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self {
            runtime: SelfAwarenessRuntime::new(),
        }
    }

    /// Prepare a validated create/reinforce memory event entirely in Rust.
    pub fn prepare_memory_event_json(
        &self,
        character_id: &str,
        kind: &str,
        text: &str,
        impact: f64,
        now: f64,
        signal: Option<&str>,
    ) -> PyResult<String> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let payload = self
            .runtime
            .prepare_memory_event(&id, kind, text, impact, now, signal)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        serde_json::to_string(&payload).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Build a deterministic character-scoped ID for a new emotional memory.
    pub fn legacy_memory_id(
        &self,
        character_id: &str,
        kind: &str,
        signal: Option<&str>,
        text: &str,
    ) -> PyResult<String> {
        crate::identity::CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        if kind != "interaction" && kind != "kira_emotion" {
            return Err(PyValueError::new_err("unsupported emotional memory kind"));
        }
        if kind == "kira_emotion" && signal.is_some() {
            return Err(PyValueError::new_err(
                "character emotion memory cannot carry a user signal",
            ));
        }
        if let Some(value) = signal {
            if crate::events::UserSignal::parse(value).is_none() {
                return Err(PyValueError::new_err("unsupported emotional memory signal"));
            }
        }
        Ok(crate::legacy_import::memory_id(
            character_id,
            kind,
            signal,
            text,
        ))
    }

    /// Read and migrate legacy emotion files entirely inside the native Rust importer.
    #[pyo3(signature = (profile_json, runtime_state_path, legacy_mood_path, now, runtime_config_json=None))]
    pub fn import_legacy_runtime_files(
        &mut self,
        profile_json: &str,
        runtime_state_path: &str,
        legacy_mood_path: &str,
        now: f64,
        runtime_config_json: Option<&str>,
    ) -> PyResult<String> {
        let profile: CharacterProfile = serde_json::from_str(profile_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let imported = crate::legacy_import::convert_files(
            &profile,
            runtime_state_path,
            legacy_mood_path,
            now,
        )
        .map_err(PyValueError::new_err)?;
        let default_engine = EmotionalEngine::new(now).map_err(PyValueError::new_err)?;
        let config = match runtime_config_json {
            Some(payload) => payload.to_owned(),
            None => default_engine
                .to_runtime_config_json()
                .map_err(PyValueError::new_err)?,
        };
        let engine =
            EmotionalEngine::from_snapshot_parts(&imported.emotional_state_json, &config, now)
                .map_err(PyValueError::new_err)?;
        let mut imported_runtime = SelfAwarenessRuntime::new();
        imported_runtime
            .register_with_engine(profile.clone(), engine)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        imported_runtime
            .restore_memories(&profile.id, &imported.memories_json, now.floor() as i64)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        imported_runtime
            .restore_learning_json(&profile.id, &imported.learning_json, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let aggregate = imported_runtime
            .aggregate_snapshot_json(&profile.id, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        // Install only this character. Replacing the whole runtime would silently drop every
        // other registered character; the aggregate restore is atomic and keeps them untouched.
        self.runtime
            .restore_aggregate_json(&profile.id, &aggregate, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        Ok(aggregate)
    }

    #[pyo3(signature = (profile_json, now, runtime_config_json=None, emotional_state_json=None))]
    pub fn register_json(
        &mut self,
        profile_json: &str,
        now: f64,
        runtime_config_json: Option<&str>,
        emotional_state_json: Option<&str>,
    ) -> PyResult<String> {
        let profile: CharacterProfile =
            serde_json::from_str(profile_json).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let default_engine = EmotionalEngine::new(now).map_err(PyValueError::new_err)?;
        let default_state = default_engine
            .to_state_json()
            .map_err(PyValueError::new_err)?;
        let config = match runtime_config_json {
            Some(payload) => payload.to_owned(),
            None => default_engine
                .to_runtime_config_json()
                .map_err(PyValueError::new_err)?,
        };
        let state = emotional_state_json.unwrap_or(&default_state);
        let engine = EmotionalEngine::from_snapshot_parts(state, &config, now)
            .map_err(PyValueError::new_err)?;
        self.runtime
            .register_with_engine(profile, engine)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok("registered".to_owned())
    }

    /// Apply a canonical typed event envelope; returns false when its ID was already accepted.
    pub fn apply_event_json(&mut self, payload: &str) -> PyResult<bool> {
        let event: EmotionEvent = serde_json::from_str(payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        self.runtime
            .apply_event(&event)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn observe_user_turn_json(
        &mut self,
        id: &str,
        signals_json: &str,
        model_signals_json: &str,
        weight: f64,
        now: f64,
    ) -> PyResult<()> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let signals: Vec<String> =
            serde_json::from_str(signals_json).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let model_names: Vec<String> = serde_json::from_str(model_signals_json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let turn = UserTurn {
            signals: parse_signals_strict(signals)?,
            model_signals: parse_signals_strict(model_names)?,
            model_weight: weight,
        };
        self.runtime
            .observe_user_turn(&id, &turn, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn observe_reply_json(
        &mut self,
        id: &str,
        emotions_json: &str,
        intensity: f64,
        now: f64,
    ) -> PyResult<()> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let emotions: Vec<String> = serde_json::from_str(emotions_json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .observe_reply(
                &id,
                &ReplyObservation {
                    emotions,
                    intensity,
                },
                now,
            )
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn observe_feedback(&mut self, id: &str, category: &str, now: f64) -> PyResult<()> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let category = FeedbackCategory::parse(category)
            .ok_or_else(|| PyValueError::new_err("unknown feedback category"))?;
        self.runtime
            .observe_feedback(&id, category, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Select delivery behaviour in the native Rust policy for one registered character.
    pub fn decide_behavior_json(
        &self,
        id: &str,
        user_text: &str,
        mood_json: &str,
        mode_name: &str,
        initiative: &str,
    ) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        // A registered character is required; this prevents ambient/global policy state.
        self.runtime
            .learning_json(&id)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let mood: serde_json::Value = serde_json::from_str(mood_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        if !mood.is_object() {
            return Err(PyValueError::new_err(
                "behavior mood payload must be an object",
            ));
        }
        if let Some(scope) = mood.get("character_id").and_then(serde_json::Value::as_str) {
            if scope != id.as_str() {
                return Err(PyValueError::new_err("behavior character scope mismatch"));
            }
        }
        let decision = behavior::decide(user_text, &mood, mode_name, initiative);
        serde_json::to_string(&decision).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    pub fn view_json(&mut self, id: &str, now: f64) -> PyResult<String> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let view = self
            .runtime
            .view(&id, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let learning_projection: serde_json::Value = serde_json::from_str(
            &self
                .runtime
                .learning_json(&id)
                .map_err(|e| PyValueError::new_err(e.to_string()))?,
        )
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let projection = serde_json::json!({
            "character_id": view.character_id.as_str(), "display_name": view.display_name,
            "identity_version": view.identity_version, "emotional_state_json": view.emotional_state_json,
            "verified_capabilities": view.verified_capabilities, "inferred_capabilities": view.inferred_capabilities,
            "unknown_capabilities": view.unknown_capabilities, "limits": view.limits,
            "active_reflection": view.active_reflection, "memory_count": view.memory_count,
            "learning": learning_projection
        });
        serde_json::to_string(&projection).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn replace_self_model_json(&mut self, id: &str, payload: &str, now: f64) -> PyResult<()> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let model: SelfModel =
            serde_json::from_str(payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .replace_self_model(&id, model, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn record_uncertainty(&mut self, id: &str) -> PyResult<u64> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .record_uncertainty(&id)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn record_error_json(
        &mut self,
        id: &str,
        evidence_ids_json: &str,
        now: i64,
    ) -> PyResult<u64> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .record_error(&id, &evidence_ids, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn record_verified_correction_json(
        &mut self,
        id: &str,
        evidence_ids_json: &str,
        now: i64,
    ) -> PyResult<u64> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .record_verified_correction(&id, &evidence_ids, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn publish_reflection_json(&mut self, id: &str, payload: &str, now: i64) -> PyResult<()> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let hint: ReflectionHint =
            serde_json::from_str(payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .publish_reflection(&id, hint, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn restore_memories_json(&mut self, id: &str, payload: &str, now: i64) -> PyResult<()> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .restore_memories(&id, payload, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn recall_memories_json(
        &self,
        id: &str,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> PyResult<String> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let records = self
            .runtime
            .recall_memories(&id, query, now, limit)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        serde_json::to_string(&records).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn memories_json(&self, id: &str, now: i64) -> PyResult<String> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .memories_json(&id, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn snapshot_json(&mut self, id: &str, now: f64) -> PyResult<String> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .aggregate_snapshot_json(&id, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn restore_snapshot_json(&mut self, id: &str, payload: &str, now: f64) -> PyResult<()> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .restore_aggregate_json(&id, payload, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn learning_json(&self, id: &str) -> PyResult<String> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .learning_json(&id)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn restore_shadow_json(
        &mut self,
        id: &str,
        snapshot_payload: &str,
        learning_payload: &str,
        now: f64,
    ) -> PyResult<()> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let snapshot_value: serde_json::Value = serde_json::from_str(snapshot_payload)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let profile: CharacterProfile = serde_json::from_value(
            snapshot_value
                .get("profile")
                .cloned()
                .ok_or_else(|| PyValueError::new_err("snapshot profile is missing"))?,
        )
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
        if profile.id != id {
            return Err(PyValueError::new_err("snapshot character scope mismatch"));
        }
        let captured_at = snapshot_value
            .get("captured_at")
            .and_then(serde_json::Value::as_f64)
            .ok_or_else(|| PyValueError::new_err("snapshot capture time is invalid"))?;
        let envelope = serde_json::json!({
            "schema_version": crate::AGGREGATE_SNAPSHOT_SCHEMA,
            "character_id": id.as_str(),
            "captured_at": captured_at,
            "snapshot": snapshot_value,
            "learning_json": learning_payload,
        });
        let payload =
            serde_json::to_string(&envelope).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .restore_aggregate_json(&id, &payload, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn rollback_learning(&mut self, id: &str, version: u64, now: f64) -> PyResult<u64> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .rollback_learning(&id, version, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn restore_learning_json(&mut self, id: &str, payload: &str, now: f64) -> PyResult<()> {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime
            .restore_learning_json(&id, payload, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }
}
