use super::{
    CapabilityEvidence, EvidenceStatus, SelfModel, SelfModelError, MAX_EVIDENCE_REFERENCES,
    MAX_REFLECTIONS_PER_WINDOW, MAX_REFLECTION_EVIDENCE_REFERENCES, MAX_REFLECTION_HINT_CHARS,
    MAX_REFLECTION_TTL_SECONDS, REFLECTION_COOLDOWN_SECONDS, REFLECTION_WINDOW_SECONDS,
};
use crate::identity::CharacterId;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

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
        now.is_finite()
            && now >= 0.0
            && !self.text.trim().is_empty()
            && self.text.chars().count() <= MAX_REFLECTION_HINT_CHARS
            && !self.evidence_ids.is_empty()
            && self.evidence_ids.len() <= MAX_REFLECTION_EVIDENCE_REFERENCES
            && self
                .evidence_ids
                .iter()
                .all(|id| !id.trim().is_empty() && id.len() <= crate::policy::MAX_EVIDENCE_ID_CHARS)
            && self.evidence_ids.iter().collect::<HashSet<_>>().len() == self.evidence_ids.len()
            && self.created_at >= 0
            && self.expires_at > self.created_at
            && self.expires_at.saturating_sub(self.created_at) <= MAX_REFLECTION_TTL_SECONDS
            && self.created_at as f64 <= now
            && now < self.expires_at as f64
    }
}

impl SelfModel {
    pub(super) fn sanitize_legacy_reflection(&mut self) {
        let evidence_by_id: HashMap<&str, &CapabilityEvidence> = self
            .evidence
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect();
        let invalid_hint = self.active_hint.as_ref().is_some_and(|hint| {
            hint.evidence_ids.iter().any(|id| {
                evidence_by_id
                    .get(id.as_str())
                    .is_none_or(|evidence| evidence.observed_at > hint.created_at)
            })
        });
        let invalid_history = self
            .reflection_evidence_history
            .iter()
            .flatten()
            .any(|id| !evidence_by_id.contains_key(id.as_str()));
        let invalid_last = self
            .last_reflection_evidence_ids
            .iter()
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

    /// Record an uncertainty event without retaining model reasoning or private chain-of-thought.
    pub fn record_uncertainty(
        &mut self,
        character_id: &CharacterId,
    ) -> Result<u64, SelfModelError> {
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
            || !self.references_are_valid(
                &hint.evidence_ids,
                EvidenceStatus::Inferred,
                0,
                now as f64,
            )
        {
            return Err(SelfModelError::InvalidEvidence);
        }
        let evidence_by_id: HashMap<&str, &CapabilityEvidence> = self
            .evidence
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect();
        if hint.evidence_ids.iter().any(|id| {
            evidence_by_id
                .get(id.as_str())
                .is_none_or(|evidence| evidence.observed_at > hint.created_at)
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
        if window_is_current
            && self.reflection_evidence_history.iter().any(|saved| {
                let mut saved_ids = saved.clone();
                saved_ids.sort();
                saved_ids == current_ids
            })
        {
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
        self.reflection_evidence_history
            .push(hint.evidence_ids.clone());
        self.active_hint = Some(hint);
        Ok(())
    }

    /// Expire a reflection at its exact expiry boundary; retain counters to prevent loops.
    pub fn expire_reflection(&mut self, now: i64) -> Result<bool, SelfModelError> {
        if now < 0 {
            return Err(SelfModelError::InvalidTimestamp);
        }
        if self
            .active_hint
            .as_ref()
            .is_some_and(|hint| hint.expires_at <= now)
        {
            self.active_hint = None;
            return Ok(true);
        }
        Ok(false)
    }
}
