//! Character-owned emotional memories. Shared evidence memory remains outside this crate.
use crate::events::UserSignal;
use crate::identity::CharacterId;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;

mod recall;

pub const MAX_MEMORIES: usize = 120;
pub const INTERACTION_TTL_SECONDS: i64 = 45 * 86_400;
pub const CHARACTER_EMOTION_TTL_SECONDS: i64 = 90 * 86_400;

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
        if !impact.is_finite() || !(0.0..=100.0).contains(&impact) {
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
            text: text.trim().chars().take(280).collect(),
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
            && self.id.len() <= 96
            && !self.text.trim().is_empty()
            && self.text.chars().count() <= 280
            && self.created_at >= 0
            && self.reinforced_at >= self.created_at
            && self.last_recalled_at >= 0
            && self.impact.is_finite()
            && (0.0..=100.0).contains(&self.impact)
            && match (self.kind, self.speaker, self.provenance) {
                (MemoryKind::Interaction, MemorySpeaker::User, MemoryProvenance::UserInteraction { .. }) => true,
                (MemoryKind::CharacterEmotion, MemorySpeaker::Character, MemoryProvenance::CharacterReply) => true,
                _ => false,
            }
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
            Self::InvalidTimestamp => f.write_str("memory timestamp must be non-negative and not in the future"),
            Self::InvalidImpact => f.write_str("memory impact delta must be finite and non-negative"),
            Self::DuplicateId => f.write_str("memory id already exists for this character"),
            Self::NotFound => f.write_str("memory not found in this character scope"),
            Self::Serialization(message) => write!(f, "memory serialization failed: {message}"),
        }
    }
}
impl std::error::Error for MemoryError {}

/// A character-bound collection. The owner and records are private; every public
/// operation requires the caller to present the matching validated character ID.
#[derive(Clone, Debug)]
pub struct EmotionalMemoryStore {
    owner: CharacterId,
    records: Vec<EmotionalMemory>,
}

impl EmotionalMemoryStore {
    pub fn new(owner: CharacterId) -> Self {
        Self {
            owner,
            records: Vec::new(),
        }
    }

    pub fn create(
        &mut self,
        character_id: &CharacterId,
        memory: EmotionalMemory,
        now: i64,
    ) -> Result<MemoryCreateOutcome, MemoryError> {
        self.ensure_scope(character_id)?;
        validate_now(now)?;
        if memory.character_id.as_str() != self.owner.as_str() {
            return Err(MemoryError::ScopeMismatch);
        }
        validate_record_at(&memory, now)?;
        if memory.expired_at(now) {
            return Err(MemoryError::InvalidRecord);
        }
        self.prune_inner(now);

        if let Some(existing) = self.records.iter_mut().find(|saved| {
            saved.kind == memory.kind
                && saved.provenance == memory.provenance
                && saved.text == memory.text
        }) {
            if now < existing.reinforced_at {
                return Err(MemoryError::InvalidTimestamp);
            }
            existing.impact = (existing.impact + 4.0).clamp(0.0, 100.0);
            existing.reinforced_at = now;
            existing.reinforcements = existing.reinforcements.saturating_add(1);
            self.compact(now);
            return Ok(MemoryCreateOutcome::Reinforced);
        }

        if self.records.iter().any(|saved| saved.id == memory.id) {
            return Err(MemoryError::DuplicateId);
        }
        self.records.push(memory);
        self.compact(now);
        Ok(MemoryCreateOutcome::Created)
    }

