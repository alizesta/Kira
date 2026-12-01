//! Character-owned emotional memories. Shared evidence memory remains outside this crate.
use crate::events::UserSignal;
use crate::identity::CharacterId;
use crate::policy::{
    CHARACTER_EMOTION_MEMORY_TTL_SECONDS, INTERACTION_MEMORY_TTL_SECONDS, MAX_MEMORY_RECORDS,
};
use serde::{Deserialize, Serialize};
use std::fmt;

mod recall;
mod store;
pub use store::EmotionalMemoryStore;

pub const MAX_MEMORIES: usize = MAX_MEMORY_RECORDS;
pub const INTERACTION_TTL_SECONDS: i64 = INTERACTION_MEMORY_TTL_SECONDS;
pub const CHARACTER_EMOTION_TTL_SECONDS: i64 = CHARACTER_EMOTION_MEMORY_TTL_SECONDS;

/// Select durable user-interaction memories from already classified Rust signals.
pub fn interaction_memory_candidates(signals: &[UserSignal]) -> Vec<(&'static str, f64)> {
    let mut seen = Vec::new();
    let mut candidates = Vec::new();
    for signal in signals {
        if seen.contains(signal) {
            continue;
        }
        seen.push(*signal);
        let impact = match signal {
            UserSignal::Down | UserSignal::Stressed => {
                crate::policy::MEMORY_CANDIDATE_DOWN_STRESSED_IMPACT
            }
            UserSignal::Excited | UserSignal::Apology | UserSignal::Goodbye => {
                crate::policy::MEMORY_CANDIDATE_EXCITED_APOLOGY_GOODBYE_IMPACT
            }
            _ => continue,
        };
        candidates.push((signal.as_str(), impact));
    }
    candidates
}

/// Decide whether a completed character reply is important enough for emotional memory.
pub fn should_store_reply_memory(emotions: &[String], intensity: f64) -> bool {
    intensity.is_finite()
        && intensity >= crate::policy::REPLY_MEMORY_MIN_INTENSITY
        && emotions.iter().any(|emotion| {
            matches!(
                emotion.as_str(),
                "sad" | "angry" | "fearful" | "disappointed"
            )
        })
}

