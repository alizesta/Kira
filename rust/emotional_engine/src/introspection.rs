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

pub const MAX_REFLECTION_HINT_CHARS: usize = crate::policy::MAX_REFLECTION_HINT_CHARS;
pub const MAX_TOOL_OBSERVATIONS: usize = crate::policy::MAX_TOOL_OBSERVATIONS;
pub const MAX_REFLECTION_TTL_SECONDS: i64 = crate::policy::MAX_REFLECTION_TTL_SECONDS;
pub const MAX_SELF_MODEL_EVIDENCE: usize = crate::policy::MAX_SELF_MODEL_EVIDENCE;
pub const MAX_CAPABILITY_ESTIMATES: usize = crate::policy::MAX_CAPABILITY_ESTIMATES;
pub const MAX_CAPABILITY_LIMITS: usize = crate::policy::MAX_CAPABILITY_LIMITS;
pub const MAX_EVIDENCE_REFERENCES: usize = crate::policy::MAX_EVIDENCE_REFERENCES;
pub const REFLECTION_COOLDOWN_SECONDS: i64 = crate::policy::REFLECTION_COOLDOWN_SECONDS;
pub const REFLECTION_WINDOW_SECONDS: i64 = crate::policy::REFLECTION_WINDOW_SECONDS;
pub const MAX_REFLECTIONS_PER_WINDOW: u32 = crate::policy::MAX_REFLECTIONS_PER_WINDOW;
pub const MAX_REFLECTION_EVIDENCE_REFERENCES: usize =
    crate::policy::MAX_REFLECTION_EVIDENCE_REFERENCES;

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

    /// Bind a snapshot model and discard only this component when its evidence is invalid.
    ///
    /// Emotional state, relationship, memories and learning live outside SelfModel and are
    /// deliberately untouched by this recovery path.
    pub(crate) fn repair_for_restore(
        mut self,
        character_id: &CharacterId,
        now: f64,
    ) -> (Self, bool) {
        if self.bind_to(character_id) && self.validate_at_time(now) {
            (self, false)
        } else {
            (SelfModel::for_character(character_id.clone()), true)
        }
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

    /// Limits whose evidence still holds at `now`; stale or unknown entries are not projected.
    pub(crate) fn current_limits(&self, now: f64) -> Vec<String> {
        self.limits
            .iter()
            .filter(|limit| {
                limit.evidence_status != EvidenceStatus::Unknown
                    && limit.validate_at_time(now)
                    && self.references_are_valid(
                        &limit.evidence_ids,
                        limit.evidence_status,
                        limit.last_verified_at,
                        now,
                    )
            })
            .map(|limit| limit.capability.clone())
            .collect()
    }

    /// The active hint, only while it is unexpired and all of its evidence still exists.
    pub(crate) fn current_hint(&self, now: f64) -> Option<ReflectionHint> {
        self.active_hint
            .as_ref()
            .filter(|hint| {
                hint.validate_at_time(now)
                    && self.references_are_valid(&hint.evidence_ids, EvidenceStatus::Inferred, 0, now)
            })
            .cloned()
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

/// Normalized tool observation supplied by the orchestration facade.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolEvidenceInput {
    pub status: String,
    pub tool: String,
    pub capability: String,
    pub confidence: Option<f64>,
    pub limit: String,
    pub limit_confidence: Option<f64>,
}

/// Counts and reflection result produced by the self-model evidence policy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolEvidenceOutcome {
    pub evidence: usize,
    pub capabilities: usize,
    pub limits: usize,
    pub errors: usize,
    pub hint: Option<String>,
}