    pub fn reinforce(
        &mut self,
        character_id: &CharacterId,
        memory_id: &str,
        impact_delta: f64,
        now: i64,
    ) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        validate_now(now)?;
        if !impact_delta.is_finite() || impact_delta < 0.0 {
            return Err(MemoryError::InvalidImpact);
        }
        self.prune_inner(now);
        let memory = self
            .records
            .iter_mut()
            .find(|item| item.id == memory_id)
            .ok_or(MemoryError::NotFound)?;
        if now < memory.reinforced_at {
            return Err(MemoryError::InvalidTimestamp);
        }
        memory.impact = (memory.impact + impact_delta).clamp(0.0, 100.0);
        memory.reinforced_at = now;
        memory.reinforcements = memory.reinforcements.saturating_add(1);
        self.compact(now);
        Ok(())
    }

    pub fn recall(
        &mut self,
        character_id: &CharacterId,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> Result<Vec<EmotionalMemory>, MemoryError> {
        self.ensure_scope(character_id)?;
        validate_now(now)?;
        self.prune_inner(now);
        Ok(recall::rank(&self.records, query, now, limit))
    }

    pub fn prune_expired(
        &mut self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<usize, MemoryError> {
        self.ensure_scope(character_id)?;
        validate_now(now)?;
        let before = self.records.len();
        self.prune_inner(now);
        Ok(before - self.records.len())
    }

    pub fn all(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<Vec<EmotionalMemory>, MemoryError> {
        self.ensure_scope(character_id)?;
        validate_now(now)?;
        let mut records: Vec<_> = self
            .records
            .iter()
            .filter(|memory| !memory.expired_at(now))
            .cloned()
            .collect();
        records.sort_by_key(|memory| (memory.reinforced_at, memory.created_at));
        Ok(records)
    }

    pub fn count(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<usize, MemoryError> {
        self.ensure_scope(character_id)?;
        validate_now(now)?;
        Ok(self.records.iter().filter(|memory| !memory.expired_at(now)).count())
    }

    pub fn to_json(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<String, MemoryError> {
        let records = self.all(character_id, now)?;
        serde_json::to_string(&records)
            .map_err(|error| MemoryError::Serialization(error.to_string()))
    }

    pub fn restore_json(
        &mut self,
        character_id: &CharacterId,
        payload: &str,
        now: i64,
    ) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        validate_now(now)?;
        let mut restored: Vec<EmotionalMemory> = serde_json::from_str(payload)
            .map_err(|error| MemoryError::Serialization(error.to_string()))?;
        let mut ids = HashSet::with_capacity(restored.len());
        for memory in &restored {
            if memory.character_id.as_str() != self.owner.as_str() {
                return Err(MemoryError::ScopeMismatch);
            }
            validate_record_at(memory, now)?;
            if !ids.insert(memory.id.as_str()) {
                return Err(MemoryError::DuplicateId);
            }
        }
        restored.retain(|memory| !memory.expired_at(now));
        restored.sort_by_key(|memory| (memory.reinforced_at, memory.created_at));
        if restored.len() > MAX_MEMORIES {
            restored.drain(..restored.len() - MAX_MEMORIES);
        }
        self.records = restored;
        Ok(())
    }

    fn ensure_scope(&self, character_id: &CharacterId) -> Result<(), MemoryError> {
        if character_id.as_str() == self.owner.as_str() {
            Ok(())
        } else {
            Err(MemoryError::ScopeMismatch)
        }
    }

    fn prune_inner(&mut self, now: i64) {
        self.records.retain(|memory| !memory.expired_at(now));
    }

    fn compact(&mut self, now: i64) {
        self.prune_inner(now);
        self.records.sort_by_key(|memory| (memory.reinforced_at, memory.created_at));
        if self.records.len() > MAX_MEMORIES {
            self.records.drain(..self.records.len() - MAX_MEMORIES);
        }
    }
}

fn validate_now(now: i64) -> Result<(), MemoryError> {
    if now < 0 {
        Err(MemoryError::InvalidTimestamp)
    } else {
        Ok(())
    }
}

fn validate_record_at(memory: &EmotionalMemory, now: i64) -> Result<(), MemoryError> {
    if !memory.validate() {
        return Err(MemoryError::InvalidRecord);
    }
    if memory.created_at > now
        || memory.reinforced_at > now
        || memory.last_recalled_at > now
    {
        return Err(MemoryError::InvalidTimestamp);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        EmotionalMemory::new(
            owner.clone(),
            key,
            kind,
            text,
            impact,
            created,
            signal,
        )
        .unwrap()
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
        assert!(EmotionalMemory::new(
            owner,
            "m-2",
            MemoryKind::Interaction,
            "   ",
            10.0,
            10,
            None,
        )
        .is_err());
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
    fn retention_uses_strict_kind_specific_ttl_and_capacity() {
        let owner = id("mika");
        let mut ttl_store = EmotionalMemoryStore::new(owner.clone());
        let interaction = memory(
            &owner,
            "interaction",
            MemoryKind::Interaction,
            "old interaction",
            20.0,
            0,
            None,
        );
        ttl_store.create(&owner, interaction, 0).unwrap();
        assert_eq!(ttl_store.count(&owner, INTERACTION_TTL_SECONDS).unwrap(), 1);
        assert_eq!(ttl_store.count(&owner, INTERACTION_TTL_SECONDS + 1).unwrap(), 0);

        let mut store = EmotionalMemoryStore::new(owner.clone());
        let mut character_emotion_store = EmotionalMemoryStore::new(owner.clone());
        let character_emotion = memory(
            &owner,
            "character-emotion",
            MemoryKind::CharacterEmotion,
            "a character response",
            40.0,
            0,
            None,
        );
        character_emotion_store.create(&owner, character_emotion, 0).unwrap();
        assert_eq!(
            character_emotion_store.count(&owner, CHARACTER_EMOTION_TTL_SECONDS).unwrap(),
            1
        );
        assert_eq!(
            character_emotion_store.count(&owner, CHARACTER_EMOTION_TTL_SECONDS + 1).unwrap(),
            0
        );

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
            store.create(&owner, item, 1_000 + index as i64).unwrap();
        }
        assert_eq!(store.count(&owner, 1_000 + MAX_MEMORIES as i64).unwrap(), MAX_MEMORIES);
        assert!(store.all(&owner, 1_000 + MAX_MEMORIES as i64).unwrap()
            .iter().all(|item| item.id != "m-0"));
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
        assert_eq!(store.reinforce(&owner, "m-1", f64::NAN, 21), Err(MemoryError::InvalidImpact));
        assert_eq!(store.reinforce(&id("kira"), "m-1", 1.0, 21), Err(MemoryError::ScopeMismatch));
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
        assert_eq!(store.recall(&owner, Some("آزمون"), 1_001, 4).unwrap().len(), 1);
        assert!(store.recall(&owner, Some("پرواز"), 1_001, 4).unwrap().is_empty());
        assert_eq!(store.recall(&id("ren"), None, 1_001, 4), Err(MemoryError::ScopeMismatch));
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
