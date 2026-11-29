//! PyO3 adapters for the pure-Rust per-character runtime and snapshot contracts.
use crate::events::UserSignal;
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::{ReflectionHint, SelfModel};
use crate::memory::{EmotionalMemory, MemoryCreateOutcome};
use crate::runtime::CharacterState;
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


// PyO3 facade bridge for the explicit KR-08 shadow adapter.
use crate::events::FeedbackCategory;
use crate::learning::{FeedbackEvidence, LearningState};
use crate::self_awareness::{ReplyObservation, SelfAwarenessRuntime, UserTurn};
use std::collections::HashMap;

#[pyclass(name = "SelfAwarenessRuntime")]
pub struct PySelfAwarenessRuntime {
    runtime: SelfAwarenessRuntime,
    learning: HashMap<CharacterId, LearningState>,
}

#[pymethods]
impl PySelfAwarenessRuntime {
    #[new]
    pub fn new() -> Self {
        Self { runtime: SelfAwarenessRuntime::new(), learning: HashMap::new() }
    }

    #[pyo3(signature = (profile_json, now, runtime_config_json=None))]
    pub fn register_json(&mut self, profile_json: &str, now: f64, runtime_config_json: Option<&str>) -> PyResult<String> {
        let profile: CharacterProfile = serde_json::from_str(profile_json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let id = profile.id.clone();
        if let Some(config) = runtime_config_json {
            let default_engine = EmotionalEngine::new(now).map_err(PyValueError::new_err)?;
            let state_payload = default_engine.to_state_json().map_err(PyValueError::new_err)?;
            let engine = EmotionalEngine::from_snapshot_parts(&state_payload, config, now).map_err(PyValueError::new_err)?;
            self.runtime.register_with_engine(profile.clone(), engine).map_err(|e| PyValueError::new_err(e.to_string()))?;
        } else {
            self.runtime.register(profile.clone(), now).map_err(|e| PyValueError::new_err(e.to_string()))?;
        }
        let learning = LearningState::with_defaults(id.clone(), &profile.baseline_traits);
        self.learning.insert(id, learning);
        Ok("registered".to_owned())
    }

    pub fn observe_user_turn_json(&mut self, id: &str, signals_json: &str, model_signals_json: &str, weight: f64, now: f64) -> PyResult<()> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let signals: Vec<String> = serde_json::from_str(signals_json).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let model_names: Vec<String> = serde_json::from_str(model_signals_json).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let convert = |names: Vec<String>| -> PyResult<Vec<UserSignal>> {
            names.into_iter().map(|name| UserSignal::parse(&name).ok_or_else(|| PyValueError::new_err(format!("unknown signal: {name}")))).collect()
        };
        let turn = UserTurn { signals: convert(signals)?, model_signals: convert(model_names)?, model_weight: weight };
        self.runtime.observe_user_turn(&id, &turn, now).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn observe_reply_json(&mut self, id: &str, emotions_json: &str, intensity: f64, now: f64) -> PyResult<()> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let emotions: Vec<String> = serde_json::from_str(emotions_json).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.observe_reply(&id, &ReplyObservation { emotions, intensity }, now).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn observe_feedback(&mut self, id: &str, category: &str, now: f64) -> PyResult<()> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let category = FeedbackCategory::parse(category).ok_or_else(|| PyValueError::new_err("unknown feedback category"))?;
        let mut next_learning = self.learning.get(&id).cloned().ok_or_else(|| PyValueError::new_err("character learning profile is not registered"))?;
        next_learning.record_feedback(&id, FeedbackEvidence::explicit(category), now).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.observe_feedback(&id, category, now).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.learning.insert(id, next_learning);
        Ok(())
    }

    pub fn view_json(&mut self, id: &str, now: f64) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let view = self.runtime.view(&id, now).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let learning = self.learning.get(&id).ok_or_else(|| PyValueError::new_err("character learning profile is not registered"))?;
        let learning_projection: serde_json::Value = serde_json::from_str(
            &learning.to_json(&id).map_err(|e| PyValueError::new_err(e.to_string()))?
        ).map_err(|e| PyValueError::new_err(e.to_string()))?;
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
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let model: SelfModel = serde_json::from_str(payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.replace_self_model(&id, model, now).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn record_uncertainty(&mut self, id: &str) -> PyResult<u64> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.record_uncertainty(&id).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn record_error_json(&mut self, id: &str, evidence_ids_json: &str, now: i64) -> PyResult<u64> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.record_error(&id, &evidence_ids, now).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn record_verified_correction_json(&mut self, id: &str, evidence_ids_json: &str, now: i64) -> PyResult<u64> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.record_verified_correction(&id, &evidence_ids, now).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn publish_reflection_json(&mut self, id: &str, payload: &str, now: i64) -> PyResult<()> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let hint: ReflectionHint = serde_json::from_str(payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.publish_reflection(&id, hint, now).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn snapshot_json(&mut self, id: &str, now: f64) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.snapshot_json(&id, now).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn restore_snapshot_json(&mut self, id: &str, payload: &str, now: f64) -> PyResult<()> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let value: serde_json::Value = serde_json::from_str(payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let profile: CharacterProfile = serde_json::from_value(value.get("profile").cloned().ok_or_else(|| PyValueError::new_err("snapshot profile is missing"))?).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.restore_snapshot_json(&id, payload, now).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.learning.entry(id.clone()).or_insert_with(|| LearningState::with_defaults(id, &profile.baseline_traits));
        Ok(())
    }

    pub fn learning_json(&self, id: &str) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let state = self.learning.get(&id).ok_or_else(|| PyValueError::new_err("character learning profile is not registered"))?;
        state.to_json(&id).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    pub fn restore_shadow_json(&mut self, id: &str, snapshot_payload: &str, learning_payload: &str, now: f64) -> PyResult<()> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let snapshot_value: serde_json::Value = serde_json::from_str(snapshot_payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let profile: CharacterProfile = serde_json::from_value(snapshot_value.get("profile").cloned().ok_or_else(|| PyValueError::new_err("snapshot profile is missing"))?).map_err(|e| PyValueError::new_err(e.to_string()))?;
        if profile.id != id {
            return Err(PyValueError::new_err("snapshot character scope mismatch"));
        }
        let mut next_learning = self.learning.get(&id).cloned().unwrap_or_else(|| LearningState::with_defaults(id.clone(), &profile.baseline_traits));
        next_learning.restore_json(&id, learning_payload, now).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.runtime.restore_snapshot_json(&id, snapshot_payload, now).map_err(|e| PyValueError::new_err(e.to_string()))?;
        self.learning.insert(id, next_learning);
        Ok(())
    }

    pub fn restore_learning_json(&mut self, id: &str, payload: &str, now: f64) -> PyResult<()> {
        let id = CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let state = self.learning.get_mut(&id).ok_or_else(|| PyValueError::new_err("character learning profile is not registered"))?;
        state.restore_json(&id, payload, now).map_err(|e| PyValueError::new_err(e.to_string()))
    }
}