impl SelfModel {
    /// Apply bounded tool evidence and optional reflection policy to this staged model.
    pub fn observe_tool_evidence(
        &mut self,
        character_id: &CharacterId,
        tools: &[ToolEvidenceInput],
        hint_text: &str,
        hint_signature: &str,
        now: i64,
    ) -> Result<ToolEvidenceOutcome, SelfModelError> {
        let hint_text: String = hint_text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(MAX_REFLECTION_HINT_CHARS)
            .collect();
        let tools = tools.iter().take(MAX_TOOL_OBSERVATIONS).collect::<Vec<_>>();
        if tools.is_empty() && hint_text.is_empty() {
            return Ok(ToolEvidenceOutcome::default());
        }

        let mut taken: HashSet<String> = self.evidence.iter().map(|item| item.id.clone()).collect();
        let mut added: Vec<CapabilityEvidence> = Vec::new();
        let mut failed_ids: Vec<String> = Vec::new();
        let mut reflection_ids: Vec<String> = Vec::new();
        let mut capability_updates: Vec<CapabilityEstimate> = Vec::new();
        let mut limit_updates: Vec<CapabilityLimit> = Vec::new();

        let make_id = |kind: &str, index: usize, label: &str, taken: &mut HashSet<String>| {
            let clean: String = label
                .chars()
                .map(|ch| {
                    if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | ':' | '-') {
                        ch
                    } else {
                        '-'
                    }
                })
                .take(40)
                .collect::<String>()
                .trim_matches('-')
                .to_owned();
            let clean = if clean.is_empty() {
                "x".to_owned()
            } else {
                clean
            };
            let base = format!("{kind}:{now}:{index}:{clean}");
            let mut candidate = base.clone();
            let mut counter = 1usize;
            while taken.contains(&candidate) {
                counter += 1;
                candidate = format!("{base}#{counter}");
            }
            taken.insert(candidate.clone());
            candidate
        };
        let read_confidence = |value: Option<f64>, default: f64| -> f64 {
            let parsed = value.unwrap_or(default);
            if parsed.is_finite() && parsed > 0.0 && parsed <= 1.0 {
                parsed
            } else {
                0.0
            }
        };

        for (index, tool) in tools.iter().enumerate() {
            let status = tool.status.to_lowercase();
            let failed = matches!(
                status.as_str(),
                "error" | "denied" | "bad_args" | "unknown_tool"
            );
            let label = if tool.tool.is_empty() {
                "x"
            } else {
                tool.tool.as_str()
            };
            let evidence_id = make_id("tool", index, label, &mut taken);
            added.push(CapabilityEvidence {
                id: evidence_id.clone(),
                source: EvidenceSource::ToolResult,
                observed_at: now,
            });
            if failed {
                failed_ids.push(evidence_id.clone());
            } else if reflection_ids.len() < MAX_REFLECTION_EVIDENCE_REFERENCES {
                reflection_ids.push(evidence_id.clone());
            }

            let capability: String = tool
                .capability
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(64)
                .collect();
            if !capability.is_empty() && !failed {
                let confidence = read_confidence(tool.confidence, 0.5);
                if confidence > 0.0 {
                    let previous = self
                        .capabilities
                        .iter()
                        .find(|item| item.capability.eq_ignore_ascii_case(&capability));
                    if !previous
                        .is_some_and(|item| item.evidence_status == EvidenceStatus::Verified)
                    {
                        let mut ids = previous
                            .map(|item| item.evidence_ids.clone())
                            .unwrap_or_default();
                        if !ids.contains(&evidence_id) {
                            ids.push(evidence_id.clone());
                        }
                        if ids.len() > MAX_EVIDENCE_REFERENCES {
                            let excess = ids.len() - MAX_EVIDENCE_REFERENCES;
                            ids.drain(0..excess);
                        }
                        capability_updates.push(CapabilityEstimate {
                            capability: capability.clone(),
                            confidence,
                            evidence_count: ids.len() as u32,
                            evidence_status: EvidenceStatus::Inferred,
                            evidence_ids: ids,
                            last_verified_at: 0,
                        });
                    }
                }
            }

            let limit_description: String = tool
                .limit
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(180)
                .collect();
            if !capability.is_empty() && !limit_description.is_empty() {
                let confidence = read_confidence(tool.limit_confidence, 0.5);
                if confidence > 0.0 {
                    let previous = self.limits.iter().find(|item| {
                        item.capability.eq_ignore_ascii_case(&capability)
                            && item.description.eq_ignore_ascii_case(&limit_description)
                    });
                    if !previous
                        .is_some_and(|item| item.evidence_status == EvidenceStatus::Verified)
                    {
                        let mut ids = previous
                            .map(|item| item.evidence_ids.clone())
                            .unwrap_or_default();
                        if !ids.contains(&evidence_id) {
                            ids.push(evidence_id.clone());
                        }
                        if ids.len() > MAX_EVIDENCE_REFERENCES {
                            let excess = ids.len() - MAX_EVIDENCE_REFERENCES;
                            ids.drain(0..excess);
                        }
                        limit_updates.push(CapabilityLimit {
                            capability: capability.clone(),
                            description: limit_description,
                            confidence,
                            evidence_status: EvidenceStatus::Inferred,
                            evidence_ids: ids,
                            last_verified_at: 0,
                        });
                    }
                }
            }
        }

