//! Versioned, domain-neutral DTOs shared by emotion, long-term memory and Initiative.
use crate::{validate_finite_timestamp, CharacterId, CoreError};
use serde::{Deserialize, Serialize};

pub const CROSS_DOMAIN_CONTRACT_VERSION: u32 = 1;

/// Affect attached to one durable chat message before it is summarized by memory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageAffect {
    pub contract_version: u32,
    pub character_id: CharacterId,
    pub message_id: String,
    pub occurred_at: f64,
    pub state_labels: Vec<String>,
    pub confidence: f64,
}

impl MessageAffect {
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.contract_version != CROSS_DOMAIN_CONTRACT_VERSION {
            return Err(CoreError::InvalidContract(
                "unsupported message-affect contract version",
            ));
        }
        validate_finite_timestamp(self.occurred_at)?;
        if self.message_id.trim().is_empty() || self.message_id.chars().count() > 128 {
            return Err(CoreError::InvalidContract(
                "message_id must contain 1..=128 characters",
            ));
        }
        if !self.confidence.is_finite() || !(0.0..=1.0).contains(&self.confidence) {
            return Err(CoreError::InvalidContract(
                "affect confidence must be within [0, 1]",
            ));
        }
        if self.state_labels.len() > 16
            || self
                .state_labels
                .iter()
                .any(|label| label.trim().is_empty() || label.chars().count() > 48)
        {
            return Err(CoreError::InvalidContract(
                "state labels must contain at most 16 non-empty labels of at most 48 characters",
            ));
        }
        Ok(())
    }
}

/// Read-only emotion data consumed by Initiative; it never grants mutation authority.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmotionProjection {
    pub contract_version: u32,
    pub character_id: CharacterId,
    pub observed_at: f64,
    pub dominant_state: String,
    pub intensity: f64,
    pub energy: f64,
    pub last_interaction_at: Option<f64>,
}

impl EmotionProjection {
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.contract_version != CROSS_DOMAIN_CONTRACT_VERSION {
            return Err(CoreError::InvalidContract(
                "unsupported emotion-projection contract version",
            ));
        }
        validate_finite_timestamp(self.observed_at)?;
        if self.dominant_state.trim().is_empty()
            || self.dominant_state.chars().count() > 48
            || !self.intensity.is_finite()
            || !(0.0..=100.0).contains(&self.intensity)
            || !self.energy.is_finite()
            || !(0.0..=100.0).contains(&self.energy)
        {
            return Err(CoreError::InvalidContract(
                "emotion projection values are outside supported bounds",
            ));
        }
        if let Some(timestamp) = self.last_interaction_at {
            validate_finite_timestamp(timestamp)?;
            if timestamp > self.observed_at {
                return Err(CoreError::InvalidContract(
                    "last interaction cannot be after projection time",
                ));
            }
        }
        Ok(())
    }
}

/// A long-term-memory candidate offered to Initiative, not an emotional-memory record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemoryCandidate {
    pub contract_version: u32,
    pub character_id: CharacterId,
    pub candidate_id: String,
    pub kind: String,
    pub text: String,
    pub created_at: f64,
    pub relevance: Option<f64>,
}

impl MemoryCandidate {
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.contract_version != CROSS_DOMAIN_CONTRACT_VERSION {
            return Err(CoreError::InvalidContract(
                "unsupported memory-candidate contract version",
            ));
        }
        validate_finite_timestamp(self.created_at)?;
        if self.candidate_id.trim().is_empty()
            || self.candidate_id.chars().count() > 128
            || !matches!(self.kind.as_str(), "event" | "promise")
            || self.text.trim().is_empty()
            || self.text.chars().count() > 2_000
            || self
                .relevance
                .is_some_and(|score| !score.is_finite() || !(0.0..=1.0).contains(&score))
        {
            return Err(CoreError::InvalidContract(
                "memory candidate fields are outside supported bounds",
            ));
        }
        Ok(())
    }
}

/// Immutable hand-off assembled by the application layer for one Initiative decision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitiativeContext {
    pub contract_version: u32,
    pub character_id: CharacterId,
    pub evaluated_at: f64,
    pub emotion: EmotionProjection,
    pub candidates: Vec<MemoryCandidate>,
}

impl InitiativeContext {
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.contract_version != CROSS_DOMAIN_CONTRACT_VERSION {
            return Err(CoreError::InvalidContract(
                "unsupported Initiative-context contract version",
            ));
        }
        validate_finite_timestamp(self.evaluated_at)?;
        self.emotion.validate()?;
        if self.emotion.character_id != self.character_id
            || self.emotion.observed_at > self.evaluated_at
        {
            return Err(CoreError::InvalidContract(
                "Initiative emotion projection has mismatched scope or future time",
            ));
        }
        if self.candidates.len() > 64 {
            return Err(CoreError::InvalidContract(
                "Initiative context may contain at most 64 memory candidates",
            ));
        }
        for candidate in &self.candidates {
            candidate.validate()?;
            if candidate.character_id != self.character_id
                || candidate.created_at > self.evaluated_at
            {
                return Err(CoreError::InvalidContract(
                    "Initiative candidate has mismatched scope or future time",
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod contract_tests {
    use super::*;

    fn character() -> CharacterId {
        CharacterId::new("kira").unwrap_or_else(|error| panic!("valid test character: {error}"))
    }

    #[test]
    fn message_affect_requires_valid_scope_time_and_confidence() {
        let value = MessageAffect {
            contract_version: CROSS_DOMAIN_CONTRACT_VERSION,
            character_id: character(),
            message_id: "msg-1".to_owned(),
            occurred_at: 10.0,
            state_labels: vec!["calm".to_owned()],
            confidence: 0.8,
        };
        assert!(value.validate().is_ok());
        let mut invalid = value;
        invalid.confidence = 1.1;
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn initiative_context_rejects_cross_character_candidates() {
        let character_id = character();
        let other =
            CharacterId::new("ren").unwrap_or_else(|error| panic!("valid test character: {error}"));
        let context = InitiativeContext {
            contract_version: CROSS_DOMAIN_CONTRACT_VERSION,
            character_id: character_id.clone(),
            evaluated_at: 20.0,
            emotion: EmotionProjection {
                contract_version: CROSS_DOMAIN_CONTRACT_VERSION,
                character_id: character_id.clone(),
                observed_at: 19.0,
                dominant_state: "calm".to_owned(),
                intensity: 30.0,
                energy: 70.0,
                last_interaction_at: Some(18.0),
            },
            candidates: vec![MemoryCandidate {
                contract_version: CROSS_DOMAIN_CONTRACT_VERSION,
                character_id: other,
                candidate_id: "event-1".to_owned(),
                kind: "event".to_owned(),
                text: "A memory".to_owned(),
                created_at: 17.0,
                relevance: Some(0.7),
            }],
        };
        assert!(context.validate().is_err());
    }
}
