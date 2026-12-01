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
use crate::events::{
    EmotionEvent, EmotionEventPayload, FeedbackCategory, RuntimeEventEffects, UserSignal,
};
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

#[pymethods]
impl EmotionalEngine {
    #[new]
    #[pyo3(signature = (now=0.0))]
    pub fn py_new(now: f64) -> PyResult<Self> {
        Self::new(now).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Construct an engine with the same tunable policy keys used by Python EmotionalRuntime.
    #[staticmethod]
    #[pyo3(name = "with_config", signature = (now=0.0, emotion_half_life_s=None, behavior_half_life_s=None, energy_recovery_per_second=None, user_message_energy_cost=None, reply_energy_cost=None, relationship_tension_recovery_per_day=None, wait_after_s=None, away_after_s=None, very_long_away_s=None, event_limit=None, decay_rate=None, relationship_deltas_json="{}"))]
    #[allow(clippy::too_many_arguments)]
    pub fn py_with_config(
        now: f64,
        emotion_half_life_s: Option<f64>,
        behavior_half_life_s: Option<f64>,
        energy_recovery_per_second: Option<f64>,
        user_message_energy_cost: Option<f64>,
        reply_energy_cost: Option<f64>,
        relationship_tension_recovery_per_day: Option<f64>,
        wait_after_s: Option<f64>,
        away_after_s: Option<f64>,
        very_long_away_s: Option<f64>,
        event_limit: Option<usize>,
        decay_rate: Option<f64>,
        relationship_deltas_json: &str,
    ) -> PyResult<Self> {
        if !now.is_finite() || now < 0.0 {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "now must be a finite non-negative timestamp",
            ));
        }
        let config = ConfigOverrides {
            emotion_half_life_s,
            behavior_half_life_s,
            energy_recovery_per_second,
            user_message_energy_cost,
            reply_energy_cost,
            relationship_tension_recovery_per_day,
            wait_after_s,
            away_after_s,
            very_long_away_s,
            event_limit,
            decay_rate,
        }
        .resolve(relationship_deltas_json)
        .map_err(pyo3::exceptions::PyValueError::new_err)?;
        let state = EmotionalState {
            updated_at: now,
            ..EmotionalState::default()
        };
        Self::from_state_and_config(state, config)
    }

    /// Advance decay and energy recovery using a caller-supplied Unix timestamp.
    pub fn advance(&mut self, now: f64) -> PyResult<()> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::advance(state, relationship, config, now)
        }).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Apply a single classified signal using the message-level compatibility path.
    pub fn observe_signal(&mut self, signal: &str, now: f64) -> PyResult<()> {
        if UserSignal::parse(signal).is_none() {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "unsupported user signal",
            ));
        }
        self.observe_user_message(vec![signal.to_string()], now)
    }

    /// Apply a character-scoped canonical envelope to this per-character shadow engine.
    /// The adapter supplies the expected ID; mismatched payloads are rejected before mutation.
    #[pyo3(signature = (character_id, payload, profile_traits_json="{}"))]
    pub fn apply_event_json(
        &mut self,
        character_id: &str,
        payload: &str,
        profile_traits_json: &str,
    ) -> PyResult<bool> {
        let expected = crate::identity::CharacterId::new(character_id.to_owned())
            .map_err(|error| pyo3::exceptions::PyValueError::new_err(error.to_string()))?;
        let event: EmotionEvent = serde_json::from_str(payload)
            .map_err(|error| pyo3::exceptions::PyValueError::new_err(error.to_string()))?;
        event
            .validate()
            .map_err(pyo3::exceptions::PyValueError::new_err)?;
        if event.character_id != expected.as_str() {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "event character scope does not match this Rust engine",
            ));
        }
        let profile_traits: std::collections::BTreeMap<String, f64> =
            serde_json::from_str(profile_traits_json)
                .map_err(|error| pyo3::exceptions::PyValueError::new_err(error.to_string()))?;
        if profile_traits.iter().any(|(name, value)| {
            name.trim().is_empty() || !value.is_finite() || !(0.0..=1.0).contains(value)
        }) {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "profile traits must have non-empty names and finite values within [0, 1]",
            ));
        }
        self.apply_event_with_profile(&event, &profile_traits)
            .map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Apply all classified signals for one user message.
    ///
    /// Time progression, energy cost and relationship message counting happen once
    /// per message, not once per signal. Inputs are fully validated before mutation.
    pub fn observe_user_message(&mut self, signals: Vec<String>, now: f64) -> PyResult<()> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::observe_user_message(state, relationship, config, signals, now)
        }).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Apply additional user signals inferred by the language model.
    ///
    /// Signals already classified for the current user message are ignored. This
    /// path deliberately does not charge message energy or count another message.
    #[pyo3(signature = (signals, now, weight=0.6))]
    pub fn on_model_signals(
        &mut self,
        signals: Vec<String>,
        now: f64,
        weight: f64,
    ) -> PyResult<()> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::on_model_signals(state, relationship, config, signals, now, weight)
        }).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Manually advance relationship time only when `advance(now)` has not already
    /// processed the same elapsed interval. Never apply the same interval twice.
    pub fn advance_relationship(&mut self, elapsed_seconds: f64) -> PyResult<()> {
        self.with_standalone_relationship(|_state, relationship, config| {
            transitions::advance_relationship(relationship, config, elapsed_seconds);
            Ok(())
        }).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Apply already-classified relationship signals. Unknown values are rejected.
    pub fn observe_relationship_signals(
        &mut self,
        signals: Vec<String>,
        count_message: bool,
    ) -> PyResult<()> {
        self.with_standalone_relationship(|_state, relationship, config| {
            transitions::observe_relationship_signals(relationship, config, signals, count_message)
        }).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    pub fn observe_relationship_reply(&mut self, emotions: Vec<String>) -> PyResult<()> {
        self.with_standalone_relationship(|_state, relationship, config| {
            transitions::observe_relationship_reply(relationship, config, emotions);
            Ok(())
        }).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    pub fn observe_relationship_feedback(&mut self, category: &str) -> PyResult<()> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::observe_relationship_feedback(state, relationship, config, category)
        }).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Apply a configured emotion-library event through its numeric runtime effects.
    /// The caller passes the event's `runtime_emotions` / `runtime_behaviors` object as JSON.
    #[pyo3(signature = (event, now, effects_json="{}", detail=None))]
    pub fn trigger_event(
        &mut self,
        event: &str,
        now: f64,
        effects_json: &str,
        detail: Option<&str>,
    ) -> PyResult<()> {
        let effects = RuntimeEventEffects::from_json(effects_json)
            .map_err(pyo3::exceptions::PyValueError::new_err)?;
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::trigger_event(state, relationship, config, event, detail, now, &effects)
        }).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Carry forward emotions selected for the character's last reply.
    #[pyo3(signature = (emotions, intensity=35.0, now=0.0))]
    pub fn observe_reply(
        &mut self,
        emotions: Vec<String>,
        intensity: f64,
        now: f64,
    ) -> PyResult<()> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::observe_reply(state, relationship, config, emotions, intensity, now)
        }).map_err(pyo3::exceptions::PyValueError::new_err)
    }

    fn snapshot(&mut self, py: Python<'_>, now: f64) -> PyResult<Py<PyDict>> {
        self.advance(now)?;
        let emotions = PyDict::new(py);
        for (key, value) in &self.state.emotions {
            emotions.set_item(key, value)?;
        }
        let behaviors = PyDict::new(py);
        for (key, value) in &self.state.behaviors {
            behaviors.set_item(key, value)?;
        }
        let relationship_state = self.relationship.as_ref()
            .ok_or_else(|| pyo3::exceptions::PyValueError::new_err(
                "relationship state is owned by CharacterState",
            ))?;
        let relationship = PyDict::new(py);
        relationship.set_item("trust", relationship_state.trust)?;
        relationship.set_item("closeness", relationship_state.closeness)?;
        relationship.set_item("familiarity", relationship_state.familiarity)?;
        relationship.set_item("comfort", relationship_state.comfort)?;
        relationship.set_item("tension", relationship_state.tension)?;
        let result = PyDict::new(py);
        result.set_item("schema", self.state.schema)?;
        result.set_item("updated_at", self.state.updated_at)?;
        result.set_item("emotions", emotions)?;
        result.set_item("behaviors", behaviors)?;
        result.set_item("energy", self.state.energy)?;
        result.set_item("relationship", relationship)?;
        result.set_item("last_signal", &self.state.last_signal)?;
        result.set_item("last_interaction", self.state.last_interaction)?;
        result.set_item("user_states", &self.state.last_user_signals)?;
        let recent_events = PyList::empty(py);
        let event_start = self.state.recent_events.len().saturating_sub(12);
        for event in self.state.recent_events.iter().skip(event_start) {
            let item = PyDict::new(py);
            item.set_item("name", &event.name)?;
            item.set_item("at", event.at)?;
            item.set_item("detail", &event.detail)?;
            recent_events.append(item)?;
        }
        result.set_item("recent_events", recent_events)?;
        Ok(result.into())
    }

    pub fn runtime_config_json(&self) -> PyResult<String> {
        serde_json::to_string(&self.config)
            .map_err(|error| pyo3::exceptions::PyValueError::new_err(error.to_string()))
    }

    pub fn to_json(&self) -> PyResult<String> {
        self.to_state_json().map_err(pyo3::exceptions::PyValueError::new_err)
    }

    #[staticmethod]
    fn from_json(payload: &str) -> PyResult<Self> {
        let state = Self::decode_state(payload)?;
        let relationship = relationship_from_state_json(payload)
            .map_err(pyo3::exceptions::PyValueError::new_err)?;
        let mut engine = Self::from_state_and_config(state, RuntimeConfig::default())?;
        engine.relationship = Some(relationship);
        Ok(engine)
    }

    /// Restore persisted state while retaining the caller's current runtime policy.
    #[staticmethod]
    #[pyo3(name = "from_json_with_config", signature = (payload, emotion_half_life_s=None, behavior_half_life_s=None, energy_recovery_per_second=None, user_message_energy_cost=None, reply_energy_cost=None, relationship_tension_recovery_per_day=None, wait_after_s=None, away_after_s=None, very_long_away_s=None, event_limit=None, decay_rate=None, relationship_deltas_json="{}"))]
    #[allow(clippy::too_many_arguments)]
    pub fn py_from_json_with_config(
        payload: &str,
        emotion_half_life_s: Option<f64>,
        behavior_half_life_s: Option<f64>,
        energy_recovery_per_second: Option<f64>,
        user_message_energy_cost: Option<f64>,
        reply_energy_cost: Option<f64>,
        relationship_tension_recovery_per_day: Option<f64>,
        wait_after_s: Option<f64>,
        away_after_s: Option<f64>,
        very_long_away_s: Option<f64>,
        event_limit: Option<usize>,
        decay_rate: Option<f64>,
        relationship_deltas_json: &str,
    ) -> PyResult<Self> {
        let config = ConfigOverrides {
            emotion_half_life_s,
            behavior_half_life_s,
            energy_recovery_per_second,
            user_message_energy_cost,
            reply_energy_cost,
            relationship_tension_recovery_per_day,
            wait_after_s,
            away_after_s,
            very_long_away_s,
            event_limit,
            decay_rate,
        }
        .resolve(relationship_deltas_json)
        .map_err(pyo3::exceptions::PyValueError::new_err)?;
        let state = Self::decode_state(payload)?;
        let relationship = relationship_from_state_json(payload)
            .map_err(pyo3::exceptions::PyValueError::new_err)?;
        let mut engine = Self::from_state_and_config(state, config)?;
        engine.relationship = Some(relationship);
        Ok(engine)
    }
}

