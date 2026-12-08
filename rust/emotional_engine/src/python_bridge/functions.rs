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

pub use crate::legacy_restore::restore_stored_envelope;
