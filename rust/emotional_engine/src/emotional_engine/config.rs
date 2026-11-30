//! Runtime policy configuration for the deterministic emotional engine.
use crate::relationship::RelationshipDeltas;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct RuntimeConfig {
    pub(super) emotion_half_life_s: f64,
    pub(super) behavior_half_life_s: f64,
    pub(super) energy_recovery_per_second: f64,
    pub(super) user_message_energy_cost: f64,
    pub(super) reply_energy_cost: f64,
    pub(super) relationship_tension_recovery_per_day: f64,
    pub(super) relationship_deltas: RelationshipDeltas,
    pub(super) wait_after_s: f64,
    pub(super) away_after_s: f64,
    pub(super) very_long_away_s: f64,
    pub(super) event_limit: usize,
    pub(super) decay_rate: f64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            emotion_half_life_s: 1_320.0,
            behavior_half_life_s: 3_300.0,
            energy_recovery_per_second: 0.0032,
            user_message_energy_cost: 0.7,
            reply_energy_cost: 0.35,
            relationship_tension_recovery_per_day: 2.0,
            relationship_deltas: RelationshipDeltas::default(),
            wait_after_s: 2_700.0,
            away_after_s: 21_600.0,
            very_long_away_s: 86_400.0,
            event_limit: 80,
            decay_rate: 1.0,
        }
    }
}

impl RuntimeConfig {
    pub(super) fn validate(self) -> Result<Self, String> {
        self.relationship_deltas.validate()?;
        if !self.decay_rate.is_finite() || !(0.1..=4.0).contains(&self.decay_rate) {
            return Err("decay_rate must be finite and within [0.1, 4.0]".into());
        }
        let positive = [
            ("emotion_half_life_s", self.emotion_half_life_s),
            ("behavior_half_life_s", self.behavior_half_life_s),
        ];
        for (name, value) in positive {
            if !value.is_finite() || value <= 0.0 {
                return Err(format!("{name} must be a finite positive number"));
            }
        }
        let non_negative = [
            (
                "energy_recovery_per_second",
                self.energy_recovery_per_second,
            ),
            ("user_message_energy_cost", self.user_message_energy_cost),
            ("reply_energy_cost", self.reply_energy_cost),
            (
                "relationship_tension_recovery_per_day",
                self.relationship_tension_recovery_per_day,
            ),
        ];
        for (name, value) in non_negative {
            if !value.is_finite() || value < 0.0 {
                return Err(format!("{name} must be a finite non-negative number"));
            }
        }
        let absence_thresholds = [
            ("wait_after_s", self.wait_after_s),
            ("away_after_s", self.away_after_s),
            ("very_long_away_s", self.very_long_away_s),
        ];
        for (name, value) in absence_thresholds {
            if !value.is_finite() || value < 0.0 {
                return Err(format!("{name} must be a finite non-negative number"));
            }
        }
        if self.wait_after_s > self.away_after_s || self.away_after_s > self.very_long_away_s {
            return Err(
                "absence thresholds must satisfy wait_after_s <= away_after_s <= very_long_away_s"
                    .to_string(),
            );
        }
        Ok(Self {
            event_limit: self.event_limit.clamp(1, 80),
            ..self
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decay_rate_is_bounded_and_defaults_to_one() {
        assert_eq!(RuntimeConfig::default().validate().unwrap().decay_rate, 1.0);
        for invalid in [0.09, 4.01, f64::NAN, f64::INFINITY] {
            let config = RuntimeConfig { decay_rate: invalid, ..RuntimeConfig::default() };
            assert!(config.validate().is_err());
        }
        let valid = RuntimeConfig { decay_rate: 2.5, ..RuntimeConfig::default() };
        assert_eq!(valid.validate().unwrap().decay_rate, 2.5);
    }

    #[test]
    fn older_serialized_runtime_config_defaults_missing_decay_rate() {
        let config: RuntimeConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(config.decay_rate, 1.0);
        assert_eq!(config.emotion_half_life_s, 1_320.0);
    }
}
