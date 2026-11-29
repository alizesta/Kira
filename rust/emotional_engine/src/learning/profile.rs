//! Live learning state of one character: bounded trait drift, history and rollback.
use super::{
    category_key, trait_effects, ChangeCause, FeedbackEvidence, LearnedProfile, LearningError,
    LearningPolicy, ProfileRevision, ProfileSnapshot, DEFAULT_BASELINE,
};
use crate::events::FeedbackCategory;
use crate::identity::CharacterId;
use std::collections::{BTreeMap, VecDeque};

/// One trait movement caused by an adjustment. `after == before` when the band clamped it.
#[derive(Clone, Debug, PartialEq)]
pub struct TraitChange {
    pub name: &'static str,
    pub before: f64,
    pub after: f64,
}

/// Result of offering one piece of feedback evidence to the learning profile.
#[derive(Clone, Debug, PartialEq)]
pub enum LearningOutcome {
    /// Confidence below the policy floor; nothing was recorded.
    BelowConfidence,
    /// The category is inside its cooldown window; nothing was recorded.
    CooldownActive,
    /// Counted, but the repetition threshold is not reached yet; no trait changed.
    Observed { count: u32 },
    /// Traits were adjusted and a new profile version was created.
    Adjusted {
        version: u64,
        changes: Vec<TraitChange>,
    },
}

/// Versioned learning profile bound to one `CharacterId`.
#[derive(Clone, Debug, PartialEq)]
pub struct LearningState {
    pub(super) owner: CharacterId,
    pub(super) policy: LearningPolicy,
    pub(super) baseline: BTreeMap<String, f64>,
    pub(super) revision: ProfileRevision,
    pub(super) profile: LearnedProfile,
    pub(super) history: VecDeque<ProfileSnapshot>,
}

impl LearningState {
    /// Create a baseline profile (version 0). Baseline values follow Python `_normalise_traits`:
    /// canonical keys only, missing or non-finite values fall back to the default, clamped to [0, 1].
    pub fn new(
        owner: CharacterId,
        baseline: &BTreeMap<String, f64>,
        policy: LearningPolicy,
    ) -> Result<Self, LearningError> {
        policy.validate()?;
        Ok(Self::build(owner, baseline, policy))
    }

    /// Baseline profile under the default (Python-parity) policy, which is always valid.
    pub fn with_defaults(owner: CharacterId, baseline: &BTreeMap<String, f64>) -> Self {
        Self::build(owner, baseline, LearningPolicy::default())
    }

    fn build(owner: CharacterId, baseline: &BTreeMap<String, f64>, policy: LearningPolicy) -> Self {
        let baseline: BTreeMap<String, f64> = DEFAULT_BASELINE
            .iter()
            .map(|(key, default)| {
                let value = baseline
                    .get(*key)
                    .copied()
                    .filter(|value| value.is_finite())
                    .unwrap_or(*default);
                ((*key).to_owned(), value.clamp(0.0, 1.0))
            })
            .collect();
        Self {
            owner,
            policy,
            profile: LearnedProfile {
                traits: baseline.clone(),
                evidence: BTreeMap::new(),
            },
            baseline,
            revision: ProfileRevision {
                version: 0,
                created_at: 0.0,
                cause: ChangeCause::Baseline,
            },
            history: VecDeque::new(),
        }
    }

    pub fn character_id(&self) -> &CharacterId {
        &self.owner
    }
    pub fn policy(&self) -> &LearningPolicy {
        &self.policy
    }
    pub fn baseline(&self) -> &BTreeMap<String, f64> {
        &self.baseline
    }
    pub fn traits(&self) -> &BTreeMap<String, f64> {
        &self.profile.traits
    }
    pub fn trait_value(&self, name: &str) -> Option<f64> {
        self.profile.traits.get(name).copied()
    }
    pub fn revision(&self) -> &ProfileRevision {
        &self.revision
    }
    pub fn version(&self) -> u64 {
        self.revision.version
    }
    pub fn evidence(&self, category: FeedbackCategory) -> Option<&super::FeedbackRecord> {
        self.profile.evidence.get(category_key(category))
    }
    /// Earlier versions available for rollback, oldest first.
    pub fn history(&self) -> impl Iterator<Item = &ProfileSnapshot> {
        self.history.iter()
    }

