//! Evidence-bounded, character-scoped self-model contracts. These describe observable system state, not consciousness.
use crate::identity::CharacterId;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;

mod evidence;
mod reflection;
#[cfg(test)]
mod tests;

pub use evidence::{
    CapabilityEstimate, CapabilityEvidence, CapabilityLimit, EvidenceSource, EvidenceStatus,
};
pub use reflection::ReflectionHint;

pub const MAX_REFLECTION_HINT_CHARS: usize = 220;
pub const MAX_REFLECTION_TTL_SECONDS: i64 = 3_600;
pub const MAX_SELF_MODEL_EVIDENCE: usize = 128;
pub const MAX_CAPABILITY_ESTIMATES: usize = 64;
pub const MAX_CAPABILITY_LIMITS: usize = 64;
pub const MAX_EVIDENCE_REFERENCES: usize = 16;
pub const REFLECTION_COOLDOWN_SECONDS: i64 = 300;
pub const REFLECTION_WINDOW_SECONDS: i64 = 86_400;
pub const MAX_REFLECTIONS_PER_WINDOW: u32 = 12;
pub const MAX_REFLECTION_EVIDENCE_REFERENCES: usize = 12;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SelfModel {
    // None is accepted only while importing a legacy snapshot; live character states bind it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    character_id: Option<CharacterId>,
    #[serde(default)]
    pub evidence: Vec<CapabilityEvidence>,
    #[serde(default)]
    pub capabilities: Vec<CapabilityEstimate>,
    #[serde(default)]
    pub limits: Vec<CapabilityLimit>,
    #[serde(default)]
    pub active_hint: Option<ReflectionHint>,
    #[serde(default)]
    pub uncertainty_count: u64,
    #[serde(default)]
    pub verified_corrections: u64,
    #[serde(default)]
    pub error_count: u64,
    #[serde(default)]
    pub last_reflection_at: i64,
    #[serde(default)]
    pub reflection_window_started_at: i64,
    #[serde(default)]
    pub reflection_window_count: u32,
    #[serde(default)]
    pub last_reflection_evidence_ids: Vec<String>,
    #[serde(default)]
    pub reflection_evidence_history: Vec<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelfModelError {
    Unbound,
    ScopeMismatch,
    InvalidModel,
    InvalidTimestamp,
    InvalidEvidence,
    DuplicateEvidence,
    InvalidCapability,
    InvalidLimit,
    CapacityExceeded,
    RateLimited,
    RecursiveReflection,
}

impl fmt::Display for SelfModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unbound => "self-model is not bound to a character",
            Self::ScopeMismatch => "self-model character scope mismatch",
            Self::InvalidModel => "invalid self-model payload",
            Self::InvalidTimestamp => "self-model timestamp must be non-negative",
            Self::InvalidEvidence => "invalid or future self-model evidence",
            Self::DuplicateEvidence => "self-model evidence id already exists",
            Self::InvalidCapability => "invalid capability estimate or evidence reference",
            Self::InvalidLimit => "invalid capability limit or evidence reference",
            Self::CapacityExceeded => "self-model collection capacity exceeded",
            Self::RateLimited => "reflection rate limit exceeded",
            Self::RecursiveReflection => "reflection repeats the previous evidence set",
        })
    }
}
impl std::error::Error for SelfModelError {}

impl SelfModel {
    pub fn for_character(character_id: CharacterId) -> Self {
        Self {
            character_id: Some(character_id),
            ..Self::default()
        }
    }

    pub fn character_id(&self) -> Option<&CharacterId> {
        self.character_id.as_ref()
    }

    pub fn bind_to(&mut self, character_id: &CharacterId) -> bool {
        if self
            .character_id
            .as_ref()
            .is_some_and(|owner| owner != character_id)
        {
            return false;
        }
        self.sanitize_legacy_reflection();
        self.character_id = Some(character_id.clone());
        true
    }

