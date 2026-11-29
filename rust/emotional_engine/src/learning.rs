//! Character-owned adaptive learning: bounded trait drift from explicit user feedback.
//!
//! Python baseline (`kira/character/{traits,learning}.py`, `kira/emotion/runtime.py::observe_feedback`):
//! offsets stay within ±0.12 of the profile baseline, a category must be observed twice before it
//! changes a trait, and the same category is ignored for 8 hours after each counted observation.
//! Rust adds explicit, tested guards on top of that baseline: a per-update delta cap, a minimum
//! evidence confidence, bounded versioned history and data-level rollback.
//!
//! Every learned value belongs to exactly one `CharacterId`. Learning never touches identity,
//! emotion, relationship or memory state; it only moves the character's own trait values.
mod codec;
mod profile;

pub use profile::{LearningOutcome, LearningState, TraitChange};

use crate::events::FeedbackCategory;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

/// Schema version of the serialized learning profile.
pub const LEARNING_SCHEMA: u32 = 1;

/// Canonical trait keys and fallback baseline (Python `BASE_TRAITS`).
pub const DEFAULT_BASELINE: [(&str, f64); 10] = [
    ("playfulness", 0.78),
    ("warmth", 0.76),
    ("curiosity", 0.72),
    ("confidence", 0.78),
    ("assertiveness", 0.62),
    ("teasing", 0.68),
    ("empathy", 0.84),
    ("independence", 0.58),
    ("patience", 0.70),
    ("carefulness", 0.76),
];

/// Trait deltas applied by one qualifying feedback category (Python `TRAIT_LEARNING_RULES`).
pub fn trait_effects(category: FeedbackCategory) -> &'static [(&'static str, f64)] {
    match category {
        FeedbackCategory::LikedTeasing => &[("teasing", 0.010), ("playfulness", 0.006)],
        FeedbackCategory::DislikedTeasing => &[
            ("teasing", -0.012),
            ("playfulness", -0.006),
            ("patience", 0.004),
        ],
        FeedbackCategory::LikedSupport => &[("warmth", 0.008), ("empathy", 0.010)],
        FeedbackCategory::DislikedFormality => &[("warmth", 0.004), ("playfulness", 0.004)],
        FeedbackCategory::LikedCuriosity => &[("curiosity", 0.010)],
        FeedbackCategory::AccuracyCorrection => &[("carefulness", 0.012), ("confidence", -0.004)],
    }
}

/// Stable storage key for a feedback category (matches the Python category names).
pub(crate) fn category_key(category: FeedbackCategory) -> &'static str {
    match category {
        FeedbackCategory::DislikedTeasing => "disliked_teasing",
        FeedbackCategory::LikedTeasing => "liked_teasing",
        FeedbackCategory::LikedSupport => "liked_support",
        FeedbackCategory::DislikedFormality => "disliked_formality",
        FeedbackCategory::LikedCuriosity => "liked_curiosity",
        FeedbackCategory::AccuracyCorrection => "accuracy_correction",
    }
}

/// Explicit learning policy. The defaults reproduce the Python baseline; the delta cap and the
/// confidence floor are Rust-only guards that do not change behavior for Python-detected feedback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LearningPolicy {
    /// Maximum distance a learned trait may move from its baseline (Python: 0.12).
    pub max_offset: f64,
    /// Maximum absolute change of one trait in one update (default equals the largest baseline rule).
    pub max_step_delta: f64,
    /// Counted observations of one category required before it adjusts traits (Python: 2).
    pub repetition_threshold: u32,
    /// Minimum evidence confidence. Direct explicit feedback carries 1.0; weaker, model-proposed
    /// evidence below this floor is never counted.
    pub min_confidence: f64,
    /// Seconds during which further feedback of the same category is ignored (Python: 8 hours).
    pub cooldown_seconds: f64,
    /// Number of earlier profile versions kept for rollback.
    pub max_history: usize,
}

impl Default for LearningPolicy {
    fn default() -> Self {
        Self {
            max_offset: 0.12,
            max_step_delta: 0.012,
            repetition_threshold: 2,
            min_confidence: 0.8,
            cooldown_seconds: 8.0 * 3600.0,
            max_history: 16,
        }
    }
}

impl LearningPolicy {
    pub fn validate(&self) -> Result<(), LearningError> {
        let finite = self.max_offset.is_finite()
            && self.max_step_delta.is_finite()
            && self.min_confidence.is_finite()
            && self.cooldown_seconds.is_finite();
        let valid = finite
            && self.max_offset > 0.0
            && self.max_offset <= 1.0
            && self.max_step_delta > 0.0
            && self.max_step_delta <= self.max_offset
            && self.repetition_threshold >= 1
            && (0.0..=1.0).contains(&self.min_confidence)
            && self.cooldown_seconds >= 0.0
            && (1..=64).contains(&self.max_history);
        if valid {
            Ok(())
        } else {
            Err(LearningError::InvalidPolicy)
        }
    }
}

/// One piece of typed feedback evidence. Free text is never stored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FeedbackEvidence {
    pub category: FeedbackCategory,
    /// Confidence in `[0, 1]` that the user really gave this feedback.
    pub confidence: f64,
}

impl FeedbackEvidence {
    /// Evidence from Python's explicit-feedback detector: a direct match is full confidence.
    pub fn explicit(category: FeedbackCategory) -> Self {
        Self {
            category,
            confidence: 1.0,
        }
    }
}

/// Counted observations for one feedback category.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackRecord {
    pub count: u32,
    pub applied: u32,
    pub last_at: Option<f64>,
}

/// The learned data of one character: trait values plus the evidence behind them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearnedProfile {
    pub traits: BTreeMap<String, f64>,
    pub evidence: BTreeMap<String, FeedbackRecord>,
}

/// What created a profile version.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChangeCause {
    /// The initial profile at the character's baseline.
    Baseline,
    /// A qualifying feedback observation adjusted traits.
    Feedback {
        category: FeedbackCategory,
        confidence: f64,
    },
    /// An earlier version was restored.
    Rollback { restored_version: u64 },
}

/// Version metadata of a learned profile.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRevision {
    pub version: u64,
    pub created_at: f64,
    pub cause: ChangeCause,
}

/// A previous profile version kept for rollback.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSnapshot {
    pub revision: ProfileRevision,
    pub profile: LearnedProfile,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LearningError {
    /// The caller's character does not own this learning profile.
    ScopeMismatch,
    /// A timestamp is non-finite, negative, in the future or earlier than recorded state.
    InvalidTimestamp,
    /// Evidence confidence is not a finite value in `[0, 1]`.
    InvalidEvidence,
    InvalidPolicy,
    /// The requested version is not (or no longer) in the bounded history.
    UnknownVersion(u64),
    VersionOverflow,
    /// A serialized profile failed validation; the live profile is unchanged.
    InvalidPayload(String),
}

impl fmt::Display for LearningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ScopeMismatch => f.write_str("learning profile belongs to another character"),
            Self::InvalidTimestamp => f.write_str("invalid learning timestamp"),
            Self::InvalidEvidence => f.write_str("invalid feedback evidence"),
            Self::InvalidPolicy => f.write_str("invalid learning policy"),
            Self::UnknownVersion(version) => write!(f, "learning version {version} is unavailable"),
            Self::VersionOverflow => f.write_str("learning version counter exhausted"),
            Self::InvalidPayload(reason) => write!(f, "invalid learning payload: {reason}"),
        }
    }
}

impl Error for LearningError {}
