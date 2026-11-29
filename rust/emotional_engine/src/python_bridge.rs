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
