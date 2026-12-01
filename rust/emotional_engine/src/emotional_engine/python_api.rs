//! Python-compatible constructor, observation and snapshot methods.
use super::*;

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
        })
        .map_err(pyo3::exceptions::PyValueError::new_err)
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
        })
        .map_err(pyo3::exceptions::PyValueError::new_err)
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
        })
        .map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Manually advance relationship time only when `advance(now)` has not already
    /// processed the same elapsed interval. Never apply the same interval twice.
    pub fn advance_relationship(&mut self, elapsed_seconds: f64) -> PyResult<()> {
        self.with_standalone_relationship(|_state, relationship, config| {
            transitions::advance_relationship(relationship, config, elapsed_seconds);
            Ok(())
        })
        .map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Apply already-classified relationship signals. Unknown values are rejected.
    pub fn observe_relationship_signals(
        &mut self,
        signals: Vec<String>,
        count_message: bool,
    ) -> PyResult<()> {
        self.with_standalone_relationship(|_state, relationship, config| {
            transitions::observe_relationship_signals(relationship, config, signals, count_message)
        })
        .map_err(pyo3::exceptions::PyValueError::new_err)
    }

    pub fn observe_relationship_reply(&mut self, emotions: Vec<String>) -> PyResult<()> {
        self.with_standalone_relationship(|_state, relationship, config| {
            transitions::observe_relationship_reply(relationship, config, emotions);
            Ok(())
        })
        .map_err(pyo3::exceptions::PyValueError::new_err)
    }

    pub fn observe_relationship_feedback(&mut self, category: &str) -> PyResult<()> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::observe_relationship_feedback(state, relationship, config, category)
        })
        .map_err(pyo3::exceptions::PyValueError::new_err)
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
        })
        .map_err(pyo3::exceptions::PyValueError::new_err)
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
        })
        .map_err(pyo3::exceptions::PyValueError::new_err)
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
        let relationship_state = self.relationship.as_ref().ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err("relationship state is owned by CharacterState")
        })?;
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
        self.to_state_json()
            .map_err(pyo3::exceptions::PyValueError::new_err)
    }

    #[staticmethod]
    pub(in crate::emotional_engine) fn from_json(payload: &str) -> PyResult<Self> {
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
