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
