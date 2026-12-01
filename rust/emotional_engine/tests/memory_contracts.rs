use kira_emotional_engine::{
    CharacterId, CharacterProfile, CharacterState, EmotionEvent, EmotionEventPayload,
    EmotionalMemory, EventApplyOutcome, EventProvenance, FeedbackCategory, MemoryCreateOutcome,
    MemoryError, MemoryKind, MemoryProvenance, UserSignal,
};
use std::collections::BTreeMap;

fn profile(id: &str, name: &str) -> CharacterProfile {
    CharacterProfile {
        id: CharacterId::new(id).unwrap(),
        display_name: name.to_owned(),
        identity_version: 1,
        baseline_traits: BTreeMap::new(),
    }
}

#[test]
fn public_memory_lifecycle_preserves_scope_provenance_and_retention() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let mut restored_kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let mut ren = CharacterState::new(profile("ren", "Ren")).unwrap();

    let memory = EmotionalMemory::new(
        kira_id.clone(),
        "exam-stress-1",
        MemoryKind::Interaction,
        "The user was stressed about an exam",
        16.0,
        1_000,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    assert_eq!(
        memory.provenance,
        MemoryProvenance::UserInteraction {
            signal: Some(UserSignal::Stressed)
        }
    );
    assert_eq!(
        kira.create_emotional_memory(&kira_id, memory.clone(), 1_000)
            .unwrap(),
        MemoryCreateOutcome::Created
    );

    kira.reinforce_emotional_memory(&kira_id, "exam-stress-1", 5.0, 1_001)
        .unwrap();
    let payload = kira.serialize_emotional_memories(&kira_id, 1_001).unwrap();
    let saved: Vec<EmotionalMemory> = serde_json::from_str(&payload).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].impact, 21.0);
    assert_eq!(saved[0].reinforcements, 1);
    assert_eq!(saved[0].reinforced_at, 1_001);
    let recalled = kira
        .recall_emotional_memories(&kira_id, Some("exam"), 1_002, 4)
        .unwrap();
    assert_eq!(recalled.len(), 1);
    assert_eq!(recalled[0].last_recalled_at, 0);
    assert_eq!(recalled[0].recall_count, 0);
    let after_recall = kira.serialize_emotional_memories(&kira_id, 1_002).unwrap();
    assert_eq!(after_recall, payload);
    let after_recall: Vec<EmotionalMemory> = serde_json::from_str(&after_recall).unwrap();
    assert_eq!(after_recall[0].last_recalled_at, 0);
    assert_eq!(after_recall[0].recall_count, 0);

    restored_kira
        .restore_emotional_memories(&kira_id, &payload, 1_002)
        .unwrap();
    assert_eq!(
        restored_kira
            .emotional_memory_count(&kira_id, 1_002)
            .unwrap(),
        1
    );

    assert_eq!(
        kira.reinforce_emotional_memory(&ren_id, "exam-stress-1", 1.0, 1_002),
        Err(MemoryError::ScopeMismatch)
    );
    assert_eq!(
        kira.recall_emotional_memories(&ren_id, None, 1_002, 4),
        Err(MemoryError::ScopeMismatch)
    );
    assert_eq!(
        kira.prune_expired_memories(&ren_id, 1_002),
        Err(MemoryError::ScopeMismatch)
    );
    assert_eq!(
        kira.serialize_emotional_memories(&ren_id, 1_002),
        Err(MemoryError::ScopeMismatch)
    );
    assert_eq!(
        ren.create_emotional_memory(&ren_id, memory, 1_002),
        Err(MemoryError::ScopeMismatch)
    );
    assert_eq!(
        ren.restore_emotional_memories(&ren_id, &payload, 1_002),
        Err(MemoryError::ScopeMismatch)
    );
    assert_eq!(ren.emotional_memory_count(&ren_id, 1_002).unwrap(), 0);

    let expiry = 1_001 + 45 * 86_400 + 1;
    assert_eq!(kira.prune_expired_memories(&kira_id, expiry).unwrap(), 1);
    assert_eq!(kira.emotional_memory_count(&kira_id, expiry).unwrap(), 0);
}