    /// Allowed band `(low, high)` of one trait: baseline ± `max_offset`, kept inside [0, 1].
    pub fn trait_bounds(&self, name: &str) -> Option<(f64, f64)> {
        self.baseline
            .get(name)
            .map(|base| self.bounds_around(*base))
    }

    pub(super) fn bounds_around(&self, base: f64) -> (f64, f64) {
        (
            (base - self.policy.max_offset).max(0.0),
            (base + self.policy.max_offset).min(1.0),
        )
    }

    pub(super) fn check_scope(&self, character_id: &CharacterId) -> Result<(), LearningError> {
        if &self.owner == character_id {
            Ok(())
        } else {
            Err(LearningError::ScopeMismatch)
        }
    }

    fn latest_timestamp(&self) -> f64 {
        self.profile
            .evidence
            .values()
            .filter_map(|record| record.last_at)
            .fold(self.revision.created_at, f64::max)
    }

    fn check_time(&self, now: f64) -> Result<(), LearningError> {
        if !now.is_finite() || now < 0.0 || now < self.latest_timestamp() {
            return Err(LearningError::InvalidTimestamp);
        }
        Ok(())
    }

    fn next_version(&self) -> Result<u64, LearningError> {
        self.revision
            .version
            .checked_add(1)
            .ok_or(LearningError::VersionOverflow)
    }

    fn remember(&mut self, revision: ProfileRevision, profile: LearnedProfile) {
        self.history
            .push_back(ProfileSnapshot { revision, profile });
        while self.history.len() > self.policy.max_history {
            self.history.pop_front();
        }
    }

    /// Offer one piece of explicit feedback evidence at an explicit timestamp.
    ///
    /// Invalid input is rejected without mutation. Valid evidence below the confidence floor or
    /// inside the category cooldown is ignored (also without mutation). Time may not move backwards
    /// relative to the newest recorded timestamp.
    pub fn record_feedback(
        &mut self,
        character_id: &CharacterId,
        evidence: FeedbackEvidence,
        now: f64,
    ) -> Result<LearningOutcome, LearningError> {
        self.check_scope(character_id)?;
        self.check_time(now)?;
        if !evidence.confidence.is_finite() || !(0.0..=1.0).contains(&evidence.confidence) {
            return Err(LearningError::InvalidEvidence);
        }
        if evidence.confidence < self.policy.min_confidence {
            return Ok(LearningOutcome::BelowConfidence);
        }
        let key = category_key(evidence.category);
        // Python treats `last_at == 0.0` as "never observed".
        let last_at = self
            .profile
            .evidence
            .get(key)
            .and_then(|record| record.last_at)
            .filter(|last| *last > 0.0);
        if last_at.is_some_and(|last| now - last < self.policy.cooldown_seconds) {
            return Ok(LearningOutcome::CooldownActive);
        }
        let next_version = self.next_version()?;

        let before = self.profile.clone();
        let record = self.profile.evidence.entry(key.to_owned()).or_default();
        record.count = record.count.saturating_add(1);
        record.last_at = Some(now);
        let count = record.count;
        if count < self.policy.repetition_threshold || count <= record.applied {
            return Ok(LearningOutcome::Observed { count });
        }
        record.applied = record.applied.saturating_add(1);

        let mut changes = Vec::new();
        for (name, raw_delta) in trait_effects(evidence.category) {
            let step = self.policy.max_step_delta;
            let delta = raw_delta.min(step).max(-step);
            let base = self.baseline.get(*name).copied().unwrap_or(0.0);
            let (low, high) = self.bounds_around(base);
            let current = self.profile.traits.get(*name).copied().unwrap_or(base);
            let after = (current + delta).min(high).max(low);
            self.profile.traits.insert((*name).to_owned(), after);
            changes.push(TraitChange {
                name,
                before: current,
                after,
            });
        }
        let previous = self.revision;
        self.remember(previous, before);
        self.revision = ProfileRevision {
            version: next_version,
            created_at: now,
            cause: ChangeCause::Feedback {
                category: evidence.category,
                confidence: evidence.confidence,
            },
        };
        Ok(LearningOutcome::Adjusted {
            version: next_version,
            changes,
        })
    }

