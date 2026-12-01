//! Bounded relationship continuity rules ported from kira/character/relationship.py.
use crate::events::{FeedbackCategory, UserSignal};
use serde::{Deserialize, Serialize};

/// Per-profile relationship impulse configuration.
///
/// The Python implementation merges partial `relationship_deltas` mappings over
/// these defaults and ignores unknown keys. Serde's struct defaults preserve the
/// same behavior for partial JSON objects.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct RelationshipDeltas {
    pub thanks_closeness: f64,
    pub thanks_comfort: f64,
    pub apology_tension: f64,
    pub apology_trust: f64,
    pub hostile_tension: f64,
    pub hostile_comfort: f64,
    pub familiarity_per_message: f64,
    pub reply_closeness: f64,
    pub liked_feedback_comfort: f64,
    pub liked_feedback_trust: f64,
    pub disliked_teasing_comfort: f64,
    pub disliked_teasing_trust: f64,
    pub disliked_teasing_tension: f64,
    pub accuracy_correction_trust: f64,
}

impl Default for RelationshipDeltas {
    fn default() -> Self {
        Self {
            thanks_closeness: crate::policy::RELATIONSHIP_THANKS_CLOSENESS,
            thanks_comfort: crate::policy::RELATIONSHIP_THANKS_COMFORT,
            apology_tension: crate::policy::RELATIONSHIP_APOLOGY_TENSION,
            apology_trust: crate::policy::RELATIONSHIP_APOLOGY_TRUST,
            hostile_tension: crate::policy::RELATIONSHIP_HOSTILE_TENSION,
            hostile_comfort: crate::policy::RELATIONSHIP_HOSTILE_COMFORT,
            familiarity_per_message: crate::policy::RELATIONSHIP_FAMILIARITY_PER_MESSAGE,
            reply_closeness: crate::policy::RELATIONSHIP_REPLY_CLOSENESS,
            liked_feedback_comfort: crate::policy::RELATIONSHIP_LIKED_FEEDBACK_COMFORT,
            liked_feedback_trust: crate::policy::RELATIONSHIP_LIKED_FEEDBACK_TRUST,
            disliked_teasing_comfort: crate::policy::RELATIONSHIP_DISLIKED_TEASING_COMFORT,
            disliked_teasing_trust: crate::policy::RELATIONSHIP_DISLIKED_TEASING_TRUST,
            disliked_teasing_tension: crate::policy::RELATIONSHIP_DISLIKED_TEASING_TENSION,
            accuracy_correction_trust: crate::policy::RELATIONSHIP_ACCURACY_CORRECTION_TRUST,
        }
    }
}

impl RelationshipDeltas {
    /// Parse Python's partial delta mapping. Unknown keys are intentionally ignored.
    pub fn from_json(payload: &str) -> Result<Self, String> {
        let deltas: Self = serde_json::from_str(payload)
            .map_err(|error| format!("invalid relationship_deltas JSON: {error}"))?;
        deltas.validate()?;
        Ok(deltas)
    }