#[test]
fn public_snapshots_preserve_expired_memories_until_explicit_prune() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut original = CharacterState::new(profile("kira", "Kira")).unwrap();
    let created_at = 1_000_i64;
    let expires_at = created_at + 45 * 86_400 + 1;
    let memory = EmotionalMemory::new(
        kira_id.clone(),
        "expired-but-retained",
        MemoryKind::Interaction,
        "an old but still persisted interaction",
        100.0,
        created_at,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    original
        .create_emotional_memory(&kira_id, memory, created_at)
        .unwrap();

    let snapshot = original.snapshot_json(&kira_id, expires_at as f64).unwrap();
    let mut restored = CharacterState::new(profile("kira", "Kira")).unwrap();
    restored
        .restore_snapshot_json(&kira_id, &snapshot, (expires_at + 1) as f64)
        .unwrap();

    assert_eq!(
        restored
            .emotional_memory_count(&kira_id, expires_at + 1)
            .unwrap(),
        1
    );
    assert!(restored
        .recall_emotional_memories(&kira_id, None, expires_at + 1, 4)
        .unwrap()
        .is_empty());
    assert!(restored
        .serialize_emotional_memories(&kira_id, expires_at + 1)
        .unwrap()
        .contains("expired-but-retained"));
    assert_eq!(
        restored
            .prune_expired_memories(&kira_id, expires_at + 1)
            .unwrap(),
        1
    );
    assert_eq!(
        restored
            .emotional_memory_count(&kira_id, expires_at + 1)
            .unwrap(),
        0
    );
}

#[test]
fn public_memory_recall_matches_python_synonym_trigrams_and_digit_normalization() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    for (id, text) in [
        ("worry", "نگرانی"),
        ("arabic-digits", "١٢٣"),
        ("persian-digits", "۱۲۳"),
    ] {
        let memory = EmotionalMemory::new(
            kira_id.clone(),
            id,
            MemoryKind::Interaction,
            text,
            20.0,
            1_000,
            Some(UserSignal::Stressed),
        )
        .unwrap();
        kira.create_emotional_memory(&kira_id, memory, 1_000)
            .unwrap();
    }

    let synonym_recall = kira
        .recall_emotional_memories(&kira_id, Some("اضطرابم"), 1_001, 4)
        .unwrap();
    assert_eq!(synonym_recall.len(), 1);
    assert_eq!(synonym_recall[0].id, "worry");

    let digit_recall = kira
        .recall_emotional_memories(&kira_id, Some("123"), 1_001, 4)
        .unwrap();
    assert_eq!(digit_recall.len(), 1);
    assert_eq!(digit_recall[0].id, "persian-digits");
}