        if !hint_text.is_empty() && reflection_ids.is_empty() {
            let signature = if hint_signature.is_empty() {
                "reply"
            } else {
                hint_signature
            };
            let evidence_id = make_id("reply", now as usize, signature, &mut taken);
            added.push(CapabilityEvidence {
                id: evidence_id.clone(),
                source: EvidenceSource::DirectObservation,
                observed_at: now,
            });
            reflection_ids.push(evidence_id);
        }

        let overflow = self
            .evidence
            .len()
            .saturating_add(added.len())
            .saturating_sub(MAX_SELF_MODEL_EVIDENCE);
        if overflow > 0 {
            let mut referenced = HashSet::<String>::new();
            for item in &self.capabilities {
                referenced.extend(item.evidence_ids.iter().cloned());
            }
            for item in &self.limits {
                referenced.extend(item.evidence_ids.iter().cloned());
            }
            if let Some(hint) = &self.active_hint {
                referenced.extend(hint.evidence_ids.iter().cloned());
            }
            referenced.extend(self.last_reflection_evidence_ids.iter().cloned());
            for group in &self.reflection_evidence_history {
                referenced.extend(group.iter().cloned());
            }
            let mut remaining = overflow;
            self.evidence.retain(|item| {
                if remaining > 0 && !referenced.contains(&item.id) {
                    remaining -= 1;
                    false
                } else {
                    true
                }
            });
            if remaining > 0 {
                return Err(SelfModelError::CapacityExceeded);
            }
        }

        for evidence in added.iter().cloned() {
            self.record_evidence(evidence, now)?;
        }
        for estimate in capability_updates.iter().cloned() {
            self.set_capability(estimate, now as f64)?;
        }
        for limit in limit_updates.iter().cloned() {
            self.set_limit(limit, now as f64)?;
        }
        if !failed_ids.is_empty() {
            self.record_error(
                character_id,
                &failed_ids
                    .iter()
                    .take(MAX_EVIDENCE_REFERENCES)
                    .cloned()
                    .collect::<Vec<_>>(),
                now,
            )?;
        }

        let mut hint_outcome = None;
        if !hint_text.is_empty() {
            let hint = ReflectionHint {
                text: hint_text,
                evidence_ids: reflection_ids,
                created_at: now,
                expires_at: now.saturating_add(MAX_REFLECTION_TTL_SECONDS),
            };
            hint_outcome = Some(match self.publish_reflection(character_id, hint, now) {
                Ok(()) => "published".to_owned(),
                Err(error) => format!("rejected: {error}"),
            });
        }

        Ok(ToolEvidenceOutcome {
            evidence: added.len(),
            capabilities: capability_updates.len(),
            limits: limit_updates.len(),
            errors: if failed_ids.is_empty() { 0 } else { 1 },
            hint: hint_outcome,
        })
    }
}

