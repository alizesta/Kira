//! Evidence-bounded self-model primitives. These describe observable system state, not consciousness.
use serde::{Deserialize, Serialize};

pub const MAX_REFLECTION_HINT_CHARS: usize = 220;
pub const MAX_REFLECTION_TTL_SECONDS: i64 = 3_600;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    Verified,
    Inferred,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CapabilityEstimate {
    pub capability: String,
    pub confidence: f64,
    pub evidence_count: u32,
    pub evidence_status: EvidenceStatus,
    pub last_verified_at: i64,
}
impl CapabilityEstimate {
    pub fn validate(&self) -> bool {
        !self.capability.trim().is_empty() && self.capability.len() <= 64
            && self.confidence.is_finite() && (0.0..=1.0).contains(&self.confidence)
            && self.last_verified_at >= 0
            && (self.evidence_status != EvidenceStatus::Verified || self.evidence_count > 0)
    }

    pub fn validate_at(&self, now: i64) -> bool {
        self.validate_at_time(now as f64)
    }

    pub fn validate_at_time(&self, now: f64) -> bool {
        now.is_finite() && now >= 0.0
            && self.last_verified_at as f64 <= now && self.validate()
    }
}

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
            && !self.text.trim().is_empty() && self.text.chars().count() <= MAX_REFLECTION_HINT_CHARS
            && !self.evidence_ids.is_empty() && self.evidence_ids.len() <= 12
            && self.evidence_ids.iter().all(|id| !id.trim().is_empty() && id.len() <= 96)
            && self.created_at >= 0 && self.expires_at >= self.created_at
            && self.expires_at.saturating_sub(self.created_at) <= MAX_REFLECTION_TTL_SECONDS
            && self.created_at as f64 <= now && now <= self.expires_at as f64
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SelfModel {
    pub capabilities: Vec<CapabilityEstimate>,
    pub active_hint: Option<ReflectionHint>,
    pub uncertainty_count: u64,
    pub verified_corrections: u64,
}
impl SelfModel {
    pub fn validate(&self, now: i64) -> bool {
        self.validate_at_time(now as f64)
    }

    pub fn validate_at_time(&self, now: f64) -> bool {
        now.is_finite() && now >= 0.0
            && self.capabilities.iter().all(|capability| capability.validate_at_time(now))
            && self.active_hint.as_ref().map_or(true, |hint| hint.validate_at_time(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn reflection_requires_evidence_and_expires() {
        let hint = ReflectionHint { text:"Check tool result before claiming success".into(),
            evidence_ids:vec!["event-1".into()], created_at:10, expires_at:100 };
        assert!(hint.validate(50));
        assert!(!hint.validate(101));
        let unsupported = ReflectionHint { evidence_ids:vec![], ..hint };
        assert!(!unsupported.validate(50));
    }

    #[test]
    fn self_model_rejects_future_evidence_and_future_reflection_creation() {
        let capability = CapabilityEstimate {
            capability: "tool_verification".into(),
            confidence: 0.9,
            evidence_count: 2,
            evidence_status: EvidenceStatus::Verified,
            last_verified_at: 101,
        };
        let future_hint = ReflectionHint {
            text: "Check the latest tool result".into(),
            evidence_ids: vec!["event-2".into()],
            created_at: 101,
            expires_at: 200,
        };
        assert!(!capability.validate_at(100));
        assert!(!future_hint.validate(100));

        let model = SelfModel {
            capabilities: vec![capability],
            active_hint: None,
            uncertainty_count: 0,
            verified_corrections: 0,
        };
        assert!(!model.validate(100));
    }

    #[test]
    fn self_model_deserialization_rejects_unknown_fields() {
        let payload = r#"{\"capabilities\":[],\"active_hint\":null,\"uncertainty_count\":0,\"verified_corrections\":0,\"unexpected\":true}"#;
        assert!(serde_json::from_str::<SelfModel>(payload).is_err());
    }
}


    #[test]
    fn fractional_time_rejects_expired_reflection_and_future_evidence() {
        let capability = CapabilityEstimate {
            capability: "tool_verification".into(),
            confidence: 0.9,
            evidence_count: 2,
            evidence_status: EvidenceStatus::Verified,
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