#[test]
fn restored_duplicate_experiences_reinforce_the_latest_matching_record() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let first = EmotionalMemory::new(
        kira_id.clone(),
        "first-copy",
        MemoryKind::Interaction,
        "the same remembered experience",
        10.0,
        1_000,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    let latest = EmotionalMemory::new(
        kira_id.clone(),
        "latest-copy",
        MemoryKind::Interaction,
        "the same remembered experience",
        20.0,
        1_001,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    let payload = serde_json::to_string(&vec![first, latest]).unwrap();
    kira.restore_emotional_memories(&kira_id, &payload, 1_001)
        .unwrap();

    let duplicate = EmotionalMemory::new(
        kira_id.clone(),
        "new-observation",
        MemoryKind::Interaction,
        "the same remembered experience",
        5.0,
        1_002,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    assert_eq!(
        kira.create_emotional_memory(&kira_id, duplicate, 1_002)
            .unwrap(),
        MemoryCreateOutcome::Reinforced
    );

    let saved: Vec<EmotionalMemory> =
        serde_json::from_str(&kira.serialize_emotional_memories(&kira_id, 1_002).unwrap()).unwrap();
    assert_eq!(saved.len(), 2);
    let first = saved.iter().find(|item| item.id == "first-copy").unwrap();
    let latest = saved.iter().find(|item| item.id == "latest-copy").unwrap();
    assert_eq!(first.impact, 10.0);
    assert_eq!(first.reinforcements, 0);
    assert_eq!(latest.impact, 24.0);
    assert_eq!(latest.reinforcements, 1);
    assert_eq!(latest.reinforced_at, 1_002);
}

#[test]
fn restored_duplicate_selection_preserves_python_list_order_not_timestamp_order() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let later_timestamp_first = EmotionalMemory::new(
        kira_id.clone(),
        "timestamp-newer",
        MemoryKind::Interaction,
        "same legacy experience",
        10.0,
        1_500,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    let last_in_python_list = EmotionalMemory::new(
        kira_id.clone(),
        "last-in-list",
        MemoryKind::Interaction,
        "same legacy experience",
        20.0,
        1_100,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    let payload = serde_json::to_string(&vec![later_timestamp_first, last_in_python_list]).unwrap();
    kira.restore_emotional_memories(&kira_id, &payload, 2_000)
        .unwrap();

    let duplicate = EmotionalMemory::new(
        kira_id.clone(),
        "new-observation",
        MemoryKind::Interaction,
        "same legacy experience",
        5.0,
        2_001,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    assert_eq!(
        kira.create_emotional_memory(&kira_id, duplicate, 2_001)
            .unwrap(),
        MemoryCreateOutcome::Reinforced
    );

    let saved: Vec<EmotionalMemory> =
        serde_json::from_str(&kira.serialize_emotional_memories(&kira_id, 2_001).unwrap()).unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].id, "timestamp-newer");
    assert_eq!(saved[0].impact, 10.0);
    assert_eq!(saved[1].id, "last-in-list");
    assert_eq!(saved[1].impact, 24.0);
    assert_eq!(saved[1].reinforcements, 1);
}

#[test]
fn canonical_memory_events_are_atomic_scoped_and_idempotent() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let memory = EmotionalMemory::new(
        kira_id.clone(),
        "memory-event-1",
        MemoryKind::Interaction,
        "The user was anxious about an exam",
        16.0,
        100,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    let event = EmotionEvent {
        event_id: "memory-create-1".into(),
        character_id: "kira".into(),
        occurred_at: 100.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::MemoryCreated { memory },
    };

    assert_eq!(
        kira.apply_event(&kira_id, event.clone()).unwrap(),
        EventApplyOutcome::Applied
    );
    assert_eq!(kira.emotional_memory_count(&kira_id, 100).unwrap(), 1);

    let mut retry = event.clone();
    retry.occurred_at = 100.0;
    assert_eq!(
        kira.apply_event(&kira_id, retry).unwrap(),
        EventApplyOutcome::Duplicate
    );
    assert_eq!(kira.emotional_memory_count(&kira_id, 100).unwrap(), 1);

    let reinforce = EmotionEvent {
        event_id: "memory-reinforce-1".into(),
        character_id: "kira".into(),
        occurred_at: 110.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::MemoryReinforced {
            memory_id: "memory-event-1".into(),
            impact_delta: 4.0,
        },
    };
    assert_eq!(
        kira.apply_event(&kira_id, reinforce).unwrap(),
        EventApplyOutcome::Applied
    );
    let saved: Vec<EmotionalMemory> =
        serde_json::from_str(&kira.serialize_emotional_memories(&kira_id, 110).unwrap()).unwrap();
    assert_eq!(saved[0].impact, 20.0);
    assert_eq!(saved[0].reinforcements, 1);

    let foreign = EmotionEvent {
        event_id: "memory-foreign".into(),
        character_id: "ren".into(),
        occurred_at: 111.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::MemoryCreated {
            memory: EmotionalMemory::new(
                ren_id,
                "ren-memory",
                MemoryKind::Interaction,
                "private to Ren",
                10.0,
                111,
                None,
            )
            .unwrap(),
        },
    };
    let before = kira.serialize_emotional_memories(&kira_id, 110).unwrap();
    assert!(kira.apply_event(&kira_id, foreign).is_err());
    assert_eq!(
        kira.serialize_emotional_memories(&kira_id, 110).unwrap(),
        before
    );
}

#[test]
fn explicit_memory_prune_uses_a_scoped_idempotent_event() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let memory = EmotionalMemory::new(
        kira_id.clone(),
        "expired-memory",
        MemoryKind::Interaction,
        "an expired emotional memory",
        20.0,
        1_000,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    kira.create_emotional_memory(&kira_id, memory, 1_000)
        .unwrap();
    let prune_at = 1_000 + kira_emotional_engine::memory::INTERACTION_TTL_SECONDS + 1;
    let event = EmotionEvent {
        event_id: "prune-expired-memories".into(),
        character_id: "kira".into(),
        occurred_at: prune_at as f64,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::MemoriesPruned,
    };
    assert_eq!(
        kira.apply_event(&kira_id, event.clone()).unwrap(),
        EventApplyOutcome::Applied
    );
    assert_eq!(kira.emotional_memory_count(&kira_id, prune_at).unwrap(), 0);
    assert_eq!(
        kira.apply_event(&kira_id, event).unwrap(),
        EventApplyOutcome::Duplicate
    );
}

#[test]
fn reset_event_clears_character_learning_alongside_relationship_and_memory() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let feedback = EmotionEvent {
        event_id: "feedback-before-reset".into(),
        character_id: "kira".into(),
        occurred_at: 100.0,
        confidence: 1.0,
        provenance: EventProvenance::Classifier,
        payload: EmotionEventPayload::Feedback {
            category: FeedbackCategory::LikedSupport,
            evidence_confidence: 1.0,
        },
    };
    kira.apply_event(&kira_id, feedback).unwrap();
    assert!(kira
        .learning(&kira_id)
        .unwrap()
        .evidence(FeedbackCategory::LikedSupport)
        .is_some());

    let reset = EmotionEvent {
        event_id: "reset-clears-learning".into(),
        character_id: "kira".into(),
        occurred_at: 110.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::Reset,
    };
    kira.apply_event(&kira_id, reset).unwrap();
    assert!(kira
        .learning(&kira_id)
        .unwrap()
        .evidence(FeedbackCategory::LikedSupport)
        .is_none());
    assert_eq!(kira.emotional_memory_count(&kira_id, 110).unwrap(), 0);
}

#[test]
fn reset_event_clears_only_the_owning_characters_emotional_memories() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let mut ren = CharacterState::new(profile("ren", "Ren")).unwrap();

    for (state, id, memory_id) in [
        (&mut kira, &kira_id, "kira-memory"),
        (&mut ren, &ren_id, "ren-memory"),
    ] {
        let memory = EmotionalMemory::new(
            id.clone(),
            memory_id,
            MemoryKind::Interaction,
            "private memory",
            12.0,
            100,
            None,
        )
        .unwrap();
        state.create_emotional_memory(id, memory, 100).unwrap();
    }

    let reset = EmotionEvent {
        event_id: "kira-reset".into(),
        character_id: "kira".into(),
        occurred_at: 110.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::Reset,
    };
    kira.apply_event(&kira_id, reset).unwrap();
    assert_eq!(kira.emotional_memory_count(&kira_id, 110).unwrap(), 0);
    assert_eq!(ren.emotional_memory_count(&ren_id, 110).unwrap(), 1);
}

