//! Versioned, validated emotion policy defaults. Values are compatibility contracts;
//! change them only with explicit owner approval.
use kira_core::PolicyVersion;

pub const POLICY_VERSION: PolicyVersion = PolicyVersion::INITIAL;
pub const EMOTION_HALF_LIFE_SECONDS: f64 = 22.0 * 60.0;
pub const BEHAVIOR_HALF_LIFE_SECONDS: f64 = 55.0 * 60.0;
pub const ENERGY_RECOVERY_PER_SECOND: f64 = 0.0032;
pub const DEFAULT_MODEL_SIGNAL_WEIGHT: f64 = 0.6;
pub const DEFAULT_REPLY_INTENSITY: f64 = 35.0;
pub const ACTIVE_EMOTION_HYSTERESIS: f64 = 8.0;
pub const KIRA_DECAY_RATE: f64 = 0.8;
pub const REN_DECAY_RATE: f64 = 1.0;
pub const MIKA_DECAY_RATE: f64 = 1.4;
pub const MAX_PROCESSED_EVENT_IDS: usize = 256;
pub const MAX_EVENT_HISTORY: usize = 80;
pub const MAX_MEMORY_RECORDS: usize = 120;
pub const INTERACTION_MEMORY_TTL_SECONDS: i64 = 45 * 86_400;
pub const CHARACTER_EMOTION_MEMORY_TTL_SECONDS: i64 = 90 * 86_400;
pub const MEMORY_REINFORCEMENT_IMPACT: f64 = 4.0;
pub const MEMORY_MAX_IMPACT: f64 = 100.0;
pub const MEMORY_RECALL_IMPACT_WEIGHT: f64 = 0.22;
pub const MEMORY_RECALL_RECENCY_BASE: f64 = 12.0;
pub const MEMORY_RECALL_RECENCY_HALF_LIFE_SECONDS: f64 = 14.0 * 86_400.0;
pub const MEMORY_RECALL_SIGNAL_BONUS: f64 = 5.0;
pub const MEMORY_RECALL_TOKEN_OVERLAP_BONUS: f64 = 24.0;
pub const MEMORY_RECALL_THRESHOLD: f64 = 8.0;
pub const MAX_SELF_MODEL_EVIDENCE: usize = 128;
pub const MAX_CAPABILITY_ESTIMATES: usize = 64;
pub const MAX_CAPABILITY_LIMITS: usize = 64;
pub const MAX_EVIDENCE_REFERENCES: usize = 16;
pub const MAX_REFLECTION_TTL_SECONDS: i64 = 3_600;
pub const MAX_TOOL_OBSERVATIONS: usize = 8;
pub const MAX_REFLECTION_HINT_CHARS: usize = 220;
pub const REFLECTION_COOLDOWN_SECONDS: i64 = 300;
pub const REFLECTION_WINDOW_SECONDS: i64 = 86_400;
pub const MAX_REFLECTIONS_PER_WINDOW: u32 = 12;
pub const MAX_REFLECTION_EVIDENCE_REFERENCES: usize = 12;
pub const MEMORY_TEXT_MAX_CHARS: usize = 280;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmotionPolicy {
    pub version: PolicyVersion,
    pub emotion_half_life_seconds: f64,
    pub behavior_half_life_seconds: f64,
    pub energy_recovery_per_second: f64,
    pub model_signal_weight: f64,
    pub reply_intensity: f64,
    pub active_emotion_hysteresis: f64,
}

impl Default for EmotionPolicy {
    fn default() -> Self {
        Self {
            version: POLICY_VERSION,
            emotion_half_life_seconds: EMOTION_HALF_LIFE_SECONDS,
            behavior_half_life_seconds: BEHAVIOR_HALF_LIFE_SECONDS,
            energy_recovery_per_second: ENERGY_RECOVERY_PER_SECOND,
            model_signal_weight: DEFAULT_MODEL_SIGNAL_WEIGHT,
            reply_intensity: DEFAULT_REPLY_INTENSITY,
            active_emotion_hysteresis: ACTIVE_EMOTION_HYSTERESIS,
        }
    }
}