impl EmotionalEngine {
    /// Native constructor with the full explicit policy (same keys as the Python-facing one).
    #[allow(clippy::too_many_arguments)]
    pub fn with_config(
        now: f64,
        emotion_half_life_s: f64,
        behavior_half_life_s: f64,
        energy_recovery_per_second: f64,
        user_message_energy_cost: f64,
        reply_energy_cost: f64,
        relationship_tension_recovery_per_day: f64,
        wait_after_s: f64,
        away_after_s: f64,
        very_long_away_s: f64,
        event_limit: usize,
        decay_rate: f64,
        relationship_deltas_json: &str,
    ) -> PyResult<Self> {
        Self::py_with_config(
            now,
            Some(emotion_half_life_s),
            Some(behavior_half_life_s),
            Some(energy_recovery_per_second),
            Some(user_message_energy_cost),
            Some(reply_energy_cost),
            Some(relationship_tension_recovery_per_day),
            Some(wait_after_s),
            Some(away_after_s),
            Some(very_long_away_s),
            Some(event_limit),
            Some(decay_rate),
            relationship_deltas_json,
        )
    }

    /// Native restore with the full explicit policy (same keys as the Python-facing one).
    #[allow(clippy::too_many_arguments)]
    pub fn from_json_with_config(
        payload: &str,
        emotion_half_life_s: f64,
        behavior_half_life_s: f64,
        energy_recovery_per_second: f64,
        user_message_energy_cost: f64,
        reply_energy_cost: f64,
        relationship_tension_recovery_per_day: f64,
        wait_after_s: f64,
        away_after_s: f64,
        very_long_away_s: f64,
        event_limit: usize,
        decay_rate: f64,
        relationship_deltas_json: &str,
    ) -> PyResult<Self> {
        Self::py_from_json_with_config(
            payload,
            Some(emotion_half_life_s),
            Some(behavior_half_life_s),
            Some(energy_recovery_per_second),
            Some(user_message_energy_cost),
            Some(reply_energy_cost),
            Some(relationship_tension_recovery_per_day),
            Some(wait_after_s),
            Some(away_after_s),
            Some(very_long_away_s),
            Some(event_limit),
            Some(decay_rate),
            relationship_deltas_json,
        )
    }
}

