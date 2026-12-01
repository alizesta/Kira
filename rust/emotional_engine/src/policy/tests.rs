//! Regression coverage for policy defaults and validation.
use super::*;

#[test]
fn default_policy_is_valid_and_matches_compatibility_contract() {
    let policy = EmotionPolicy::default()
        .validate()
        .expect("default policy must validate");
    assert_eq!(policy.version, POLICY_VERSION);
    assert_eq!(policy.emotion_half_life_seconds, 22.0 * 60.0);
    assert_eq!(policy.behavior_half_life_seconds, 55.0 * 60.0);
    assert_eq!(policy.energy_recovery_per_second, 0.0032);
    assert_eq!(policy.model_signal_weight, 0.6);
    assert_eq!(policy.reply_intensity, 35.0);
    assert_eq!(policy.active_emotion_hysteresis, 8.0);
    assert_eq!(policy.max_memory_records, 120);
    assert_eq!(policy.max_self_model_evidence, 128);
    assert_eq!(
        policy.default_initial_emotional_behaviors,
        DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS
    );
    assert_eq!(policy.max_unseen_model_signals_per_turn, 2);
    assert_eq!(policy.reply_emotion_weights, REPLY_EMOTION_WEIGHTS);
    assert_eq!(
        policy.default_emotion_duration_seconds,
        DEFAULT_EMOTION_DURATION_SECONDS
    );
    assert_eq!(
        policy.classifier_keyword_base_score,
        CLASSIFIER_KEYWORD_BASE_SCORE
    );
    assert_eq!(policy.prompt_max_memory_items, PROMPT_MAX_MEMORY_ITEMS);
    assert_eq!(policy.max_evidence_id_chars, MAX_EVIDENCE_ID_CHARS);
}

#[test]
fn policy_rejects_non_finite_negative_and_inconsistent_values() {
    let base = EmotionPolicy::default();
    assert!(EmotionPolicy {
        emotion_half_life_seconds: f64::NAN,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        behavior_half_life_seconds: 0.0,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        energy_recovery_per_second: -0.1,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        model_signal_weight: 1.01,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        reply_intensity: 100.1,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        max_event_history: 0,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        min_decay_rate: 5.0,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        energy_tired_max: 10,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        active_emotion_hysteresis: f64::INFINITY,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        behavior_task_teasing_penalty: f64::NEG_INFINITY,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        emotion_refresh_mix: 1.5,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        classifier_keyword_max_score: 0,
        ..base
    }
    .validate()
    .is_err());
    assert!(EmotionPolicy {
        max_evidence_id_chars: 0,
        ..base
    }
    .validate()
    .is_err());
}