impl EmotionPolicy {
    pub fn validate(self) -> Result<Self, &'static str> {
        let values = [
            self.emotion_half_life_seconds,
            self.behavior_half_life_seconds,
            self.energy_recovery_per_second,
            self.model_signal_weight,
            self.reply_intensity,
            self.active_emotion_hysteresis,
        ];
        if values.iter().any(|value| !value.is_finite() || *value < 0.0)
            || self.emotion_half_life_seconds == 0.0
            || self.behavior_half_life_seconds == 0.0
            || self.model_signal_weight > 1.0
            || self.reply_intensity > 100.0
        {
            return Err("emotion policy contains an invalid value");
        }
        Ok(self)
    }
}

/// Stable projection thresholds; these preserve the Python-facing output contract.
pub const PROJECTION_SECONDARY_EMOTION_MIN: f64 = 20.0;
pub const PROJECTION_ACTIVE_BEHAVIOR_MIN: f64 = 16.0;
pub const PROJECTION_DEFAULT_EMOTION_INTENSITY: f64 = 16.0;
pub const PROJECTION_DEFAULT_ENERGY: f64 = 76.0;
pub const ENERGY_EXHAUSTED_MAX: i64 = 15;
pub const ENERGY_TIRED_MAX: i64 = 35;
pub const ENERGY_LOW_MAX: i64 = 55;
pub const ENERGY_NORMAL_MAX: i64 = 74;
pub const ENERGY_ACTIVE_MAX: i64 = 90;
pub const AWAY_HOURS_THRESHOLD_SECONDS: f64 = 6.0 * 3_600.0;
pub const UNKNOWN_INTERACTION_AGE_SECONDS: f64 = 1.0e9;
pub const PROJECTION_RECENT_EVENT_COUNT: usize = 12;
pub const PROJECTION_MEMORY_ID_MAX_CHARS: usize = 64;

pub const DEFAULT_USER_MESSAGE_ENERGY_COST: f64 = 0.7;
pub const DEFAULT_REPLY_ENERGY_COST: f64 = 0.35;
pub const DEFAULT_RELATIONSHIP_TENSION_RECOVERY_PER_DAY: f64 = 2.0;
pub const DEFAULT_WAIT_AFTER_SECONDS: f64 = 2_700.0;
pub const DEFAULT_AWAY_AFTER_SECONDS: f64 = 21_600.0;
pub const DEFAULT_VERY_LONG_AWAY_SECONDS: f64 = 86_400.0;
pub const MIN_EVENT_HISTORY: usize = 1;
pub const MIN_DECAY_RATE: f64 = 0.1;
pub const MAX_DECAY_RATE: f64 = 4.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_is_valid_and_matches_compatibility_contract() {
        let policy = EmotionPolicy::default().validate().expect("default policy must validate");
        assert_eq!(policy.version, POLICY_VERSION);
        assert_eq!(policy.emotion_half_life_seconds, 22.0 * 60.0);
        assert_eq!(policy.behavior_half_life_seconds, 55.0 * 60.0);
        assert_eq!(policy.energy_recovery_per_second, 0.0032);
        assert_eq!(policy.model_signal_weight, 0.6);
        assert_eq!(policy.reply_intensity, 35.0);
        assert_eq!(policy.active_emotion_hysteresis, 8.0);
    }

    #[test]
    fn policy_rejects_non_finite_negative_and_out_of_range_values() {
        let base = EmotionPolicy::default();
        assert!(EmotionPolicy { emotion_half_life_seconds: f64::NAN, ..base }.validate().is_err());
        assert!(EmotionPolicy { behavior_half_life_seconds: 0.0, ..base }.validate().is_err());
        assert!(EmotionPolicy { energy_recovery_per_second: -0.1, ..base }.validate().is_err());
        assert!(EmotionPolicy { model_signal_weight: 1.01, ..base }.validate().is_err());
        assert!(EmotionPolicy { reply_intensity: 100.1, ..base }.validate().is_err());
        assert!(EmotionPolicy { active_emotion_hysteresis: f64::INFINITY, ..base }.validate().is_err());
    }
}
