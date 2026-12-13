//! Serializable emotional state and deterministic numeric transition helpers.
use super::signal_effects::{BEHAVIORS, EMOTIONS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct RecentEvent {
    pub(super) name: String,
    pub(super) at: f64,
    pub(super) detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct EmotionalState {
    pub(super) schema: u32,
    pub(super) updated_at: f64,
    pub(super) emotions: BTreeMap<String, f64>,
    pub(super) behaviors: BTreeMap<String, f64>,
    pub(super) energy: f64,
    #[serde(default)]
    pub(super) last_signal: String,
    #[serde(default)]
    pub(super) last_interaction: f64,
    #[serde(default)]
    pub(super) last_user_signals: Vec<String>,
    #[serde(default)]
    pub(super) recent_events: Vec<RecentEvent>,
    /// Signed recent impulse trend per emotion; decays independently from emotion level.
    #[serde(default)]
    pub(super) emotion_momentum: BTreeMap<String, f64>,
    /// Hysteresis-stabilized semantic leader used by read-only projections.
    #[serde(default)]
    pub(super) active_emotion: Option<String>,
}

impl Default for EmotionalState {
    fn default() -> Self {
        Self {
            schema: 1,
            updated_at: 0.0,
            emotions: BTreeMap::new(),
            behaviors: BTreeMap::from([
                (
                    crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS[0]
                        .0
                        .to_string(),
                    crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS[0].1,
                ),
                (
                    crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS[1]
                        .0
                        .to_string(),
                    crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS[1].1,
                ),
                (
                    crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS[2]
                        .0
                        .to_string(),
                    crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS[2].1,
                ),
                (
                    crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS[3]
                        .0
                        .to_string(),
                    crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS[3].1,
                ),
            ]),
            energy: crate::policy::DEFAULT_INITIAL_ENERGY,
            last_signal: String::new(),
            last_interaction: 0.0,
            last_user_signals: Vec::new(),
            recent_events: Vec::new(),
            emotion_momentum: BTreeMap::new(),
            active_emotion: None,
        }
    }
}

pub(super) fn clamp(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, crate::policy::ENERGY_MAX)
    } else {
        0.0
    }
}

/// Match Python's round(value, 3) tie-to-even behavior for state impulses.
pub(super) fn round_three(value: f64) -> f64 {
    format!("{value:.3}").parse::<f64>().unwrap_or(value)
}

pub(super) fn decay(
    values: &mut BTreeMap<String, f64>,
    elapsed: f64,
    half_life: f64,
    decay_rate: f64,
    baseline: &[(&str, f64)],
) {
    // Multiplying the exponent avoids underflow from dividing a valid subnormal
    // half-life by the maximum supported decay rate.
    let factor = 0.5_f64.powf((elapsed.max(0.0) / half_life) * decay_rate);
    values.retain(|name, value| {
        let floor = baseline
            .iter()
            .find(|(key, _)| *key == name.as_str())
            .map(|(_, floor)| *floor)
            .unwrap_or(0.0);
        let decayed = (*value * factor).max(floor);
        let remains_visible = decayed >= crate::policy::MIN_VISIBLE_EMOTION_INTENSITY;
        *value = round_three(decayed);
        remains_visible
    });
    for (name, floor) in baseline {
        values.entry((*name).to_string()).or_insert(*floor);
    }
}

impl EmotionalState {
    /// Validate persisted timestamps against the restore clock. Sub-millisecond future
    /// drift is treated as wall-clock skew and clamped; larger future timestamps fail closed.
    pub(super) fn validate_at(&mut self, now: f64) -> Result<(), String> {
        const RESTORE_CLOCK_SKEW_TOLERANCE_SECONDS: f64 = 1e-3;
        if !now.is_finite() || now < 0.0 {
            return Err("now must be a finite non-negative timestamp".to_string());
        }
        let latest_recent_event_at = self
            .recent_events
            .iter()
            .map(|event| event.at)
            .fold(0.0_f64, f64::max);
        let future = |timestamp: f64| timestamp - now > RESTORE_CLOCK_SKEW_TOLERANCE_SECONDS;
        if future(self.updated_at)
            || future(self.last_interaction)
            || future(latest_recent_event_at)
        {
            return Err(format!(
                concat!(
                    "emotional state contains timestamps beyond restore clock-skew tolerance ",
                    "(now={:.6}, updated_at={:.6}, last_interaction={:.6}, ",
                    "latest_recent_event_at={:.6})",
                ),
                now,
                self.updated_at,
                self.last_interaction,
                latest_recent_event_at,
            ));
        }
        self.updated_at = self.updated_at.min(now);
        self.last_interaction = self.last_interaction.min(now);
        for event in &mut self.recent_events {
            event.at = event.at.min(now);
        }
        Ok(())
    }
}

