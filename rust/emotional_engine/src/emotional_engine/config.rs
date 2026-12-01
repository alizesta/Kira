//! Runtime policy configuration for the deterministic emotional engine.
use crate::policy::EmotionPolicy;
use crate::policy::{
    BEHAVIOR_HALF_LIFE_SECONDS, DEFAULT_AWAY_AFTER_SECONDS,
    DEFAULT_RELATIONSHIP_TENSION_RECOVERY_PER_DAY, DEFAULT_REPLY_ENERGY_COST,
    DEFAULT_USER_MESSAGE_ENERGY_COST, DEFAULT_VERY_LONG_AWAY_SECONDS, DEFAULT_WAIT_AFTER_SECONDS,
    EMOTION_HALF_LIFE_SECONDS, ENERGY_RECOVERY_PER_SECOND, MAX_DECAY_RATE, MAX_EVENT_HISTORY,
    MIN_DECAY_RATE, MIN_EVENT_HISTORY, POLICY_VERSION,
};
use crate::relationship::RelationshipDeltas;
use kira_core::PolicyVersion;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct RuntimeConfig {
    #[serde(default = "default_policy_version")]
    pub(super) policy_version: PolicyVersion,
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

fn default_policy_version() -> PolicyVersion {
    POLICY_VERSION
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            policy_version: POLICY_VERSION,
            emotion_half_life_s: EMOTION_HALF_LIFE_SECONDS,
            behavior_half_life_s: BEHAVIOR_HALF_LIFE_SECONDS,
            energy_recovery_per_second: ENERGY_RECOVERY_PER_SECOND,
            user_message_energy_cost: DEFAULT_USER_MESSAGE_ENERGY_COST,
            reply_energy_cost: DEFAULT_REPLY_ENERGY_COST,
            relationship_tension_recovery_per_day: DEFAULT_RELATIONSHIP_TENSION_RECOVERY_PER_DAY,
            relationship_deltas: RelationshipDeltas::default(),
            wait_after_s: DEFAULT_WAIT_AFTER_SECONDS,
            away_after_s: DEFAULT_AWAY_AFTER_SECONDS,
            very_long_away_s: DEFAULT_VERY_LONG_AWAY_SECONDS,
            event_limit: MAX_EVENT_HISTORY,
            decay_rate: crate::policy::DEFAULT_DECAY_RATE,
        }
    }
}

/// Caller-supplied policy overrides. A missing value falls back to `RuntimeConfig::default()`,
/// so the defaults live in exactly one place and cannot drift from the Python-facing signature.
#[derive(Default)]
pub(super) struct ConfigOverrides {
    pub(super) emotion_half_life_s: Option<f64>,
    pub(super) behavior_half_life_s: Option<f64>,
    pub(super) energy_recovery_per_second: Option<f64>,
    pub(super) user_message_energy_cost: Option<f64>,
    pub(super) reply_energy_cost: Option<f64>,
    pub(super) relationship_tension_recovery_per_day: Option<f64>,
    pub(super) wait_after_s: Option<f64>,
    pub(super) away_after_s: Option<f64>,
    pub(super) very_long_away_s: Option<f64>,
    pub(super) event_limit: Option<usize>,
    pub(super) decay_rate: Option<f64>,
}

impl ConfigOverrides {
    /// Merge the overrides over the defaults. Validation still happens in `validate`.
    pub(super) fn resolve(self, relationship_deltas_json: &str) -> Result<RuntimeConfig, String> {
        let base = RuntimeConfig::default();
        Ok(RuntimeConfig {
            emotion_half_life_s: self.emotion_half_life_s.unwrap_or(base.emotion_half_life_s),
            behavior_half_life_s: self
                .behavior_half_life_s
                .unwrap_or(base.behavior_half_life_s),
            energy_recovery_per_second: self
                .energy_recovery_per_second
                .unwrap_or(base.energy_recovery_per_second),
            user_message_energy_cost: self
                .user_message_energy_cost
                .unwrap_or(base.user_message_energy_cost),
            reply_energy_cost: self.reply_energy_cost.unwrap_or(base.reply_energy_cost),
            relationship_tension_recovery_per_day: self
                .relationship_tension_recovery_per_day
                .unwrap_or(base.relationship_tension_recovery_per_day),
            relationship_deltas: RelationshipDeltas::from_json(relationship_deltas_json)?,
            wait_after_s: self.wait_after_s.unwrap_or(base.wait_after_s),
            away_after_s: self.away_after_s.unwrap_or(base.away_after_s),
            very_long_away_s: self.very_long_away_s.unwrap_or(base.very_long_away_s),
            policy_version: base.policy_version,
            event_limit: self.event_limit.unwrap_or(base.event_limit),
            decay_rate: self.decay_rate.unwrap_or(base.decay_rate),
        })
    }
}

impl RuntimeConfig {
    pub(super) fn validate(self) -> Result<Self, String> {
        EmotionPolicy::default().validate().map_err(str::to_owned)?;
        self.relationship_deltas.validate()?;
        if !self.decay_rate.is_finite()
            || !(MIN_DECAY_RATE..=MAX_DECAY_RATE).contains(&self.decay_rate)
        {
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
            event_limit: self.event_limit.clamp(MIN_EVENT_HISTORY, MAX_EVENT_HISTORY),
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
            let config = RuntimeConfig {
                decay_rate: invalid,
                ..RuntimeConfig::default()
            };
            assert!(config.validate().is_err());
        }
        let valid = RuntimeConfig {
            decay_rate: 2.5,
            ..RuntimeConfig::default()
        };
        assert_eq!(valid.validate().unwrap().decay_rate, 2.5);
    }

    #[test]
    fn older_serialized_runtime_config_defaults_missing_decay_rate() {
        let config: RuntimeConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(config.decay_rate, 1.0);
        assert_eq!(config.emotion_half_life_s, 1_320.0);
    }
}
