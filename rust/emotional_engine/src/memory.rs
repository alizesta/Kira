//! Character-owned emotional memories. Shared evidence memory remains outside this crate.
use serde::{Deserialize, Serialize};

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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EmotionalMemory {
    pub id: String,
    pub kind: MemoryKind,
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
            && match self.kind {
                MemoryKind::Interaction => self.speaker == MemorySpeaker::User,
                MemoryKind::CharacterEmotion => self.speaker == MemorySpeaker::Character,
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

pub fn retain_recent(mut memories: Vec<EmotionalMemory>, now: i64) -> Vec<EmotionalMemory> {
    memories.retain(|memory| memory.validate() && !memory.expired_at(now));
    memories.sort_by_key(|memory| (memory.reinforced_at, memory.created_at));
    if memories.len() > MAX_MEMORIES {
        memories.drain(..memories.len() - MAX_MEMORIES);
    }
    memories
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(id: &str, kind: MemoryKind, created: i64) -> EmotionalMemory {
        let speaker = match kind {
            MemoryKind::Interaction => MemorySpeaker::User,
            MemoryKind::CharacterEmotion => MemorySpeaker::Character,
        };
        EmotionalMemory {
            id: id.into(),
            kind,
            text: "test".into(),
            created_at: created,
            reinforced_at: created,
            last_recalled_at: 0,
            recall_count: 0,
            reinforcements: 0,
            speaker,
            impact: 50.0,
        }
    }

    #[test]
    fn retention_respects_kind_ttl_and_cap() {
        let now = 100 * 86_400;
        let old_interaction = memory("old", MemoryKind::Interaction, 1);
        let recent_emotion = memory("recent", MemoryKind::CharacterEmotion, now - 60 * 86_400);
        let kept = retain_recent(vec![old_interaction, recent_emotion], now);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "recent");
    }

    #[test]
    fn memory_kind_and_speaker_must_match() {
        let mut item = memory("wrong", MemoryKind::Interaction, 10);
        item.speaker = MemorySpeaker::Character;
        assert!(!item.validate());
    }
}