    pub fn record_evidence(
        &mut self,
        evidence: CapabilityEvidence,
        now: i64,
    ) -> Result<(), SelfModelError> {
        if self.character_id.is_none() {
            return Err(SelfModelError::Unbound);
        }
        if now < 0 {
            return Err(SelfModelError::InvalidTimestamp);
        }
        if self.evidence.iter().any(|saved| saved.id == evidence.id) {
            return Err(SelfModelError::DuplicateEvidence);
        }
        if self.evidence.len() >= MAX_SELF_MODEL_EVIDENCE {
            return Err(SelfModelError::CapacityExceeded);
        }
        if !evidence.validate_at_time(now as f64) {
            return Err(SelfModelError::InvalidEvidence);
        }
        self.evidence.push(evidence);
        Ok(())
    }

    pub fn set_capability(
        &mut self,
        estimate: CapabilityEstimate,
        now: f64,
    ) -> Result<(), SelfModelError> {
        if self.character_id.is_none() {
            return Err(SelfModelError::Unbound);
        }
        if !estimate.validate_at_time(now)
            || !self.references_are_valid(
                &estimate.evidence_ids,
                estimate.evidence_status,
                estimate.last_verified_at,
                now,
            )
        {
            return Err(SelfModelError::InvalidCapability);
        }
        if let Some(existing) = self
            .capabilities
            .iter_mut()
            .find(|item| item.capability.eq_ignore_ascii_case(&estimate.capability))
        {
            *existing = estimate;
        } else {
            if self.capabilities.len() >= MAX_CAPABILITY_ESTIMATES {
                return Err(SelfModelError::CapacityExceeded);
            }
            self.capabilities.push(estimate);
        }
        Ok(())
    }

    pub fn set_limit(&mut self, limit: CapabilityLimit, now: f64) -> Result<(), SelfModelError> {
        if self.character_id.is_none() {
            return Err(SelfModelError::Unbound);
        }
        if !limit.validate_at_time(now)
            || !self.references_are_valid(
                &limit.evidence_ids,
                limit.evidence_status,
                limit.last_verified_at,
                now,
            )
        {
            return Err(SelfModelError::InvalidLimit);
        }
        if let Some(existing) = self.limits.iter_mut().find(|item| {
            item.capability.eq_ignore_ascii_case(&limit.capability)
                && item.description.eq_ignore_ascii_case(&limit.description)
        }) {
            *existing = limit;
        } else {
            if self.limits.len() >= MAX_CAPABILITY_LIMITS {
                return Err(SelfModelError::CapacityExceeded);
            }
            self.limits.push(limit);
        }
        Ok(())
    }

    pub fn capability_status(&self, capability: &str, now: f64) -> Option<EvidenceStatus> {
        let estimate = self
            .capabilities
            .iter()
            .find(|item| item.capability.eq_ignore_ascii_case(capability))?;
        if self.character_id.is_none()
            || !estimate.validate_at_time(now)
            || !self.references_are_valid(
                &estimate.evidence_ids,
                estimate.evidence_status,
                estimate.last_verified_at,
                now,
            )
        {
            return Some(EvidenceStatus::Unknown);
        }
        Some(estimate.evidence_status)
    }

    pub fn is_capability_verified(&self, capability: &str, now: f64) -> bool {
        self.capability_status(capability, now) == Some(EvidenceStatus::Verified)
    }

    pub fn validate(&self, now: i64) -> bool {
        self.validate_at_time(now as f64)
    }

    // Snapshot restore may temporarily accept legacy unlinked hints; bind_to sanitizes them
    // before the model can become live. Live state validation always requires linked evidence.
    pub fn validate_for(&self, character_id: &CharacterId, now: f64) -> bool {
        self.character_id
            .as_ref()
            .is_none_or(|owner| owner == character_id)
            && self.validate_contents(now, false)
    }

    pub fn validate_at_time(&self, now: f64) -> bool {
        self.character_id.is_some() && self.validate_contents(now, true)
    }