impl EmotionalEngine {
    /// Construct a native engine only from a valid, explicit Unix timestamp.
    pub fn new(now: f64) -> Result<Self, String> {
        if !now.is_finite() || now < 0.0 {
            return Err("now must be a finite non-negative timestamp".to_string());
        }
        let state = EmotionalState {
            updated_at: now,
            ..EmotionalState::default()
        };
        let config = RuntimeConfig::default().validate()?;
        Ok(Self { state, config, relationship: Some(RelationshipState::default()) })
    }

    /// Advance the deterministic state through the native Rust API.
    pub fn validate_advance_time(&self, now: f64) -> Result<(), String> {
        if !now.is_finite() || now < 0.0 {
            return Err("now must be a finite non-negative timestamp".to_string());
        }
        if now < self.state.updated_at {
            return Err("emotional state timestamp cannot move backwards".to_string());
        }
        Ok(())
    }

    pub fn advance_native(&mut self, now: f64) -> Result<(), String> {
        self.with_standalone_relationship(|state, relationship, config| {
            if !now.is_finite() || now < state.updated_at {
                return Err("emotional state timestamp cannot move backwards".to_string());
            }
            transitions::advance(state, relationship, config, now)
        })
    }

    pub(crate) fn advance_native_with_relationship(
        &mut self,
        now: f64,
        relationship: &mut RelationshipState,
    ) -> Result<(), String> {
        self.with_relationship(relationship, |state, relation, config| {
            if !now.is_finite() || now < state.updated_at {
                return Err("emotional state timestamp cannot move backwards".to_string());
            }
            transitions::advance(state, relation, config, now)
        })
    }

