//! Native, Python-independent recovery for validated Emotion sidecars and aggregate snapshots.

use crate::{
    identity::CharacterId,
    self_awareness::SelfAwarenessRuntime,
};

pub fn restore_stored_envelope(
    runtime: &mut SelfAwarenessRuntime,
    id: &CharacterId,
    candidate: &crate::persistence::StoredEnvelope,
    now: f64,
    runtime_config_json: Option<&str>,
) -> Result<(), String> {
    fn parse_config(payload: &str) -> Result<serde_json::Value, String> {
        serde_json::from_str(payload)
            .map_err(|error| format!("runtime config JSON is invalid: {error}"))
    }

    fn apply_config(aggregate: &mut serde_json::Value, config: &str) -> Result<(), String> {
        let config_value = parse_config(config)?;
        let object = aggregate
            .as_object_mut()
            .ok_or_else(|| "aggregate body is not an object".to_owned())?;
        match object
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
        {
            Some(version) if version == u64::from(crate::AGGREGATE_SNAPSHOT_SCHEMA) => {
                object.insert("runtime_config".to_owned(), config_value);
            }
            Some(4) => {
                let snapshot = object
                    .get_mut("snapshot")
                    .and_then(serde_json::Value::as_object_mut)
                    .ok_or_else(|| "legacy aggregate snapshot body is invalid".to_owned())?;
                snapshot.insert(
                    "runtime_config_json".to_owned(),
                    serde_json::Value::String(config.to_owned()),
                );
            }
            Some(3) => {
                object.insert(
                    "runtime_config_json".to_owned(),
                    serde_json::Value::String(config.to_owned()),
                );
            }
            _ => {
                return Err(
                    "unsupported aggregate schema for runtime configuration override".to_owned(),
                )
            }
        }
        Ok(())
    }

    let aggregate = match candidate.schema_version {
        1 => {
            let snapshot = candidate
                .value
                .get("snapshot")
                .cloned()
                .ok_or_else(|| "legacy sidecar snapshot is missing".to_owned())?;
            let snapshot_object = snapshot
                .as_object()
                .ok_or_else(|| "legacy sidecar snapshot is not an object".to_owned())?;
            let emotional_state: serde_json::Value = serde_json::from_str(
                snapshot_object
                    .get("emotional_engine_json")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "legacy emotional state is missing".to_owned())?,
            )
            .map_err(|error| format!("legacy emotional state JSON is invalid: {error}"))?;
            let runtime_config = match runtime_config_json {
                Some(config) => parse_config(config)?,
                None => serde_json::from_str(
                    snapshot_object
                        .get("runtime_config_json")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| "legacy runtime config is missing".to_owned())?,
                )
                .map_err(|error| format!("legacy runtime config JSON is invalid: {error}"))?,
            };
            let mut learning = candidate
                .value
                .get("learning")
                .cloned()
                .ok_or_else(|| "legacy sidecar learning payload is missing".to_owned())?;
            let learning_object = learning
                .as_object_mut()
                .ok_or_else(|| "legacy learning payload is not an object".to_owned())?;
            if learning_object
                .remove("schema_version")
                .and_then(|value| value.as_u64())
                != Some(u64::from(crate::learning::LEARNING_SCHEMA))
                || learning_object
                    .get("character_id")
                    .and_then(serde_json::Value::as_str)
                    != Some(id.as_str())
            {
                return Err(
                    "legacy learning payload failed schema or character validation".to_owned(),
                );
            }
            learning_object.remove("character_id");
            serde_json::json!({
                "schema_version": crate::AGGREGATE_SNAPSHOT_SCHEMA,
                "character_id": id.as_str(),
                "captured_at": candidate.captured_at,
                "profile": snapshot_object.get("profile").cloned()
                    .ok_or_else(|| "legacy character profile is missing".to_owned())?,
                "emotional_state": emotional_state,
                "runtime_config": runtime_config,
                "self_model": snapshot_object.get("self_model").cloned()
                    .ok_or_else(|| "legacy self-model is missing".to_owned())?,
                "emotional_memories": snapshot_object.get("emotional_memories").cloned()
                    .ok_or_else(|| "legacy emotional memories are missing".to_owned())?,
                "learning": learning,
            })
        }
        crate::persistence::SIDECAR_SCHEMA_VERSION => {
            let mut aggregate = candidate
                .value
                .get("aggregate")
                .cloned()
                .ok_or_else(|| "aggregate sidecar body is missing".to_owned())?;
            if let Some(config) = runtime_config_json {
                apply_config(&mut aggregate, config)?;
            }
            aggregate
        }
        _ => return Err("unsupported persisted sidecar schema".to_owned()),
    };
    let encoded = serde_json::to_string(&aggregate)
        .map_err(|error| format!("aggregate restore serialization failed: {error}"))?;
    runtime
        .restore_aggregate_json(id, &encoded, now)
        .map_err(|error| error.to_string())
}
