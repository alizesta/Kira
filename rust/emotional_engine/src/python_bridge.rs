//! PyO3 adapters for the pure-Rust per-character runtime and snapshot contracts.
use crate::behavior;
use crate::events::{EmotionEvent, EventApplyOutcome, FeedbackCategory, UserSignal};
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::{ReflectionHint, SelfModel};
use crate::memory::{EmotionalMemory, MemoryCreateOutcome};
use crate::runtime::CharacterState;
use crate::self_awareness::{ReplyObservation, SelfAwarenessRuntime, UserTurn};
use crate::EmotionalEngine;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};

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
            let mut guard = state.lock()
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

    pub fn observe_user_signals_json(&self, py: Python<'_>, payload: &str, now: f64) -> PyResult<()> {
        self.with_state(py, move |state, character_id| {
        let signals: Vec<UserSignal> = serde_json::from_str(payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        state
            .emotional_engine_mut(character_id)
            .map_err(|error| PyValueError::new_err(error.to_string()))?
            .observe_typed_user_message(&signals, now)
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
            .emotional_engine(character_id)
            .map_err(|error| PyValueError::new_err(error.to_string()))?
            .to_state_json()
            .map_err(PyValueError::new_err)
    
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

    pub fn record_error_json(&self, py: Python<'_>, evidence_ids_json: &str, now: i64) -> PyResult<u64> {
        self.with_state(py, move |state, character_id| {
        let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        state
            .record_error(character_id, &evidence_ids, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    
        })
    }

    pub fn record_verified_correction_json(
        &self, py: Python<'_>,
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

    pub fn create_emotional_memory_json(&self, py: Python<'_>, payload: &str, now: i64) -> PyResult<String> {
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

    pub fn restore_emotional_memories_json(&self, py: Python<'_>, payload: &str, now: i64) -> PyResult<()> {
        self.with_state(py, move |state, character_id| {
        state
            .restore_emotional_memories(character_id, payload, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))
    
        })
    }

    pub fn recall_emotional_memories_json(
        &self, py: Python<'_>,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> PyResult<String> {
        self.with_state(py, move |state, character_id| {
        let records = state
            .recall_emotional_memories(character_id, query, now, limit)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        serde_json::to_string(&records).map_err(|error| PyValueError::new_err(error.to_string()))
    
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

/// Resolve an emotion's reaction through native capability gates and fallback chains.
#[pyfunction]
pub fn resolve_emotion_reaction_json(
    emotion_id: &str,
    emotions_json: &str,
    reactions_json: &str,
    profile_json: &str,
) -> PyResult<String> {
    let emotions: serde_json::Value = serde_json::from_str(emotions_json)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    let reactions: serde_json::Value = serde_json::from_str(reactions_json)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    let profile: serde_json::Value = serde_json::from_str(profile_json)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    if !emotions.is_array() || !reactions.is_object() || !profile.is_object() {
        return Err(PyValueError::new_err("emotion reaction payload has an invalid shape"));
    }
    serde_json::to_string(&crate::emotion_library::resolve_reaction(
        emotion_id, &emotions, &reactions, &profile,
    )).map_err(|error| PyValueError::new_err(error.to_string()))
}

/// Load and merge all versioned emotion-library assets in native Rust.
#[pyfunction]
pub fn load_emotion_library_json(directory: &str) -> PyResult<String> {
    crate::emotion_library::load_directory_json(directory)
        .map_err(PyValueError::new_err)
}

/// Parse model-authored emotion tags using the native, validated emotion vocabulary.
#[pyfunction]
pub fn parse_reply_tags_json(text: &str, library_json: &str) -> PyResult<String> {
    let library: serde_json::Value = serde_json::from_str(library_json)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    crate::emotion_parser::parse_reply_tags(text, &library)
        .map_err(PyValueError::new_err)
}


/// Build only the emotional-state section of a character prompt from a Rust snapshot.
#[pyfunction]
pub fn build_emotional_prompt_json(state_json: &str, mode: &str) -> PyResult<String> {
    let state: serde_json::Value = serde_json::from_str(state_json)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    if !state.is_object() {
        return Err(PyValueError::new_err("emotional prompt state must be a JSON object"));
    }
    Ok(crate::emotion_prompt::build_emotional_prompt(&state, mode))
}


/// Validate a versioned emotion-library JSON document in native Rust.
#[pyfunction]
pub fn validate_emotion_library_document_json(payload: &str, expected_kind: &str) -> PyResult<String> {
    crate::emotion_library::validate_document(payload, expected_kind)
        .map_err(PyValueError::new_err)
}

/// Resolve an emotion ID, display name, or alias using the native library vocabulary.
#[pyfunction]
pub fn resolve_emotion_name_json(name: &str, emotions_json: &str) -> PyResult<Option<String>> {
    let emotions: serde_json::Value = serde_json::from_str(emotions_json)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    if !emotions.is_array() {
        return Err(PyValueError::new_err("emotion vocabulary must be an array"));
    }
    Ok(crate::emotion_library::resolve_name(name, &emotions))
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

fn restore_stored_envelope(
    runtime: &mut SelfAwarenessRuntime,
    id: &CharacterId,
    candidate: &crate::persistence::StoredEnvelope,
    now: f64,
    runtime_config_json: Option<&str>,
) -> Result<(), String> {
    let aggregate = match candidate.schema_version {
        1 => {
            let mut snapshot = candidate
                .value
                .get("snapshot")
                .cloned()
                .ok_or_else(|| "legacy sidecar snapshot is missing".to_owned())?;
            if let Some(config) = runtime_config_json {
                serde_json::from_str::<serde_json::Value>(config)
                    .map_err(|error| format!("runtime config JSON is invalid: {error}"))?;
                let object = snapshot
                    .as_object_mut()
                    .ok_or_else(|| "legacy sidecar snapshot is not an object".to_owned())?;
                object.insert(
                    "runtime_config_json".to_owned(),
                    serde_json::Value::String(config.to_owned()),
                );
            }
            let learning = candidate
                .value
                .get("learning")
                .ok_or_else(|| "legacy sidecar learning payload is missing".to_owned())?;
            let learning_json = serde_json::to_string(learning)
                .map_err(|error| format!("legacy learning serialization failed: {error}"))?;
            serde_json::json!({
                "schema_version": crate::AGGREGATE_SNAPSHOT_SCHEMA,
                "character_id": id.as_str(),
                "captured_at": candidate.captured_at,
                "snapshot": snapshot,
                "learning_json": learning_json,
            })
        }
        crate::persistence::SIDECAR_SCHEMA_VERSION => {
            let mut aggregate = candidate
                .value
                .get("aggregate")
                .cloned()
                .ok_or_else(|| "aggregate sidecar body is missing".to_owned())?;
            if let Some(config) = runtime_config_json {
                serde_json::from_str::<serde_json::Value>(config)
                    .map_err(|error| format!("runtime config JSON is invalid: {error}"))?;
                let object = aggregate
                    .as_object_mut()
                    .ok_or_else(|| "aggregate sidecar body is not an object".to_owned())?;
                let snapshot = object
                    .get_mut("snapshot")
                    .and_then(serde_json::Value::as_object_mut)
                    .ok_or_else(|| "aggregate snapshot body is invalid".to_owned())?;
                snapshot.insert(
                    "runtime_config_json".to_owned(),
                    serde_json::Value::String(config.to_owned()),
                );
            }
            aggregate
        }
        _ => return Err("unsupported persisted sidecar schema".to_owned()),
    };
    let encoded = serde_json::to_string(&aggregate)
        .map_err(|error| format!("aggregate restore serialization failed: {error}"))?;
    runtime
        .restore_aggregate_json(id, &encoded, now)
        .map_err(|error| error.to_string())
}

#[pyclass(name = "SelfAwarenessRuntime")]
pub struct PySelfAwarenessRuntime {
    // Lock order: runtime_for briefly acquires the registry RwLock to clone/create an
    // Arc, releases it, and only then with_runtime acquires that character's Mutex.
    // Never acquire the registry lock while holding a character Mutex; native calls
    // never hold the registry lock. Each character has an independent runtime lock.
    runtimes: Arc<RwLock<HashMap<String, Arc<Mutex<SelfAwarenessRuntime>>>>>,
}

impl PySelfAwarenessRuntime {
    fn runtime_for(&self, character_id: &str) -> PyResult<Arc<Mutex<SelfAwarenessRuntime>>> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let key = id.as_str();
        if let Some(runtime) = self.runtimes
            .read()
            .map_err(|_| PyRuntimeError::new_err("Rust runtime registry lock is poisoned"))?
            .get(key)
            .cloned()
        {
            return Ok(runtime);
        }
        let mut registry = self.runtimes
            .write()
            .map_err(|_| PyRuntimeError::new_err("Rust runtime registry lock is poisoned"))?;
        Ok(registry
            .entry(key.to_owned())
            .or_insert_with(|| Arc::new(Mutex::new(SelfAwarenessRuntime::new())))
            .clone())
    }

    fn with_runtime<T, F>(
        &self, py: Python<'_>, character_id: &str, operation: F,
    ) -> PyResult<T>
    where
        T: Send,
        F: FnOnce(&mut SelfAwarenessRuntime) -> PyResult<T> + Send,
    {
        let runtime = self.runtime_for(character_id)?;
        py.detach(move || {
            let mut guard = runtime
                .lock()
                .map_err(|_| PyRuntimeError::new_err("Rust character runtime lock is poisoned"))?;
            operation(&mut guard)
        })
    }
}

#[pymethods]
impl PySelfAwarenessRuntime {
    /// Record explicit user-confirmed capability evidence through native self-model policy.
    pub fn record_user_confirmed_capability_json(
        &self, py: Python<'_>, character_id: &str, capability: &str, evidence_id: &str,
        now: f64, confidence: f64, limit: Option<&str>, correction: bool,
    ) -> PyResult<String> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let capability = capability.to_owned();
        let evidence_id = evidence_id.to_owned();
        let limit = limit.map(str::to_owned);
        self.with_runtime(py, character_id, move |runtime| runtime.record_user_confirmed_capability(
            &id, &capability, &evidence_id, now, confidence, limit.as_deref(), correction,
        ).map_err(|error| PyValueError::new_err(error.to_string())))
    }

    /// Apply tool evidence and a bounded reflection hint through native self-model policy.
    pub fn observe_tool_evidence_json(
        &self, py: Python<'_>, character_id: &str, tools_json: &str,
        hint_json: Option<&str>, now: f64,
    ) -> PyResult<String> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let tools_json = tools_json.to_owned();
        let hint_json = hint_json.map(str::to_owned);
        self.with_runtime(py, character_id, move |runtime| runtime.observe_tool_evidence_json(
            &id, &tools_json, hint_json.as_deref(), now,
        ).map_err(|error| PyValueError::new_err(error.to_string())))
    }

    /// Return only model-proposed signals not already accepted for this character.
    /// Unsupported model tags are skipped on purpose (see `parse_supported_model_signals`).
    pub fn unseen_model_signals_json(&self, py: Python<'_>, id: &str, signals_json: &str) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let names: Vec<String> = serde_json::from_str(signals_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let signals = parse_supported_model_signals(&names);
        self.with_runtime(py, id.as_str(), move |runtime| {
            let unseen = runtime.unseen_model_signals(&id, &signals)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let names: Vec<&str> = unseen.iter().map(|signal| signal.as_str()).collect();
            serde_json::to_string(&names).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Return only unseen model signals as a native Python list.
    pub fn unseen_model_signals(
        &self, py: Python<'_>, id: &str, names: Vec<String>,
    ) -> PyResult<Vec<String>> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let signals = parse_supported_model_signals(&names);
        self.with_runtime(py, id.as_str(), move |runtime| {
            let unseen = runtime.unseen_model_signals(&id, &signals)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            Ok(unseen.into_iter().map(|signal| signal.as_str().to_owned()).collect())
        })
    }

    /// Return the canonical model-signal evidence weight owned by Rust.
    pub fn default_model_signal_weight(&self) -> f64 {
        crate::DEFAULT_MODEL_SIGNAL_WEIGHT
    }

    /// Read immutable baseline traits as a native Python dictionary.
    pub fn baseline_traits<'py>(
        &self, py: Python<'py>, id: &str,
    ) -> PyResult<Bound<'py, PyDict>> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let traits = self.with_runtime(py, id.as_str(), move |runtime| {
            runtime.baseline_traits(&id)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })?;
        let result = PyDict::new(py);
        for (name, value) in traits {
            result.set_item(name, value)?;
        }
        Ok(result)
    }

    /// Read one character's immutable baseline traits without mutating runtime time.
    pub fn baseline_traits_json(&self, py: Python<'_>, id: &str) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        self.with_runtime(py, id.as_str(), move |runtime| {
            let traits = runtime.baseline_traits(&id)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            serde_json::to_string(&traits).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Classify raw user text into typed emotion inputs in Rust.
    pub fn classify_user_message_json(&self, py: Python<'_>, text: &str) -> PyResult<String> {
        py.detach(move || {
            let signals: Vec<&str> = crate::classifier::classify_user_message(text)
                .iter()
                .map(|signal| signal.as_str())
                .collect();
            serde_json::to_string(&signals).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Classify raw user text and return a native Python list of signal names.
    pub fn classify_user_message(&self, py: Python<'_>, text: &str) -> PyResult<Vec<String>> {
        py.detach(move || Ok(crate::classifier::classify_user_message(text)
            .into_iter().map(|signal| signal.as_str().to_owned()).collect()))
    }

    /// Classify explicit character-style feedback in Rust.
    pub fn classify_feedback(&self, py: Python<'_>, text: &str) -> Option<String> {
        py.detach(move || crate::classifier::classify_feedback(text)
            .map(|category| category.as_str().to_owned()))
    }

    /// Select interaction-memory candidates from a typed Python sequence.
    pub fn interaction_memory_candidates(
        &self, py: Python<'_>, names: Vec<String>,
    ) -> PyResult<Vec<(String, f64)>> {
        py.detach(move || {
            let signals = parse_signals_strict(names)?;
            Ok(crate::memory::interaction_memory_candidates(&signals)
                .into_iter().map(|(name, score)| (name.to_owned(), score)).collect())
        })
    }

    /// Calculate the qualifying reply-memory impact from a typed emotion sequence.
    pub fn reply_memory_impact(
        &self, py: Python<'_>, emotions: Vec<String>, intensity: f64, text: &str,
    ) -> Option<f64> {
        py.detach(move || crate::memory::reply_memory_impact(&emotions, intensity, text))
    }

    /// Normalize reply metadata and return a native Python tuple/list structure.
    pub fn normalize_reply_emotions(
        &self, py: Python<'_>, emotions: Vec<String>, intensity: f64,
    ) -> PyResult<(Vec<String>, f64)> {
        py.detach(move || crate::events::normalize_reply_emotions(emotions, intensity)
            .map_err(PyValueError::new_err))
    }

    /// Classify reply emotion using typed Python emotion/config containers.
    pub fn classify_reply_emotion(
        &self, py: Python<'_>, text: &str,
        emotions: &Bound<'_, PyAny>, config: &Bound<'_, PyAny>,
    ) -> PyResult<Option<(String, i64)>> {
        let json = py.import("json")?;
        let emotions_json: String = json.call_method1("dumps", (emotions,))?.extract()?;
        let config_json: String = json.call_method1("dumps", (config,))?.extract()?;
        py.detach(move || {
            let emotions: serde_json::Value = serde_json::from_str(&emotions_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let config: serde_json::Value = serde_json::from_str(&config_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            if !emotions.is_array() || !config.is_object() {
                return Err(PyValueError::new_err(
                    "reply emotion classifier payload has invalid shape",
                ));
            }
            Ok(crate::classifier::classify_reply_emotion(text, &emotions, &config))
        })
    }

    /// Select high-signal interaction memories using the native memory policy.
    pub fn interaction_memory_candidates_json(&self, py: Python<'_>, signals_json: &str) -> PyResult<String> {
        py.detach(move || {
            let names: Vec<String> = serde_json::from_str(signals_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let signals = parse_signals_strict(names)?;
            let candidates = crate::memory::interaction_memory_candidates(&signals);
            serde_json::to_string(&candidates).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Calculate the native impact for a qualifying reply memory.
    pub fn reply_memory_impact_json(
        &self, py: Python<'_>, emotions_json: &str, intensity: f64, text: &str,
    ) -> PyResult<String> {
        py.detach(move || {
            let emotions: Vec<String> = serde_json::from_str(emotions_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let impact = crate::memory::reply_memory_impact(&emotions, intensity, text);
            serde_json::to_string(&impact).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Normalize model reply metadata using the Rust-owned reply vocabulary and bounds.
    pub fn normalize_reply_emotions_json(
        &self, py: Python<'_>, emotions_json: &str, intensity: f64,
    ) -> PyResult<String> {
        py.detach(move || {
            let emotions: Vec<String> = serde_json::from_str(emotions_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let normalized = crate::events::normalize_reply_emotions(emotions, intensity)
                .map_err(PyValueError::new_err)?;
            serde_json::to_string(&normalized).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Classify weak reply-text emotion hints using the supplied validated library projection.
    pub fn classify_reply_emotion_json(
        &self, py: Python<'_>, text: &str, emotions_json: &str, config_json: &str,
    ) -> PyResult<String> {
        py.detach(move || {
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
        })
    }

    #[new]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self {
            runtimes: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Prepare a validated create/reinforce memory event entirely in Rust.
    pub fn prepare_memory_event_json(
        &self, py: Python<'_>, character_id: &str, kind: &str, text: &str,
        impact: f64, now: f64, signal: Option<&str>,
    ) -> PyResult<String> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let kind = kind.to_owned();
        let text = text.to_owned();
        let signal = signal.map(str::to_owned);
        self.with_runtime(py, character_id, move |runtime| {
            let payload = runtime.prepare_memory_event(&id, &kind, &text, impact, now, signal.as_deref())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            serde_json::to_string(&payload).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Prepare a memory event and return its payload as a native Python mapping.
    pub fn prepare_memory_event<'py>(
        &self, py: Python<'py>, character_id: &str, kind: &str, text: &str,
        impact: f64, now: f64, signal: Option<&str>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let kind = kind.to_owned();
        let text = text.to_owned();
        let signal = signal.map(str::to_owned);
        let encoded = self.with_runtime(py, character_id, move |runtime| {
            let payload = runtime.prepare_memory_event(&id, &kind, &text, impact, now, signal.as_deref())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            payload.map(|value| serde_json::to_string(&value)
                .map_err(|error| PyValueError::new_err(error.to_string()))).transpose()
        })?;
        match encoded {
            Some(value) => Ok(Some(py.import("json")?.call_method1("loads", (value,))?)),
            None => Ok(None),
        }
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
        &self, py: Python<'_>,
        profile_json: &str,
        runtime_state_path: &str,
        legacy_mood_path: &str,
        now: f64,
        runtime_config_json: Option<&str>,
    ) -> PyResult<String> {
        let profile: CharacterProfile = serde_json::from_str(profile_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let runtime_key = profile.id.as_str().to_owned();
        self.with_runtime(py, &runtime_key, move |runtime| {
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
        // This runtime handle is scoped to this character; install the migrated aggregate atomically.
        runtime
            .restore_aggregate_json(&profile.id, &aggregate, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        Ok(aggregate)
        })
    }

    #[pyo3(signature = (profile_json, now, runtime_config_json=None, emotional_state_json=None))]
    pub fn register_json(
        &self, py: Python<'_>,
        profile_json: &str,
        now: f64,
        runtime_config_json: Option<&str>,
        emotional_state_json: Option<&str>,
    ) -> PyResult<String> {
        let profile: CharacterProfile =
            serde_json::from_str(profile_json).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let runtime_key = profile.id.as_str().to_owned();
        self.with_runtime(py, &runtime_key, move |runtime| {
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
        runtime
            .register_with_engine(profile, engine)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok("registered".to_owned())
        })
    }

    /// Apply a typed Python event mapping; returns false for a duplicate event ID.
    pub fn apply_event(&self, py: Python<'_>, payload: &Bound<'_, PyDict>) -> PyResult<bool> {
        let json = py.import("json")?;
        let encoded: String = json.call_method1("dumps", (payload,))?.extract()?;
        let event: EmotionEvent = serde_json::from_str(&encoded)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let runtime_key = event.character_id.as_str().to_owned();
        self.with_runtime(py, &runtime_key, move |runtime| {
            runtime.apply_event(&event)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Apply a canonical typed event envelope; returns false when its ID was already accepted.
    pub fn apply_event_json(&self, py: Python<'_>, payload: &str) -> PyResult<bool> {
        let event: EmotionEvent = serde_json::from_str(payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let runtime_key = event.character_id.clone();
        self.with_runtime(py, &runtime_key, move |runtime| {
            runtime.apply_event(&event)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Observe typed signal lists without a JSON-string boundary.
    pub fn observe_user_turn(
        &self, py: Python<'_>, id: &str, signals: Vec<String>,
        model_signals: Vec<String>, weight: f64, now: f64,
    ) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let turn = UserTurn {
                signals: parse_signals_strict(signals)?,
                model_signals: parse_signals_strict(model_signals)?,
                model_weight: weight,
            };
            runtime.observe_user_turn(&id, &turn, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Observe typed reply emotion names without a JSON-string boundary.
    pub fn observe_reply(
        &self, py: Python<'_>, id: &str, emotions: Vec<String>,
        intensity: f64, now: f64,
    ) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            runtime.observe_reply(&id, &ReplyObservation { emotions, intensity }, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn observe_user_turn_json(
        &self, py: Python<'_>,
        id: &str,
        signals_json: &str,
        model_signals_json: &str,
        weight: f64,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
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
        runtime
            .observe_user_turn(&id, &turn, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn observe_reply_json(
        &self, py: Python<'_>,
        id: &str,
        emotions_json: &str,
        intensity: f64,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let emotions: Vec<String> = serde_json::from_str(emotions_json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .observe_reply(
                &id,
                &ReplyObservation {
                    emotions,
                    intensity,
                },
                now,
            )
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn observe_feedback(&self, py: Python<'_>, id: &str, category: &str, now: f64) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let category = FeedbackCategory::parse(category)
            .ok_or_else(|| PyValueError::new_err("unknown feedback category"))?;
        runtime
            .observe_feedback(&id, category, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    /// Select delivery behaviour in the native Rust policy for one registered character.
    /// Decide behavior from a typed mood dictionary and return a native Python mapping.
    pub fn decide_behavior<'py>(
        &self, py: Python<'py>, id: &str, user_text: &str,
        mood: &Bound<'_, PyDict>, mode_name: &str, initiative: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        let json = py.import("json")?;
        let mood_json: String = json.call_method1("dumps", (mood,))?.extract()?;
        let encoded = self.decide_behavior_json(
            py, id, user_text, &mood_json, mode_name, initiative,
        )?;
        py.import("json")?.call_method1("loads", (encoded,))
    }

    pub fn decide_behavior_json(
        &self, py: Python<'_>,
        id: &str,
        user_text: &str,
        mood_json: &str,
        mode_name: &str,
        initiative: &str,
    ) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        // A registered character is required; this prevents ambient/global policy state.
        runtime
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
        })
    }

    /// Return the production snapshot as a Python dictionary, not an encoded JSON string.
    pub fn production_snapshot<'py>(
        &self, py: Python<'py>, id: &str, now: f64, query: Option<&str>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let encoded = self.with_runtime(py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            runtime.production_snapshot_json(&id, now, query)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })?;
        py.import("json")?.call_method1("loads", (encoded,))
    }

    /// Return the stable production snapshot DTO from the native character aggregate.
    pub fn production_snapshot_json(
        &self, py: Python<'_>,
        id: &str,
        now: f64,
        query: Option<&str>,
    ) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        runtime.production_snapshot_json(&id, now, query)
            .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Return a validated, versioned emotion projection for Initiative.
    pub fn initiative_projection_json(
        &self, py: Python<'_>, id: &str, now: f64,
    ) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
            let character_id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let raw = runtime.production_snapshot_json(&character_id, now, None)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let snapshot: serde_json::Value = serde_json::from_str(&raw)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let dominant_state = snapshot.get("emotion").and_then(serde_json::Value::as_str)
                .ok_or_else(|| PyValueError::new_err("emotion projection has no dominant state"))?;
            let intensity = snapshot.get("intensity").and_then(serde_json::Value::as_f64)
                .ok_or_else(|| PyValueError::new_err("emotion projection has no intensity"))?;
            let energy = snapshot.get("energy").and_then(serde_json::Value::as_f64)
                .ok_or_else(|| PyValueError::new_err("emotion projection has no energy"))?;
            let age = snapshot.get("age").and_then(serde_json::Value::as_f64)
                .ok_or_else(|| PyValueError::new_err("emotion projection has no activity age"))?;
            let projection = kira_core::EmotionProjection {
                contract_version: kira_core::CROSS_DOMAIN_CONTRACT_VERSION,
                character_id,
                observed_at: now,
                dominant_state: dominant_state.to_owned(),
                intensity,
                energy,
                last_interaction_at: if age < 1.0e8 { Some((now - age).max(0.0)) } else { None },
            };
            projection.validate().map_err(|error| PyValueError::new_err(error.to_string()))?;
            serde_json::to_string(&projection).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Return the character view as a native Python dictionary.
    pub fn view<'py>(
        &self, py: Python<'py>, id: &str, now: f64,
    ) -> PyResult<Bound<'py, PyAny>> {
        let encoded = self.view_json(py, id, now)?;
        py.import("json")?.call_method1("loads", (encoded,))
    }

    pub fn view_json(&self, py: Python<'_>, id: &str, now: f64) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let view = runtime
            .view(&id, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let learning_projection: serde_json::Value = serde_json::from_str(
            &runtime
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
        })
    }

    pub fn replace_self_model_json(&self, py: Python<'_>, id: &str, payload: &str, now: f64) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let model: SelfModel =
            serde_json::from_str(payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .replace_self_model(&id, model, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn record_uncertainty(&self, py: Python<'_>, id: &str) -> PyResult<u64> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .record_uncertainty(&id)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn record_error_json(
        &self, py: Python<'_>,
        id: &str,
        evidence_ids_json: &str,
        now: i64,
    ) -> PyResult<u64> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .record_error(&id, &evidence_ids, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn record_verified_correction_json(
        &self, py: Python<'_>,
        id: &str,
        evidence_ids_json: &str,
        now: i64,
    ) -> PyResult<u64> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .record_verified_correction(&id, &evidence_ids, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn publish_reflection_json(&self, py: Python<'_>, id: &str, payload: &str, now: i64) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let hint: ReflectionHint =
            serde_json::from_str(payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .publish_reflection(&id, hint, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn restore_memories_json(&self, py: Python<'_>, id: &str, payload: &str, now: i64) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .restore_memories(&id, payload, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn recall_memories_json(
        &self, py: Python<'_>,
        id: &str,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let records = runtime
            .recall_memories(&id, query, now, limit)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        serde_json::to_string(&records).map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn memories_json(&self, py: Python<'_>, id: &str, now: i64) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .memories_json(&id, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn snapshot_json(&self, py: Python<'_>, id: &str, now: f64) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .aggregate_snapshot_json(&id, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn restore_snapshot_json(&self, py: Python<'_>, id: &str, payload: &str, now: f64) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .restore_aggregate_json(&id, payload, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }


    /// Persist the complete native aggregate and rotate its validated recovery generation.
    /// Persist a validated aggregate checkpoint and append its journal record atomically.
    pub fn save_persisted_snapshot(
        &self, py: Python<'_>, id: &str, directory: &str, now: f64,
    ) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let aggregate = runtime.aggregate_snapshot_json(&id, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let path = crate::journaled_store::save_checkpoint(
                Path::new(directory), &id, now, &aggregate,
            ).map_err(PyValueError::new_err)?;
            Ok(path.to_string_lossy().into_owned())
        })
    }

    

    /// Restore the newest valid per-character sidecar; a rejected candidate leaves Rust state unchanged.
    #[pyo3(signature = (id, directory, now, runtime_config_json=None, minimum_captured_at=0.0))]
    pub fn restore_persisted_snapshot(
        &self, py: Python<'_>, id: &str, directory: &str, now: f64,
        runtime_config_json: Option<&str>, minimum_captured_at: f64,
    ) -> PyResult<f64> {
        if !now.is_finite() || now < 0.0
            || !minimum_captured_at.is_finite()
            || minimum_captured_at < 0.0
            || minimum_captured_at > now
        {
            return Err(PyValueError::new_err("emotion recovery timestamp range is invalid"));
        }
        self.with_runtime(py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            if let Some((captured_at, payload)) = crate::journaled_store::load_checkpoint(
                Path::new(directory), &id,
            ).map_err(PyValueError::new_err)? {
                if captured_at < minimum_captured_at || captured_at > now {
                    return Err(PyValueError::new_err("SQLite emotion checkpoint is outside the requested recovery window"));
                }
                let candidate = crate::persistence::StoredEnvelope {
                    schema_version: crate::persistence::SIDECAR_SCHEMA_VERSION,
                    captured_at,
                    value: serde_json::json!({
                        "schema_version": crate::persistence::SIDECAR_SCHEMA_VERSION,
                        "character_id": id.as_str(),
                        "captured_at": captured_at,
                        "aggregate": serde_json::from_str::<serde_json::Value>(&payload)
                            .map_err(|error| PyValueError::new_err(error.to_string()))?
                    }),
                };
                restore_stored_envelope(runtime, &id, &candidate, now, runtime_config_json)
                    .map_err(PyValueError::new_err)?;
                return Ok(captured_at);
            }
            let candidates = crate::persistence::load_sidecar_candidates(
                Path::new(directory), &id, minimum_captured_at, now,
            ).map_err(PyValueError::new_err)?;
            for candidate in candidates {
                match restore_stored_envelope(runtime, &id, &candidate, now, runtime_config_json) {
                    Ok(()) => return Ok(candidate.captured_at),
                    Err(_) => continue,
                }
            }
            Err(PyValueError::new_err("no valid SQLite checkpoint or legacy sidecar generation is available"))
        })
    }

    

    /// Open one character by restoring its newest valid generation or importing legacy files once.
    ///
    /// The current directory is written using the stable emotion filename. The legacy directory
    /// and legacy filename variants are read-only migration sources and are never removed.
    #[pyo3(signature = (
        profile_json, directory, legacy_directory, runtime_state_path, legacy_mood_path,
        now, runtime_config_json=None
    ))]
    pub fn open_character_json(
        &self, py: Python<'_>, profile_json: &str, directory: &str,
        legacy_directory: &str, runtime_state_path: &str, legacy_mood_path: &str,
        now: f64, runtime_config_json: Option<&str>,
    ) -> PyResult<f64> {
        let profile: CharacterProfile = serde_json::from_str(profile_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let id = profile.id.clone();

        // SQLite is the authoritative store. Opening it is read-only; a corrupt
        // database is reported and preserved rather than silently replaced.
        if py.detach(|| crate::journaled_store::has_database(Path::new(directory), &id)) {
            let checkpoint = py.detach(|| crate::journaled_store::load_checkpoint(
                Path::new(directory), &id,
            ).map_err(PyValueError::new_err))?;
            let (captured_at, payload) = checkpoint.ok_or_else(|| PyValueError::new_err(
                "emotion SQLite database exists without a recoverable checkpoint; file preserved",
            ))?;
            let candidate = crate::persistence::StoredEnvelope {
                schema_version: crate::persistence::SIDECAR_SCHEMA_VERSION,
                captured_at,
                value: serde_json::json!({
                    "schema_version": crate::persistence::SIDECAR_SCHEMA_VERSION,
                    "character_id": id.as_str(),
                    "captured_at": captured_at,
                    "aggregate": serde_json::from_str::<serde_json::Value>(&payload)
                        .map_err(|error| PyValueError::new_err(error.to_string()))?
                }),
            };
            let restore_id = id.clone();
            self.with_runtime(py, id.as_str(), move |runtime| {
                restore_stored_envelope(runtime, &restore_id, &candidate, now, runtime_config_json)
                    .map_err(PyValueError::new_err)
            })?;
            return Ok(captured_at);
        }

        for source_directory in [directory, legacy_directory] {
            let source = Path::new(source_directory);
            let candidates = py.detach(|| {
                crate::persistence::load_sidecar_candidates(source, &id, 0.0, now)
                    .map_err(PyValueError::new_err)
            })?;
            if candidates.is_empty() {
                if py.detach(|| crate::persistence::has_sidecar_files(source, &id)) {
                    return Err(PyValueError::new_err(
                        "persisted emotion files exist but no valid generation can be restored; preserving files",
                    ));
                }
                continue;
            }

            let mut failures = Vec::new();
            for candidate in candidates {
                let restore_id = id.clone();
                let restore_candidate = candidate.clone();
                let restored = self.with_runtime(py, id.as_str(), move |runtime| {
                    restore_stored_envelope(runtime, &restore_id, &restore_candidate, now, runtime_config_json)
                        .map_err(PyValueError::new_err)
                });
                match restored {
                    Ok(()) => {
                        let snapshot_id = id.clone();
                        let aggregate = self.with_runtime(py, snapshot_id.as_str(), move |runtime| {
                            runtime.aggregate_snapshot_json(&snapshot_id, now)
                                .map_err(|error| PyValueError::new_err(error.to_string()))
                        })?;
                        py.detach(|| crate::journaled_store::save_checkpoint(
                            Path::new(directory), &id, now, &aggregate,
                        ).map_err(PyValueError::new_err))?;
                        return Ok(candidate.captured_at);
                    }
                    Err(error) => failures.push(format!(
                        "generation {}: {}", candidate.captured_at, error
                    )),
                }
            }
            return Err(PyValueError::new_err(format!(
                "persisted emotion generations could not be restored ({})",
                failures.join("; ")
            )));
        }

        self.import_legacy_runtime_files(
            py, profile_json, runtime_state_path, legacy_mood_path, now, runtime_config_json,
        )?;
        let snapshot_id = id.clone();
        let aggregate = self.with_runtime(py, snapshot_id.as_str(), move |runtime| {
            runtime.aggregate_snapshot_json(&snapshot_id, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })?;
        py.detach(|| crate::journaled_store::save_checkpoint(
            Path::new(directory), &id, now, &aggregate,
        ).map_err(PyValueError::new_err))?;
        Ok(now)
    }

    /// Flush one character's current aggregate during orderly application shutdown.
    pub fn close_character(
        &self, py: Python<'_>, id: &str, directory: &str, now: f64,
    ) -> PyResult<String> {
        self.save_persisted_snapshot(py, id, directory, now)
    }

    /// Capture a durable pre-transition rollback point from the native aggregate.
    pub fn capture_rollback_point(
        &self, py: Python<'_>,
        id: &str,
        directory: &str,
        now: f64,
    ) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let aggregate = runtime.aggregate_snapshot_json(&id, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let path = crate::persistence::save_rollback_point(
            Path::new(directory), &id, now, &aggregate,
        )
        .map_err(PyValueError::new_err)?;
        Ok(path.to_string_lossy().into_owned())
        })
    }

    /// Restore the durable Rust rollback checkpoint without invoking the retired Python engine.
    pub fn restore_rollback_point(
        &self, py: Python<'_>,
        id: &str,
        directory: &str,
        now: f64,
    ) -> PyResult<f64> {
        self.with_runtime(py, id, move |runtime| {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let (captured_at, aggregate) = crate::persistence::load_rollback_point(
            Path::new(directory), &id, now,
        )
        .map_err(PyValueError::new_err)?;
        runtime.restore_aggregate_json(&id, &aggregate, now)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        Ok(captured_at)
        })
    }

    pub fn learning_json(&self, py: Python<'_>, id: &str) -> PyResult<String> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .learning_json(&id)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn rollback_learning(&self, py: Python<'_>, id: &str, version: u64, now: f64) -> PyResult<u64> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .rollback_learning(&id, version, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn restore_learning_json(&self, py: Python<'_>, id: &str, payload: &str, now: f64) -> PyResult<()> {
        self.with_runtime(py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        runtime
            .restore_learning_json(&id, payload, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }
}

#[cfg(test)]
mod concurrency_tests {
    use super::*;

    #[test]
    fn runtime_registry_uses_one_lock_per_character() {
        let adapter = PySelfAwarenessRuntime {
            runtimes: Arc::new(RwLock::new(HashMap::new())),
        };
        let kira = adapter.runtime_for("kira").expect("Kira runtime");
        let ren = adapter.runtime_for("ren").expect("Ren runtime");
        let kira_again = adapter.runtime_for("kira").expect("same Kira runtime");

        assert!(Arc::ptr_eq(&kira, &kira_again));
        assert!(!Arc::ptr_eq(&kira, &ren));

        let _kira_guard = kira.lock().expect("Kira lock");
        assert!(kira_again.try_lock().is_err());
        assert!(ren.try_lock().is_ok());
    }
}