#[cfg(test)]
mod tool_evidence_tests {
    use super::*;

    #[test]
    fn tool_evidence_policy_records_inferred_capability() {
        let id = CharacterId::new("kira".to_owned()).expect("valid character id");
        let mut model = SelfModel::for_character(id.clone());
        let tool = ToolEvidenceInput {
            status: "ok".to_owned(),
            tool: "calendar".to_owned(),
            capability: "schedule lookup".to_owned(),
            confidence: Some(0.75),
            limit: "read only".to_owned(),
            limit_confidence: Some(0.6),
        };

        let outcome = model
            .observe_tool_evidence(&id, &[tool], "", "", 100)
            .expect("tool evidence should be accepted");

        assert_eq!(outcome.evidence, 1);
        assert_eq!(outcome.capabilities, 1);
        assert_eq!(outcome.limits, 1);
        assert_eq!(outcome.errors, 0);
        assert_eq!(
            model.capabilities[0].evidence_status,
            EvidenceStatus::Inferred
        );
        assert_eq!(model.limits[0].evidence_status, EvidenceStatus::Inferred);
    }

    #[test]
    fn user_confirmed_capability_records_verified_evidence() {
        let id = CharacterId::new("mika".to_owned()).expect("valid character id");
        let mut model = SelfModel::for_character(id.clone());

        let outcome = model
            .record_user_confirmed_capability(
                &id,
                "calendar management",
                "user:confirmation:1",
                200,
                0.95,
                Some("cannot edit external calendars"),
                true,
            )
            .expect("confirmed evidence should be accepted");

        assert_eq!(outcome.capability, "calendar management");
        assert!(outcome.limit_recorded);
        assert!(outcome.correction_recorded);
        assert!(model.is_capability_verified("calendar management", 200.0));
        assert_eq!(model.verified_corrections, 1);
    }

    #[test]
    fn failed_tool_evidence_does_not_infer_capability() {
        let id = CharacterId::new("ren".to_owned()).expect("valid character id");
        let mut model = SelfModel::for_character(id.clone());
        let tool = ToolEvidenceInput {
            status: "denied".to_owned(),
            tool: "filesystem".to_owned(),
            capability: "write files".to_owned(),
            confidence: Some(0.9),
            limit: String::new(),
            limit_confidence: None,
        };

        let outcome = model
            .observe_tool_evidence(&id, &[tool], "", "", 100)
            .expect("failed tool evidence should be recorded");

        assert_eq!(outcome.evidence, 1);
        assert_eq!(outcome.capabilities, 0);
        assert_eq!(outcome.errors, 1);
        assert!(model.capabilities.is_empty());
        assert_eq!(model.error_count, 1);
    }
}

pub const MAX_CAPABILITY_NAME_CHARS: usize = 64;
pub const MAX_EVIDENCE_ID_CHARS: usize = 96;
pub const MAX_LIMIT_DESCRIPTION_CHARS: usize = 180;

#[derive(Clone, Debug, PartialEq)]
pub struct UserConfirmedCapabilityOutcome {
    pub capability: String,
    pub evidence_id: String,
    pub limit_recorded: bool,
    pub correction_recorded: bool,
}

impl SelfModel {
    /// Apply explicitly user-confirmed capability evidence and optional correction atomically.
    #[allow(clippy::too_many_arguments)]
    pub fn record_user_confirmed_capability(
        &mut self,
        character_id: &CharacterId,
        capability: &str,
        evidence_id: &str,
        now: i64,
        confidence: f64,
        limit: Option<&str>,
        correction: bool,
    ) -> Result<UserConfirmedCapabilityOutcome, SelfModelError> {
        if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) || confidence == 0.0 {
            return Err(SelfModelError::InvalidCapability);
        }
        let name: String = capability
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(MAX_CAPABILITY_NAME_CHARS)
            .collect();
        let key = evidence_id.trim();
        let description: String = limit
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(MAX_LIMIT_DESCRIPTION_CHARS)
            .collect();
        if name.is_empty() || key.is_empty() || key.len() > MAX_EVIDENCE_ID_CHARS {
            return Err(SelfModelError::InvalidEvidence);
        }
        if self.evidence.iter().any(|item| item.id == key) {
            return Err(SelfModelError::DuplicateEvidence);
        }
        self.record_evidence(
            CapabilityEvidence {
                id: key.to_owned(),
                source: EvidenceSource::UserConfirmation,
                observed_at: now,
            },
            now,
        )?;

