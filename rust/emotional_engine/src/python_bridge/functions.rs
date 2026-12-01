//! Stateless PyO3 functions for emotion library and reply parsing.
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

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
pub(super) fn parse_signals_strict(names: Vec<String>) -> PyResult<Vec<UserSignal>> {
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
pub(super) fn parse_supported_model_signals(names: &[String]) -> Vec<UserSignal> {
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
