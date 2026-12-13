//! Native constructor, observation and snapshot methods.
use super::*;

impl EmotionalEngine {
    pub fn new_checked(now: f64) -> Result<Self, String> {
        Self::new(now)
    }

    /// Construct an engine with the same tunable policy keys for the runtime.
    #[allow(clippy::too_many_arguments)]
    pub fn with_config_options(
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
    ) -> Result<Self, String> {
        if !now.is_finite() || now < 0.0 {
            return Err("now must be a finite non-negative timestamp".to_owned());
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
        .resolve(relationship_deltas_json)?;
        let state = EmotionalState {
            updated_at: now,
            ..EmotionalState::default()
        };
        Self::from_state_and_config(state, config)
    }

    /// Advance decay and energy recovery using a caller-supplied Unix timestamp.
    pub fn advance(&mut self, now: f64) -> Result<(), String> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::advance(state, relationship, config, now)
        })
    }

    /// Apply a single classified signal using the message-level compatibility path.
    pub fn observe_signal(&mut self, signal: &str, now: f64) -> Result<(), String> {
        if UserSignal::parse(signal).is_none() {
            return Err("unsupported user signal".to_owned());
        }
        self.observe_user_message(vec![signal.to_string()], now)
    }

    /// Apply a character-scoped canonical envelope to this per-character shadow engine.
    /// The adapter supplies the expected ID; mismatched payloads are rejected before mutation.
    pub fn apply_event_json(
        &mut self,
        character_id: &str,
        payload: &str,
        profile_traits_json: &str,
    ) -> Result<bool, String> {
        let expected = crate::identity::CharacterId::new(character_id.to_owned())
            .map_err(|error| error.to_string())?;
        let event: EmotionEvent = serde_json::from_str(payload)
            .map_err(|error| error.to_string())?;
        event
            .validate()?;
        if event.character_id != expected.as_str() {
            return Err("event character scope does not match this Rust engine".to_owned());
        }
        let profile_traits: std::collections::BTreeMap<String, f64> =
            serde_json::from_str(profile_traits_json)
                .map_err(|error| error.to_string())?;
        if profile_traits.iter().any(|(name, value)| {
            name.trim().is_empty() || !value.is_finite() || !(0.0..=1.0).contains(value)
        }) {
            return Err("profile traits must have non-empty names and finite values within [0, 1]".to_owned());
        }
        self.apply_event_with_profile(&event, &profile_traits)
    }

    /// Apply all classified signals for one user message.
    ///
    /// Time progression, energy cost and relationship message counting happen once
    /// per message, not once per signal. Inputs are fully validated before mutation.
    pub fn observe_user_message(&mut self, signals: Vec<String>, now: f64) -> Result<(), String> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::observe_user_message(state, relationship, config, signals, now)
        })
    }

    /// Apply additional user signals inferred by the language model.
    ///
    /// Signals already classified for the current user message are ignored. This
    /// path deliberately does not charge message energy or count another message.
    pub fn on_model_signals(
        &mut self,
        signals: Vec<String>,
        now: f64,
        weight: f64,
    ) -> Result<(), String> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::on_model_signals(state, relationship, config, signals, now, weight)
        })
    }

    /// Manually advance relationship time only when `advance(now)` has not already
    /// processed the same elapsed interval. Never apply the same interval twice.
    pub fn advance_relationship(&mut self, elapsed_seconds: f64) -> Result<(), String> {
        self.with_standalone_relationship(|_state, relationship, config| {
            transitions::advance_relationship(relationship, config, elapsed_seconds);
            Ok(())
        })
    }

    /// Apply already-classified relationship signals. Unknown values are rejected.
    pub fn observe_relationship_signals(
        &mut self,
        signals: Vec<String>,
        count_message: bool,
    ) -> Result<(), String> {
        self.with_standalone_relationship(|_state, relationship, config| {
            transitions::observe_relationship_signals(relationship, config, signals, count_message)
        })
    }

    pub fn observe_relationship_reply(&mut self, emotions: Vec<String>) -> Result<(), String> {
        self.with_standalone_relationship(|_state, relationship, config| {
            transitions::observe_relationship_reply(relationship, config, emotions);
            Ok(())
        })
    }

    pub fn observe_relationship_feedback(&mut self, category: &str) -> Result<(), String> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::observe_relationship_feedback(state, relationship, config, category)
        })
    }

    /// Apply a configured emotion-library event through its numeric runtime effects.
    /// The caller passes the event's `runtime_emotions` / `runtime_behaviors` object as JSON.
    pub fn trigger_event(
        &mut self,
        event: &str,
        now: f64,
        effects_json: &str,
        detail: Option<&str>,
    ) -> Result<(), String> {
        let effects = RuntimeEventEffects::from_json(effects_json)?;
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::trigger_event(state, relationship, config, event, detail, now, &effects)
        })
    }

    /// Carry forward emotions selected for the character's last reply.
    pub fn observe_reply(
        &mut self,
        emotions: Vec<String>,
        intensity: f64,
        now: f64,
    ) -> Result<(), String> {
        self.with_standalone_relationship(|state, relationship, config| {
            transitions::observe_reply(state, relationship, config, emotions, intensity, now)
        })
    }

    pub fn runtime_config_json(&self) -> Result<String, String> {
        serde_json::to_string(&self.config).map_err(|error| error.to_string())
    }

    pub fn to_json(&self) -> Result<String, String> {
        self.to_state_json()
    }

    #[cfg(test)]
    pub(in crate::emotional_engine) fn from_json(payload: &str) -> Result<Self, String> {
        let state = Self::decode_state(payload)?;
        let relationship = relationship_from_state_json(payload)?;
        let mut engine = Self::from_state_and_config(state, RuntimeConfig::default())?;
        engine.relationship = Some(relationship);
        Ok(engine)
    }

    /// Restore persisted state while retaining the caller's current runtime policy.
    #[allow(clippy::too_many_arguments)]
    pub fn from_json_with_config_options(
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
    ) -> Result<Self, String> {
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
        .resolve(relationship_deltas_json)?;
        let state = Self::decode_state(payload)?;
        let relationship = relationship_from_state_json(payload)?;
        let mut engine = Self::from_state_and_config(state, config)?;
        engine.relationship = Some(relationship);
        Ok(engine)
    }
}
