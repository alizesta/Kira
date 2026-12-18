use crate::common::*;
use kira_chat::gateway::{
    ModelProvider, ModelRequest, ToolCall, ToolExchange, ToolSpec, TurnOutput,
};
use kira_chat::retry::ProviderError;
use kira_chat::route::Route;
use serde_json::{json, Value};

/// FunctionDeclaration.parameters supports only this documented GenerateContent subset.
const GEMINI_FUNCTION_SCHEMA_FIELDS: &[&str] = &[
    "type",
    "nullable",
    "required",
    "format",
    "description",
    "properties",
    "items",
    "enum",
    "anyOf",
    "ref",
    "defs",
];

/// Tool providers (especially MCP) may supply full JSON Schema with keywords Gemini rejects.
/// Normalize every nested schema at this provider boundary; capability/MCP validation remains
/// authoritative and is not weakened by omitting model-facing validation hints.
fn gemini_function_schema(schema: &Value) -> Value {
    fn normalize(value: &Value) -> Value {
        match value {
            Value::Object(fields) => {
                let mut output = serde_json::Map::new();
                for (key, child) in fields {
                    let normalized_key = match key.as_str() {
                        "$ref" => "ref",
                        "$defs" | "definitions" => "defs",
                        other => other,
                    };
                    if !GEMINI_FUNCTION_SCHEMA_FIELDS.contains(&normalized_key) {
                        continue;
                    }
                    let normalized_value = match normalized_key {
                        "properties" | "defs" => match child {
                            Value::Object(children) => Value::Object(
                                children
                                    .iter()
                                    .map(|(name, schema)| (name.clone(), normalize(schema)))
                                    .collect(),
                            ),
                            _ => continue,
                        },
                        "items" => match child {
                            Value::Object(_) => normalize(child),
                            _ => continue,
                        },
                        "anyOf" => match child {
                            Value::Array(variants) => Value::Array(
                                variants.iter().map(normalize).collect(),
                            ),
                            _ => continue,
                        },
                        "ref" => match child.as_str() {
                            Some(reference) => Value::String(
                                reference
                                    .replace("#/$defs/", "#/defs/")
                                    .replace("#/definitions/", "#/defs/"),
                            ),
                            None => continue,
                        },
                        _ => child.clone(),
                    };
                    output.insert(normalized_key.to_owned(), normalized_value);
                }
                Value::Object(output)
            }
            Value::Array(values) => Value::Array(values.iter().map(normalize).collect()),
            _ => value.clone(),
        }
    }

    normalize(schema)
}

/// Choose a thinking control supported by the selected Gemini model generation.
fn minimal_thinking_config(model: &str) -> Option<Value> {
    let model = model.trim().to_ascii_lowercase();
    if model == "gemini-flash-lite-latest" || model.starts_with("gemini-3.5-flash-lite") {
        // Gemini 3.5 Flash-Lite defaults to MINIMAL. Omitting the explicit level also avoids
        // requiring thought signatures that this adapter does not preserve in tool history.
        None
    } else if model.starts_with("gemini-3.") || model.starts_with("gemini-4.") {
        // Some newer Flash/4.x models reject MINIMAL; LOW is their lowest supported tier.
        Some(json!({"thinkingLevel": "LOW"}))
    } else if model.starts_with("gemini-2.5-flash") && !model.contains("pro") {
        // thinkingBudget=0 is the supported opt-out for Gemini 2.5 Flash variants only.
        Some(json!({"thinkingBudget": 0}))
    } else {
        // Do not send an unsupported thinking parameter to unknown/Pro model families.
        None
    }
}

use std::io::BufReader;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Resolves one request-scoped secret for OpenAI-compatible and Anthropic providers.
pub trait KeySource: Send + Sync {
    fn lease(&self) -> Result<crate::credential::SecretLease, crate::credential::CredentialAvailability>;
}

/// Google resolves a set of independent Credential Manager entries.
pub trait GoogleKeySource: Send + Sync {
    fn leases(&self) -> Result<Vec<crate::credential::SecretLease>, crate::credential::CredentialAvailability>;
}

/// Converts a failed lookup into a typed ProviderError without looking up the key again.
pub fn missing_key_error(
    availability: crate::credential::CredentialAvailability,
    provider: &str,
) -> ProviderError {
    availability.into_error(provider).unwrap_or_else(|| {
        ProviderError::new(
            crate::credential::KIND_NOT_CONFIGURED,
            "API key is not configured",
            false,
        )
    })
}