/// Decode and validate persisted emotional state independently of the Python boundary.
pub(super) fn decode(payload: &str) -> Result<EmotionalState, String> {
    let mut state: EmotionalState =
        serde_json::from_str(payload).map_err(|error| error.to_string())?;

    // Python EmotionalRuntime._normalize removes unsupported persisted classifier tags
    // and retains only the last 16 supported user signals on restart.
    state
        .last_user_signals
        .retain(|signal| crate::events::UserSignal::parse(signal).is_some());
    if state.last_user_signals.len() > crate::policy::MAX_EVENT_SIGNALS {
        let excess = state.last_user_signals.len() - crate::policy::MAX_EVENT_SIGNALS;
        state.last_user_signals.drain(0..excess);
    }
    let invalid_emotions = state.emotions.iter().any(|(key, value)| {
        !EMOTIONS.contains(&key.as_str())
            || !value.is_finite()
            || !(0.0..=crate::policy::ENERGY_MAX).contains(value)
    });
    let invalid_behaviors = state.behaviors.iter().any(|(key, value)| {
        !BEHAVIORS.contains(&key.as_str())
            || !value.is_finite()
            || !(0.0..=crate::policy::ENERGY_MAX).contains(value)
    });
    let invalid_momentum = state.emotion_momentum.iter().any(|(key, value)| {
        !EMOTIONS.contains(&key.as_str())
            || !value.is_finite()
            || !(-crate::policy::ENERGY_MAX..=crate::policy::ENERGY_MAX).contains(value)
    }) || state.active_emotion.as_ref().is_some_and(|name| {
        !EMOTIONS.contains(&name.as_str()) || !state.emotions.contains_key(name)
    });
    let invalid_recent_events = state.recent_events.len() > crate::policy::MAX_EVENT_HISTORY
        || state.recent_events.iter().any(|event| {
            !event.at.is_finite()
                || event.at < 0.0
                || event.name.chars().count() > crate::policy::MAX_LIBRARY_EVENT_NAME_CHARS
                || event.detail.chars().count() > crate::policy::MAX_LIBRARY_EVENT_DETAIL_CHARS
        });

    if state.schema != 1
        || !state.updated_at.is_finite()
        || state.updated_at < 0.0
        || !state.last_interaction.is_finite()
        || state.last_interaction < 0.0
        || !state.energy.is_finite()
        || !(0.0..=crate::policy::ENERGY_MAX).contains(&state.energy)
        || invalid_emotions
        || invalid_behaviors
        || invalid_recent_events
        || invalid_momentum
    {
        return Err("invalid emotional state payload".to_string());
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_state_restore_normalizes_legacy_signal_history_like_python() {
        let mut payload = serde_json::to_value(EmotionalState::default()).unwrap();
        payload.as_object_mut().unwrap().remove("last_signal");
        // Pre-KR-10 snapshots omit momentum and hysteresis fields.
        payload.as_object_mut().unwrap().remove("emotion_momentum");
        payload.as_object_mut().unwrap().remove("active_emotion");
        payload["last_user_signals"] = serde_json::json!([
            "down",
            "unsupported_old_signal",
            "thanks",
            "praise",
            "stressed",
            "hostile",
            "frustrated",
            "flirt",
            "excited",
            "joke",
            "apology",
            "goodbye",
            "jealous",
            "bored",
            "achievement",
            "hurt",
            "gaming",
            "down"
        ]);
        let restored = decode(&payload.to_string()).unwrap();

        assert_eq!(restored.last_signal, "");
        assert!(restored.emotion_momentum.is_empty());
        assert_eq!(restored.active_emotion, None);
        assert_eq!(
            restored.last_user_signals,
            vec![
                "thanks",
                "praise",
                "stressed",
                "hostile",
                "frustrated",
                "flirt",
                "excited",
                "joke",
                "apology",
                "goodbye",
                "jealous",
                "bored",
                "achievement",
                "hurt",
                "gaming",
                "down"
            ]
        );
    }

    #[test]
    fn restore_clamps_sub_millisecond_future_timestamps_and_rejects_larger_skew() {
        let mut state = EmotionalState {
            updated_at: 100.0005,
            last_interaction: 100.0007,
            recent_events: vec![RecentEvent {
                name: "test".into(),
                at: 100.0009,
                detail: String::new(),
            }],
            ..EmotionalState::default()
        };
        state.validate_at(100.0).unwrap();
        assert_eq!(state.updated_at, 100.0);
        assert_eq!(state.last_interaction, 100.0);
        assert_eq!(state.recent_events[0].at, 100.0);

        let mut invalid = EmotionalState {
            updated_at: 100.01,
            ..EmotionalState::default()
        };
        assert!(invalid.validate_at(100.0).is_err());
    }

    #[test]
    fn decimal_rounding_matches_python_three_digit_cases() {
        let cases = [
            (1.2345, 1.234),
            (1.2355, 1.236),
            (1.2344, 1.234),
            (1.2346, 1.235),
            (15.0005, 15.001),
            (8.0005, 8.001),
        ];
        for (input, expected) in cases {
            assert_eq!(round_three(input), expected, "{input}");
        }
    }

    #[test]
    fn decay_visibility_uses_unrounded_threshold_value() {
        let mut values = BTreeMap::from([("below".to_string(), 0.7999), ("at".to_string(), 0.8)]);
        decay(&mut values, 0.0, 1_320.0, 1.0, &[]);
        assert!(!values.contains_key("below"));
        assert_eq!(values.get("at"), Some(&0.8));
    }

    #[test]
    fn future_snapshot_timestamp_error_identifies_offending_fields() {
        let mut state = EmotionalState {
            updated_at: 11.0,
            last_interaction: 12.0,
            recent_events: vec![RecentEvent {
                name: "test".to_owned(),
                at: 13.0,
                detail: String::new(),
            }],
            ..EmotionalState::default()
        };

        let error = state.validate_at(10.0).unwrap_err();

        assert!(error.contains("now=10.000000"));
        assert!(error.contains("updated_at=11.000000"));
        assert!(error.contains("last_interaction=12.000000"));
        assert!(error.contains("latest_recent_event_at=13.000000"));
        state.updated_at = 10.0;
        assert!(state.validate_at(10.0).is_err());
    }
}
