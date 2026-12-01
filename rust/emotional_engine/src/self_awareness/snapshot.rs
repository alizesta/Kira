//! snapshot operations for the self-awareness runtime facade.
use super::*;

impl SelfAwarenessRuntime {
    /// Capture and restore the complete schema-v5 aggregate, including learning.
    pub fn aggregate_snapshot_json(
        &mut self,
        id: &CharacterId,
        now: f64,
    ) -> Result<String, SelfAwarenessError> {
        self.registry
            .aggregate_snapshot_json(id, now)
            .map_err(SelfAwarenessError::AggregateSnapshot)
    }

    pub fn restore_aggregate_json(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.registry
            .restore_aggregate_json(id, payload, now)
            .map_err(SelfAwarenessError::AggregateSnapshot)
    }

    pub fn snapshot_json(
        &mut self,
        id: &CharacterId,
        now: f64,
    ) -> Result<String, SelfAwarenessError> {
        self.aggregate_snapshot_json(id, now)
    }

    /// Restore one character atomically; a snapshot for an unregistered ID installs a new state.
    pub fn restore_snapshot_json(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.restore_aggregate_json(id, payload, now)
    }
}

#[cfg(test)]
mod model_signal_tests {
    use super::*;
    use crate::events::EventProvenance;

    fn profile(id: &str) -> CharacterProfile {
        CharacterProfile {
            id: CharacterId::new(id).unwrap(),
            display_name: id.to_owned(),
            identity_version: 1,
            baseline_traits: Default::default(),
        }
    }

    #[test]
    fn memory_event_preparation_builds_and_reinforces_records_in_rust() {
        let id = CharacterId::new("kira").unwrap();
        let mut runtime = SelfAwarenessRuntime::new();
        runtime.register(profile("kira"), 0.0).unwrap();

        let first = runtime
            .prepare_memory_event(
                &id,
                "interaction",
                "A meaningful user interaction",
                0.0,
                1.0,
                Some("down"),
            )
            .unwrap()
            .unwrap();
        assert!(matches!(&first, EmotionEventPayload::MemoryCreated { .. }));
        runtime
            .apply_event(&EmotionEvent {
                event_id: "memory-create-1".into(),
                character_id: "kira".into(),
                occurred_at: 1.0,
                confidence: 1.0,
                provenance: EventProvenance::System,
                payload: first,
            })
            .unwrap();

        let second = runtime
            .prepare_memory_event(
                &id,
                "interaction",
                "A meaningful user interaction",
                0.0,
                2_592_000.0,
                Some("down"),
            )
            .unwrap()
            .unwrap();
        match second {
            EmotionEventPayload::MemoryReinforced { impact_delta, .. } => {
                assert_eq!(impact_delta, 4.0);
            }
            _ => panic!("expected a native memory reinforcement event"),
        }
        assert!(runtime
            .prepare_memory_event(&id, "interaction", "   ", 16.0, 2.0, Some("down"),)
            .unwrap()
            .is_none());
    }

    #[test]
    fn baseline_trait_reads_do_not_advance_emotional_runtime_time() {
        let id = CharacterId::new("kira").unwrap();
        let mut runtime = SelfAwarenessRuntime::new();
        runtime.register(profile("kira"), 100.0).unwrap();

        assert!(runtime.baseline_traits(&id).unwrap().is_empty());

        // A baseline read must not move the engine beyond this exact timestamp.
        runtime.advance(&id, 100.0).unwrap();
    }

    #[test]
    fn model_signal_filter_deduplicates_against_current_character_state_and_caps_two() {
        let id = CharacterId::new("kira").unwrap();
        let mut runtime = SelfAwarenessRuntime::new();
        runtime.register(profile("kira"), 0.0).unwrap();
        runtime
            .observe_user_turn(
                &id,
                &UserTurn {
                    signals: vec![UserSignal::Down],
                    model_signals: Vec::new(),
                    model_weight: DEFAULT_MODEL_SIGNAL_WEIGHT,
                },
                1.0,
            )
            .unwrap();

        let result = runtime
            .unseen_model_signals(
                &id,
                &[
                    UserSignal::Down,
                    UserSignal::Stressed,
                    UserSignal::Excited,
                    UserSignal::Apology,
                ],
            )
            .unwrap();
        assert_eq!(result, vec![UserSignal::Stressed]);

        let capped = runtime
            .unseen_model_signals(
                &id,
                &[
                    UserSignal::Stressed,
                    UserSignal::Excited,
                    UserSignal::Apology,
                ],
            )
            .unwrap();
        assert_eq!(capped, vec![UserSignal::Stressed, UserSignal::Excited]);
    }
}
