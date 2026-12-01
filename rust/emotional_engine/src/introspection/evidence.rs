use super::MAX_EVIDENCE_REFERENCES;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashSet;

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
            && self.id.len() <= crate::policy::MAX_EVIDENCE_ID_CHARS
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
        let unique_ids: HashSet<&str> = self.evidence_ids.iter().map(String::as_str).collect();
        now.is_finite()
            && now >= 0.0
            && !self.capability.trim().is_empty()
            && self.capability.len() <= crate::policy::MAX_CAPABILITY_NAME_CHARS
            && self.confidence.is_finite()
            && (0.0..=1.0).contains(&self.confidence)
            && self.last_verified_at >= 0
            && self.evidence_ids.len() <= MAX_EVIDENCE_REFERENCES
            && unique_ids.len() == self.evidence_ids.len()
            && self
                .evidence_ids
                .iter()
                .all(|id| !id.trim().is_empty() && id.len() <= crate::policy::MAX_EVIDENCE_ID_CHARS)
            && self.evidence_count as usize == self.evidence_ids.len()
            && match self.evidence_status {
                EvidenceStatus::Verified => {
                    self.evidence_count > 0
                        && self.confidence > 0.0
                        && self.last_verified_at as f64 <= now
                }
                EvidenceStatus::Inferred => {
                    self.evidence_count > 0 && self.confidence > 0.0 && self.last_verified_at == 0
                }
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
        let unique_ids: HashSet<&str> = self.evidence_ids.iter().map(String::as_str).collect();
        now.is_finite()
            && now >= 0.0
            && !self.capability.trim().is_empty()
            && self.capability.len() <= crate::policy::MAX_CAPABILITY_NAME_CHARS
            && !self.description.trim().is_empty()
            && self.description.chars().count() <= crate::policy::MAX_CAPABILITY_DESCRIPTION_CHARS
            && self.confidence.is_finite()
            && (0.0..=1.0).contains(&self.confidence)
            && self.last_verified_at >= 0
            && self.evidence_ids.len() <= MAX_EVIDENCE_REFERENCES
            && unique_ids.len() == self.evidence_ids.len()
            && self
                .evidence_ids
                .iter()
                .all(|id| !id.trim().is_empty() && id.len() <= crate::policy::MAX_EVIDENCE_ID_CHARS)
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
