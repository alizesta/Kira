//! Native validation and canonical name resolution for emotion-library documents.
use serde_json::Value;

fn name_key(value: &str) -> String {
    value.trim().to_lowercase().chars()
        .map(|ch| if ch == '-' || ch == ' ' { '_' } else { ch })
        .collect()
}

pub fn validate_document(payload: &str, expected_kind: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(payload)
        .map_err(|error| format!("invalid emotion-library JSON: {error}"))?;
    let object = value.as_object().ok_or_else(|| "emotion-library document must be an object".to_owned())?;
    let schema = object.get("schema_version").and_then(Value::as_u64).unwrap_or(1);
    if schema != 1 {
        return Err(format!("unsupported emotion-library schema version: {schema}"));
    }
    if expected_kind != "manifest" {
        let kind = object.get("kind").and_then(Value::as_str).unwrap_or(expected_kind);
        if kind != expected_kind {
            return Err(format!("emotion-library kind mismatch: expected {expected_kind}, received {kind}"));
        }
    }
    match expected_kind {
        "manifest" => {
            if !object.get("files").is_some_and(Value::is_object) {
                return Err("emotion-library manifest must contain a files object".to_owned());
            }
        }
        "emotions" => {
            let entries = object.get("emotions").and_then(Value::as_array)
                .ok_or_else(|| "emotion-library emotions must be an array".to_owned())?;
            let mut ids = std::collections::HashSet::new();
            for entry in entries {
                let item = entry.as_object().ok_or_else(|| "emotion entry must be an object".to_owned())?;
                let id = item.get("id").and_then(Value::as_str).map(str::trim)
                    .filter(|id| !id.is_empty()).ok_or_else(|| "emotion entry requires a non-empty id".to_owned())?;
                if !ids.insert(id.to_lowercase()) {
                    return Err(format!("duplicate emotion id: {id}"));
                }
                if let Some(aliases) = item.get("aliases") {
                    let aliases = aliases.as_array().ok_or_else(|| format!("aliases for {id} must be an array"))?;
                    if aliases.iter().any(|alias| !alias.is_string()) {
                        return Err(format!("aliases for {id} must contain only strings"));
                    }
                }
            }
        }
        "reactions" => {
            if !object.get("reactions").is_some_and(Value::is_object) {
                return Err("emotion-library reactions must be an object".to_owned());
            }
        }
        "rules" => {
            if !object.get("rules").is_some_and(Value::is_object) {
                return Err("emotion-library rules must be an object".to_owned());
            }
        }
        _ => {}
    }
    serde_json::to_string(&value).map_err(|error| error.to_string())
}

pub fn resolve_name(value: &str, emotions: &Value) -> Option<String> {
    let key = name_key(value);
    if key.is_empty() { return None; }
    for entry in emotions.as_array()? {
        let item = entry.as_object()?;
        let id = item.get("id")?.as_str()?.trim().to_lowercase();
        if name_key(&id) == key { return Some(id); }
        if item.get("name").and_then(Value::as_str).is_some_and(|name| name_key(name) == key) {
            return Some(id);
        }
        if item.get("aliases").and_then(Value::as_array).is_some_and(|aliases| {
            aliases.iter().filter_map(Value::as_str).any(|alias| name_key(alias) == key)
        }) {
            return Some(id);
        }
    }
    None
}