    /// Apply one canonical event exactly once. All validation and transitions happen
    /// against a staged state; rejected events never partially mutate the live engine.
    pub fn apply_event(&mut self, event: &EmotionEvent) -> Result<bool, String> {
        self.apply_event_with_profile(event, &std::collections::BTreeMap::new())
    }

    /// Apply a canonical event using immutable, owner-approved character profile traits.
    pub fn apply_event_with_profile(
        &mut self,
        event: &EmotionEvent,
        profile_traits: &std::collections::BTreeMap<String, f64>,
    ) -> Result<bool, String> {
        let mut relationship = self.relationship.clone().ok_or_else(|| {
            "relationship state is owned by CharacterState".to_string()
        })?;
        let applied = self.apply_event_with_profile_and_relationship(event, profile_traits, &mut relationship)?;
        self.relationship = Some(relationship);
        Ok(applied)
    }

    pub(crate) fn apply_event_with_profile_and_relationship(
        &mut self,
        event: &EmotionEvent,
        profile_traits: &std::collections::BTreeMap<String, f64>,
        relationship: &mut RelationshipState,
    ) -> Result<bool, String> {
        event.validate()?;
        self.with_relationship(relationship, |state, relation, config| {
            match &event.payload {
                EmotionEventPayload::UserMessage { signals } => {
                    let names = signals.iter().map(|signal| signal.as_str().to_string()).collect();
                    transitions::observe_user_message_with_confidence(
                        state, relation, config, names, event.occurred_at, event.confidence,
                    )?;
                }
                EmotionEventPayload::MemoryCreated { .. }
                | EmotionEventPayload::MemoryReinforced { .. }
                | EmotionEventPayload::MemoriesPruned => {
                    transitions::advance(state, relation, config, event.occurred_at)?;
                }
                EmotionEventPayload::Feedback { category, evidence_confidence } => {
                    transitions::advance(state, relation, config, event.occurred_at)?;
                    transitions::observe_relationship_feedback_with_confidence(
                        state, relation, config, category.as_str(),
                        *evidence_confidence * event.confidence,
                    )?;
                }
                EmotionEventPayload::ModelSignals { signals, weight } => {
                    let names = signals.iter().map(|signal| signal.as_str().to_string()).collect();
                    transitions::on_model_signals(
                        state, relation, config, names, event.occurred_at,
                        *weight * event.confidence,
                    )?;
                }
                EmotionEventPayload::Reply { emotions, intensity } => {
                    transitions::observe_reply(
                        state, relation, config, emotions.clone(),
                        *intensity * event.confidence, event.occurred_at,
                    )?;
                    transitions::observe_relationship_reply(relation, config, emotions.clone());
                }
                EmotionEventPayload::LibraryEvent { name, detail, effects } => {
                    let mut scaled_effects = effects.clone();
                    for amount in scaled_effects.runtime_emotions.values_mut() {
                        *amount *= event.confidence;
                    }
                    for amount in scaled_effects.runtime_behaviors.values_mut() {
                        *amount *= event.confidence;
                    }
                    transitions::trigger_event(
                        state, relation, config, name, detail.as_deref(),
                        event.occurred_at, &scaled_effects,
                    )?;
                }
                EmotionEventPayload::Absence { elapsed_seconds } => {
                    transitions::observe_absence(
                        state, relation, config, *elapsed_seconds, event.occurred_at,
                    )?;
                }
                EmotionEventPayload::Return => {
                    transitions::observe_return(state, relation, config, event.occurred_at)?;
                }
                EmotionEventPayload::Initiative { kind, intensity, detail } => {
                    transitions::observe_initiative(
                        state, relation, config, profile_traits, kind,
                        *intensity * event.confidence, detail.as_deref(), event.occurred_at,
                    )?;
                }
                EmotionEventPayload::Reset => {
                    transitions::reset(state, relation, event.occurred_at)?;
                }
            }
            Ok(true)
        })
    }