/// Return the Rust-owned impact for a qualifying reply memory, if the text is retainable.
pub fn reply_memory_impact(emotions: &[String], intensity: f64, text: &str) -> Option<f64> {
    if text.trim().is_empty() || !should_store_reply_memory(emotions, intensity) {
        return None;
    }
    Some(intensity * crate::policy::REPLY_MEMORY_IMPACT_FACTOR)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    Interaction,
    #[serde(rename = "kira_emotion")]
    CharacterEmotion,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemorySpeaker {
    User,
    #[serde(rename = "assistant")]
    Character,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryProvenance {
    UserInteraction { signal: Option<UserSignal> },
    CharacterReply,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EmotionalMemory {
    pub character_id: CharacterId,
    pub id: String,
    pub kind: MemoryKind,
    pub provenance: MemoryProvenance,
    pub text: String,
    pub created_at: i64,
    pub reinforced_at: i64,
    pub last_recalled_at: i64,
    pub recall_count: u32,
    pub reinforcements: u32,
    pub speaker: MemorySpeaker,
    pub impact: f64,
}

impl EmotionalMemory {
    pub fn new(
        character_id: CharacterId,
        id: impl Into<String>,
        kind: MemoryKind,
        text: impl Into<String>,
        impact: f64,
        created_at: i64,
        signal: Option<UserSignal>,
    ) -> Result<Self, MemoryError> {
        if created_at < 0 {
            return Err(MemoryError::InvalidTimestamp);
        }
        if !impact.is_finite() || !(0.0..=crate::policy::MAX_RUNTIME_EVENT_EFFECT).contains(&impact)
        {
            return Err(MemoryError::InvalidImpact);
        }
        if kind == MemoryKind::CharacterEmotion && signal.is_some() {
            return Err(MemoryError::InvalidRecord);
        }
        let text: String = text.into();
        let memory = Self {
            character_id,
            id: id.into(),
            kind,
            provenance: match kind {
                MemoryKind::Interaction => MemoryProvenance::UserInteraction { signal },
                MemoryKind::CharacterEmotion => MemoryProvenance::CharacterReply,
            },
            text: text
                .trim()
                .chars()
                .take(crate::policy::MEMORY_TEXT_MAX_CHARS)
                .collect(),
            created_at,
            reinforced_at: created_at,
            last_recalled_at: 0,
            recall_count: 0,
            reinforcements: 0,
            speaker: match kind {
                MemoryKind::Interaction => MemorySpeaker::User,
                MemoryKind::CharacterEmotion => MemorySpeaker::Character,
            },
            impact,
        };
        if !memory.validate() {
            return Err(MemoryError::InvalidRecord);
        }
        Ok(memory)
    }

    pub fn signal(&self) -> Option<UserSignal> {
        match self.provenance {
            MemoryProvenance::UserInteraction { signal } => signal,
            MemoryProvenance::CharacterReply => None,
        }
    }

    pub fn validate(&self) -> bool {
        !self.id.trim().is_empty()
            && self.id.len() <= crate::policy::MAX_MEMORY_ID_CHARS
            && !self.text.trim().is_empty()
            && self.text.chars().count() <= crate::policy::MEMORY_TEXT_MAX_CHARS
            && self.created_at >= 0
            && self.reinforced_at >= self.created_at
            && self.last_recalled_at >= 0
            && self.impact.is_finite()
            && (0.0..=crate::policy::ENERGY_MAX).contains(&self.impact)
            && matches!(
                (self.kind, self.speaker, self.provenance),
                (
                    MemoryKind::Interaction,
                    MemorySpeaker::User,
                    MemoryProvenance::UserInteraction { .. }
                ) | (
                    MemoryKind::CharacterEmotion,
                    MemorySpeaker::Character,
                    MemoryProvenance::CharacterReply
                )
            )
    }

    pub fn expired_at(&self, now: i64) -> bool {
        let ttl = match self.kind {
            MemoryKind::Interaction => INTERACTION_TTL_SECONDS,
            MemoryKind::CharacterEmotion => CHARACTER_EMOTION_TTL_SECONDS,
        };
        now.saturating_sub(self.reinforced_at) > ttl
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemoryCreateOutcome {
    Created,
    Reinforced,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MemoryError {
    ScopeMismatch,
    InvalidRecord,
    InvalidTimestamp,
    InvalidImpact,
    DuplicateId,
    NotFound,
    Serialization(String),
}

impl fmt::Display for MemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ScopeMismatch => f.write_str("character memory scope mismatch"),
            Self::InvalidRecord => f.write_str("invalid emotional memory record"),
            Self::InvalidTimestamp => {
                f.write_str("memory timestamp must be non-negative and not in the future")
            }
            Self::InvalidImpact => {
                f.write_str("memory impact delta must be finite and non-negative")
            }
            Self::DuplicateId => f.write_str("memory id already exists for this character"),
            Self::NotFound => f.write_str("memory not found in this character scope"),
            Self::Serialization(message) => write!(f, "memory serialization failed: {message}"),
        }
    }
}
impl std::error::Error for MemoryError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interaction_memory_policy_selects_only_high_signal_unique_signals() {
        let candidates = interaction_memory_candidates(&[
            UserSignal::Down,
            UserSignal::Stressed,
            UserSignal::Down,
            UserSignal::Excited,
            UserSignal::Hostile,
        ]);
        assert_eq!(
            candidates,
            vec![("down", 16.0), ("stressed", 16.0), ("excited", 9.0)]
        );
    }

    #[test]
    fn reply_memory_policy_requires_serious_emotion_and_minimum_intensity() {
        let emotions = vec!["happy".to_owned(), "sad".to_owned()];
        assert!(!should_store_reply_memory(&emotions, 49.9));
        assert!(should_store_reply_memory(&emotions, 50.0));
        assert!(!should_store_reply_memory(&["happy".to_owned()], 90.0));
        assert!(!should_store_reply_memory(&emotions, f64::NAN));
        assert_eq!(
            reply_memory_impact(&emotions, 50.0, "a meaningful reply"),
            Some(12.5)
        );
        assert_eq!(reply_memory_impact(&emotions, 50.0, "  "), None);
        assert_eq!(
            reply_memory_impact(&emotions, 49.9, "a meaningful reply"),
            None
        );
    }

    fn id(value: &str) -> CharacterId {
        CharacterId::new(value).unwrap()
    }

    fn memory(
        owner: &CharacterId,
        key: &str,
        kind: MemoryKind,
        text: &str,
        impact: f64,
        created: i64,
        signal: Option<UserSignal>,
    ) -> EmotionalMemory {
        EmotionalMemory::new(owner.clone(), key, kind, text, impact, created, signal).unwrap()
    }

    #[test]
    fn memory_validation_binds_kind_speaker_and_character() {
        let owner = id("kira");
        let valid = memory(
            &owner,
            "m-1",
            MemoryKind::Interaction,
            "The user was stressed before an exam",
            16.0,
            10,
            Some(UserSignal::Stressed),
        );
        assert!(valid.validate());

        let mut invalid = valid.clone();
        invalid.speaker = MemorySpeaker::Character;
        assert!(!invalid.validate());
        let mut invalid_provenance = valid;
        invalid_provenance.provenance = MemoryProvenance::CharacterReply;
        assert!(!invalid_provenance.validate());
        assert!(
            EmotionalMemory::new(owner, "m-2", MemoryKind::Interaction, "   ", 10.0, 10, None,)
                .is_err()
        );
    }

    #[test]
    fn duplicate_experiences_reinforce_instead_of_filling_capacity() {
        let owner = id("kira");
        let mut store = EmotionalMemoryStore::new(owner.clone());
        let first = memory(
            &owner,
            "m-1",
            MemoryKind::Interaction,
            "exam stress",
            16.0,
            10,
            Some(UserSignal::Stressed),
        );
        assert_eq!(
            store.create(&owner, first, 10).unwrap(),
            MemoryCreateOutcome::Created
        );
        let duplicate = memory(
            &owner,
            "m-2",
            MemoryKind::Interaction,
            "exam stress",
            9.0,
            20,
            Some(UserSignal::Stressed),
        );
        assert_eq!(
            store.create(&owner, duplicate, 20).unwrap(),
            MemoryCreateOutcome::Reinforced
        );
        let all = store.all(&owner, 20).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].impact, 20.0);
        assert_eq!(all[0].reinforcements, 1);
        assert_eq!(all[0].reinforced_at, 20);
    }

    #[test]
    fn ttl_filters_recall_but_does_not_delete_persisted_records() {
        let owner = id("mika");
        let mut store = EmotionalMemoryStore::new(owner.clone());
        let interaction = memory(
            &owner,
            "interaction",
            MemoryKind::Interaction,
            "a highly relevant old interaction",
            100.0,
            0,
            Some(UserSignal::Stressed),
        );
        store.create(&owner, interaction, 0).unwrap();

        assert_eq!(store.count(&owner, INTERACTION_TTL_SECONDS).unwrap(), 1);
        assert_eq!(
            store
                .recall(&owner, None, INTERACTION_TTL_SECONDS, 4)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(store.count(&owner, INTERACTION_TTL_SECONDS + 1).unwrap(), 1);
        assert!(store
            .recall(&owner, None, INTERACTION_TTL_SECONDS + 1, 4)
            .unwrap()
            .is_empty());
        assert_eq!(
            store
                .all(&owner, INTERACTION_TTL_SECONDS + 1)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            serde_json::from_str::<Vec<EmotionalMemory>>(
                &store.to_json(&owner, INTERACTION_TTL_SECONDS + 1).unwrap()
            )
            .unwrap()
            .len(),
            1
        );
        assert_eq!(
            store
                .prune_expired(&owner, INTERACTION_TTL_SECONDS + 1)
                .unwrap(),
            1
        );
        assert_eq!(store.count(&owner, INTERACTION_TTL_SECONDS + 1).unwrap(), 0);

        let mut emotion_store = EmotionalMemoryStore::new(owner.clone());
        let character_emotion = memory(
            &owner,
            "character-emotion",
            MemoryKind::CharacterEmotion,
            "a character response",
            40.0,
            0,
            None,
        );
        emotion_store.create(&owner, character_emotion, 0).unwrap();
        assert_eq!(
            emotion_store
                .count(&owner, CHARACTER_EMOTION_TTL_SECONDS + 1)
                .unwrap(),
            1
        );
        assert!(emotion_store
            .recall(&owner, None, CHARACTER_EMOTION_TTL_SECONDS + 1, 4)
            .unwrap()
            .is_empty());
        assert_eq!(
            emotion_store
                .prune_expired(&owner, CHARACTER_EMOTION_TTL_SECONDS + 1)
                .unwrap(),
            1
        );

        let mut capacity_store = EmotionalMemoryStore::new(owner.clone());
        for index in 0..(MAX_MEMORIES + 1) {
            let item = memory(
                &owner,
                &format!("m-{index}"),
                MemoryKind::CharacterEmotion,
                &format!("emotion-{index}"),
                50.0,
                1_000 + index as i64,
                None,
            );
            capacity_store
                .create(&owner, item, 1_000 + index as i64)
                .unwrap();
        }
        assert_eq!(
            capacity_store
                .count(&owner, 1_000 + MAX_MEMORIES as i64)
                .unwrap(),
            MAX_MEMORIES
        );
        assert!(capacity_store
            .all(&owner, 1_000 + MAX_MEMORIES as i64)
            .unwrap()
            .iter()
            .all(|item| item.id != "m-0"));
    }

    #[test]
    fn repeating_an_expired_experience_reinforces_the_existing_python_memory() {
        let owner = id("kira");
        let mut store = EmotionalMemoryStore::new(owner.clone());
        let first = memory(
            &owner,
            "first-id",
            MemoryKind::Interaction,
            "same old experience",
            20.0,
            0,
            Some(UserSignal::Stressed),
        );
        store.create(&owner, first, 0).unwrap();

        let repeated_at = INTERACTION_TTL_SECONDS + 1;
        let duplicate = memory(
            &owner,
            "new-id",
            MemoryKind::Interaction,
            "same old experience",
            5.0,
            repeated_at,
            Some(UserSignal::Stressed),
        );
        assert_eq!(
            store.create(&owner, duplicate, repeated_at).unwrap(),
            MemoryCreateOutcome::Reinforced
        );

        let saved = store.all(&owner, repeated_at).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, "first-id");
        assert_eq!(saved[0].impact, 24.0);
        assert_eq!(saved[0].reinforcements, 1);
        assert_eq!(saved[0].reinforced_at, repeated_at);
    }

    #[test]
    fn reinforcement_is_bounded_and_rejects_invalid_values() {
        let owner = id("ren");
        let mut store = EmotionalMemoryStore::new(owner.clone());
        let item = memory(
            &owner,
            "m-1",
            MemoryKind::Interaction,
            "support",
            98.0,
            10,
            None,
        );
        store.create(&owner, item, 10).unwrap();
        store.reinforce(&owner, "m-1", 10.0, 20).unwrap();
        assert_eq!(store.all(&owner, 20).unwrap()[0].impact, 100.0);
        assert_eq!(
            store.reinforce(&owner, "m-1", f64::NAN, 21),
            Err(MemoryError::InvalidImpact)
        );
        assert_eq!(
            store.reinforce(&id("kira"), "m-1", 1.0, 21),
            Err(MemoryError::ScopeMismatch)
        );
    }

    #[test]
    fn recall_is_scoped_topic_ranked_and_bounded() {
        let owner = id("kira");
        let mut store = EmotionalMemoryStore::new(owner.clone());
        let item = memory(
            &owner,
            "m-1",
            MemoryKind::Interaction,
            "برای امتحان آماده می‌شوم",
            50.0,
            1_000,
            Some(UserSignal::Stressed),
        );
        store.create(&owner, item, 1_000).unwrap();
        assert_eq!(
            store.recall(&owner, Some("آزمون"), 1_001, 4).unwrap().len(),
            1
        );
        assert!(store
            .recall(&owner, Some("پرواز"), 1_001, 4)
            .unwrap()
            .is_empty());
        assert_eq!(
            store.recall(&id("ren"), None, 1_001, 4),
            Err(MemoryError::ScopeMismatch)
        );
    }

    #[test]
    fn serialization_round_trip_rejects_foreign_character_records() {
        let owner = id("kira");
        let other = id("ren");
        let mut store = EmotionalMemoryStore::new(owner.clone());
        let item = memory(
            &owner,
            "m-1",
            MemoryKind::CharacterEmotion,
            "Kira was concerned",
            60.0,
            10,
            None,
        );
        store.create(&owner, item, 10).unwrap();
        let payload = store.to_json(&owner, 10).unwrap();
        let mut restored = EmotionalMemoryStore::new(owner.clone());
        restored.restore_json(&owner, &payload, 10).unwrap();
        assert_eq!(restored.all(&owner, 10).unwrap().len(), 1);

        let foreign = memory(
            &other,
            "m-2",
            MemoryKind::Interaction,
            "private to Ren",
            30.0,
            10,
            None,
        );
        let foreign_payload = serde_json::to_string(&vec![foreign]).unwrap();
        assert_eq!(
            restored.restore_json(&owner, &foreign_payload, 10),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(restored.all(&owner, 10).unwrap().len(), 1);
    }
}
