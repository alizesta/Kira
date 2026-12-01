//! Pure deterministic state transitions; this module has no Python/PyO3 dependency.
//! Domain transitions are grouped by lifecycle, observation and reply/event responsibility.
use super::config::RuntimeConfig;
use super::signal_effects::{signal_effects, SignalEffects, BEHAVIORS, EMOTIONS};
use super::state::{clamp, decay, round_three, EmotionalState, RecentEvent};
use crate::events::{FeedbackCategory, RuntimeEventEffects, UserSignal};
use crate::relationship::RelationshipState;
use std::collections::{BTreeMap, HashSet};

mod lifecycle;
mod observations;
mod replies;

pub(super) use lifecycle::{
    adjust_behavior, advance, bump_behavior, bump_emotion, observe_absence, observe_initiative,
    observe_return, record_event, reset,
};
pub(super) use observations::{
    advance_relationship, observe_relationship_feedback,
    observe_relationship_feedback_with_confidence, observe_relationship_reply,
    observe_relationship_signals, observe_user_message, observe_user_message_with_confidence,
    on_model_signals,
};
pub(super) use replies::{observe_reply, trigger_event};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A Python-loaded fresh state has updated=0 and no materialized behaviors.
    fn python_like_state() -> EmotionalState {
        EmotionalState {
            updated_at: 0.0,
            behaviors: BTreeMap::new(),
            ..EmotionalState::default()
        }
    }

    #[test]
    fn character_decay_rate_scales_emotion_and_behavior_half_lives_in_rust() {
        let mut state = EmotionalState {
            updated_at: 0.0,
            emotions: BTreeMap::from([("happy".to_owned(), 100.0)]),
            behaviors: BTreeMap::from([("playful".to_owned(), 100.0)]),
            ..EmotionalState::default()
        };
        let config = RuntimeConfig {
            decay_rate: 2.0,
            ..RuntimeConfig::default()
        };
        advance(
            &mut state,
            &mut RelationshipState::default(),
            &config,
            1_320.0,
        )
        .unwrap();
        assert_eq!(state.emotions.get("happy"), Some(&25.0));
        assert_eq!(state.behaviors.get("playful"), Some(&57.435));
    }

    #[test]
    fn first_advance_seeds_behavior_baseline_before_user_signal_impulses() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let cases = [
            ("praise", "playful", 23.0),
            ("flirt", "affectionate", 26.0),
            ("thanks", "affectionate", 22.0),
            ("joke", "playful", 35.0),
            ("joke", "teasing", 20.0),
            ("bored", "playful", 31.0),
            ("achievement", "playful", 23.0),
            ("gaming", "playful", 27.0),
        ];

        for (signal, behavior, expected) in cases {
            let mut state = python_like_state();
            observe_user_message(
                &mut state,
                &mut RelationshipState::default(),
                &config,
                vec![signal.to_string()],
                now,
            )
            .unwrap();
            assert_eq!(
                state.behaviors[behavior].round(),
                expected,
                "{signal}/{behavior}"
            );
            assert_eq!(state.behaviors["sarcastic"], 6.0, "{signal}: baseline");
        }
    }

    #[test]
    fn first_advance_seeds_baseline_before_reply_behavior_impulses() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let cases = [
            ("proud", "playful", 21.0),
            ("smug", "teasing", 17.0),
            ("playful", "playful", 25.0),
            ("teasing", "teasing", 18.0),
            ("affectionate", "affectionate", 24.0),
            ("laughing", "playful", 25.0),
        ];

        for (emotion, behavior, expected) in cases {
            let mut state = python_like_state();
            observe_reply(
                &mut state,
                &mut RelationshipState::default(),
                &config,
                vec![emotion.to_string()],
                60.0,
                now,
            )
            .unwrap();
            assert_eq!(
                state.behaviors[behavior].round(),
                expected,
                "{emotion}/{behavior}"
            );
            assert_eq!(state.behaviors["sarcastic"], 6.0, "{emotion}: baseline");
        }
    }

    #[test]
    fn first_advance_seeds_baseline_before_configured_library_event_impulses() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let effects = RuntimeEventEffects {
            runtime_emotions: BTreeMap::from([
                ("laughing".to_string(), 18.0),
                ("playful".to_string(), 14.0),
            ]),
            runtime_behaviors: BTreeMap::from([
                ("playful".to_string(), 14.0),
                ("teasing".to_string(), 8.0),
            ]),
        };
        let mut state = python_like_state();

        trigger_event(
            &mut state,
            &mut RelationshipState::default(),
            &config,
            "game_funny",
            None,
            now,
            &effects,
        )
        .unwrap();

        assert_eq!(state.behaviors["playful"], 29.0);
        assert_eq!(state.behaviors["teasing"], 16.0);
        assert_eq!(state.behaviors["affectionate"], 14.0);
        assert_eq!(state.behaviors["sarcastic"], 6.0);
    }

    #[test]
    fn first_advance_seeds_baseline_for_batch_and_model_signal_paths() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let mut batch = python_like_state();

        observe_user_message(
            &mut batch,
            &mut RelationshipState::default(),
            &config,
            vec![
                "thanks".to_string(),
                "praise".to_string(),
                "thanks".to_string(),
            ],
            now,
        )
        .unwrap();

        assert_eq!(batch.behaviors["affectionate"], 22.0);
        assert_eq!(batch.behaviors["playful"], 23.0);

        let mut model = python_like_state();
        on_model_signals(
            &mut model,
            &mut RelationshipState::default(),
            &config,
            vec!["flirt".to_string()],
            now,
            0.6,
        )
        .unwrap();

        assert_eq!(model.behaviors["affectionate"], 21.2);
        assert_eq!(model.behaviors["playful"], 15.0);
        assert_eq!(model.behaviors["sarcastic"], 6.0);
    }

    #[test]
    fn unknown_user_signal_only_materializes_python_behavior_baseline() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let mut state = python_like_state();

        observe_user_message(
            &mut state,
            &mut RelationshipState::default(),
            &config,
            vec!["not_a_real_signal".to_string()],
            now,
        )
        .unwrap();

        assert_eq!(
            state.behaviors,
            BTreeMap::from([
                ("playful".to_string(), 15.0),
                ("affectionate".to_string(), 14.0),
                ("teasing".to_string(), 8.0),
                ("sarcastic".to_string(), 6.0),
            ])
        );
    }
}