    pub fn state_updated_at(&self) -> f64 {
        self.state.updated_at
    }

    /// Serialize only the domain state; runtime policy remains supplied by the adapter.
    pub fn to_state_json(&self) -> Result<String, String> {
        let relationship = self.relationship.as_ref().ok_or_else(|| {
            "relationship state is owned by CharacterState".to_string()
        })?;
        self.to_state_json_with_relationship(relationship)
    }

    pub(crate) fn to_state_json_with_relationship(
        &self,
        relationship: &RelationshipState,
    ) -> Result<String, String> {
        let mut value = serde_json::to_value(&self.state).map_err(|error| error.to_string())?;
        value.as_object_mut()
            .ok_or_else(|| "emotional state snapshot must be an object".to_string())?
            .insert("relationship".to_owned(), serde_json::to_value(relationship)
                .map_err(|error| error.to_string())?);
        serde_json::to_string(&value).map_err(|error| error.to_string())
    }

    /// Serialize the validated runtime policy so a new aggregate can recover exact behavior.
    pub fn to_runtime_config_json(&self) -> Result<String, String> {
        serde_json::to_string(&self.config).map_err(|error| error.to_string())
    }

    /// Rebuild an engine from a snapshot's state and policy without silently defaulting config.
    pub fn from_snapshot_parts(
        state_payload: &str,
        config_payload: &str,
        now: f64,
    ) -> Result<Self, String> {
        let (mut engine, relationship) =
            Self::from_snapshot_parts_for_aggregate(state_payload, config_payload, now)?;
        engine.relationship = Some(relationship);
        Ok(engine)
    }