    /// Restore the traits and evidence of an earlier version (data-level rollback).
    ///
    /// The restored data becomes a new, higher version; the pre-rollback profile stays in the
    /// bounded history, so a rollback can itself be undone. Other characters are not affected.
    pub fn rollback(
        &mut self,
        character_id: &CharacterId,
        target_version: u64,
        now: f64,
    ) -> Result<u64, LearningError> {
        self.check_scope(character_id)?;
        self.check_time(now)?;
        let target = self
            .history
            .iter()
            .find(|snapshot| snapshot.revision.version == target_version)
            .map(|snapshot| snapshot.profile.clone())
            .ok_or(LearningError::UnknownVersion(target_version))?;
        let next_version = self.next_version()?;
        let live = std::mem::replace(&mut self.profile, target);
        let previous = self.revision;
        self.remember(previous, live);
        self.revision = ProfileRevision {
            version: next_version,
            created_at: now,
            cause: ChangeCause::Rollback {
                restored_version: target_version,
            },
        };
        Ok(next_version)
    }

    /// Validate learned data against this state's baseline band and the Python evidence shape.
    pub(super) fn validate_profile(
        &self,
        profile: &LearnedProfile,
        now: f64,
    ) -> Result<(), LearningError> {
        let invalid = |reason: &str| Err(LearningError::InvalidPayload(reason.to_owned()));
        if profile.traits.len() != DEFAULT_BASELINE.len() {
            return invalid("trait set is not the canonical trait set");
        }
        for (name, value) in &profile.traits {
            let Some((low, high)) = self.trait_bounds(name) else {
                return invalid("unknown trait");
            };
            if !value.is_finite() || *value < low || *value > high {
                return invalid("trait outside its baseline band");
            }
        }
        for (key, record) in &profile.evidence {
            if FeedbackCategory::parse(key).is_none() {
                return invalid("unknown feedback category");
            }
            if record.applied > record.count {
                return invalid("applied count exceeds observed count");
            }
            if record
                .last_at
                .is_some_and(|at| !at.is_finite() || at < 0.0 || at > now)
            {
                return invalid("feedback timestamp out of range");
            }
        }
        Ok(())
    }

    /// Validate version metadata: finite, not in the future, cause consistent with the version.
    pub(super) fn validate_revision(
        revision: &ProfileRevision,
        now: f64,
    ) -> Result<(), LearningError> {
        let invalid = |reason: &str| Err(LearningError::InvalidPayload(reason.to_owned()));
        if !revision.created_at.is_finite()
            || revision.created_at < 0.0
            || revision.created_at > now
        {
            return invalid("revision timestamp out of range");
        }
        match revision.cause {
            ChangeCause::Baseline if revision.version == 0 => Ok(()),
            ChangeCause::Feedback { confidence, .. }
                if revision.version > 0
                    && confidence.is_finite()
                    && (0.0..=1.0).contains(&confidence) =>
            {
                Ok(())
            }
            ChangeCause::Rollback { restored_version }
                if revision.version > 0 && restored_version < revision.version =>
            {
                Ok(())
            }
            _ => invalid("revision cause does not match its version"),
        }
    }
}
