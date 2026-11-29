//! Character-stamped JSON for the learning profile. Restore is validated and atomic.
use super::{
    LearnedProfile, LearningError, LearningState, ProfileRevision, ProfileSnapshot, LEARNING_SCHEMA,
};
use crate::identity::CharacterId;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LearningPayload {
    schema_version: u32,
    character_id: CharacterId,
    revision: ProfileRevision,
    profile: LearnedProfile,
    history: Vec<ProfileSnapshot>,
}

impl LearningState {
    /// Export the live profile and its bounded version history for this character only.
    pub fn to_json(&self, character_id: &CharacterId) -> Result<String, LearningError> {
        self.check_scope(character_id)?;
        let payload = LearningPayload {
            schema_version: LEARNING_SCHEMA,
            character_id: self.owner.clone(),
            revision: self.revision,
            profile: self.profile.clone(),
            history: self.history.iter().cloned().collect(),
        };
        serde_json::to_string(&payload)
            .map_err(|error| LearningError::InvalidPayload(error.to_string()))
    }

    /// Replace the live profile from a payload exported by the same character.
    ///
    /// Everything is validated first (scope, schema, trait bands, evidence shape, timestamps not
    /// after `now`, strictly increasing history versions); on any failure the live profile is
    /// left exactly as it was.
    pub fn restore_json(
        &mut self,
        character_id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), LearningError> {
        self.check_scope(character_id)?;
        if !now.is_finite() || now < 0.0 {
            return Err(LearningError::InvalidTimestamp);
        }
        let invalid = |reason: &str| Err(LearningError::InvalidPayload(reason.to_owned()));
        let parsed: LearningPayload = serde_json::from_str(payload)
            .map_err(|error| LearningError::InvalidPayload(error.to_string()))?;
        if parsed.schema_version != LEARNING_SCHEMA {
            return invalid("unsupported learning schema");
        }
        if &parsed.character_id != character_id {
            return Err(LearningError::ScopeMismatch);
        }
        if parsed.history.len() > self.policy.max_history {
            return invalid("history exceeds the policy bound");
        }
        Self::validate_revision(&parsed.revision, now)?;
        self.validate_profile(&parsed.profile, now)?;

        let mut previous: Option<&ProfileRevision> = None;
        for snapshot in &parsed.history {
            Self::validate_revision(&snapshot.revision, now)?;
            self.validate_profile(&snapshot.profile, now)?;
            if let Some(earlier) = previous {
                if snapshot.revision.version <= earlier.version
                    || snapshot.revision.created_at < earlier.created_at
                {
                    return invalid("history is not ordered by version and time");
                }
            }
            if snapshot.revision.version >= parsed.revision.version
                || snapshot.revision.created_at > parsed.revision.created_at
            {
                return invalid("history is newer than the live revision");
            }
            previous = Some(&snapshot.revision);
        }

        self.revision = parsed.revision;
        self.profile = parsed.profile;
        self.history = VecDeque::from(parsed.history);
        Ok(())
    }
}
