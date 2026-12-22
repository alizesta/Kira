//! Embedded canonical schema + a validator for the JSON-Schema subset it uses.
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

const SCHEMA: &str = include_str!("../../../kira/ui_bridge/ui-bridge-v1.schema.json");

pub struct Registry {
    commands: HashMap<String, Value>,
    responses: HashMap<String, Value>,
    events: HashSet<String>,
}

impl Registry {
    pub fn load() -> Result<Self, String> {
        let root: Value = serde_json::from_str(SCHEMA).map_err(|e| e.to_string())?;
        let commands = root
            .get("x-kira-commands")
            .and_then(Value::as_object)
            .ok_or("missing x-kira-commands")?
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let responses: HashMap<String, Value> = root
            .get("x-kira-responses")
            .and_then(Value::as_object)
            .map(|items| items.iter().map(|(name, schema)| (name.clone(), schema.clone())).collect())
            .unwrap_or_default();
        let events = root
            .get("x-kira-events")
            .and_then(|e| {
                e.as_array().cloned().or_else(|| {
                    e.as_object()
                        .map(|o| o.keys().map(|k| Value::String(k.clone())).collect())
                })
            })
            .ok_or("missing x-kira-events")?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        Ok(Self { commands, responses, events })
    }

    pub fn has_command(&self, name: &str) -> bool {
        self.commands.contains_key(name)
    }

    pub fn command_names(&self) -> impl Iterator<Item = &String> {
        self.commands.keys()
    }

    pub fn has_event(&self, name: &str) -> bool {
        self.events.contains(name)
    }

    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    pub fn command_schema(&self, name: &str) -> Option<&Value> {
        self.commands.get(name)
    }

    pub fn response_schema(&self, command: &str) -> Option<&Value> {
        self.responses.get(command)
    }

    pub fn validate_response(
        &self,
        command: &str,
        payload: &Map<String, Value>,
    ) -> Result<(), String> {
        let schema = self.responses.get(command).ok_or("unknown response contract")?;
        validate_object(schema, payload, "response")
    }

    pub fn validate_payload(
        &self,
        command: &str,
        payload: &Map<String, Value>,
    ) -> Result<(), String> {
        let schema = self.commands.get(command).ok_or("unknown command")?;
        validate_object(schema, payload, "payload")
    }
}

fn validate_object(
    schema: &Value,
    object: &Map<String, Value>,
    path: &str,
) -> Result<(), String> {
    let Some(schema) = schema.as_object() else {
        return Ok(());
    };
    if let Some(constant) = schema.get("const") {
        if constant.as_object() != Some(object) {
            return Err(format!("{path}: must equal constant"));
        }
    }
    if let Some(ty) = schema.get("type").and_then(Value::as_str) {
        if ty != "object" {
            return Err(format!("{path}: expected {ty}"));
        }
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        if !values.iter().any(|value| value.as_object() == Some(object)) {
            return Err(format!("{path}: value not allowed"));
        }
    }
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for key in required.iter().filter_map(Value::as_str) {
            if !object.contains_key(key) {
                return Err(format!("{path}: missing {key}"));
            }
        }
    }
    let properties = schema.get("properties").and_then(Value::as_object);
    for (key, value) in object {
        match properties.and_then(|items| items.get(key)) {
            Some(property_schema) => validate(property_schema, value, &format!("{path}.{key}"))?,
            None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => {
                return Err(format!("{path}: unknown property {key}"));
            }
            None => {}
        }
    }
    Ok(())
}

fn type_ok(ty: &str, v: &Value) -> bool {
    match ty {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        "null" => v.is_null(),
        _ => false,
    }
}

