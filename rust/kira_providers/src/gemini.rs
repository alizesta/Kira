use crate::common::*;
use kira_chat::gateway::{
    ModelProvider, ModelRequest, ToolCall, ToolExchange, ToolSpec, TurnOutput,
};
use kira_chat::retry::ProviderError;
use kira_chat::route::Route;
use serde_json::{json, Value};

/// FunctionDeclaration.parameters supports only this documented GenerateContent subset.
const GEMINI_FUNCTION_SCHEMA_FIELDS: &[&str] = &[
    "type", "nullable", "required", "format", "description", "properties", "items",
    "enum", "anyOf", "ref", "defs",
];

const GEMINI_SCHEMA_TYPES: &[&str] = &[
    "string", "number", "integer", "boolean", "array", "object",
];

/// Tool providers (especially MCP) may supply full JSON Schema with keywords Gemini rejects.
/// Normalize every nested schema at this provider boundary; capability/MCP validation remains
/// authoritative and is not weakened by omitting model-facing validation hints.
fn gemini_function_schema(schema: &Value) -> Value {
    fn normalize(value: &Value) -> Value {
        match value {
            Value::Object(fields) => {
                let mut output = serde_json::Map::new();
                let mut nullable_from_any_of = false;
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
                                children.iter().map(|(name, schema)| (name.clone(), normalize(schema))).collect(),
                            ),
                            _ => continue,
                        },
                        "items" => match child {
                            Value::Object(_) => normalize(child),
                            _ => continue,
                        },
                        "anyOf" => match child {
                            Value::Array(variants) => {
                                let normalized: Vec<Value> = variants.iter().map(normalize).collect();
                                let is_null = |variant: &Value| variant.as_object().map_or(false, |fields| {
                                    fields.len() == 1 && fields.get("nullable") == Some(&Value::Bool(true))
                                });
                                if normalized.iter().any(is_null) {
                                    nullable_from_any_of = true;
                                }
                                let remaining: Vec<Value> = normalized.into_iter()
                                    .filter(|variant| !is_null(variant)).collect();
                                if remaining.is_empty() {
                                    continue;
                                }
                                Value::Array(remaining)
                            }
                            _ => continue,
                        },
                        "ref" => match child.as_str() {
                            Some(reference) => Value::String(
                                reference.replace("#/$defs/", "#/defs/").replace("#/definitions/", "#/defs/"),
                            ),
                            None => continue,
                        },
                        "required" => match child.as_array() {
                            Some(values) => {
                                let names: Vec<Value> = values.iter()
                                    .filter(|value| value.as_str().map_or(false, |name| !name.is_empty()))
                                    .cloned().collect();
                                if names.is_empty() { continue; }
                                Value::Array(names)
                            }
                            None => continue,
                        },
                        "enum" => match child.as_array() {
                            Some(values) => {
                                let values: Vec<Value> = values.iter().filter_map(|item| {
                                    if let Some(text) = item.as_str() {
                                        Some(Value::String(text.to_owned()))
                                    } else if let Some(number) = item.as_i64() {
                                        Some(Value::String(number.to_string()))
                                    } else if let Some(number) = item.as_u64() {
                                        Some(Value::String(number.to_string()))
                                    } else if let Some(number) = item.as_f64() {
                                        Some(Value::String(number.to_string()))
                                    } else {
                                        item.as_bool().map(|value| Value::String(value.to_string()))
                                    }
                                }).collect();
                                if values.is_empty() { continue; }
                                Value::Array(values)
                            }
                            None => continue,
                        },
                        "nullable" => match child.as_bool() {
                            Some(value) => Value::Bool(value),
                            None => continue,
                        },
                        "type" => match child {
                            Value::String(_) | Value::Array(_) => child.clone(),
                            _ => continue,
                        },
                        "description" | "format" => match child.as_str() {
                            Some(value) => Value::String(value.to_owned()),
                            None => continue,
                        },
                        _ => child.clone(),
                    };
                    output.insert(normalized_key.to_owned(), normalized_value);
                }

                if nullable_from_any_of {
                    output.insert("nullable".to_owned(), Value::Bool(true));
                }
                let declared_type = output.remove("type");
                let mut types: Vec<String> = Vec::new();
                let mut nullable = output.get("nullable") == Some(&Value::Bool(true));
                match declared_type {
                    Some(Value::String(kind)) => {
                        if kind == "null" {
                            nullable = true;
                        } else if GEMINI_SCHEMA_TYPES.contains(&kind.as_str()) {
                            types.push(kind);
                        }
                    }
                    Some(Value::Array(kinds)) => {
                        for kind in kinds.iter().filter_map(Value::as_str) {
                            if kind == "null" {
                                nullable = true;
                            } else if GEMINI_SCHEMA_TYPES.contains(&kind)
                                && !types.iter().any(|known| known == kind)
                            {
                                types.push(kind.to_owned());
                            }
                        }
                    }
                    _ => {}
                }

                if nullable {
                    output.insert("nullable".to_owned(), Value::Bool(true));
                }
                match types.len() {
                    0 => {
                        let has_properties = output.get("properties").and_then(Value::as_object)
                            .map_or(false, |properties| !properties.is_empty());
                        if has_properties {
                            output.insert("type".to_owned(), Value::String("object".to_owned()));
                            if let (Some(required), Some(properties)) = (
                                output.get("required").and_then(Value::as_array).cloned(),
                                output.get("properties").and_then(Value::as_object),
                            ) {
                                let required: Vec<Value> = required.into_iter().filter(|name| {
                                    name.as_str().map_or(false, |name| properties.contains_key(name))
                                }).collect();
                                if required.is_empty() {
                                    output.remove("required");
                                } else {
                                    output.insert("required".to_owned(), Value::Array(required));
                                }
                            }
                        } else if output.contains_key("items") {
                            output.remove("properties");
                            output.remove("required");
                            output.insert("type".to_owned(), Value::String("array".to_owned()));
                        } else {
                            output.remove("properties");
                            output.remove("required");
                        }
                    }
                    1 => {
                        let kind = types[0].clone();
                        output.insert("type".to_owned(), Value::String(kind.clone()));
                        match kind.as_str() {
                            "object" => {
                                output.remove("items");
                                output.remove("format");
                                let has_properties = output.get("properties").and_then(Value::as_object)
                                    .map_or(false, |properties| !properties.is_empty());
                                if !has_properties {
                                    output.remove("properties");
                                    output.remove("required");
                                } else if let (Some(required), Some(properties)) = (
                                    output.get("required").and_then(Value::as_array).cloned(),
                                    output.get("properties").and_then(Value::as_object),
                                ) {
                                    let required: Vec<Value> = required.into_iter().filter(|name| {
                                        name.as_str().map_or(false, |name| properties.contains_key(name))
                                    }).collect();
                                    if required.is_empty() {
                                        output.remove("required");
                                    } else {
                                        output.insert("required".to_owned(), Value::Array(required));
                                    }
                                }
                            }
                            "array" => {
                                output.remove("properties");
                                output.remove("required");
                                output.remove("format");
                            }
                            "string" => {
                                output.remove("properties");
                                output.remove("required");
                                output.remove("items");
                            }
                            "integer" | "number" => {
                                output.remove("properties");
                                output.remove("required");
                                output.remove("items");
                            }
                            _ => {
                                output.remove("properties");
                                output.remove("required");
                                output.remove("items");
                                output.remove("format");
                            }
                        }
                    }
                    _ => {
                        let properties = output.remove("properties");
                        let required = output.remove("required");
                        let items = output.remove("items");
                        let format = output.remove("format");
                        let original_any_of = output.remove("anyOf");
                        let mut branches = Vec::with_capacity(types.len());
                        for kind in types {
                            let mut branch = serde_json::Map::new();
                            branch.insert("type".to_owned(), Value::String(kind.clone()));
                            match kind.as_str() {
                                "object" => {
                                    if let Some(Value::Object(properties)) = properties.as_ref() {
                                        if !properties.is_empty() {
                                            branch.insert("properties".to_owned(), Value::Object(properties.clone()));
                                            if let Some(Value::Array(required)) = required.as_ref() {
                                                let required: Vec<Value> = required.iter().filter(|name| {
                                                    name.as_str().map_or(false, |name| properties.contains_key(name))
                                                }).cloned().collect();
                                                if !required.is_empty() {
                                                    branch.insert("required".to_owned(), Value::Array(required));
                                                }
                                            }
                                        }
                                    }
                                }
                                "array" => {
                                    if let Some(items) = items.as_ref() {
                                        branch.insert("items".to_owned(), items.clone());
                                    }
                                }
                                "string" => {
                                    if let Some(format) = format.as_ref() {
                                        branch.insert("format".to_owned(), format.clone());
                                    }
                                }
                                "integer" | "number" => {
                                    if let Some(Value::String(format)) = format.as_ref() {
                                        if ["int32", "int64", "float", "double"].contains(&format.as_str()) {
                                            branch.insert("format".to_owned(), Value::String(format.clone()));
                                        }
                                    }
                                }
                                _ => {}
                            }
                            if let Some(any_of) = original_any_of.as_ref() {
                                branch.insert("anyOf".to_owned(), any_of.clone());
                            }
                            branches.push(Value::Object(branch));
                        }
                        output.insert("anyOf".to_owned(), Value::Array(branches));
                    }
                }
                Value::Object(output)
            }
            Value::Array(values) => Value::Array(values.iter().map(normalize).collect()),
            _ => value.clone(),
        }
    }

    normalize(schema)
}