pub struct GeminiProvider {
    base_url: String,
    keys: Arc<dyn GoogleKeySource>,
    usage: Arc<crate::usage::UsageLedger>,
}

impl GeminiProvider {
    pub fn new(base_url: &str, keys: Arc<dyn GoogleKeySource>) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            keys,
            usage: crate::usage::shared(),
        }
    }

    /// Token counts the provider reported, per key label and model. Nothing is estimated.
    pub fn usage(&self) -> Arc<crate::usage::UsageLedger> {
        self.usage.clone()
    }
}

/// Convert Gemini's terminal candidate reason into an explicit success or failure.
/// An empty reason is not a successful end: the stream may have been cut off before its
/// final candidate event arrived.
fn validate_finish_reason(reason: Option<&str>) -> Result<(), ProviderError> {
    match reason.map(str::trim).filter(|value| !value.is_empty()) {
        Some("STOP") => Ok(()),
        Some("MAX_TOKENS") => Err(ProviderError::new(
            "response_truncated",
            "Gemini reached its output token limit before completing the response",
            false,
        )),
        Some("CONTINUATION") => Err(ProviderError::new(
            "response_incomplete",
            "Gemini requires a continuation token to finish this response",
            false,
        )),
        Some("SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII") => {
            Err(ProviderError::new(
                "blocked",
                "Gemini stopped generation for a safety or policy reason",
                false,
            ))
        }
        Some("FINISH_REASON_UNSPECIFIED") | None => Err(ProviderError::new(
            "stream_incomplete",
            "Gemini stream ended without a terminal finish reason",
            true,
        )),
        Some(_) => Err(ProviderError::new(
            "bad_response",
            "Gemini ended the stream with a non-success finish reason",
            false,
        )),
    }
}

/// Reads one successful streaming response into text and tool calls.
fn read_stream(
    resp: ureq::Response,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(&str),
    on_usage: &mut dyn FnMut(u64, u64),
) -> Result<TurnOutput, ProviderError> {
    let mut full = String::new();
    let mut usage: Option<(u64, u64)> = None;
    let mut finish_reason: Option<String> = None;
    let mut calls: Vec<ToolCall> = Vec::new();
    for_each_line(BufReader::new(resp.into_reader()), cancel, |line| {
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(false);
        };
        let v: Value = serde_json::from_str(data.trim()).map_err(|_| {
            ProviderError::new("bad_response", "provider sent an unreadable stream", true)
        })?;
        if let Some(reported) = crate::usage::gemini_usage(&v) {
            usage = Some(reported);
        }
        if let Some(reason) = v["promptFeedback"]["blockReason"].as_str() {
            return Err(ProviderError::new(
                "blocked",
                &format!("prompt blocked: {reason}"),
                false,
            ));
        }
        if let Some(reason) = v["candidates"][0]["finishReason"].as_str() {
            finish_reason = Some(reason.to_owned());
        }
        for part in v["candidates"][0]["content"]["parts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(t) = part["text"].as_str().filter(|t| !t.is_empty()) {
                full.push_str(t);
                emit(t);
            }
            if let Some(name) = part["functionCall"]["name"].as_str() {
                let args = &part["functionCall"]["args"];
                calls.push(ToolCall {
                    id: crate::common::synthetic_call_id(),
                    name: name.to_string(),
                    arguments: if args.is_null() {
                        json!({})
                    } else {
                        args.clone()
                    },
                });
            }
        }
        Ok(false)
    })?;
    if let Some((input, output)) = usage {
        on_usage(input, output);
    }
    if cancel.load(std::sync::atomic::Ordering::SeqCst) {
        calls.clear();
        return Ok(TurnOutput { text: full, calls });
    }
    validate_finish_reason(finish_reason.as_deref())?;
    Ok(TurnOutput { text: full, calls })
}

impl ModelProvider for GeminiProvider {
    fn stream(
        &self,
        route: &Route,
        q: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        self.stream_turn(route, q, &[], &[], cancel, emit)
            .map(|o| o.text)
    }

