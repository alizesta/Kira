//! Deterministic emotional-state core shared by Kira, Ren, and Mika.
//!
//! The engine owns numerical state transitions. Language models may interpret
//! context and suggest expression, but they never directly mutate this state.

#[path = "emotional_engine/config.rs"]
mod config;
#[path = "emotional_engine/signal_effects.rs"]
mod signal_effects;
#[path = "emotional_engine/state.rs"]
mod state;
#[path = "emotional_engine/transitions.rs"]
mod transitions;

use self::config::{ConfigOverrides, RuntimeConfig};
use self::state::EmotionalState;
use crate::events::{EmotionEvent, EmotionEventPayload, FeedbackCategory, RuntimeEventEffects, UserSignal};
use crate::relationship::RelationshipState;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};

#[derive(Clone)]
#[pyclass]
pub struct EmotionalEngine {
    state: EmotionalState,
    config: RuntimeConfig,
    relationship: Option<RelationshipState>,
}

mod python_api;
mod native_config;
mod native_state;
mod native_observation;
mod native_runtime;

#[pymodule]
fn kira_emotional_engine(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<EmotionalEngine>()?;
    module.add_class::<crate::python_bridge::PyCharacterState>()?;
    module.add_class::<crate::python_bridge::PySelfAwarenessRuntime>()?;
    module.add_function(wrap_pyfunction!(crate::python_bridge::parse_reply_tags_json, module)?)?;
    module.add_function(wrap_pyfunction!(crate::python_bridge::build_emotional_prompt_json, module)?)?;
    module.add_function(wrap_pyfunction!(crate::python_bridge::validate_emotion_library_document_json, module)?)?;
    module.add_function(wrap_pyfunction!(crate::python_bridge::resolve_emotion_name_json, module)?)?;
    module.add_function(wrap_pyfunction!(crate::python_bridge::load_emotion_library_json, module)?)?;
    module.add_function(wrap_pyfunction!(crate::python_bridge::resolve_emotion_reaction_json, module)?)?;
    Ok(())
}

#[cfg(test)]
mod tests;
