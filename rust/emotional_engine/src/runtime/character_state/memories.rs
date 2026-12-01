//! memories operations for the character-scoped aggregate.
use super::*;

impl CharacterState {

    pub fn create_emotional_memory(
        &mut self,
        character_id: &CharacterId,
        memory: EmotionalMemory,
        now: i64,
    ) -> Result<MemoryCreateOutcome, MemoryError> {
        self.emotional_memories.create(character_id, memory, now)
    }


    pub fn reinforce_emotional_memory(
        &mut self,
        character_id: &CharacterId,
        memory_id: &str,
        impact_delta: f64,
        now: i64,
    ) -> Result<(), MemoryError> {
        self.emotional_memories
            .reinforce(character_id, memory_id, impact_delta, now)
    }


    pub fn recall_emotional_memories(
        &self,
        character_id: &CharacterId,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> Result<Vec<EmotionalMemory>, MemoryError> {
        self.emotional_memories
            .recall(character_id, query, now, limit)
    }


    pub fn prune_expired_memories(
        &mut self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<usize, MemoryError> {
        self.emotional_memories.prune_expired(character_id, now)
    }


    pub fn emotional_memory_count(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<usize, MemoryError> {
        self.emotional_memories.count(character_id, now)
    }


    pub fn all_emotional_memories(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<Vec<EmotionalMemory>, MemoryError> {
        self.emotional_memories.all(character_id, now)
    }


    pub fn serialize_emotional_memories(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<String, MemoryError> {
        self.emotional_memories.to_json(character_id, now)
    }


    pub fn restore_emotional_memories(
        &mut self,
        character_id: &CharacterId,
        payload: &str,
        now: i64,
    ) -> Result<(), MemoryError> {
        self.emotional_memories
            .restore_json(character_id, payload, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryKind;
    use std::collections::BTreeMap;

    fn profile(id: &str, name: &str) -> CharacterProfile {
        CharacterProfile {
            id: CharacterId::new(id).unwrap(),
            display_name: name.into(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        }
    }

    #[test]
    fn character_state_is_never_shared_by_registry() {
        let mut registry = CharacterRegistry::default();
        registry
            .insert(CharacterState::new(profile("kira", "Kira")).unwrap())
            .unwrap();
        registry
            .insert(CharacterState::new(profile("ren", "Ren")).unwrap())
            .unwrap();
        registry
            .get_mut(&CharacterId::new("kira").unwrap())
            .unwrap()
            .self_model
            .uncertainty_count = 7;
        assert_eq!(
            registry
                .get(&CharacterId::new("ren").unwrap())
                .unwrap()
                .self_model
                .uncertainty_count,
            0
        );
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn emotional_engines_are_isolated_per_character() {
        let mut registry = CharacterRegistry::default();
        registry
            .insert(CharacterState::new(profile("kira", "Kira")).unwrap())
            .unwrap();
        registry
            .insert(CharacterState::new(profile("mika", "Mika")).unwrap())
            .unwrap();
        let kira_id = CharacterId::new("kira").unwrap();
        let mika_id = CharacterId::new("mika").unwrap();
        registry
            .get_mut(&kira_id)
            .unwrap()
            .observe_typed_user_message(&kira_id, &[UserSignal::Praise], 100.0)
            .unwrap();
        registry
            .get_mut(&kira_id)
            .unwrap()
            .observe_relationship_signals(&kira_id, vec!["thanks".into()], true)
            .unwrap();

        let mika = registry.get(&mika_id).unwrap();
        let mika_json = mika.emotional_state_json(&mika_id).unwrap();
        assert!(mika_json.contains("\"emotions\":{}"));
        assert!(mika_json.contains("\"closeness\":28.0"));
        assert!(mika_json.contains("\"familiarity\":12.0"));
    }

    #[test]
    fn emotional_memory_operations_are_character_scoped() {
        let kira_id = CharacterId::new("kira").unwrap();
        let ren_id = CharacterId::new("ren").unwrap();
        let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
        let mut ren = CharacterState::new(profile("ren", "Ren")).unwrap();
        let item = EmotionalMemory::new(
            kira_id.clone(),
            "kira-memory-1",
            MemoryKind::Interaction,
            "The user shared exam stress",
            16.0,
            100,
            None,
        )
        .unwrap();

        assert_eq!(
            kira.create_emotional_memory(&kira_id, item.clone(), 100)
                .unwrap(),
            MemoryCreateOutcome::Created
        );
        assert_eq!(kira.emotional_memory_count(&kira_id, 100).unwrap(), 1);
        assert_eq!(
            kira.recall_emotional_memories(&kira_id, None, 100, 4)
                .unwrap()
                .len(),
            1
        );

        assert_eq!(
            kira.emotional_memory_count(&ren_id, 100),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(
            ren.create_emotional_memory(&ren_id, item, 100),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(ren.emotional_memory_count(&ren_id, 100).unwrap(), 0);

        let kira_json = kira.serialize_emotional_memories(&kira_id, 100).unwrap();
        assert_eq!(
            ren.restore_emotional_memories(&ren_id, &kira_json, 100),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(ren.emotional_memory_count(&ren_id, 100).unwrap(), 0);
    }

    #[test]
    fn reset_clears_every_private_domain_for_only_the_target_character() {
        let kira_id = CharacterId::new("kira").unwrap();
        let ren_id = CharacterId::new("ren").unwrap();
        let mut registry = CharacterRegistry::default();
        registry
            .insert(CharacterState::new(profile("kira", "Kira")).unwrap())
            .unwrap();
        registry
            .insert(CharacterState::new(profile("ren", "Ren")).unwrap())
            .unwrap();

        let kira_memory = EmotionalMemory::new(
            kira_id.clone(),
            "kira-reset-memory",
            MemoryKind::Interaction,
            "Kira private memory",
            12.0,
            100,
            None,
        )
        .unwrap();
        let ren_memory = EmotionalMemory::new(
            ren_id.clone(),
            "ren-preserved-memory",
            MemoryKind::Interaction,
            "Ren private memory",
            14.0,
            100,
            None,
        )
        .unwrap();

        let kira = registry.get_mut(&kira_id).unwrap();
        kira.record_uncertainty(&kira_id).unwrap();
        kira.observe_feedback_and_learn(
            &kira_id,
            crate::events::FeedbackCategory::LikedSupport,
            100.0,
        )
        .unwrap();
        kira.create_emotional_memory(&kira_id, kira_memory, 100).unwrap();
        kira.observe_typed_user_message(
            &kira_id, &[UserSignal::Praise], 100.0,
        ).unwrap();

        let ren = registry.get_mut(&ren_id).unwrap();
        for _ in 0..3 {
            ren.record_uncertainty(&ren_id).unwrap();
        }
        ren.create_emotional_memory(&ren_id, ren_memory, 100).unwrap();
        ren.observe_feedback_and_learn(
            &ren_id,
            crate::events::FeedbackCategory::LikedSupport,
            100.0,
        )
        .unwrap();
        ren.observe_relationship_signals(
            &ren_id, vec!["thanks".into()], true,
        ).unwrap();

        let reset = EmotionEvent {
            event_id: "kira-reset-only".into(),
            character_id: "kira".into(),
            occurred_at: 101.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::System,
            payload: EmotionEventPayload::Reset,
        };
        registry
            .get_mut(&kira_id)
            .unwrap()
            .apply_event(&kira_id, reset)
            .unwrap();

        let kira_after = registry.get(&kira_id).unwrap();
        assert_eq!(kira_after.self_model(&kira_id).unwrap().uncertainty_count, 0);
        assert_eq!(kira_after.emotional_memory_count(&kira_id, 101).unwrap(), 0);
        assert!(kira_after
            .learning(&kira_id)
            .unwrap()
            .evidence(crate::events::FeedbackCategory::LikedSupport)
            .is_none());
        assert_eq!(kira_after.profile().display_name, "Kira");

        let ren_after = registry.get(&ren_id).unwrap();
        assert_eq!(ren_after.self_model(&ren_id).unwrap().uncertainty_count, 3);
        assert_eq!(ren_after.emotional_memory_count(&ren_id, 101).unwrap(), 1);
        assert!(ren_after
            .learning(&ren_id)
            .unwrap()
            .evidence(crate::events::FeedbackCategory::LikedSupport)
            .is_some());
        assert_eq!(ren_after.profile().display_name, "Ren");
        let ren_emotions: serde_json::Value = serde_json::from_str(
            &ren_after.emotional_state_json(&ren_id).unwrap(),
        )
        .unwrap();
        assert!(
            ren_emotions["relationship"]["closeness"]
                .as_f64()
                .unwrap_or_default() > 28.0
        );
    }

    #[test]
    fn canonical_events_are_scoped_idempotent_and_rejected_atomically() {
        let id = CharacterId::new("kira").unwrap();
        let mut state = CharacterState::new(profile("kira", "Kira")).unwrap();
        let event = EmotionEvent {
            event_id: "user-message-1".into(),
            character_id: "kira".into(),
            occurred_at: 100.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: vec![crate::events::UserSignal::Praise],
            },
        };
        assert_eq!(
            state.apply_event(&id, event.clone()).unwrap(),
            EventApplyOutcome::Applied
        );
        let after_first = state.emotional_state_json(&id).unwrap();
        assert_eq!(
            state.apply_event(&id, event).unwrap(),
            EventApplyOutcome::Duplicate
        );
        assert_eq!(
            state.emotional_state_json(&id).unwrap(),
            after_first
        );

        let stale = EmotionEvent {
            event_id: "stale-event".into(),
            character_id: "kira".into(),
            occurred_at: 99.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: vec![crate::events::UserSignal::Flirt],
            },
        };
        assert!(state.apply_event(&id, stale).is_err());
        assert_eq!(
            state.emotional_state_json(&id).unwrap(),
            after_first
        );

        let foreign = EmotionEvent {
            event_id: "foreign-event".into(),
            character_id: "ren".into(),
            occurred_at: 101.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: vec![crate::events::UserSignal::Praise],
            },
        };
        assert!(state.apply_event(&id, foreign).is_err());
        assert_eq!(
            state.emotional_state_json(&id).unwrap(),
            after_first
        );
    }

    #[test]
    fn aggregate_owned_event_ledger_survives_schema_v3_snapshot_restore() {
        let id = CharacterId::new("kira").unwrap();
        let mut state = CharacterState::new(profile("kira", "Kira")).unwrap();
        let event = EmotionEvent {
            event_id: "persisted-event-1".into(),
            character_id: "kira".into(),
            occurred_at: 100.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: vec![crate::events::UserSignal::Praise],
            },
        };

        assert_eq!(
            state.apply_event(&id, event.clone()).unwrap(),
            EventApplyOutcome::Applied
        );
        let payload = state.snapshot_json(&id, 100.0).unwrap();
        assert!(payload.contains("\"processed_event_ids\":[\"persisted-event-1\"]"));

        let snapshot = CharacterSnapshot::from_json(&payload, &id, 100.0).unwrap();
        let mut restored = CharacterState::from_snapshot(&id, snapshot, 100.0).unwrap();
        assert_eq!(
            restored.apply_event(&id, event).unwrap(),
            EventApplyOutcome::Duplicate
        );
    }
}