    pub fn validate(self) -> Result<(), String> {
        let values = [
            ("thanks_closeness", self.thanks_closeness),
            ("thanks_comfort", self.thanks_comfort),
            ("apology_tension", self.apology_tension),
            ("apology_trust", self.apology_trust),
            ("hostile_tension", self.hostile_tension),
            ("hostile_comfort", self.hostile_comfort),
            ("familiarity_per_message", self.familiarity_per_message),
            ("reply_closeness", self.reply_closeness),
            ("liked_feedback_comfort", self.liked_feedback_comfort),
            ("liked_feedback_trust", self.liked_feedback_trust),
            ("disliked_teasing_comfort", self.disliked_teasing_comfort),
            ("disliked_teasing_trust", self.disliked_teasing_trust),
            ("disliked_teasing_tension", self.disliked_teasing_tension),
            ("accuracy_correction_trust", self.accuracy_correction_trust),
        ];
        for (name, value) in values {
            if !value.is_finite() {
                return Err(format!("{name} must be finite"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RelationshipState {
    pub trust: f64,
    pub closeness: f64,
    pub familiarity: f64,
    pub comfort: f64,
    pub tension: f64,
}
impl Default for RelationshipState {
    fn default() -> Self {
        Self {
            trust: crate::policy::DEFAULT_RELATIONSHIP_TRUST,
            closeness: crate::policy::DEFAULT_RELATIONSHIP_CLOSENESS,
            familiarity: crate::policy::DEFAULT_RELATIONSHIP_FAMILIARITY,
            comfort: crate::policy::DEFAULT_RELATIONSHIP_COMFORT,
            tension: crate::policy::DEFAULT_RELATIONSHIP_TENSION,
        }
    }
}
impl RelationshipState {
    /// Validate persisted relationship values before they enter the character aggregate.
    pub fn validate(&self) -> Result<(), String> {
        let values = [
            self.trust,
            self.closeness,
            self.familiarity,
            self.comfort,
            self.tension,
        ];
        if values
            .iter()
            .any(|value| !value.is_finite() || !(0.0..=crate::policy::ENERGY_MAX).contains(value))
        {
            return Err("relationship values must be finite and within [0, 100]".to_string());
        }
        Ok(())
    }

    fn clamp(value: f64) -> f64 {
        if value.is_finite() {
            value.clamp(0.0, crate::policy::ENERGY_MAX)
        } else {
            0.0
        }
    }
    pub fn advance(&mut self, elapsed_seconds: f64) {
        self.advance_with_recovery(
            elapsed_seconds,
            crate::policy::DEFAULT_RELATIONSHIP_TENSION_RECOVERY_PER_DAY,
        );
    }

    pub fn advance_with_recovery(&mut self, elapsed_seconds: f64, recovery_per_day: f64) {
        let elapsed = if elapsed_seconds.is_finite() {
            elapsed_seconds.max(0.0)
        } else {
            0.0
        };
        let recovery = if recovery_per_day.is_finite() {
            recovery_per_day.max(0.0)
        } else {
            0.0
        };
        self.tension =
            Self::clamp(self.tension - elapsed * recovery / crate::policy::SECONDS_PER_DAY);
    }

    pub fn on_user_signals(
        &mut self,
        signals: &[UserSignal],
        count_message: bool,
        deltas: &RelationshipDeltas,
    ) {
        if signals
            .iter()
            .any(|s| matches!(s, UserSignal::Thanks | UserSignal::Praise))
        {
            self.closeness = Self::clamp(self.closeness + deltas.thanks_closeness);
            self.comfort = Self::clamp(self.comfort + deltas.thanks_comfort);
        }
        if signals.contains(&UserSignal::Apology) {
            self.tension = Self::clamp(self.tension + deltas.apology_tension);
            self.trust = Self::clamp(self.trust + deltas.apology_trust);
        }
        if signals.contains(&UserSignal::Hostile) {
            self.tension = Self::clamp(self.tension + deltas.hostile_tension);
            self.comfort = Self::clamp(self.comfort + deltas.hostile_comfort);
        }
        if count_message {
            self.familiarity = Self::clamp(self.familiarity + deltas.familiarity_per_message);
        }
    }

    pub fn on_reply(&mut self, emotions: &[String], deltas: &RelationshipDeltas) {
        if emotions.iter().any(|emotion| {
            matches!(
                emotion.as_str(),
                "happy" | "affectionate" | "grateful" | "relieved"
            )
        }) {
            self.closeness = Self::clamp(self.closeness + deltas.reply_closeness);
        }
    }

    pub fn on_feedback(&mut self, category: FeedbackCategory, deltas: &RelationshipDeltas) {
        match category {
            FeedbackCategory::LikedTeasing
            | FeedbackCategory::LikedSupport
            | FeedbackCategory::LikedCuriosity
            | FeedbackCategory::DislikedFormality => {
                self.comfort = Self::clamp(self.comfort + deltas.liked_feedback_comfort);
                self.trust = Self::clamp(self.trust + deltas.liked_feedback_trust);
            }
            FeedbackCategory::DislikedTeasing => {
                self.comfort = Self::clamp(self.comfort + deltas.disliked_teasing_comfort);
                self.trust = Self::clamp(self.trust + deltas.disliked_teasing_trust);
                self.tension = Self::clamp(self.tension + deltas.disliked_teasing_tension);
            }
            FeedbackCategory::AccuracyCorrection => {
                self.trust = Self::clamp(self.trust + deltas.accuracy_correction_trust);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absence_recovers_tension_but_does_not_decay_trust_or_closeness() {
        let mut state = RelationshipState {
            trust: 62.0,
            closeness: 44.0,
            tension: 20.0,
            ..Default::default()
        };
        state.advance(86_400.0);
        assert_eq!(state.trust, 62.0);
        assert_eq!(state.closeness, 44.0);
        assert_eq!(state.tension, 18.0);
    }

    #[test]
    fn default_user_signal_deltas_match_python() {
        let mut state = RelationshipState::default();
        state.on_user_signals(&[UserSignal::Thanks], true, &RelationshipDeltas::default());
        assert!((state.closeness - 28.12).abs() < 0.0001);
        assert!((state.comfort - 45.10).abs() < 0.0001);
        assert!((state.familiarity - 12.025).abs() < 0.0001);
    }

    #[test]
    fn configured_deltas_cover_every_relationship_transition() {
        let deltas = RelationshipDeltas {
            thanks_closeness: 1.5,
            thanks_comfort: 0.7,
            apology_tension: -2.0,
            apology_trust: 0.9,
            hostile_tension: 3.1,
            hostile_comfort: -0.4,
            familiarity_per_message: 0.6,
            reply_closeness: 0.8,
            liked_feedback_comfort: 1.1,
            liked_feedback_trust: 1.2,
            disliked_teasing_comfort: 2.2,
            disliked_teasing_trust: 2.3,
            disliked_teasing_tension: -0.9,
            accuracy_correction_trust: -1.3,
        };
        let mut state = RelationshipState::default();

        state.on_user_signals(
            &[UserSignal::Thanks, UserSignal::Apology, UserSignal::Hostile],
            true,
            &deltas,
        );
        assert_eq!(state.closeness, 29.5);
        assert!((state.comfort - 45.3).abs() < 0.0001);
        assert_eq!(state.trust, 50.9);
        assert_eq!(state.tension, 3.1);
        assert_eq!(state.familiarity, 12.6);

        state.on_reply(&["happy".to_string()], &deltas);
        assert!((state.closeness - 30.3).abs() < 0.0001);

        state.on_feedback(FeedbackCategory::LikedSupport, &deltas);
        assert!((state.comfort - 46.4).abs() < 0.0001);
        assert!((state.trust - 52.1).abs() < 0.0001);

        state.on_feedback(FeedbackCategory::DislikedTeasing, &deltas);
        assert!((state.comfort - 48.6).abs() < 0.0001);
        assert!((state.trust - 54.4).abs() < 0.0001);
        assert!((state.tension - 2.2).abs() < 0.0001);

        state.on_feedback(FeedbackCategory::AccuracyCorrection, &deltas);
        assert!((state.trust - 53.1).abs() < 0.0001);
    }

    #[test]
    fn partial_delta_json_merges_defaults_and_ignores_unknown_keys() {
        let deltas =
            RelationshipDeltas::from_json(r#"{"thanks_closeness":0.5,"unrecognized":99}"#).unwrap();
        assert_eq!(deltas.thanks_closeness, 0.5);
        assert_eq!(deltas.thanks_comfort, 0.10);
        assert_eq!(deltas.apology_tension, -0.8);
        assert_eq!(deltas.accuracy_correction_trust, -0.12);
    }

    #[test]
    fn malformed_or_non_finite_delta_json_is_rejected() {
        assert!(RelationshipDeltas::from_json("{").is_err());
        assert!(RelationshipDeltas::from_json(r#"{"thanks_closeness":1e999}"#).is_err());
    }
}
