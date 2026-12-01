//! Native constructors and configuration-preserving restore methods.
use super::*;

impl EmotionalEngine {
    /// Native constructor with the full explicit policy (same keys as the Python-facing one).
    #[allow(clippy::too_many_arguments)]
    pub fn with_config(
        now: f64,
        emotion_half_life_s: f64,
        behavior_half_life_s: f64,
        energy_recovery_per_second: f64,
        user_message_energy_cost: f64,
        reply_energy_cost: f64,
        relationship_tension_recovery_per_day: f64,
        wait_after_s: f64,
        away_after_s: f64,
        very_long_away_s: f64,
        event_limit: usize,
        decay_rate: f64,
        relationship_deltas_json: &str,
    ) -> PyResult<Self> {
        Self::py_with_config(
            now,
            Some(emotion_half_life_s),
            Some(behavior_half_life_s),
            Some(energy_recovery_per_second),
            Some(user_message_energy_cost),
            Some(reply_energy_cost),
            Some(relationship_tension_recovery_per_day),
            Some(wait_after_s),
            Some(away_after_s),
            Some(very_long_away_s),
            Some(event_limit),
            Some(decay_rate),
            relationship_deltas_json,
        )
    }

    /// Native restore with the full explicit policy (same keys as the Python-facing one).
    #[allow(clippy::too_many_arguments)]
    pub fn from_json_with_config(
        payload: &str,
        emotion_half_life_s: f64,
        behavior_half_life_s: f64,
        energy_recovery_per_second: f64,
        user_message_energy_cost: f64,
        reply_energy_cost: f64,
        relationship_tension_recovery_per_day: f64,
        wait_after_s: f64,
        away_after_s: f64,
        very_long_away_s: f64,
        event_limit: usize,
        decay_rate: f64,
        relationship_deltas_json: &str,
    ) -> PyResult<Self> {
        Self::py_from_json_with_config(
            payload,
            Some(emotion_half_life_s),
            Some(behavior_half_life_s),
            Some(energy_recovery_per_second),
            Some(user_message_energy_cost),
            Some(reply_energy_cost),
            Some(relationship_tension_recovery_per_day),
            Some(wait_after_s),
            Some(away_after_s),
            Some(very_long_away_s),
            Some(event_limit),
            Some(decay_rate),
            relationship_deltas_json,
        )
    }
}