    pub(crate) fn from_snapshot_parts_for_aggregate(
        state_payload: &str,
        config_payload: &str,
        now: f64,
    ) -> Result<(Self, RelationshipState), String> {
        if !now.is_finite() || now < 0.0 {
            return Err("now must be a finite non-negative timestamp".to_string());
        }
        let state = state::decode(state_payload)?;
        state.validate_at(now)?;
        let relationship = relationship_from_state_json(state_payload)?;
        let config: RuntimeConfig = serde_json::from_str(config_payload)
            .map_err(|error| format!("invalid runtime policy snapshot: {error}"))?;
        let config = config.validate()?;
        Ok((Self { state, config, relationship: None }, relationship))
    }

    /// Restore state while retaining this engine's existing validated runtime policy.
    pub fn with_state_json(&self, payload: &str, now: f64) -> Result<Self, String> {
        if !now.is_finite() || now < 0.0 {
            return Err("now must be a finite non-negative timestamp".to_string());
        }
        let state = state::decode(payload)?;
        state.validate_at(now)?;
        let relationship = relationship_from_state_json(payload)?;
        Ok(Self {
            state,
            config: self.config,
            relationship: Some(relationship),
        })
    }

    /// Restore domain state with the current default policy and reject future timestamps.
    pub fn from_state_json(payload: &str, now: f64) -> Result<Self, String> {
        if !now.is_finite() || now < 0.0 {
            return Err("now must be a finite non-negative timestamp".to_string());
        }
        let state = state::decode(payload)?;
        state.validate_at(now)?;
        let relationship = relationship_from_state_json(payload)?;
        let config = RuntimeConfig::default().validate()?;
        Ok(Self { state, config, relationship: Some(relationship) })
    }

    /// Expose the latest accepted user-signal names for native duplicate suppression.
    pub fn last_user_signals(&self) -> &[String] {
        &self.state.last_user_signals
    }

    /// Apply validated typed signals from native Rust orchestration without string reparsing.
    pub fn observe_typed_user_message(
        &mut self,
        signals: &[UserSignal],
        now: f64,
    ) -> Result<(), String> {
        let mut relationship = self.relationship.clone().ok_or_else(|| {
            "relationship state is owned by CharacterState".to_string()
        })?;
        self.observe_typed_user_message_with_relationship(signals, now, &mut relationship)?;
        self.relationship = Some(relationship);
        Ok(())
    }

