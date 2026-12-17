//! introspection operations for the self-awareness runtime facade.
use super::*;
use crate::introspection::SelfModelError;

impl SelfAwarenessRuntime {
    /// Record explicit user-confirmed capability evidence atomically in the character's self-model.
    #[allow(clippy::too_many_arguments)]
    pub fn record_user_confirmed_capability(
        &mut self,
        id: &CharacterId,
        capability: &str,
        evidence_id: &str,
        now: f64,
        confidence: f64,
        limit: Option<&str>,
        correction: bool,
    ) -> Result<String, SelfAwarenessError> {
        check_time(now)?;
        let mut model = self.state(id)?.self_model(id)?.clone();
        let outcome = model
            .record_user_confirmed_capability(
                id,
                capability,
                evidence_id,
                now.floor() as i64,
                confidence,
                limit,
                correction,
            )
            .map_err(SelfAwarenessError::SelfModel)?;
        self.state_mut(id)?.replace_self_model(id, model, now)?;
        serde_json::to_string(&serde_json::json!({
            "character_id": id.as_str(),
            "capability": outcome.capability,
            "evidence_id": outcome.evidence_id,
            "verified": true,
            "limit_recorded": outcome.limit_recorded,
            "correction_recorded": outcome.correction_recorded
        }))
        .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))
    }

    /// Canonicalize tool observations and reflection hints inside Rust for one character.
    /// The complete self-model update is staged and committed only after all evidence validates.
    pub fn observe_tool_evidence_json(
        &mut self,
        id: &CharacterId,
        tools_json: &str,
        hint_json: Option<&str>,
        now: f64,
    ) -> Result<String, SelfAwarenessError> {
        check_time(now)?;
        let tools_value: serde_json::Value = serde_json::from_str(tools_json)
            .map_err(|_| SelfAwarenessError::SelfModel(SelfModelError::InvalidModel))?;
        let tools_array = tools_value
            .as_array()
            .ok_or(SelfAwarenessError::SelfModel(SelfModelError::InvalidModel))?;
        let hint_value = match hint_json {
            Some(payload) => Some(
                serde_json::from_str::<serde_json::Value>(payload)
                    .map_err(|_| SelfAwarenessError::SelfModel(SelfModelError::InvalidModel))?,
            ),
            None => None,
        };
        let read_confidence = |value: Option<&serde_json::Value>| -> Option<f64> {
            value.and_then(|item| {
                item.as_f64()
                    .or_else(|| item.as_str().and_then(|text| text.parse::<f64>().ok()))
            })
        };
        let tools: Vec<crate::introspection::ToolEvidenceInput> = tools_array
            .iter()
            .filter_map(|item| item.as_object())
            .take(MAX_TOOL_OBSERVATIONS)
            .map(|tool| crate::introspection::ToolEvidenceInput {
                status: tool
                    .get("status")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                tool: tool
                    .get("tool")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("x")
                    .to_owned(),
                capability: tool
                    .get("capability")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                confidence: read_confidence(tool.get("confidence")),
                limit: tool
                    .get("limit")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                limit_confidence: read_confidence(tool.get("limit_confidence")),
            })
            .collect();
        let hint_text = hint_value
            .as_ref()
            .and_then(|value| value.get("text"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let hint_signature = hint_value
            .as_ref()
            .and_then(|value| value.get("signature"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("reply");

        let mut model = self.state(id)?.self_model(id)?.clone();
        let outcome = model
            .observe_tool_evidence(id, &tools, hint_text, hint_signature, now.floor() as i64)
            .map_err(SelfAwarenessError::SelfModel)?;
        self.state_mut(id)?.replace_self_model(id, model, now)?;
        serde_json::to_string(&serde_json::json!({
            "evidence": outcome.evidence,
            "capabilities": outcome.capabilities,
            "limits": outcome.limits,
            "errors": outcome.errors,
            "hint": outcome.hint,
        }))
        .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))
    }

    /// Atomically replace a character's self-model after scope and evidence validation.
    pub fn replace_self_model(
        &mut self,
        id: &CharacterId,
        model: SelfModel,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        Ok(self.state_mut(id)?.replace_self_model(id, model, now)?)
    }

    pub fn record_uncertainty(&mut self, id: &CharacterId) -> Result<u64, SelfAwarenessError> {
        Ok(self.state_mut(id)?.record_uncertainty(id)?)
    }

    pub fn record_error(
        &mut self,
        id: &CharacterId,
        evidence_ids: &[String],
        now: i64,
    ) -> Result<u64, SelfAwarenessError> {
        Ok(self.state_mut(id)?.record_error(id, evidence_ids, now)?)
    }

    pub fn record_verified_correction(
        &mut self,
        id: &CharacterId,
        evidence_ids: &[String],
        now: i64,
    ) -> Result<u64, SelfAwarenessError> {
        Ok(self
            .state_mut(id)?
            .record_verified_correction(id, evidence_ids, now)?)
    }

    /// Publish `text` as the Self-Model reflection hint, backed by the newest recorded evidence.
    /// Returns false (no mutation) when there is no evidence or the engine's cooldown, budget or
    /// same-evidence guard refuses it.
    pub fn publish_reflection_from_evidence(
        &mut self,
        id: &CharacterId,
        text: &str,
        now: f64,
    ) -> Result<bool, SelfAwarenessError> {
        check_time(now)?;
        let at = now.floor() as i64;
        let text: String = text
            .trim()
            .chars()
            .take(crate::policy::MAX_REFLECTION_HINT_CHARS)
            .collect();
        if text.is_empty() {
            return Ok(false);
        }
        let mut evidence: Vec<_> = self
            .state(id)?
            .self_model(id)?
            .evidence
            .iter()
            .filter(|item| item.validate_at_time(at as f64))
            .map(|item| (item.observed_at, item.id.clone()))
            .collect();
        evidence.sort();
        let evidence_ids: Vec<String> = evidence
            .into_iter()
            .rev()
            .take(crate::policy::MAX_REFLECTION_EVIDENCE_REFERENCES)
            .map(|(_, id)| id)
            .collect();
        if evidence_ids.is_empty() {
            return Ok(false);
        }
        let hint = ReflectionHint {
            text,
            evidence_ids,
            created_at: at,
            expires_at: at.saturating_add(crate::policy::MAX_REFLECTION_TTL_SECONDS),
        };
        match self.state_mut(id)?.publish_reflection(id, hint, at) {
            Ok(()) => Ok(true),
            Err(SelfModelError::RateLimited | SelfModelError::RecursiveReflection) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    pub fn publish_reflection(
        &mut self,
        id: &CharacterId,
        hint: ReflectionHint,
        now: i64,
    ) -> Result<(), SelfAwarenessError> {
        Ok(self.state_mut(id)?.publish_reflection(id, hint, now)?)
    }
}