    fn stream_turn(
        &self,
        route: &Route,
        q: &ModelRequest,
        tools: &[ToolSpec],
        history: &[ToolExchange],
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<TurnOutput, ProviderError> {
        let key_leases = self.keys.leases()
            .map_err(|availability| missing_key_error(availability, "Google"))?;
        let mut keys: Vec<&str> = Vec::with_capacity(key_leases.len());
        for lease in &key_leases {
            let text = std::str::from_utf8(lease.as_bytes()).map_err(|_| ProviderError::new(
                "credential_invalid_encoding",
                "stored Google credential is not valid UTF-8",
                false,
            ))?;
            let key = text.trim();
            if !key.is_empty() && !key.starts_with('#') {
                keys.push(key);
            }
        }
        if keys.is_empty() {
            return Err(missing_key_error(
                crate::credential::CredentialAvailability::NotConfigured,
                "Google",
            ));
        }
        let mut contents: Vec<Value> = non_empty(&q.messages)
            .filter(|m| m.role != "system")
            .map(|m| {
                let role = role_for(&m.role, "model");
                let mut parts = vec![json!({"text": m.content})];
                if role == "user" {
                    parts.extend(
                        image_parts(m)
                            .iter()
                            .map(|i| json!({"inlineData": {"mimeType": i.mime, "data": i.data}})),
                    );
                }
                json!({"role": role, "parts": parts})
            })
            .collect();
        if !history.is_empty() {
            let calls: Vec<Value> = history
                .iter()
                .map(|h| json!({"functionCall": {"name": h.call.name, "args": h.call.arguments}}))
                .collect();
            contents.push(json!({"role": "model", "parts": calls}));
            let results: Vec<Value> = history
                .iter()
                .map(|h| {
                    let key = if h.is_error { "error" } else { "result" };
                    json!({"functionResponse": {"name": h.call.name,
                        "response": {key: h.result}}})
                })
                .collect();
            contents.push(json!({"role": "user", "parts": results}));
        }
        let mut body = json!({"systemInstruction": {"parts": [{"text": q.system_prompt}]}, "contents": contents});
        if !tools.is_empty() {
            let decls: Vec<Value> = tools
                .iter()
                .map(|t| {
                    json!({"name": t.name, "description": t.description,
                    "parameters": gemini_function_schema(&t.schema)})
                })
                .collect();
            body["tools"] = json!([{"functionDeclarations": decls}]);
        }
        if q.minimal_thinking || route.minimal_thinking {
            if let Some(thinking_config) = minimal_thinking_config(&route.model) {
                body["generationConfig"] = json!({"thinkingConfig": thinking_config});
            }
        }
        let url = format!(
            "{}/v1beta/models/{}:streamGenerateContent?alt=sse",
            self.base_url, route.model
        );
        // Keys are tried in stored order. Only a quota refusal moves on to the next key, and only
        // because the refusal arrived before any answer text; every other error is returned as is.
        let mut last_error: Option<ProviderError> = None;
        for (index, key) in keys.iter().enumerate() {
            let label = format!("google-key-{}", index + 1);
            let agent = guarded_agent(
                &url,
                q.timeout.min(std::time::Duration::from_secs(5)),
                q.timeout,
                true,
                true,
            )?;
            // header, never the query string: URLs end up in logs and error text
            let sent = agent
                .post(&url)
                .set("x-goog-api-key", key)
                .send_json(body.clone())
                .map_err(map_error);
            match sent {
                Ok(resp) => {
                    let mut record = |input: u64, output: u64| {
                        self.usage.record("google", &label, &route.model, input, output);
                    };
                    return read_stream(resp, cancel, emit, &mut record);
                }
                Err(error) if error.kind == "quota" && index + 1 < keys.len() => {
                    last_error = Some(error);
                }
                Err(error) => return Err(error),
            }
        }
        Err(last_error.unwrap_or_else(|| {
            ProviderError::new(
                crate::credential::KIND_NOT_CONFIGURED,
                "API key is not configured",
                false,
            )
        }))
    }
}


#[cfg(test)]
mod gemini_function_schema_tests {
    use super::gemini_function_schema;
    use serde_json::json;