/// Fails closed: an unsupported keyword-type is a mismatch, never a pass.
pub fn validate(schema_value: &Value, v: &Value, path: &str) -> Result<(), String> {
    let Some(s) = schema_value.as_object() else {
        return Ok(());
    };
    if let Some(c) = s.get("const") {
        if c != v {
            return Err(format!("{path}: must equal constant"));
        }
    }
    if let Some(ty) = s.get("type").and_then(Value::as_str) {
        if !type_ok(ty, v) {
            return Err(format!("{path}: expected {ty}"));
        }
    }
    if let Some(en) = s.get("enum").and_then(Value::as_array) {
        if !en.contains(v) {
            return Err(format!("{path}: value not allowed"));
        }
    }
    if let Some(text) = v.as_str() {
        let n = text.chars().count() as u64;
        if s.get("minLength")
            .and_then(Value::as_u64)
            .is_some_and(|m| n < m)
        {
            return Err(format!("{path}: too short"));
        }
        if s.get("maxLength")
            .and_then(Value::as_u64)
            .is_some_and(|m| n > m)
        {
            return Err(format!("{path}: too long"));
        }
    }
    if let Some(n) = v.as_f64().filter(|_| v.is_number()) {
        if s.get("minimum")
            .and_then(Value::as_f64)
            .is_some_and(|m| n < m)
        {
            return Err(format!("{path}: below minimum"));
        }
        if s.get("maximum")
            .and_then(Value::as_f64)
            .is_some_and(|m| n > m)
        {
            return Err(format!("{path}: above maximum"));
        }
    }
    if let Some(items) = v.as_array() {
        let n = items.len() as u64;
        if s.get("minItems")
            .and_then(Value::as_u64)
            .is_some_and(|m| n < m)
        {
            return Err(format!("{path}: too few items"));
        }
        if s.get("maxItems")
            .and_then(Value::as_u64)
            .is_some_and(|m| n > m)
        {
            return Err(format!("{path}: too many items"));
        }
        if let Some(item_schema) = s.get("items") {
            for (i, item) in items.iter().enumerate() {
                validate(item_schema, item, &format!("{path}[{i}]"))?;
            }
        }
    }
    if let Some(object) = v.as_object() {
        validate_object(schema_value, object, path)?;
    }
    Ok(())
}


#[cfg(test)]
mod contract_regression_tests {
    use super::Registry;
    use serde_json::{json, Value};

    fn validate(command: &str, payload: Value) -> Result<(), String> {
        let object = payload.as_object().expect("test payload is an object");
        Registry::load()?.validate_payload(command, object)
    }

    #[test]
    fn news_list_response_contract_requires_structured_editorial_provenance() {
        let registry = Registry::load().unwrap();
        let valid = json!({
            "posts":[{
                "category":"gaming_news","title":"خبر","summary":"متن",
                "source":"Publisher","url":"https://news.example/story","image_url":"",
                "published_at":"","first_seen_at":1.0,"expires_at":2.0,"region":"",
                "story_key":"url:https://news.example/story","confidence":"reported",
                "importance":"high","sentiment":"neutral","update_state":"new",
                "corroboration_count":1,"updated_at":0.0,
                "sources":[{"url":"https://news.example/story","source_label":"Publisher",
                    "publisher_key":"publisher:news","published_at":""}]
            }],
            "offset":0,"next_offset":1,"has_more":false,"refreshing":false,
            "source_health":[],"character_health":{"status":"healthy"}
        });
        registry.validate_response("news.list", valid.as_object().unwrap()).unwrap();

        let mut missing = valid.clone();
        missing["posts"][0].as_object_mut().unwrap().remove("sources");
        assert!(registry.validate_response("news.list", missing.as_object().unwrap()).is_err());

        let mut invalid_state = valid;
        invalid_state["posts"][0]["update_state"] = json!("silently_deleted");
        assert!(registry.validate_response("news.list", invalid_state.as_object().unwrap()).is_err());
    }

