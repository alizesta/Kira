//! native state operations for the deterministic emotional engine.
use super::*;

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
        Ok(Self {
            state,
            config,
            relationship: Some(RelationshipState::default()),
        })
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
        let mut relationship = self
            .relationship
            .clone()
            .ok_or_else(|| "relationship state is owned by CharacterState".to_string())?;
        let applied = self.apply_event_with_profile_and_relationship(
            event,
            profile_traits,
            &mut relationship,
        )?;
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
                    let names = signals
                        .iter()
                        .map(|signal| signal.as_str().to_string())
                        .collect();
                    transitions::observe_user_message_with_confidence(
                        state,
                        relation,
                        config,
                        names,
                        event.occurred_at,
                        event.confidence,
                    )?;
                }
                EmotionEventPayload::MemoryCreated { .. }
                | EmotionEventPayload::MemoryReinforced { .. }
                | EmotionEventPayload::MemoriesPruned => {
                    transitions::advance(state, relation, config, event.occurred_at)?;
                }
                EmotionEventPayload::Feedback {
                    category,
                    evidence_confidence,
                } => {
                    transitions::advance(state, relation, config, event.occurred_at)?;
                    transitions::observe_relationship_feedback_with_confidence(
                        state,
                        relation,
                        config,
                        category.as_str(),
                        *evidence_confidence * event.confidence,
                    )?;
                }
                EmotionEventPayload::ModelSignals { signals, weight } => {
                    let names = signals
                        .iter()
                        .map(|signal| signal.as_str().to_string())
                        .collect();
                    transitions::on_model_signals(
                        state,
                        relation,
                        config,
                        names,
                        event.occurred_at,
                        *weight * event.confidence,
                    )?;
                }
                EmotionEventPayload::Reply {
                    emotions,
                    intensity,
                } => {
                    transitions::observe_reply(
                        state,
                        relation,
                        config,
                        emotions.clone(),
                        *intensity * event.confidence,
                        event.occurred_at,
                    )?;
                    transitions::observe_relationship_reply(relation, config, emotions.clone());
                }
                EmotionEventPayload::LibraryEvent {
                    name,
                    detail,
                    effects,
                } => {
                    let mut scaled_effects = effects.clone();
                    for amount in scaled_effects.runtime_emotions.values_mut() {
                        *amount *= event.confidence;
                    }
                    for amount in scaled_effects.runtime_behaviors.values_mut() {
                        *amount *= event.confidence;
                    }
                    transitions::trigger_event(
                        state,
                        relation,
                        config,
                        name,
                        detail.as_deref(),
                        event.occurred_at,
                        &scaled_effects,
                    )?;
                }
                EmotionEventPayload::Absence { elapsed_seconds } => {
                    transitions::observe_absence(
                        state,
                        relation,
                        config,
                        *elapsed_seconds,
                        event.occurred_at,
                    )?;
                }
                EmotionEventPayload::Return => {
                    transitions::observe_return(state, relation, config, event.occurred_at)?;
                }
                EmotionEventPayload::Initiative {
                    kind,
                    intensity,
                    detail,
                } => {
                    transitions::observe_initiative(
                        state,
                        relation,
                        config,
                        profile_traits,
                        kind,
                        *intensity * event.confidence,
                        detail.as_deref(),
                        event.occurred_at,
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
        let relationship = self
            .relationship
            .as_ref()
            .ok_or_else(|| "relationship state is owned by CharacterState".to_string())?;
        self.to_state_json_with_relationship(relationship)
    }

    pub(crate) fn to_state_json_with_relationship(
        &self,
        relationship: &RelationshipState,
    ) -> Result<String, String> {
        let mut value = serde_json::to_value(&self.state).map_err(|error| error.to_string())?;
        value
            .as_object_mut()
            .ok_or_else(|| "emotional state snapshot must be an object".to_string())?
            .insert(
                "relationship".to_owned(),
                serde_json::to_value(relationship).map_err(|error| error.to_string())?,
            );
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
        let mut state = state::decode(state_payload)?;
        state.validate_at(now)?;
        let relationship = relationship_from_state_json(state_payload)?;
        let config: RuntimeConfig = serde_json::from_str(config_payload)
            .map_err(|error| format!("invalid runtime policy snapshot: {error}"))?;
        let config = config.validate()?;
        Ok((
            Self {
                state,
                config,
                relationship: None,
            },
            relationship,
        ))
    }

    /// Restore state while retaining this engine's existing validated runtime policy.
    pub fn with_state_json(&self, payload: &str, now: f64) -> Result<Self, String> {
        if !now.is_finite() || now < 0.0 {
            return Err("now must be a finite non-negative timestamp".to_string());
        }
        let mut state = state::decode(payload)?;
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
        let mut state = state::decode(payload)?;
        state.validate_at(now)?;
        let relationship = relationship_from_state_json(payload)?;
        let config = RuntimeConfig::default().validate()?;
        Ok(Self {
            state,
            config,
            relationship: Some(relationship),
        })
    }
}
