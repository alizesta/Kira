//! Embedded canonical schema + a validator for the JSON-Schema subset it uses.
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

const SCHEMA: &str = include_str!("../../../kira/ui_bridge/ui-bridge-v1.schema.json");

pub struct Registry {
    commands: HashMap<String, Value>,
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
        Ok(Self { commands, events })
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

    pub fn validate_payload(
        &self,
        command: &str,
        payload: &Map<String, Value>,
    ) -> Result<(), String> {
        let schema = self.commands.get(command).ok_or("unknown command")?;
        validate(schema, &Value::Object(payload.clone()), "payload")
    }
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
pub fn validate(schema: &Value, v: &Value, path: &str) -> Result<(), String> {
    let Some(s) = schema.as_object() else {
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
    if let Some(obj) = v.as_object() {
        let props = s.get("properties").and_then(Value::as_object);
        if let Some(req) = s.get("required").and_then(Value::as_array) {
            for r in req.iter().filter_map(Value::as_str) {
                if !obj.contains_key(r) {
                    return Err(format!("{path}: missing {r}"));
                }
            }
        }
        for (k, val) in obj {
            match props.and_then(|p| p.get(k)) {
                Some(ps) => validate(ps, val, &format!("{path}.{k}"))?,
                None if s.get("additionalProperties") == Some(&Value::Bool(false)) => {
                    return Err(format!("{path}: unknown property {k}"));
                }
                None => {}
            }
        }
    }
    Ok(())
}