/// Build one Gemini declaration. Parameters may be omitted for a zero-argument tool.
fn gemini_function_declaration(tool: &ToolSpec) -> Value {
    let mut declaration = json!({
        "name": tool.name,
        "description": tool.description,
    });
    let schema = gemini_function_schema(&tool.schema);
    let empty_object = schema.get("type").and_then(Value::as_str) == Some("object")
        && schema.get("properties").and_then(Value::as_object).map_or(true, |p| p.is_empty())
        && schema.get("required").and_then(Value::as_array).map_or(true, |r| r.is_empty())
        && schema.get("anyOf").is_none()
        && schema.get("ref").is_none()
        && schema.get("defs").is_none()
        && schema.get("items").is_none()
        && schema.get("enum").is_none()
        && schema.get("format").is_none();
    let has_schema_fields = schema.as_object().map_or(false, |fields| !fields.is_empty());
    if has_schema_fields && !empty_object {
        declaration["parameters"] = schema;
    }
    declaration
}

/// Gemini 3+/thinking models return a `thoughtSignature` on a functionCall part and reject the
/// follow-up request (HTTP 400 INVALID_ARGUMENT) if it is not echoed back. ToolCall has no field
/// for it, so it travels inside the call id as `<id>|<signature>`.
const SIGNATURE_SEPARATOR: char = '|';