    pub(crate) fn observe_typed_user_message_with_relationship(
        &mut self,
        signals: &[UserSignal],
        now: f64,
        relationship: &mut RelationshipState,
    ) -> Result<(), String> {
        self.with_relationship(relationship, |state, relation, config| {
            transitions::observe_user_message(state, relation, config, signal_names(signals), now)
        })
    }

    pub fn observe_typed_model_signals(
        &mut self,
        signals: &[UserSignal],
        now: f64,
        weight: f64,
    ) -> Result<(), String> {
        let mut relationship = self.relationship.clone().ok_or_else(|| {
            "relationship state is owned by CharacterState".to_string()
        })?;
        self.observe_typed_model_signals_with_relationship(signals, now, weight, &mut relationship)?;
        self.relationship = Some(relationship);
        Ok(())
    }

    pub(crate) fn observe_typed_model_signals_with_relationship(
        &mut self,
        signals: &[UserSignal],
        now: f64,
        weight: f64,
        relationship: &mut RelationshipState,
    ) -> Result<(), String> {
        self.with_relationship(relationship, |state, relation, config| {
            transitions::on_model_signals(state, relation, config, signal_names(signals), now, weight)
        })
    }

    pub fn observe_typed_turn(
        &mut self,
        signals: &[UserSignal],
        model_signals: &[UserSignal],
        model_weight: f64,
        now: f64,
    ) -> Result<(), String> {
        let mut relationship = self.relationship.clone().ok_or_else(|| {
            "relationship state is owned by CharacterState".to_string()
        })?;
        self.observe_typed_turn_with_relationship(
            signals, model_signals, model_weight, now, &mut relationship,
        )?;
        self.relationship = Some(relationship);
        Ok(())
    }

    pub(crate) fn observe_typed_turn_with_relationship(
        &mut self,
        signals: &[UserSignal],
        model_signals: &[UserSignal],
        model_weight: f64,
        now: f64,
        relationship: &mut RelationshipState,
    ) -> Result<(), String> {
        self.with_relationship(relationship, |state, relation, config| {
            transitions::observe_user_message(state, relation, config, signal_names(signals), now)?;
            if !model_signals.is_empty() {
                transitions::on_model_signals(
                    state, relation, config, signal_names(model_signals), now, model_weight,
                )?;
            }
            Ok(())
        })
    }

    pub fn observe_typed_reply(
        &mut self,
        emotions: &[String],
        intensity: f64,
        now: f64,
    ) -> Result<(), String> {
        let mut relationship = self.relationship.clone().ok_or_else(|| {
            "relationship state is owned by CharacterState".to_string()
        })?;
        self.observe_typed_reply_with_relationship(emotions, intensity, now, &mut relationship)?;
        self.relationship = Some(relationship);
        Ok(())
    }

    pub(crate) fn observe_typed_reply_with_relationship(
        &mut self,
        emotions: &[String],
        intensity: f64,
        now: f64,
        relationship: &mut RelationshipState,
    ) -> Result<(), String> {
        self.with_relationship(relationship, |state, relation, config| {
            transitions::observe_reply(state, relation, config, emotions.to_vec(), intensity, now)?;
            transitions::observe_relationship_reply(relation, config, emotions.to_vec());
            Ok(())
        })
    }

    pub fn observe_typed_feedback(
        &mut self,
        category: FeedbackCategory,
        now: f64,
        confidence: f64,
    ) -> Result<(), String> {
        let mut relationship = self.relationship.clone().ok_or_else(|| {
            "relationship state is owned by CharacterState".to_string()
        })?;
        self.observe_typed_feedback_with_relationship(category, now, confidence, &mut relationship)?;
        self.relationship = Some(relationship);
        Ok(())
    }

