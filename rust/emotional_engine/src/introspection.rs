//! Evidence-bounded, character-scoped self-model contracts. These describe observable system state, not consciousness.
use crate::identity::CharacterId;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt;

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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    Verified,
    Inferred,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    DirectObservation,
    ToolResult,
    UserConfirmation,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CapabilityEvidence {
    pub id: String,
    pub source: EvidenceSource,
    pub observed_at: i64,
}

impl CapabilityEvidence {
    pub fn validate_at_time(&self, now: f64) -> bool {
        now.is_finite()
            && now >= 0.0
            && !self.id.trim().is_empty()
            && self.id.len() <= 96
            && self.observed_at >= 0
            && self.observed_at as f64 <= now
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CapabilityEstimate {
    pub capability: String,
    pub confidence: f64,
    pub evidence_count: u32,
    pub evidence_status: EvidenceStatus,
    pub evidence_ids: Vec<String>,
    pub last_verified_at: i64,
}

// Legacy snapshots had a count but no evidence references. A count alone cannot verify a claim.
impl<'de> Deserialize<'de> for CapabilityEstimate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct RawCapabilityEstimate {
            capability: String,
            confidence: f64,
            evidence_count: u32,
            evidence_status: EvidenceStatus,
            #[serde(default)]
            evidence_ids: Vec<String>,
            last_verified_at: i64,
        }

        let raw = RawCapabilityEstimate::deserialize(deserializer)?;
        let mut estimate = Self {
            capability: raw.capability,
            confidence: raw.confidence,
            evidence_count: raw.evidence_count,
            evidence_status: raw.evidence_status,
            evidence_ids: raw.evidence_ids,
            last_verified_at: raw.last_verified_at,
        };
        if estimate.evidence_ids.is_empty()
            || estimate.evidence_count as usize != estimate.evidence_ids.len()
        {
            estimate.evidence_status = EvidenceStatus::Unknown;
            estimate.confidence = 0.0;
            estimate.evidence_count = 0;
            estimate.evidence_ids.clear();
            estimate.last_verified_at = 0;
        }
        Ok(estimate)
    }
}

impl CapabilityEstimate {
    pub fn validate(&self) -> bool {
        self.validate_at_time(f64::MAX)
    }

    pub fn validate_at(&self, now: i64) -> bool {
        self.validate_at_time(now as f64)
    }

    pub fn validate_at_time(&self, now: f64) -> bool {
        let unique_ids: HashSet<&str> =
            self.evidence_ids.iter().map(String::as_str).collect();
        now.is_finite()
            && now >= 0.0
            && !self.capability.trim().is_empty()
            && self.capability.len() <= 64
            && self.confidence.is_finite()
            && (0.0..=1.0).contains(&self.confidence)
            && self.last_verified_at >= 0
            && self.evidence_ids.len() <= MAX_EVIDENCE_REFERENCES
            && unique_ids.len() == self.evidence_ids.len()
            && self.evidence_ids.iter().all(|id| !id.trim().is_empty() && id.len() <= 96)
            && self.evidence_count as usize == self.evidence_ids.len()
            && match self.evidence_status {
                EvidenceStatus::Verified => {
                    self.evidence_count > 0
                        && self.confidence > 0.0
                        && self.last_verified_at as f64 <= now
                }
                EvidenceStatus::Inferred => {
                    self.evidence_count > 0
                        && self.confidence > 0.0
                        && self.last_verified_at == 0
                },
                EvidenceStatus::Unknown => self.confidence == 0.0 && self.last_verified_at == 0,
            }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CapabilityLimit {
    pub capability: String,
    pub description: String,
    pub confidence: f64,
    pub evidence_status: EvidenceStatus,
    pub evidence_ids: Vec<String>,
    pub last_verified_at: i64,
}

impl CapabilityLimit {
    pub fn validate_at_time(&self, now: f64) -> bool {
        let unique_ids: HashSet<&str> =
            self.evidence_ids.iter().map(String::as_str).collect();
        now.is_finite()
            && now >= 0.0
            && !self.capability.trim().is_empty()
            && self.capability.len() <= 64
            && !self.description.trim().is_empty()
            && self.description.chars().count() <= 180
            && self.confidence.is_finite()
            && (0.0..=1.0).contains(&self.confidence)
            && self.last_verified_at >= 0
            && self.evidence_ids.len() <= MAX_EVIDENCE_REFERENCES
            && unique_ids.len() == self.evidence_ids.len()
            && self.evidence_ids.iter().all(|id| !id.trim().is_empty() && id.len() <= 96)
            && match self.evidence_status {
                EvidenceStatus::Verified => {
                    !self.evidence_ids.is_empty()
                        && self.confidence > 0.0
                        && self.last_verified_at as f64 <= now
                }
                EvidenceStatus::Inferred => {
                    !self.evidence_ids.is_empty()
                        && self.confidence > 0.0
                        && self.last_verified_at == 0
                }
                EvidenceStatus::Unknown => self.confidence == 0.0 && self.last_verified_at == 0,
            }
    }
}

/// A short actionable outcome backed by observed evidence; never a model reasoning trace.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ReflectionHint {
    pub text: String,
    pub evidence_ids: Vec<String>,
    pub created_at: i64,
    pub expires_at: i64,
}
impl ReflectionHint {
    pub fn validate(&self, now: i64) -> bool {
        self.validate_at_time(now as f64)
    }

