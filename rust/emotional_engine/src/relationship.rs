//! Bounded relationship continuity rules ported from kira/character/relationship.py.
use crate::events::{FeedbackCategory, UserSignal};
use serde::{Deserialize, Serialize};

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
        Self { trust: 50.0, closeness: 28.0, familiarity: 12.0, comfort: 45.0, tension: 0.0 }
    }
}
impl RelationshipState {
    fn clamp(value: f64) -> f64 {
        if value.is_finite() { value.clamp(0.0, 100.0) } else { 0.0 }
    }
    pub fn advance(&mut self, elapsed_seconds: f64) {
        self.advance_with_recovery(elapsed_seconds, 2.0);
    }

    pub fn advance_with_recovery(&mut self, elapsed_seconds: f64, recovery_per_day: f64) {
        let elapsed = if elapsed_seconds.is_finite() { elapsed_seconds.max(0.0) } else { 0.0 };
        let recovery = if recovery_per_day.is_finite() { recovery_per_day.max(0.0) } else { 0.0 };
        self.tension = Self::clamp(self.tension - elapsed * recovery / 86_400.0);
    }
    pub fn on_user_signals(&mut self, signals: &[UserSignal], count_message: bool) {
        if signals.iter().any(|s| matches!(s, UserSignal::Thanks | UserSignal::Praise)) {
            self.closeness = Self::clamp(self.closeness + 0.12);
            self.comfort = Self::clamp(self.comfort + 0.10);
        }
        if signals.contains(&UserSignal::Apology) {
            self.tension = Self::clamp(self.tension - 0.8);
            self.trust = Self::clamp(self.trust + 0.08);
        }
        if signals.contains(&UserSignal::Hostile) {
            self.tension = Self::clamp(self.tension + 0.5);
            self.comfort = Self::clamp(self.comfort - 0.12);
        }
        if count_message {
            self.familiarity = Self::clamp(self.familiarity + 0.025);
        }
    }
    pub fn on_reply(&mut self, emotions: &[String]) {
        if emotions.iter().any(|emotion| matches!(emotion.as_str(), "happy" | "affectionate" | "grateful" | "relieved")) {
            self.closeness = Self::clamp(self.closeness + 0.025);
        }
    }
    pub fn on_feedback(&mut self, category: FeedbackCategory) {
        match category {
            FeedbackCategory::LikedTeasing | FeedbackCategory::LikedSupport
            | FeedbackCategory::LikedCuriosity | FeedbackCategory::DislikedFormality => {
                self.comfort = Self::clamp(self.comfort + 0.08);
                self.trust = Self::clamp(self.trust + 0.04);
            }
            FeedbackCategory::DislikedTeasing => {
                self.comfort = Self::clamp(self.comfort + 0.10);
                self.trust = Self::clamp(self.trust + 0.06);
                self.tension = Self::clamp(self.tension - 0.08);
            }
            FeedbackCategory::AccuracyCorrection => {
                self.trust = Self::clamp(self.trust - 0.12);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absence_recovers_tension_but_does_not_decay_trust_or_closeness() {
        let mut state = RelationshipState { trust: 62.0, closeness: 44.0, tension: 20.0, ..Default::default() };
        state.advance(86_400.0);
        assert_eq!(state.trust, 62.0);
        assert_eq!(state.closeness, 44.0);
        assert_eq!(state.tension, 18.0);
    }
    #[test]
    fn user_signals_apply_small_bounded_deltas() {
        let mut state = RelationshipState::default();
        state.on_user_signals(&[UserSignal::Thanks], true);
        assert!((state.closeness - 28.12).abs() < 0.0001);
        assert!((state.familiarity - 12.025).abs() < 0.0001);
    }
    #[test]
    fn configured_tension_recovery_rate_is_respected() {
        let mut state = RelationshipState { tension: 20.0, ..Default::default() };
        state.advance_with_recovery(86_400.0, 4.0);
        assert_eq!(state.tension, 16.0);
    }


}
