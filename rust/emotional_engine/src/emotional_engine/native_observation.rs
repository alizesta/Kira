//! native observation operations for the deterministic emotional engine.
use super::*;

impl EmotionalEngine {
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
        let mut relationship = self
            .relationship
            .clone()
            .ok_or_else(|| "relationship state is owned by CharacterState".to_string())?;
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
        let mut relationship = self
            .relationship
            .clone()
            .ok_or_else(|| "relationship state is owned by CharacterState".to_string())?;
        self.observe_typed_model_signals_with_relationship(
            signals,
            now,
            weight,
            &mut relationship,
        )?;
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
            transitions::on_model_signals(
                state,
                relation,
                config,
                signal_names(signals),
                now,
                weight,
            )
        })
    }

    pub fn observe_typed_turn(
        &mut self,
        signals: &[UserSignal],
        model_signals: &[UserSignal],
        model_weight: f64,
        now: f64,
    ) -> Result<(), String> {
        let mut relationship = self
            .relationship
            .clone()
            .ok_or_else(|| "relationship state is owned by CharacterState".to_string())?;
        self.observe_typed_turn_with_relationship(
            signals,
            model_signals,
            model_weight,
            now,
            &mut relationship,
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
                    state,
                    relation,
                    config,
                    signal_names(model_signals),
                    now,
                    model_weight,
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
        let mut relationship = self
            .relationship
            .clone()
            .ok_or_else(|| "relationship state is owned by CharacterState".to_string())?;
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
        let mut relationship = self
            .relationship
            .clone()
            .ok_or_else(|| "relationship state is owned by CharacterState".to_string())?;
        self.observe_typed_feedback_with_relationship(
            category,
            now,
            confidence,
            &mut relationship,
        )?;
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
                state,
                relation,
                config,
                category.as_str(),
                confidence,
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
        let mut relationship = self
            .relationship
            .clone()
            .ok_or_else(|| "relationship state is owned by CharacterState".to_string())?;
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
}
