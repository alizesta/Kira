//! Character-owned memory collection, retention and scoped serialization.
use super::{EmotionalMemory, MemoryCreateOutcome, MemoryError, MAX_MEMORIES};
use crate::identity::CharacterId;
use std::collections::HashSet;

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

        // Python scans restored memories in reverse order when reinforcing a duplicate.
        if let Some(index) = self.records.iter().rposition(|saved| {
            saved.kind == memory.kind
                && saved.provenance == memory.provenance
                && saved.text == memory.text
        }) {
            {
                let existing = &mut self.records[index];
                if now < existing.reinforced_at {
                    return Err(MemoryError::InvalidTimestamp);
                }
                existing.impact = (existing.impact + 4.0).clamp(0.0, 100.0);
                existing.reinforced_at = now;
                existing.reinforcements = existing.reinforcements.saturating_add(1);
            }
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
        let index = self
            .records
            .iter()
            .position(|item| item.id == memory_id)
            .ok_or(MemoryError::NotFound)?;
        {
            let memory = &mut self.records[index];
            if now < memory.reinforced_at {
                return Err(MemoryError::InvalidTimestamp);
            }
            memory.impact = (memory.impact + impact_delta).clamp(0.0, 100.0);
            memory.reinforced_at = now;
            memory.reinforcements = memory.reinforcements.saturating_add(1);
        }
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
        let mut recalled = super::recall::rank(&self.records, query, now, limit);
        for item in &mut recalled {
            if let Some(saved) = self.records.iter_mut().find(|saved| saved.id == item.id) {
                saved.last_recalled_at = now;
                saved.recall_count = saved.recall_count.saturating_add(1);
                item.last_recalled_at = saved.last_recalled_at;
                item.recall_count = saved.recall_count;
            }
        }
        Ok(recalled)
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
        let records: Vec<_> = self
            .records
            .iter()
            .filter(|memory| !memory.expired_at(now))
            .cloned()
            .collect();
        // Preserve Python's insertion order; recall applies its own ranking.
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
        let mut ids: HashSet<String> = HashSet::with_capacity(restored.len());
        for memory in &restored {
            if memory.character_id.as_str() != self.owner.as_str() {
                return Err(MemoryError::ScopeMismatch);
            }
            validate_record_at(memory, now)?;
            if !ids.insert(memory.id.clone()) {
                return Err(MemoryError::DuplicateId);
            }
        }
        restored.retain(|memory| !memory.expired_at(now));
        // Python restores the serialized list as-is; duplicate reinforcement scans it in reverse.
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
        // Python keeps insertion order and evicts from the front when over capacity.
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