fn encode_call_id(base: &str, signature: Option<&str>) -> String {
    match signature {
        Some(signature) => format!("{base}{SIGNATURE_SEPARATOR}{signature}"),
        None => base.to_owned(),
    }
}

fn signature_from_call_id(id: &str) -> Option<&str> {
    id.split_once(SIGNATURE_SEPARATOR)
        .map(|(_, signature)| signature)
        .filter(|signature| !signature.is_empty())
}

/// The low-latency Gemini model used only for short, bounded action-status questions.
const BOUNDED_QUESTION_MODEL: &str = "gemini-flash-lite-latest";

fn effective_request_model(route_model: &str, is_google: bool, bounded_question: bool) -> String {
    if is_google && bounded_question {
        BOUNDED_QUESTION_MODEL.to_owned()
    } else {
        route_model.to_owned()
    }
}

/// The thinking level the owner picked next to the chat box, and the model it was picked for.
static PICKED_THINKING: std::sync::Mutex<Option<(String, &'static str)>> = std::sync::Mutex::new(None);

pub fn set_picked_thinking(picked: Option<(String, &'static str)>) {
    *PICKED_THINKING.lock().unwrap_or_else(|e| e.into_inner()) = picked;
}

/// `None` unless a level was picked for exactly this model.
fn picked_thinking_config(model: &str) -> Option<Value> {
    let guard = PICKED_THINKING.lock().unwrap_or_else(|e| e.into_inner());
    let (picked, level) = guard.as_ref()?;
    picked.eq_ignore_ascii_case(model).then(|| level_config(model, level))
}

/// Gemini 2.5 takes a token budget; later generations take a named level.
fn level_config(model: &str, level: &str) -> Value {
    if model.starts_with("gemini-2.5") {
        let budget = match level {
            "MINIMAL" => 0,
            "LOW" => 1024,
            "MEDIUM" => 8192,
            _ => 24576,
        };
        json!({"thinkingBudget": budget})
    } else {
        json!({"thinkingLevel": level})
    }
}

/// Choose a thinking control supported by the selected Gemini model generation.
fn minimal_thinking_config(model: &str) -> Option<Value> {
    let model = model.trim().to_ascii_lowercase();
    if model == "gemini-flash-lite-latest" || model.starts_with("gemini-3.5-flash-lite") {
        // Gemini 3.5 Flash-Lite defaults to MINIMAL. Omitting the explicit level also avoids
        // requiring thought signatures that this adapter does not preserve in tool history.
        None
    } else if model.starts_with("gemini-3.") || model.starts_with("gemini-4") {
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

/// Gemini can send a structured error as an SSE data event even when the HTTP status is 200.
/// Route it through the same bounded status/reason sanitizer as ordinary HTTP failures.
fn gemini_stream_error(event: &Value) -> Option<ProviderError> {
    let value = event.get("error")?;
    let Some(error) = value.as_object() else {
        return Some(ProviderError::new(
            "bad_response",
            "Gemini returned an invalid provider error event",
            false,
        ));
    };
    let code = error.get("code").and_then(Value::as_u64)
        .and_then(|code| u16::try_from(code).ok())
        .filter(|code| (400..=599).contains(code));
    match code {
        Some(code) => {
            let body = serde_json::to_vec(event).ok()?;
            Some(map_status_with_detail(code, &body))
        }
        None => Some(ProviderError::new(
            "bad_response",
            "Gemini returned an invalid provider error event",
            false,
        )),
    }
}

/// Drops leading model turns and joins neighbours with the same role, keeping every part.
fn normalize_turns(contents: &mut Vec<Value>) {
    let first_user = contents.iter().position(|turn| turn["role"] == "user").unwrap_or(0);
    contents.drain(..first_user);
    let mut merged: Vec<Value> = Vec::with_capacity(contents.len());
    for turn in contents.drain(..) {
        if let Some(last) = merged.last_mut().filter(|last| last["role"] == turn["role"]) {
            if let (Some(parts), Some(more)) = (last["parts"].as_array_mut(), turn["parts"].as_array()) {
                parts.extend(more.iter().cloned());
                continue;
            }
        }
        merged.push(turn);
    }
    *contents = merged;
}

/// The structure of a refused request, never its text, so a 400 can be traced.
fn request_shape(model: &str, body: &Value) -> String {
    let turns: String = body["contents"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|turn| {
            let parts = turn["parts"].as_array().into_iter().flatten();
            let kind = if parts.clone().any(|part| part.get("functionCall").is_some()) {
                "C"
            } else if parts.clone().any(|part| part.get("functionResponse").is_some()) {
                "R"
            } else if parts.clone().any(|part| part.get("inlineData").is_some()) {
                "I"
            } else if turn["role"] == "user" {
                "u"
            } else {
                "m"
            };
            kind
        })
        .collect();
    let tools = body["tools"][0]["functionDeclarations"].as_array().map_or(0, Vec::len);
    format!("[model={model} turns={turns} tools={tools}]")
}

/// Parse a Gemini functionCall part strictly before handing it to the tool runtime.
fn parse_function_call_part(part: &Value) -> Result<Option<ToolCall>, ProviderError> {
    let Some(function_call) = part.get("functionCall") else {
        return Ok(None);
    };
    let name = function_call.get("name").and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty() && name.len() <= 128)
        .ok_or_else(|| ProviderError::new(
            "bad_response",
            "Gemini returned a malformed function call",
            false,
        ))?;
    let arguments = match function_call.get("args") {
        None | Some(Value::Null) => json!({}),
        Some(Value::Object(_)) => function_call["args"].clone(),
        Some(_) => return Err(ProviderError::new(
            "bad_response",
            "Gemini returned malformed function arguments",
            false,
        )),
    };
    let signature = part.get("thoughtSignature").and_then(Value::as_str)
        .filter(|signature| !signature.is_empty());
    Ok(Some(ToolCall {
        id: encode_call_id(&crate::common::synthetic_call_id(), signature),
        name: name.to_owned(),
        arguments,
    }))
}

/// Reads one successful streaming response into text and tool calls.
fn read_stream_reader(
    reader: impl std::io::Read + Send + 'static,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(&str),
    on_usage: &mut dyn FnMut(u64, u64),
) -> Result<TurnOutput, ProviderError> {
    let mut full = String::new();
    let mut usage: Option<(u64, u64)> = None;
    let mut finish_reason: Option<String> = None;
    let mut calls: Vec<ToolCall> = Vec::new();
    for_each_line(BufReader::new(reader), cancel, |line| {
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(false);
        };
        let v: Value = serde_json::from_str(data.trim()).map_err(|_| {
            ProviderError::new("bad_response", "provider sent an unreadable stream", false)
        })?;
        if let Some(error) = gemini_stream_error(&v) {
            return Err(error);
        }
        if let Some(reported) = crate::usage::gemini_usage(&v) {
            usage = Some(reported);
        }
        if v.get("promptFeedback").and_then(|value| value.get("blockReason")).is_some() {
            return Err(ProviderError::new(
                "blocked",
                "Gemini blocked the prompt",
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
            if let Some(call) = parse_function_call_part(part)? {
                calls.push(call);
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

/// Resolves each key's owner-assigned project using its stable credential identity.
pub type KeyProjectResolver = Arc<dyn Fn(&[(u32, &str)]) -> Vec<String> + Send + Sync>;
static KEY_PROJECTS: std::sync::OnceLock<KeyProjectResolver> = std::sync::OnceLock::new();

pub fn set_key_project_resolver(resolver: KeyProjectResolver) {
    let _ = KEY_PROJECTS.set(resolver);
}

fn key_projects(keys: &[(u32, &str)]) -> Vec<String> {
    KEY_PROJECTS.get().map(|resolve| resolve(keys)).unwrap_or_default()
}

/// How a failed attempt may be recovered: quota retires the project, a transient server or
/// conflict error rotates the key; everything else (bad key, bad request, safety) is final.
fn failure_class(error: &ProviderError) -> Option<kira_chat::failover::Failure> {
    use kira_chat::failover::Failure;
    match error.kind.as_str() {
        "quota" => Some(Failure::Quota),
        "server_error" | "conflict" => Some(Failure::Transient),
        _ => None,
    }
}

#[allow(dead_code)]
fn can_retry_sse_quota(
    error: &ProviderError,
    emitted_text: bool,
    cancelled: bool,
    has_next_key: bool,
) -> bool {
    error.kind == "quota" && !emitted_text && !cancelled && has_next_key
}

fn read_stream(
    resp: ureq::Response,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(&str),
    on_usage: &mut dyn FnMut(u64, u64),
) -> Result<TurnOutput, ProviderError> {
    read_stream_reader(resp.into_reader(), cancel, emit, on_usage)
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
        let mut keys: Vec<(u32, &str)> = Vec::with_capacity(key_leases.len());
        for (slot, lease) in key_leases.iter().enumerate() {
            let text = std::str::from_utf8(lease.as_bytes()).map_err(|_| ProviderError::new(
                "credential_invalid_encoding",
                "stored Google credential is not valid UTF-8",
                false,
            ))?;
            let key = text.trim();
            if !key.is_empty() && !key.starts_with('#') {
                keys.push((slot as u32 + 1, key));
            }
        }
        if keys.is_empty() {
            return Err(missing_key_error(
                crate::credential::CredentialAvailability::NotConfigured,
                "Google",
            ));
        }
        // Bounded action-status questions are served by Flash-Lite instead of the configured
        // deep model. Role-level minimal-thinking remains a generation setting on the chosen route.
        let model = effective_request_model(&route.model, route.is_google, q.minimal_thinking);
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
        // A turn list that starts with a reply, or repeats a role, can be refused with 400
        // INVALID_ARGUMENT, above all before a function call.
        normalize_turns(&mut contents);
        if !history.is_empty() {
            // Gemini 3.x/4.x reject a replayed functionCall without a thoughtSignature. The real
            // one is echoed when the model sent it; otherwise the first call of the turn carries
            // Google's documented validator bypass value.
            let needs_signature = {
                let model = model.trim().to_ascii_lowercase();
                // Everything but 1.x/2.x, including names without a number
                // (gemini-helium, gemini-flash-latest), which point at signature models.
                !(model.starts_with("gemini-1") || model.starts_with("gemini-2"))
                    || picked_thinking_config(&model).is_some()
            };
            let calls: Vec<Value> = history
                .iter()
                .enumerate()
                .map(|(index, h)| {
                    let mut part =
                        json!({"functionCall": {"name": h.call.name, "args": h.call.arguments}});
                    if let Some(signature) = signature_from_call_id(&h.call.id) {
                        part["thoughtSignature"] = json!(signature);
                    } else if needs_signature && index == 0 {
                        part["thoughtSignature"] = json!("skip_thought_signature_validator");
                    }
                    part
                })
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
            let decls: Vec<Value> = tools.iter().map(gemini_function_declaration).collect();
            body["tools"] = json!([{"functionDeclarations": decls}]);
        }
        let thinking = picked_thinking_config(&model).or_else(|| {
            (q.minimal_thinking || route.minimal_thinking)
                .then(|| minimal_thinking_config(&model))
                .flatten()
        });
        if let Some(thinking_config) = thinking {
            body["generationConfig"] = json!({"thinkingConfig": thinking_config});
        }
        let url = format!(
            "{}/v1beta/models/{}:streamGenerateContent?alt=sse",
            self.base_url, model
        );
        // One deterministic plan per request (OPT-092): a transient 409/503 rotates to the next
        // key of the SAME model; a 429 retires the key's whole project (one quota pool) so only a
        // key of another project is tried; every other error is returned as is. Nothing is retried
        // once answer text was emitted or after cancellation. The last failure is kept in the
        // usage ledger so the Keys page can show why the model stopped.
        let projects = key_projects(&keys);
        let slots: Vec<kira_chat::failover::KeySlot> = keys
            .iter()
            .enumerate()
            .map(|(slot, (position, _))| kira_chat::failover::KeySlot {
                index: *position,
                project: projects.get(slot).cloned().unwrap_or_else(|| "default".to_owned()),
            })
            .collect();
        let mut plan = kira_chat::failover::FailoverPlan::new(vec![model.clone()], slots);
        let mut last_error: Option<ProviderError> = None;
        while let Some(attempt) = plan.next_attempt() {
            let position = attempt.key.index;
            let key = keys
                .iter()
                .find(|(p, _)| *p == position)
                .map(|(_, key)| *key)
                .unwrap_or_default();
            let label = format!("google-key-{position}");
            let agent = guarded_agent(
                &url,
                q.timeout.min(std::time::Duration::from_secs(5)),
                q.timeout,
                true,
                true,
                cancel,
            )?;
            // header, never the query string: URLs end up in logs and error text
            let sent = agent
                .post(&url)
                .set("x-goog-api-key", key)
                .send_json(body.clone())
                .map_err(map_error);
            let error = match sent {
                Ok(resp) => {
                    let mut record = |input: u64, output: u64| {
                        self.usage.record("google", &label, &model, input, output);
                    };
                    let mut emitted_text = false;
                    let mut attempt_emit = |chunk: &str| {
                        if !chunk.is_empty() {
                            emitted_text = true;
                        }
                        emit(chunk);
                    };
                    let outcome = read_stream(resp, cancel, &mut attempt_emit, &mut record);
                    match outcome {
                        Ok(turn) => {
                            self.usage.clear_error(&route.model);
                            return Ok(turn);
                        }
                        // An SSE error event may arrive after an HTTP 200; only before output.
                        Err(error) => {
                            if emitted_text {
                                self.usage.record_error(&route.model, &error.kind, &error.message);
                                return Err(error);
                            }
                            error
                        }
                    }
                }
                Err(error) => error,
            };
            let cancelled = cancel.load(std::sync::atomic::Ordering::SeqCst);
            match failure_class(&error).filter(|_| !cancelled) {
                Some(failure) => {
                    plan.report(&attempt, failure);
                    last_error = Some(error);
                }
                None => {
                    let mut error = error;
                    if error.kind == "bad_request" {
                        error.message = format!("{} {}", error.message, request_shape(&model, &body));
                    }
                    self.usage.record_error(&route.model, &error.kind, &error.message);
                    return Err(error);
                }
            }
        }
        let error = last_error.unwrap_or_else(|| {
            ProviderError::new(
                crate::credential::KIND_NOT_CONFIGURED,
                "API key is not configured",
                false,
            )
        });
        self.usage.record_error(&route.model, &error.kind, &error.message);
        Err(error)
    }
}

#[cfg(test)]
mod thought_signature_tests {
    use super::{encode_call_id, signature_from_call_id};

    #[test]
    fn signature_round_trips_through_call_id() {
        let id = encode_call_id("call_1", Some("abc123=="));
        assert_eq!(signature_from_call_id(&id), Some("abc123=="));
    }

    #[test]
    fn call_id_without_signature_has_none() {
        let id = encode_call_id("call_1", None);
        assert_eq!(id, "call_1");
        assert_eq!(signature_from_call_id(&id), None);
    }
}

#[cfg(test)]
mod gemini_function_schema_tests {
    use super::{gemini_function_declaration, gemini_function_schema};
    use kira_chat::gateway::ToolSpec;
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
    #[test]
    fn converts_nullable_object_and_property_types_from_json_schema_unions() {
        let input = json!({
            "type": ["object", "null"],
            "properties": {
                "enabled": { "type": ["boolean", "null"] }
            },
            "required": []
        });
        assert_eq!(gemini_function_schema(&input), json!({
            "type": "object",
            "nullable": true,
            "properties": {
                "enabled": { "type": "boolean", "nullable": true }
            }
        }));
    }

    #[test]
    fn converts_multiple_non_null_types_to_supported_any_of_branches() {
        let input = json!({
            "type": ["object", "string", "null"],
            "properties": { "name": { "type": "string" } },
            "required": ["name", "missing"]
        });
        assert_eq!(gemini_function_schema(&input), json!({
            "nullable": true,
            "anyOf": [
                {
                    "type": "object",
                    "properties": { "name": { "type": "string" } },
                    "required": ["name"]
                },
                { "type": "string" }
            ]
        }));
    }

    #[test]
    fn removes_empty_object_constraints_and_omits_parameters_for_no_argument_tools() {
        let schema = gemini_function_schema(&json!({
            "type": "object",
            "properties": {},
            "required": []
        }));
        assert_eq!(schema, json!({"type": "object"}));
        let tool = ToolSpec {
            name: "health_check".into(),
            description: "Check health".into(),
            schema,
        };
        let declaration = gemini_function_declaration(&tool);
        assert!(declaration.get("parameters").is_none());

        let with_parameters = ToolSpec {
            name: "open_app".into(),
            description: "Open an installed application".into(),
            schema: json!({
                "type": "object",
                "properties": { "app": { "type": "string" } },
                "required": ["app"]
            }),
        };
        assert_eq!(
            gemini_function_declaration(&with_parameters)["parameters"]["required"],
            json!(["app"])
        );
    }

    #[test]
    fn normalizes_non_string_enum_values_to_generate_content_strings() {
        let input = json!({
            "type": "object",
            "properties": {
                "mode": { "type": "integer", "enum": [1, 2, 3] }
            }
        });
        assert_eq!(
            gemini_function_schema(&input)["properties"]["mode"]["enum"],
            json!(["1", "2", "3"])
        );
    }

}

#[cfg(test)]
mod minimal_thinking_config_tests {
    use super::minimal_thinking_config;
    use serde_json::json;

    #[test]
    fn bounded_questions_use_flash_lite_without_changing_normal_route_models() {
        assert_eq!(
            super::effective_request_model("gemini-4-hydrogen", true, true),
            "gemini-flash-lite-latest"
        );
        assert_eq!(
            super::effective_request_model("gemini-4-hydrogen", true, false),
            "gemini-4-hydrogen"
        );
        assert_eq!(
            super::effective_request_model("custom-model", false, true),
            "custom-model"
        );
    }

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

#[cfg(test)]
mod function_call_payload_tests {
    use super::parse_function_call_part;
    use serde_json::json;

    #[test]
    fn accepts_object_arguments_and_defaults_missing_arguments() {
        let call = parse_function_call_part(&json!({
            "functionCall": {"name": "desktop_open_app", "args": {"app": "Steam"}}
        })).unwrap().unwrap();
        assert_eq!(call.name, "desktop_open_app");
        assert_eq!(call.arguments, json!({"app": "Steam"}));

        let empty = parse_function_call_part(&json!({
            "functionCall": {"name": "health_check"}
        })).unwrap().unwrap();
        assert_eq!(empty.arguments, json!({}));
    }

    #[test]
    fn rejects_missing_or_invalid_function_names() {
        for payload in [
            json!({"functionCall": {"args": {}}}),
            json!({"functionCall": {"name": "", "args": {}}}),
            json!({"functionCall": {"name": 42, "args": {}}}),
        ] {
            assert_eq!(parse_function_call_part(&payload).unwrap_err().kind, "bad_response");
        }
    }

    #[test]
    fn rejects_non_object_function_arguments() {
        for args in [json!("not-an-object"), json!([1, 2]), json!(true)] {
            let payload = json!({"functionCall": {"name": "open_app", "args": args}});
            assert_eq!(parse_function_call_part(&payload).unwrap_err().kind, "bad_response");
        }
    }

    #[test]
    fn ignores_parts_without_function_calls() {
        assert!(parse_function_call_part(&json!({"text": "hello"})).unwrap().is_none());
    }
}

#[cfg(test)]
mod stream_error_event_tests {
    use super::{gemini_stream_error, normalize_turns, request_shape};
    use serde_json::json;

    #[test]
    fn turns_start_with_the_owner_and_alternate() {
        let turn = |role: &str| json!({"role": role, "parts": [{"text": role}]});
        let mut contents = vec![turn("model"), turn("user"), turn("model"), turn("model")];
        normalize_turns(&mut contents);
        assert_eq!(contents.len(), 2);
        assert_eq!(contents[1]["parts"].as_array().unwrap().len(), 2);
        let body = json!({"contents": contents});
        assert_eq!(request_shape("m", &body), "[model=m turns=um tools=0]");
    }

    #[test]
    fn maps_sse_http_200_quota_error_to_retryable_quota() {
        let error = gemini_stream_error(&json!({
            "error": {"code": 429, "status": "RESOURCE_EXHAUSTED",
                      "message": "provider text must not be surfaced"}
        })).unwrap();
        assert_eq!(error.kind, "quota");
        assert!(error.retryable);
        assert!(error.message.contains("HTTP 429"));
        assert!(error.message.contains("RESOURCE_EXHAUSTED"));
        assert!(!error.message.contains("provider text"));
    }

    #[test]
    fn maps_sse_server_error_to_retryable_server_failure() {
        let error = gemini_stream_error(&json!({
            "error": {"code": 503, "status": "UNAVAILABLE"}
        })).unwrap();
        assert_eq!(error.kind, "server_error");
        assert!(error.retryable);
    }

    #[test]
    fn malformed_sse_error_is_explicit_and_non_retryable() {
        let error = gemini_stream_error(&json!({
            "error": {"message": "private provider detail"}
        })).unwrap();
        assert_eq!(error.kind, "bad_response");
        assert!(!error.retryable);
        assert!(!error.message.contains("private provider detail"));
    }

    #[test]
    fn ordinary_candidate_events_are_not_provider_errors() {
        assert!(gemini_stream_error(&json!({
            "candidates": [{"finishReason": "STOP"}]
        })).is_none());
    }
}


#[cfg(test)]
mod gemini_stream_reader_tests {
    use super::read_stream_reader;
    use serde_json::json;
    use std::io::Cursor;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn event(value: serde_json::Value) -> String {
        format!("data: {}\n\n", value)
    }

    fn read(input: String, cancel: &AtomicBool) -> Result<String, kira_chat::retry::ProviderError> {
        let mut output = String::new();
        let mut usage = |_: u64, _: u64| {};
        let mut emit = |chunk: &str| output.push_str(chunk);
        let result = read_stream_reader(Cursor::new(input.into_bytes()), cancel, &mut emit, &mut usage);
        result.map(|turn| turn.text)
    }

    #[test]
    fn complete_sse_returns_text_only_after_stop() {
        let stream = event(json!({"candidates":[{"content":{"parts":[{"text":"hello"}]}}]}))
            + &event(json!({"candidates":[{"finishReason":"STOP"}]}));
        assert_eq!(read(stream, &AtomicBool::new(false)).unwrap(), "hello");
    }

    #[test]
    fn eof_after_partial_text_is_not_success() {
        let stream = event(json!({"candidates":[{"content":{"parts":[{"text":"partial"}]}}]}));
        let error = read(stream, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(error.kind, "stream_incomplete");
    }

    #[test]
    fn max_tokens_and_continuation_are_not_successful_streams() {
        for (reason, expected) in [
            ("MAX_TOKENS", "response_truncated"),
            ("CONTINUATION", "response_incomplete"),
        ] {
            let stream = event(json!({"candidates":[{"finishReason":reason}]}));
            assert_eq!(read(stream, &AtomicBool::new(false)).unwrap_err().kind, expected);
        }
    }

    #[test]
    fn structured_sse_quota_error_is_returned_as_quota() {
        let stream = event(json!({"error":{"code":429,"status":"RESOURCE_EXHAUSTED"}}));
        let error = read(stream, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(error.kind, "quota");
        assert!(error.retryable);
    }

    #[test]
    fn malformed_error_event_is_not_treated_as_an_empty_candidate() {
        let stream = event(json!({"error":"invalid"}));
        assert_eq!(read(stream, &AtomicBool::new(false)).unwrap_err().kind, "bad_response");
    }

    #[test]
    fn cancellation_after_emitted_text_returns_cancelled_partial_turn() {
        let cancel = AtomicBool::new(false);
        let stream = event(json!({"candidates":[{"content":{"parts":[{"text":"partial"}]}}]}))
            + &event(json!({"candidates":[{"finishReason":"STOP"}]}));
        let mut output = String::new();
        let mut usage = |_: u64, _: u64| {};
        let flag = &cancel;
        let mut emit = |chunk: &str| {
            output.push_str(chunk);
            flag.store(true, Ordering::SeqCst);
        };
        let turn = read_stream_reader(Cursor::new(stream.into_bytes()), &cancel, &mut emit, &mut usage).unwrap();
        assert_eq!(turn.text, "partial");
        assert!(turn.calls.is_empty());
    }
}


#[cfg(test)]
mod sse_quota_retry_policy_tests {
    use super::can_retry_sse_quota;
    use kira_chat::retry::ProviderError;

    #[test]
    fn retries_sse_quota_only_before_output_and_when_another_key_is_available() {
        let quota = ProviderError::new("quota", "HTTP 429", true);
        assert!(can_retry_sse_quota(&quota, false, false, true));
        assert!(!can_retry_sse_quota(&quota, true, false, true));
        assert!(!can_retry_sse_quota(&quota, false, true, true));
        assert!(!can_retry_sse_quota(&quota, false, false, false));

        let unavailable = ProviderError::new("server_error", "HTTP 503", true);
        assert!(!can_retry_sse_quota(&unavailable, false, false, true));
    }
}

#[cfg(test)]
mod picked_thinking_tests {
    use super::*;

    #[test]
    fn a_picked_level_applies_only_to_its_model() {
        set_picked_thinking(Some(("gemini-4-neon".to_owned(), "XHIGH")));
        assert_eq!(picked_thinking_config("gemini-4-neon"), Some(json!({"thinkingLevel": "XHIGH"})));
        assert_eq!(picked_thinking_config("gemini-flash-lite-latest"), None);
        set_picked_thinking(None);
        assert_eq!(level_config("gemini-2.5-flash", "LOW"), json!({"thinkingBudget": 1024}));
    }
}