#[test]
fn python_memory_recall_scoring_and_both_retention_boundaries_match() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let fourteen_days = 14 * 86_400_i64;
    let now = 2_000_000_i64;

    let recent_signal = EmotionalMemory::new(
        kira_id.clone(),
        "recent-stress",
        MemoryKind::Interaction,
        "exam stress before the interview",
        50.0,
        now,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    let older_high_impact = EmotionalMemory::new(
        kira_id.clone(),
        "older-exam",
        MemoryKind::Interaction,
        "exam revision plan",
        90.0,
        now - fourteen_days,
        None,
    )
    .unwrap();
    let unrelated = EmotionalMemory::new(
        kira_id.clone(),
        "unrelated",
        MemoryKind::Interaction,
        "weekend cooking plans",
        100.0,
        now,
        Some(UserSignal::Excited),
    )
    .unwrap();

    for memory in [recent_signal, older_high_impact, unrelated] {
        kira.create_emotional_memory(&kira_id, memory, now).unwrap();
    }

    let recalled = kira
        .recall_emotional_memories(&kira_id, Some("exam"), now, 4)
        .unwrap();
    assert_eq!(
        recalled
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        vec!["recent-stress", "older-exam"],
        "Python score includes impact, 14-day recency decay, signal bonus and token overlap"
    );
    assert!(kira
        .recall_emotional_memories(&kira_id, Some(""), now, 4)
        .unwrap()
        .is_empty());

    let interaction_expiry = now + 45 * 86_400;
    let interaction = EmotionalMemory::new(
        kira_id.clone(),
        "interaction-expiry",
        MemoryKind::Interaction,
        "interaction at the retention boundary",
        30.0,
        interaction_expiry,
        Some(UserSignal::Down),
    )
    .unwrap();
    let emotion_expiry = now + 90 * 86_400;
    let character_emotion = EmotionalMemory::new(
        kira_id.clone(),
        "emotion-expiry",
        MemoryKind::CharacterEmotion,
        "character emotion at the retention boundary",
        30.0,
        emotion_expiry,
        None,
    )
    .unwrap();
    kira.create_emotional_memory(&kira_id, interaction, interaction_expiry)
        .unwrap();
    kira.create_emotional_memory(&kira_id, character_emotion, emotion_expiry)
        .unwrap();

    assert!(kira
        .recall_emotional_memories(
            &kira_id,
            Some("boundary"),
            interaction_expiry + 45 * 86_400,
            8
        )
        .unwrap()
        .iter()
        .any(|item| item.id == "interaction-expiry"));
    assert!(!kira
        .recall_emotional_memories(
            &kira_id,
            Some("boundary"),
            interaction_expiry + 45 * 86_400 + 1,
            8
        )
        .unwrap()
        .iter()
        .any(|item| item.id == "interaction-expiry"));
    assert!(kira
        .recall_emotional_memories(&kira_id, Some("boundary"), emotion_expiry + 90 * 86_400, 8)
        .unwrap()
        .iter()
        .any(|item| item.id == "emotion-expiry"));
    assert!(!kira
        .recall_emotional_memories(
            &kira_id,
            Some("boundary"),
            emotion_expiry + 90 * 86_400 + 1,
            8
        )
        .unwrap()
        .iter()
        .any(|item| item.id == "emotion-expiry"));
}