    fn validate_contents(&self, now: f64, require_reflection_evidence: bool) -> bool {
        if !now.is_finite()
            || now < 0.0
            || self.evidence.len() > MAX_SELF_MODEL_EVIDENCE
            || self.capabilities.len() > MAX_CAPABILITY_ESTIMATES
            || self.limits.len() > MAX_CAPABILITY_LIMITS
            || self.last_reflection_at < 0
            || self.reflection_window_started_at < 0
            || self.reflection_window_count > MAX_REFLECTIONS_PER_WINDOW
            || self.last_reflection_evidence_ids.len() > MAX_REFLECTION_EVIDENCE_REFERENCES
            || self.reflection_evidence_history.len() > MAX_REFLECTIONS_PER_WINDOW as usize
            || self.reflection_evidence_history.len() != self.reflection_window_count as usize
            || self.reflection_evidence_history.iter().any(|ids| {
                ids.is_empty()
                    || ids.len() > MAX_REFLECTION_EVIDENCE_REFERENCES
                    || ids.iter().collect::<HashSet<_>>().len() != ids.len()
            })
            || self
                .last_reflection_evidence_ids
                .iter()
                .any(|id| id.trim().is_empty() || id.len() > 96)
            || self
                .last_reflection_evidence_ids
                .iter()
                .collect::<HashSet<_>>()
                .len()
                != self.last_reflection_evidence_ids.len()
            || self.last_reflection_at as f64 > now
            || self.reflection_window_started_at as f64 > now
            || (self.reflection_window_count == 0
                && (self.reflection_window_started_at != 0
                    || self.last_reflection_at != 0
                    || !self.last_reflection_evidence_ids.is_empty()))
            || (self.reflection_window_count > 0
                && (self.last_reflection_at < self.reflection_window_started_at
                    || self.reflection_evidence_history.last()
                        != Some(&self.last_reflection_evidence_ids)))
            || !self
                .capabilities
                .iter()
                .all(|item| item.validate_at_time(now))
            || !self.limits.iter().all(|item| item.validate_at_time(now))
            || self
                .active_hint
                .as_ref()
                .is_some_and(|hint| !hint.validate_at_time(now))
        {
            return false;
        }

        let evidence_by_id: HashMap<&str, &CapabilityEvidence> = self
            .evidence
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect();
        if evidence_by_id.len() != self.evidence.len()
            || !self.evidence.iter().all(|item| item.validate_at_time(now))
        {
            return false;
        }

        if require_reflection_evidence {
            if let Some(hint) = self.active_hint.as_ref() {
                if hint.evidence_ids != self.last_reflection_evidence_ids
                    || !self.references_are_valid(
                        &hint.evidence_ids,
                        EvidenceStatus::Inferred,
                        0,
                        now,
                    )
                    || hint.evidence_ids.iter().any(|id| {
                        evidence_by_id
                            .get(id.as_str())
                            .is_none_or(|evidence| evidence.observed_at > hint.created_at)
                    })
                {
                    return false;
                }
            }
        }
        if require_reflection_evidence
            && !self.last_reflection_evidence_ids.is_empty()
            && self
                .last_reflection_evidence_ids
                .iter()
                .any(|id| !evidence_by_id.contains_key(id.as_str()))
        {
            return false;
        }
        if require_reflection_evidence
            && self
                .reflection_evidence_history
                .iter()
                .flatten()
                .any(|id| !evidence_by_id.contains_key(id.as_str()))
        {
            return false;
        }

        let mut capability_names = HashSet::new();
        for capability in &self.capabilities {
            if !capability_names.insert(capability.capability.to_lowercase())
                || !self.references_are_valid(
                    &capability.evidence_ids,
                    capability.evidence_status,
                    capability.last_verified_at,
                    now,
                )
            {
                return false;
            }
        }

        let mut limit_keys = HashSet::new();
        for limit in &self.limits {
            let key = (
                limit.capability.to_lowercase(),
                limit.description.to_lowercase(),
            );
            if !limit_keys.insert(key)
                || !self.references_are_valid(
                    &limit.evidence_ids,
                    limit.evidence_status,
                    limit.last_verified_at,
                    now,
                )
            {
                return false;
            }
        }
        true
    }

    fn references_are_valid(
        &self,
        evidence_ids: &[String],
        status: EvidenceStatus,
        last_verified_at: i64,
        now: f64,
    ) -> bool {
        let evidence_by_id: HashMap<&str, &CapabilityEvidence> = self
            .evidence
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect();
        if evidence_ids.iter().any(|id| {
            evidence_by_id
                .get(id.as_str())
                .is_none_or(|item| !item.validate_at_time(now))
        }) {
            return false;
        }
        if status != EvidenceStatus::Verified {
            return true;
        }
        evidence_ids.iter().all(|id| {
            evidence_by_id
                .get(id.as_str())
                .is_some_and(|item| item.observed_at <= last_verified_at)
        })
    }
}