        let mut evidence_ids = self
            .capabilities
            .iter()
            .find(|item| item.capability.eq_ignore_ascii_case(&name))
            .map(|item| item.evidence_ids.clone())
            .unwrap_or_default();
        if !evidence_ids.iter().any(|saved| saved == key) {
            evidence_ids.push(key.to_owned());
        }
        if evidence_ids.len() > MAX_EVIDENCE_REFERENCES {
            let excess = evidence_ids.len() - MAX_EVIDENCE_REFERENCES;
            evidence_ids.drain(0..excess);
        }
        self.set_capability(
            CapabilityEstimate {
                capability: name.clone(),
                confidence,
                evidence_count: evidence_ids.len() as u32,
                evidence_status: EvidenceStatus::Verified,
                evidence_ids,
                last_verified_at: now,
            },
            now as f64,
        )?;

        if !description.is_empty() {
            let mut limit_ids = self
                .limits
                .iter()
                .find(|item| {
                    item.capability.eq_ignore_ascii_case(&name)
                        && item.description.eq_ignore_ascii_case(&description)
                })
                .map(|item| item.evidence_ids.clone())
                .unwrap_or_default();
            if !limit_ids.iter().any(|saved| saved == key) {
                limit_ids.push(key.to_owned());
            }
            if limit_ids.len() > MAX_EVIDENCE_REFERENCES {
                let excess = limit_ids.len() - MAX_EVIDENCE_REFERENCES;
                limit_ids.drain(0..excess);
            }
            self.set_limit(
                CapabilityLimit {
                    capability: name.clone(),
                    description: description.clone(),
                    confidence,
                    evidence_status: EvidenceStatus::Verified,
                    evidence_ids: limit_ids,
                    last_verified_at: now,
                },
                now as f64,
            )?;
        }
        if correction {
            self.record_verified_correction(character_id, &[key.to_owned()], now)?;
        }

        Ok(UserConfirmedCapabilityOutcome {
            capability: name,
            evidence_id: key.to_owned(),
            limit_recorded: !description.is_empty(),
            correction_recorded: correction,
        })
    }
}

#[cfg(test)]
mod projection_validation_tests {
    use super::*;

    #[test]
    fn limits_and_hints_without_evidence_are_not_projected() {
        let id = CharacterId::new("kira".to_owned()).expect("valid character id");
        let mut model = SelfModel::for_character(id.clone());
        let tool = ToolEvidenceInput {
            status: "ok".to_owned(),
            tool: "calendar".to_owned(),
            capability: "schedule lookup".to_owned(),
            confidence: Some(0.75),
            limit: "read only".to_owned(),
            limit_confidence: Some(0.6),
        };
        model.observe_tool_evidence(&id, &[tool], "", "", 100).expect("accepted");
        let ids = vec![model.evidence[0].id.clone()];
        model.active_hint = Some(ReflectionHint {
            text: "check the date".to_owned(),
            evidence_ids: ids,
            created_at: 100,
            expires_at: 200,
        });
        assert!(!model.current_limits(150.0).is_empty());
        assert!(model.current_hint(150.0).is_some());
        assert!(model.current_hint(200.0).is_none());
        model.evidence.clear();
        assert!(model.current_limits(150.0).is_empty());
        assert!(model.current_hint(150.0).is_none());
    }
}