    #[test]
    fn removes_unsupported_schema_keywords_recursively() {
        let input = json!({
            "type": "object",
            "properties": {
                "task": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": 4096,
                    "description": "Coding task"
                },
                "nested": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "label": {
                            "type": "string",
                            "pattern": "^[a-z]+$",
                            "default": "safe"
                        }
                    },
                    "required": ["label"]
                }
            },
            "required": ["task"],
            "additionalProperties": false
        });

        assert_eq!(
            gemini_function_schema(&input),
            json!({
                "type": "object",
                "properties": {
                    "task": {
                        "type": "string",
                        "description": "Coding task"
                    },
                    "nested": {
                        "type": "object",
                        "properties": {
                            "label": {
                                "type": "string"
                            }
                        },
                        "required": ["label"]
                    }
                },
                "required": ["task"]
            })
        );
    }

    #[test]
    fn preserves_supported_union_array_and_enum_schema_fields() {
        let input = json!({
            "type": "object",
            "properties": {
                "status": {
                    "anyOf": [
                        {"type": "string", "enum": ["ready", "busy"], "title": "Status"},
                        {"type": "string", "nullable": true}
                    ]
                },
                "items": {
                    "type": "array",
                    "items": {"type": "integer", "format": "int64", "maximum": 10}
                }
            },
            "required": ["status"]
        });

        assert_eq!(
            gemini_function_schema(&input),
            json!({
                "type": "object",
                "properties": {
                    "status": {
                        "anyOf": [
                            {"type": "string", "enum": ["ready", "busy"]},
                            {"type": "string", "nullable": true}
                        ]
                    },
                    "items": {
                        "type": "array",
                        "items": {"type": "integer", "format": "int64"}
                    }
                },
                "required": ["status"]
            })
        );
    }

    #[test]
    fn converts_json_schema_references_to_generate_content_spellings() {
        let input = json!({
            "type": "object",
            "properties": {
                "name": {"$ref": "#/$defs/name"}
            },
            "$defs": {
                "name": {"type": "string", "maxLength": 40}
            }
        });

        assert_eq!(
            gemini_function_schema(&input),
            json!({
                "type": "object",
                "properties": {
                    "name": {"ref": "#/defs/name"}
                },
                "defs": {
                    "name": {"type": "string"}
                }
            })
        );
    }
}

#[cfg(test)]
mod minimal_thinking_config_tests {
    use super::minimal_thinking_config;
    use serde_json::json;

    #[test]
    fn uses_model_generation_specific_thinking_parameters() {
        assert_eq!(minimal_thinking_config("gemini-flash-lite-latest"), None);
        assert_eq!(
            minimal_thinking_config("gemini-3.8-flash"),
            Some(json!({"thinkingLevel": "LOW"}))
        );
        assert_eq!(
            minimal_thinking_config("gemini-4-hydrogen"),
            Some(json!({"thinkingLevel": "LOW"}))
        );
        assert_eq!(
            minimal_thinking_config("gemini-2.5-flash"),
            Some(json!({"thinkingBudget": 0}))
        );
        assert_eq!(minimal_thinking_config("gemini-2.5-pro"), None);
        assert_eq!(minimal_thinking_config("unknown-model"), None);
    }
}

#[cfg(test)]
mod finish_reason_tests {
    use super::validate_finish_reason;

    #[test]
    fn only_natural_stop_is_accepted_as_complete() {
        assert!(validate_finish_reason(Some("STOP")).is_ok());
    }

    #[test]
    fn max_tokens_is_reported_as_truncation() {
        let error = validate_finish_reason(Some("MAX_TOKENS")).expect_err("MAX_TOKENS is incomplete");
        assert_eq!(error.kind, "response_truncated");
    }

    #[test]
    fn continuation_is_not_reported_as_complete_without_following_token() {
        let error = validate_finish_reason(Some("CONTINUATION")).expect_err("continuation is incomplete");
        assert_eq!(error.kind, "response_incomplete");
    }

    #[test]
    fn eof_without_finish_reason_is_an_incomplete_stream() {
        let error = validate_finish_reason(None).expect_err("missing finish reason is incomplete");
        assert_eq!(error.kind, "stream_incomplete");
    }

    #[test]
    fn safety_and_unknown_finish_reasons_are_not_successful() {
        let safety = validate_finish_reason(Some("SAFETY")).expect_err("safety is not a normal completion");
        assert_eq!(safety.kind, "blocked");
        let unknown = validate_finish_reason(Some("UNRECOGNIZED_REASON"))
            .expect_err("unknown terminal reasons must not be accepted");
        assert_eq!(unknown.kind, "bad_response");
    }
}