    pub fn validate_at_time(&self, now: f64) -> bool {
        now.is_finite() && now >= 0.0
            && !self.text.trim().is_empty()
            && self.text.chars().count() <= MAX_REFLECTION_HINT_CHARS
            && !self.evidence_ids.is_empty() && self.evidence_ids.len() <= 12
            && self.evidence_ids.iter().all(|id| !id.trim().is_empty() && id.len() <= 96)
            && self.created_at >= 0 && self.expires_at > self.created_at
            && self.expires_at.saturating_sub(self.created_at) <= MAX_REFLECTION_TTL_SECONDS
            && self.created_at as f64 <= now && now < self.expires_at as f64
    }
}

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
        if self.character_id.as_ref().is_some_and(|owner| owner != character_id) {
            return false;
        }
        self.sanitize_legacy_reflection();
        self.character_id = Some(character_id.clone());
        true
    }

    fn sanitize_legacy_reflection(&mut self) {
        let evidence_by_id: HashMap<&str, &CapabilityEvidence> =
            self.evidence.iter().map(|item| (item.id.as_str(), item)).collect();
        let invalid_hint = self.active_hint.as_ref().is_some_and(|hint| {
            hint.evidence_ids.iter().any(|id| {
                evidence_by_id.get(id.as_str())
                    .is_none_or(|evidence| evidence.observed_at > hint.created_at)
            })
        });
        let invalid_history = self.reflection_evidence_history.iter().flatten()
            .any(|id| !evidence_by_id.contains_key(id.as_str()));
        let invalid_last = self.last_reflection_evidence_ids.iter()
            .any(|id| !evidence_by_id.contains_key(id.as_str()));
        if invalid_hint || invalid_history || invalid_last {
            // Older snapshots could persist hints without their evidence records.
            // Drop only unverifiable reflection state; preserve independent counters.
            self.active_hint = None;
            self.last_reflection_at = 0;
            self.reflection_window_started_at = 0;
            self.reflection_window_count = 0;
            self.last_reflection_evidence_ids.clear();
            self.reflection_evidence_history.clear();
        } else if let Some(hint) = self.active_hint.as_ref() {
            // Migrate a legacy evidence-backed hint into the bounded rate-limit history.
            if self.reflection_window_count == 0 {
                self.last_reflection_at = hint.created_at;
                self.reflection_window_started_at = hint.created_at;
                self.reflection_window_count = 1;
                self.last_reflection_evidence_ids = hint.evidence_ids.clone();
                self.reflection_evidence_history = vec![hint.evidence_ids.clone()];
            }
        }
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
        if let Some(existing) = self.capabilities.iter_mut().find(|item| {
            item.capability.eq_ignore_ascii_case(&estimate.capability)
        }) {
            *existing = estimate;
        } else {
            if self.capabilities.len() >= MAX_CAPABILITY_ESTIMATES {
                return Err(SelfModelError::CapacityExceeded);
            }
            self.capabilities.push(estimate);
        }
        Ok(())
    }

    pub fn set_limit(
        &mut self,
        limit: CapabilityLimit,
        now: f64,
    ) -> Result<(), SelfModelError> {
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

    /// Record an uncertainty event without retaining model reasoning or private chain-of-thought.
    pub fn record_uncertainty(&mut self, character_id: &CharacterId) -> Result<u64, SelfModelError> {
        if self.character_id.as_ref() != Some(character_id) {
            return Err(SelfModelError::ScopeMismatch);
        }
        self.uncertainty_count = self.uncertainty_count.saturating_add(1);
        Ok(self.uncertainty_count)
    }

    /// Record an observed error only when its event has a traceable evidence record.
    pub fn record_error(
        &mut self,
        character_id: &CharacterId,
        evidence_ids: &[String],
        now: i64,
    ) -> Result<u64, SelfModelError> {
        if self.character_id.as_ref() != Some(character_id) {
            return Err(SelfModelError::ScopeMismatch);
        }
        if now < 0 {
            return Err(SelfModelError::InvalidTimestamp);
        }
        if evidence_ids.is_empty()
            || evidence_ids.len() > MAX_EVIDENCE_REFERENCES
            || evidence_ids.iter().collect::<HashSet<_>>().len() != evidence_ids.len()
            || !self.references_are_valid(evidence_ids, EvidenceStatus::Inferred, 0, now as f64)
        {
            return Err(SelfModelError::InvalidEvidence);
        }
        self.error_count = self.error_count.saturating_add(1);
        Ok(self.error_count)
    }

    /// Count a correction only when it is backed by existing, timestamp-valid evidence.
    pub fn record_verified_correction(
        &mut self,
        character_id: &CharacterId,
        evidence_ids: &[String],
        now: i64,
    ) -> Result<u64, SelfModelError> {
        if self.character_id.as_ref() != Some(character_id) {
            return Err(SelfModelError::ScopeMismatch);
        }
        if now < 0 {
            return Err(SelfModelError::InvalidTimestamp);
        }
        if evidence_ids.is_empty()
            || evidence_ids.len() > MAX_EVIDENCE_REFERENCES
            || evidence_ids.iter().collect::<HashSet<_>>().len() != evidence_ids.len()
            || !self.references_are_valid(evidence_ids, EvidenceStatus::Verified, now, now as f64)
        {
            return Err(SelfModelError::InvalidEvidence);
        }
        self.verified_corrections = self.verified_corrections.saturating_add(1);
        Ok(self.verified_corrections)
    }

    /// Publish an evidence-backed reflection under a cooldown and a fixed 24-hour budget window.
    /// The update is atomic: invalid, repeated, or rate-limited hints do not mutate state.
    pub fn publish_reflection(
        &mut self,
        character_id: &CharacterId,
        hint: ReflectionHint,
        now: i64,
    ) -> Result<(), SelfModelError> {
        if self.character_id.as_ref() != Some(character_id) {
            return Err(SelfModelError::ScopeMismatch);
        }
        if now < 0 {
            return Err(SelfModelError::InvalidTimestamp);
        }
        if !hint.validate(now)
            || hint.evidence_ids.len() > MAX_REFLECTION_EVIDENCE_REFERENCES
            || hint.evidence_ids.iter().collect::<HashSet<_>>().len() != hint.evidence_ids.len()
            || !self.references_are_valid(&hint.evidence_ids, EvidenceStatus::Inferred, 0, now as f64)
        {
            return Err(SelfModelError::InvalidEvidence);
        }
        let evidence_by_id: HashMap<&str, &CapabilityEvidence> =
            self.evidence.iter().map(|item| (item.id.as_str(), item)).collect();
        if hint.evidence_ids.iter().any(|id| {
            evidence_by_id.get(id.as_str()).is_none_or(|evidence| evidence.observed_at > hint.created_at)
        }) {
            return Err(SelfModelError::InvalidEvidence);
        }
        if self.reflection_window_count > 0
            && now.saturating_sub(self.last_reflection_at) < REFLECTION_COOLDOWN_SECONDS
        {
            return Err(SelfModelError::RateLimited);
        }
        let window_is_current = self.reflection_window_count > 0
            && now.saturating_sub(self.reflection_window_started_at) < REFLECTION_WINDOW_SECONDS;
        if window_is_current && self.reflection_window_count >= MAX_REFLECTIONS_PER_WINDOW {
            return Err(SelfModelError::RateLimited);
        }
        let mut current_ids = hint.evidence_ids.clone();
        current_ids.sort();
        if window_is_current && self.reflection_evidence_history.iter().any(|saved| {
            let mut saved_ids = saved.clone();
            saved_ids.sort();
            saved_ids == current_ids
        }) {
            return Err(SelfModelError::RecursiveReflection);
        }

        if !window_is_current {
            self.reflection_window_started_at = now;
            self.reflection_window_count = 0;
            self.reflection_evidence_history.clear();
        }
        self.reflection_window_count = self.reflection_window_count.saturating_add(1);
        self.last_reflection_at = now;
        self.last_reflection_evidence_ids = hint.evidence_ids.clone();
        self.reflection_evidence_history.push(hint.evidence_ids.clone());
        self.active_hint = Some(hint);
        Ok(())
    }

    /// Expire a reflection at its exact expiry boundary; retain counters to prevent loops.
    pub fn expire_reflection(&mut self, now: i64) -> Result<bool, SelfModelError> {
        if now < 0 {
            return Err(SelfModelError::InvalidTimestamp);
        }
        if self.active_hint.as_ref().is_some_and(|hint| hint.expires_at <= now) {
            self.active_hint = None;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn capability_status(
        &self,
        capability: &str,
        now: f64,
    ) -> Option<EvidenceStatus> {
        let estimate = self.capabilities.iter().find(|item| {
            item.capability.eq_ignore_ascii_case(capability)
        })?;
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

    // An unbound model is accepted only inside a snapshot whose enclosing character ID
    // has already been checked; restore then binds it before the state becomes live.
    pub fn validate_for(&self, character_id: &CharacterId, now: f64) -> bool {
        self.character_id.as_ref().is_none_or(|owner| owner == character_id)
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
            || self.reflection_evidence_history.iter().any(|ids| ids.is_empty() || ids.len() > MAX_REFLECTION_EVIDENCE_REFERENCES || ids.iter().collect::<HashSet<_>>().len() != ids.len())
            || self.last_reflection_evidence_ids.iter().any(|id| id.trim().is_empty() || id.len() > 96)
            || self.last_reflection_evidence_ids.iter().collect::<HashSet<_>>().len() != self.last_reflection_evidence_ids.len()
            || self.last_reflection_at as f64 > now
            || self.reflection_window_started_at as f64 > now
            || (self.reflection_window_count == 0
                && (self.reflection_window_started_at != 0
                    || self.last_reflection_at != 0
                    || !self.last_reflection_evidence_ids.is_empty()))
            || (self.reflection_window_count > 0
                && (self.last_reflection_at < self.reflection_window_started_at
                    || self.reflection_evidence_history.last() != Some(&self.last_reflection_evidence_ids)))
            || !self.capabilities.iter().all(|item| item.validate_at_time(now))
            || !self.limits.iter().all(|item| item.validate_at_time(now))
            || self.active_hint.as_ref().is_some_and(|hint| !hint.validate_at_time(now))
        {
            return false;
        }

        let evidence_by_id: HashMap<&str, &CapabilityEvidence> =
            self.evidence.iter().map(|item| (item.id.as_str(), item)).collect();
        if evidence_by_id.len() != self.evidence.len()
            || !self.evidence.iter().all(|item| item.validate_at_time(now))
        {
            return false;
        }

        if require_reflection_evidence {
            if let Some(hint) = self.active_hint.as_ref() {
                if hint.evidence_ids != self.last_reflection_evidence_ids
                || !self.references_are_valid(&hint.evidence_ids, EvidenceStatus::Inferred, 0, now)
                || hint.evidence_ids.iter().any(|id| {
                    evidence_by_id.get(id.as_str()).is_none_or(|evidence| evidence.observed_at > hint.created_at)
                })
                {
                    return false;
                }
            }
        }
        if require_reflection_evidence && !self.last_reflection_evidence_ids.is_empty()
            && self.last_reflection_evidence_ids.iter().any(|id| !evidence_by_id.contains_key(id.as_str()))
        {
            return false;
        }
        if require_reflection_evidence && self.reflection_evidence_history.iter().flatten().any(|id| !evidence_by_id.contains_key(id.as_str())) {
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
        let evidence_by_id: HashMap<&str, &CapabilityEvidence> =
            self.evidence.iter().map(|item| (item.id.as_str(), item)).collect();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflection_requires_evidence_and_expires() {
        let hint = ReflectionHint {
            text: "Check tool result before claiming success".into(),
            evidence_ids: vec!["event-1".into()],
            created_at: 10,
            expires_at: 100,
        };
        assert!(hint.validate(50));
        assert!(!hint.validate(101));
        let unsupported = ReflectionHint {
            evidence_ids: vec![],
            ..hint
        };
        assert!(!unsupported.validate(50));
    }

    #[test]
    fn self_model_rejects_future_evidence_and_future_reflection_creation() {
        let capability = CapabilityEstimate {
            capability: "tool_verification".into(),
            confidence: 0.9,
            evidence_count: 2,
            evidence_status: EvidenceStatus::Verified,
            evidence_ids: vec!["event-1".into()],
            last_verified_at: 101,
        };
        let future_hint = ReflectionHint {
            text: "Check the latest tool result".into(),
            evidence_ids: vec!["event-2".into()],
            created_at: 101,
            expires_at: 200,
        };
        assert!(!capability.validate_at_time(100.0));
        assert!(!future_hint.validate(100));

        let model = SelfModel {
            character_id: Some(CharacterId::new("kira").unwrap()),
            capabilities: vec![capability],
            active_hint: None,
            uncertainty_count: 0,
            verified_corrections: 0,
            ..SelfModel::default()
        };
        assert!(!model.validate(100));
    }

    #[test]
    fn self_model_deserialization_rejects_unknown_fields() {
        let payload = r#"{
            "character_id": "kira",
            "evidence": [],
            "capabilities": [],
            "limits": [],
            "active_hint": null,
            "uncertainty_count": 0,
            "verified_corrections": 0,
            "unexpected": true
        }"#;
        assert!(serde_json::from_str::<SelfModel>(payload).is_err());
    }

    #[test]
    fn fractional_time_rejects_expired_reflection_and_future_evidence() {
        let capability = CapabilityEstimate {
            capability: "tool_verification".into(),
            confidence: 0.9,
            evidence_count: 1,
            evidence_status: EvidenceStatus::Verified,
            evidence_ids: vec!["event-4".into()],
            last_verified_at: 101,
        };
        let expired_hint = ReflectionHint {
            text: "This hint expires at the integer boundary".into(),
            evidence_ids: vec!["event-4".into()],
            created_at: 90,
            expires_at: 100,
        };
        assert!(!capability.validate_at_time(100.5));
        assert!(!expired_hint.validate_at_time(100.5));
    }

    #[test]
    fn legacy_unreferenced_capability_is_downgraded_to_unknown() {
        let payload = r#"{
            "capability": "tool_verification",
            "confidence": 0.9,
            "evidence_count": 2,
            "evidence_status": "verified",
            "last_verified_at": 101
        }"#;
        let estimate: CapabilityEstimate = serde_json::from_str(payload).unwrap();
        assert_eq!(estimate.evidence_status, EvidenceStatus::Unknown);
        assert_eq!(estimate.confidence, 0.0);
        assert_eq!(estimate.evidence_count, 0);
        assert_eq!(estimate.last_verified_at, 0);
    }
}
