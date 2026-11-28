//! Character-owned emotional memories. Shared evidence memory remains outside this crate.
use serde::{Deserialize, Serialize};

pub const MAX_MEMORIES: usize = 120;
pub const INTERACTION_TTL_SECONDS: i64 = 45 * 86_400;
pub const CHARACTER_EMOTION_TTL_SECONDS: i64 = 90 * 86_400;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind { Interaction, CharacterEmotion }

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
    pub impact: f64,
}
impl EmotionalMemory {
    pub fn validate(&self) -> bool {
        !self.id.trim().is_empty() && self.id.len() <= 96
            && !self.text.trim().is_empty() && self.text.len() <= 280
            && self.created_at >= 0 && self.reinforced_at >= self.created_at
            && self.last_recalled_at >= 0 && self.impact.is_finite()
            && (0.0..=100.0).contains(&self.impact)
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
    memories.retain(|m| m.validate() && !m.expired_at(now));
    memories.sort_by_key(|m| (m.reinforced_at, m.created_at));
    if memories.len() > MAX_MEMORIES { memories.drain(..memories.len() - MAX_MEMORIES); }
    memories
}

#[cfg(test)]
mod tests {
    use super::*;
    fn memory(id: &str, kind: MemoryKind, created: i64) -> EmotionalMemory {
        EmotionalMemory { id:id.into(), kind, text:"test".into(), created_at:created,
            reinforced_at:created, last_recalled_at:0, recall_count:0, reinforcements:0, impact:50.0 }
    }
    #[test] fn retention_respects_kind_ttl_and_cap() {
        let now = 100 * 86_400;
        let old_interaction = memory("old", MemoryKind::Interaction, 1);
        let recent_emotion = memory("recent", MemoryKind::CharacterEmotion, now - 60 * 86_400);
        let kept = retain_recent(vec![old_interaction, recent_emotion], now);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "recent");
    }
}