    pub(crate) fn observe_typed_feedback_with_relationship(
        &mut self,
        category: FeedbackCategory,
        now: f64,
        confidence: f64,
        relationship: &mut RelationshipState,
    ) -> Result<(), String> {
        self.with_relationship(relationship, |state, relation, config| {
            transitions::advance(state, relation, config, now)?;
            transitions::observe_relationship_feedback_with_confidence(
                state, relation, config, category.as_str(), confidence,
            )
        })
    }

    pub fn trigger_typed_event(
        &mut self,
        event: &str,
        detail: Option<&str>,
        effects: &RuntimeEventEffects,
        now: f64,
    ) -> Result<(), String> {
        let mut relationship = self.relationship.clone().ok_or_else(|| {
            "relationship state is owned by CharacterState".to_string()
        })?;
        self.trigger_typed_event_with_relationship(event, detail, effects, now, &mut relationship)?;
        self.relationship = Some(relationship);
        Ok(())
    }

    pub(crate) fn trigger_typed_event_with_relationship(
        &mut self,
        event: &str,
        detail: Option<&str>,
        effects: &RuntimeEventEffects,
        now: f64,
        relationship: &mut RelationshipState,
    ) -> Result<(), String> {
        self.with_relationship(relationship, |state, relation, config| {
            transitions::trigger_event(state, relation, config, event, detail, now, effects)
        })
    }

    fn with_standalone_relationship<T>(
        &mut self,
        operation: impl FnOnce(&mut EmotionalState, &mut RelationshipState, &RuntimeConfig) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut relationship = self.relationship.clone().ok_or_else(|| {
            "relationship state is owned by CharacterState".to_string()
        })?;
        let output = self.with_relationship(&mut relationship, operation)?;
        self.relationship = Some(relationship);
        Ok(output)
    }

    pub(crate) fn take_relationship_for_aggregate(&mut self) -> Result<RelationshipState, String> {
        self.relationship.take().ok_or_else(|| {
            "relationship state has already been transferred to an aggregate".to_string()
        })
    }

    pub(crate) fn observe_relationship_signals_with_relationship(
        &mut self,
        signals: Vec<String>,
        count_message: bool,
        relationship: &mut RelationshipState,
    ) -> Result<(), String> {
        self.with_relationship(relationship, |_state, relation, config| {
            transitions::observe_relationship_signals(relation, config, signals, count_message)
        })
    }

    pub(crate) fn with_relationship<T>(
        &mut self,
        relationship: &mut RelationshipState,
        operation: impl FnOnce(&mut EmotionalState, &mut RelationshipState, &RuntimeConfig) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut next_state = self.state.clone();
        let mut next_relationship = relationship.clone();
        let output = operation(&mut next_state, &mut next_relationship, &self.config)?;
        self.state = next_state;
        *relationship = next_relationship;
        Ok(output)
    }

    fn from_state_and_config(state: EmotionalState, config: RuntimeConfig) -> PyResult<Self> {
        let config = config
            .validate()
            .map_err(pyo3::exceptions::PyValueError::new_err)?;
        Ok(Self { state, config, relationship: Some(RelationshipState::default()) })
    }

    fn decode_state(payload: &str) -> PyResult<EmotionalState> {
        state::decode(payload).map_err(pyo3::exceptions::PyValueError::new_err)
    }
}

fn relationship_from_state_json(payload: &str) -> Result<RelationshipState, String> {
    let value: serde_json::Value = serde_json::from_str(payload)
        .map_err(|error| error.to_string())?;
    let relationship = value.get("relationship")
        .map(|value| serde_json::from_value::<RelationshipState>(value.clone())
            .map_err(|error| format!("invalid relationship snapshot: {error}")))
        .transpose()?
        .unwrap_or_default();
    relationship.validate()?;
    Ok(relationship)
}

fn signal_names(signals: &[UserSignal]) -> Vec<String> {
    signals
        .iter()
        .map(|signal| signal.as_str().to_string())
        .collect()
}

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