    #[test]
    fn vision_state_and_policy_commands_have_strict_payload_shapes() {
        assert!(validate("vision.get_state", json!({})).is_ok());
        assert!(validate("vision.get_state", json!({"enabled": true})).is_err());
        assert!(validate(
            "vision.set_eye_enabled",
            json!({"enabled": true, "user_confirmed": true})
        ).is_ok());
        assert!(validate(
            "vision.set_eye_enabled",
            json!({"enabled": false, "user_confirmed": true})
        ).is_ok());
        assert!(validate("vision.set_eye_enabled", json!({"enabled": true})).is_err());
        assert!(validate(
            "vision.set_eye_enabled",
            json!({"enabled": true, "user_confirmed": false})
        ).is_err());
        assert!(validate(
            "vision.set_eye_enabled",
            json!({"enabled": true, "user_confirmed": true, "unexpected": true})
        ).is_err());
        assert!(validate("vision.set_profile", json!({"profile": "story"})).is_ok());
        assert!(validate("vision.set_profile", json!({"profile": "unrestricted"})).is_err());
        assert!(validate("vision.set_budget", json!({
            "interval_seconds": 5.0,
            "frames_per_minute": 12
        })).is_ok());
        assert!(validate("vision.set_budget", json!({
            "interval_seconds": 0.1,
            "frames_per_minute": 12
        })).is_err());
    }

    #[test]
    fn game_audio_requires_explicit_confirmation_and_eye_stream_is_removed() {
        for command in ["eye_stream.start", "eye_stream.stop", "eye_stream.state"] {
            assert!(validate(command, json!({})).is_err(), "{command} must be removed");
        }
        for command in ["game_audio.start"] {
            assert!(validate(command, json!({"user_confirmed": true})).is_ok());
            assert!(validate(command, json!({"user_confirmed": false})).is_err());
            assert!(validate(command, json!({})).is_err());
            assert!(validate(command, json!({"user_confirmed": true, "force": true})).is_err());
        }
        for command in ["game_audio.stop", "game_audio.level"] {
            assert!(validate(command, json!({})).is_ok());
            assert!(validate(command, json!({"unexpected": true})).is_err());
        }
    }

    #[test]
    fn news_and_mcp_payload_contracts_are_bounded_and_explicit() {
        assert!(validate("news.list", json!({"character_id": "mika", "limit": 50})).is_ok());
        assert!(validate("news.list", json!({"character_id": "mika", "limit": 101})).is_err());
        assert!(validate("news.list", json!({"limit": 10})).is_err());
        assert!(validate("news.refresh", json!({"character_id": "kira"})).is_ok());
        assert!(validate("news.refresh", json!({"character_id": "kira", "cancel": true})).is_ok());
        assert!(validate("news.refresh", json!({"character_id": "kira", "cancel": "yes"})).is_err());
        assert!(validate("mcp.list", json!({})).is_ok());
        assert!(validate("mcp.list", json!({"server": "untrusted"})).is_err());
    }

    #[test]
    fn required_capability_commands_are_registered_in_the_canonical_schema() {
        let registry = Registry::load().expect("canonical IPC schema loads");
        for command in [
            "vision.get_state",
            "vision.capture_attachment",
            "game_audio.start",
            "game_audio.stop",
            "game_audio.level",
            "news.list",
            "news.refresh",
            "presence.current",
            "mcp.list",
        ] {
            assert!(registry.has_command(command), "missing schema command {command}");
        }
    }

    #[test]
    fn chat_compaction_command_and_events_are_in_the_canonical_contract() {
        let registry = Registry::load().expect("canonical IPC schema loads");
        assert!(registry.has_command("chat.compact_session"));
        for event in [
            "session_compaction_started",
            "session_compacted",
            "session_compaction_failed",
        ] {
            assert!(registry.has_event(event), "missing schema event {event}");
        }

        let valid = json!({
            "session_id": "session-1",
            "character_id": "kira",
            "conversation_id": "conversation-1"
        });
        assert!(registry
            .validate_payload("chat.compact_session", valid.as_object().expect("object"))
            .is_ok());

        let missing_scope = json!({
            "session_id": "session-1",
            "character_id": "kira"
        });
        assert!(registry
            .validate_payload("chat.compact_session", missing_scope.as_object().expect("object"))
            .is_err());

        let unexpected = json!({
            "session_id": "session-1",
            "character_id": "kira",
            "conversation_id": "conversation-1",
            "force": true
        });
        assert!(registry
            .validate_payload("chat.compact_session", unexpected.as_object().expect("object"))
            .is_err());
    }

}
