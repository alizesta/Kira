//! PyO3 adapter for one character aggregate. Kept separate from runtime management APIs.
use crate::events::{EmotionEvent, EventApplyOutcome, UserSignal};
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::{ReflectionHint, SelfModel};
use crate::memory::{EmotionalMemory, MemoryCreateOutcome};
use crate::runtime::CharacterState;
use crate::EmotionalEngine;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[pyclass(name = "CharacterState")]
pub struct PyCharacterState {
    character_id: CharacterId,
    state: Arc<Mutex<CharacterState>>,
}

impl PyCharacterState {
    fn with_state<T, F>(&self, py: Python<'_>, operation: F) -> PyResult<T>
    where
        T: Send,
        F: FnOnce(&mut CharacterState, &CharacterId) -> PyResult<T> + Send,
    {
        let state = Arc::clone(&self.state);
        let character_id = self.character_id.clone();
        py.detach(move || {
            let mut guard = state
                .lock()
                .map_err(|_| PyRuntimeError::new_err("Rust character state lock is poisoned"))?;
            operation(&mut guard, &character_id)
        })
    }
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
            state: Arc::new(Mutex::new(state)),
        })
    }

    #[getter]
    pub fn character_id(&self) -> String {
        self.character_id.as_str().to_owned()
    }

    pub fn advance(&self, py: Python<'_>, now: f64) -> PyResult<()> {
        self.with_state(py, move |state, character_id| {
            state
                .advance(character_id, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn snapshot_json(&self, py: Python<'_>, now: f64) -> PyResult<String> {
        self.with_state(py, move |state, character_id| {
            state
                .snapshot_json(character_id, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn restore_snapshot_json(&self, py: Python<'_>, payload: &str, now: f64) -> PyResult<()> {
        self.with_state(py, move |state, character_id| {
            state
                .restore_snapshot_json(character_id, payload, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn observe_user_signals_json(
        &self,
        py: Python<'_>,
        payload: &str,
        now: f64,
    ) -> PyResult<()> {
        self.with_state(py, move |state, character_id| {
            let signals: Vec<UserSignal> = serde_json::from_str(payload)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            state
                .observe_typed_user_message(character_id, &signals, now)
                .map_err(PyValueError::new_err)
        })
    }

    /// Apply one validated canonical event through the per-character aggregate.
    pub fn apply_event_json(&self, py: Python<'_>, payload: &str) -> PyResult<String> {
        self.with_state(py, move |state, character_id| {
            let envelope: EmotionEvent = serde_json::from_str(payload)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let outcome = state
                .apply_event(character_id, envelope)
                .map_err(PyValueError::new_err)?;
            Ok(match outcome {
                EventApplyOutcome::Applied => "applied",
                EventApplyOutcome::Duplicate => "duplicate",
            }
            .to_owned())
        })
    }

    pub fn emotional_state_json(&self, py: Python<'_>) -> PyResult<String> {
        self.with_state(py, move |state, character_id| {
            state
                .emotional_state_json(character_id)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn self_model_json(&self, py: Python<'_>) -> PyResult<String> {
        self.with_state(py, move |state, character_id| {
            let model = state
                .self_model(character_id)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            serde_json::to_string(model).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn replace_self_model_json(&self, py: Python<'_>, payload: &str, now: i64) -> PyResult<()> {
        self.with_state(py, move |state, character_id| {
            if now < 0 {
                return Err(PyValueError::new_err("now must be non-negative"));
            }
            let model: SelfModel = serde_json::from_str(payload)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            state
                .replace_self_model(character_id, model, now as f64)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn record_uncertainty(&self, py: Python<'_>) -> PyResult<u64> {
        self.with_state(py, move |state, character_id| {
            state
                .record_uncertainty(character_id)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn record_error_json(
        &self,
        py: Python<'_>,
        evidence_ids_json: &str,
        now: i64,
    ) -> PyResult<u64> {
        self.with_state(py, move |state, character_id| {
            let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            state
                .record_error(character_id, &evidence_ids, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn record_verified_correction_json(
        &self,
        py: Python<'_>,
        evidence_ids_json: &str,
        now: i64,
    ) -> PyResult<u64> {
        self.with_state(py, move |state, character_id| {
            let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            state
                .record_verified_correction(character_id, &evidence_ids, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn publish_reflection_json(&self, py: Python<'_>, payload: &str, now: i64) -> PyResult<()> {
        self.with_state(py, move |state, character_id| {
            let hint: ReflectionHint = serde_json::from_str(payload)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            state
                .publish_reflection(character_id, hint, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn create_emotional_memory_json(
        &self,
        py: Python<'_>,
        payload: &str,
        now: i64,
    ) -> PyResult<String> {
        self.with_state(py, move |state, character_id| {
            let memory: EmotionalMemory = serde_json::from_str(payload)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let outcome = state
                .create_emotional_memory(character_id, memory, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            Ok(match outcome {
                MemoryCreateOutcome::Created => "created".to_owned(),
                MemoryCreateOutcome::Reinforced => "reinforced".to_owned(),
            })
        })
    }

    pub fn restore_emotional_memories_json(
        &self,
        py: Python<'_>,
        payload: &str,
        now: i64,
    ) -> PyResult<()> {
        self.with_state(py, move |state, character_id| {
            state
                .restore_emotional_memories(character_id, payload, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn recall_emotional_memories_json(
        &self,
        py: Python<'_>,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> PyResult<String> {
        self.with_state(py, move |state, character_id| {
            let records = state
                .recall_emotional_memories(character_id, query, now, limit)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            serde_json::to_string(&records)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn emotional_memories_json(&self, py: Python<'_>, now: i64) -> PyResult<String> {
        self.with_state(py, move |state, character_id| {
            state
                .serialize_emotional_memories(character_id, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn runtime_config_json(&self, py: Python<'_>) -> PyResult<String> {
        self.with_state(py, move |state, character_id| {
            state
                .emotional_engine(character_id)
                .map_err(|error| PyValueError::new_err(error.to_string()))?
                .to_runtime_config_json()
                .map_err(PyValueError::new_err)
        })
    }
}
