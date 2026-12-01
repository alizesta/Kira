//! Stateless PyO3 functions for emotion library and reply parsing.
use super::{CharacterId, SelfAwarenessRuntime};
use crate::events::UserSignal;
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
        return Err(PyValueError::new_err(
            "emotion reaction payload has an invalid shape",
        ));
    }
    serde_json::to_string(&crate::emotion_library::resolve_reaction(
        emotion_id, &emotions, &reactions, &profile,
    ))
    .map_err(|error| PyValueError::new_err(error.to_string()))
}

/// Load and merge all versioned emotion-library assets in native Rust.
#[pyfunction]
pub fn load_emotion_library_json(directory: &str) -> PyResult<String> {
    crate::emotion_library::load_directory_json(directory).map_err(PyValueError::new_err)
}

/// Parse model-authored emotion tags using the native, validated emotion vocabulary.
#[pyfunction]
pub fn parse_reply_tags_json(text: &str, library_json: &str) -> PyResult<String> {
    let library: serde_json::Value = serde_json::from_str(library_json)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    crate::emotion_parser::parse_reply_tags(text, &library).map_err(PyValueError::new_err)
}

/// Build only the emotional-state section of a character prompt from a Rust snapshot.
#[pyfunction]
pub fn build_emotional_prompt_json(state_json: &str, mode: &str) -> PyResult<String> {
    let state: serde_json::Value = serde_json::from_str(state_json)
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    if !state.is_object() {
        return Err(PyValueError::new_err(
            "emotional prompt state must be a JSON object",
        ));
    }
    Ok(crate::emotion_prompt::build_emotional_prompt(&state, mode))
}

/// Validate a versioned emotion-library JSON document in native Rust.
#[pyfunction]
pub fn validate_emotion_library_document_json(
    payload: &str,
    expected_kind: &str,
) -> PyResult<String> {
    crate::emotion_library::validate_document(payload, expected_kind).map_err(PyValueError::new_err)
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

pub(super) fn restore_stored_envelope(
    runtime: &mut SelfAwarenessRuntime,
    id: &CharacterId,
    candidate: &crate::persistence::StoredEnvelope,
    now: f64,
    runtime_config_json: Option<&str>,
) -> Result<(), String> {
    fn parse_config(payload: &str) -> Result<serde_json::Value, String> {
        serde_json::from_str(payload)
            .map_err(|error| format!("runtime config JSON is invalid: {error}"))
    }

    fn apply_config(aggregate: &mut serde_json::Value, config: &str) -> Result<(), String> {
        let config_value = parse_config(config)?;
        let object = aggregate
            .as_object_mut()
            .ok_or_else(|| "aggregate body is not an object".to_owned())?;
        match object
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
        {
            Some(version) if version == u64::from(crate::AGGREGATE_SNAPSHOT_SCHEMA) => {
                object.insert("runtime_config".to_owned(), config_value);
            }
            Some(4) => {
                let snapshot = object
                    .get_mut("snapshot")
                    .and_then(serde_json::Value::as_object_mut)
                    .ok_or_else(|| "legacy aggregate snapshot body is invalid".to_owned())?;
                snapshot.insert(
                    "runtime_config_json".to_owned(),
                    serde_json::Value::String(config.to_owned()),
                );
            }
            Some(3) => {
                object.insert(
                    "runtime_config_json".to_owned(),
                    serde_json::Value::String(config.to_owned()),
                );
            }
            _ => {
                return Err(
                    "unsupported aggregate schema for runtime configuration override".to_owned(),
                )
            }
        }
        Ok(())
    }

    let aggregate = match candidate.schema_version {
        1 => {
            let snapshot = candidate
                .value
                .get("snapshot")
                .cloned()
                .ok_or_else(|| "legacy sidecar snapshot is missing".to_owned())?;
            let snapshot_object = snapshot
                .as_object()
                .ok_or_else(|| "legacy sidecar snapshot is not an object".to_owned())?;
            let emotional_state: serde_json::Value = serde_json::from_str(
                snapshot_object
                    .get("emotional_engine_json")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "legacy emotional state is missing".to_owned())?,
            )
            .map_err(|error| format!("legacy emotional state JSON is invalid: {error}"))?;
            let runtime_config = match runtime_config_json {
                Some(config) => parse_config(config)?,
                None => serde_json::from_str(
                    snapshot_object
                        .get("runtime_config_json")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "legacy runtime config is missing".to_owned())?,
                )
                .map_err(|error| format!("legacy runtime config JSON is invalid: {error}"))?,
            };
            let mut learning = candidate
                .value
                .get("learning")
                .cloned()
                .ok_or_else(|| "legacy sidecar learning payload is missing".to_owned())?;
            let learning_object = learning
                .as_object_mut()
                .ok_or_else(|| "legacy learning payload is not an object".to_owned())?;
            if learning_object
                .remove("schema_version")
                .and_then(|value| value.as_u64())
                != Some(u64::from(crate::learning::LEARNING_SCHEMA))
                || learning_object
                    .get("character_id")
                    .and_then(serde_json::Value::as_str)
                    != Some(id.as_str())
            {
                return Err(
                    "legacy learning payload failed schema or character validation".to_owned(),
                );
            }
            learning_object.remove("character_id");
            serde_json::json!({
                "schema_version": crate::AGGREGATE_SNAPSHOT_SCHEMA,
                "character_id": id.as_str(),
                "captured_at": candidate.captured_at,
                "profile": snapshot_object.get("profile").cloned()
                    .ok_or_else(|| "legacy character profile is missing".to_owned())?,
                "emotional_state": emotional_state,
                "runtime_config": runtime_config,
                "self_model": snapshot_object.get("self_model").cloned()
                    .ok_or_else(|| "legacy self-model is missing".to_owned())?,
                "emotional_memories": snapshot_object.get("emotional_memories").cloned()
                    .ok_or_else(|| "legacy emotional memories are missing".to_owned())?,
                "learning": learning,
            })
        }
        crate::persistence::SIDECAR_SCHEMA_VERSION => {
            let mut aggregate = candidate
                .value
                .get("aggregate")
                .cloned()
                .ok_or_else(|| "aggregate sidecar body is missing".to_owned())?;
            if let Some(config) = runtime_config_json {
                apply_config(&mut aggregate, config)?;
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
