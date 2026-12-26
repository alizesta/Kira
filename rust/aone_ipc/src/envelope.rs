//! Strict v1 envelopes. Unknown top-level fields, non-integer/unknown versions and oversized
//! ids are rejected without coercion.
use crate::schema::Registry;
use serde_json::{json, Map, Value};

pub const PROTOCOL_VERSION: i64 = 1;
/// Absolute JSON envelope cap. A 10 MiB WAV expands to about 13.34 MiB in base64.
pub const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
/// Ordinary IPC calls retain the smaller 8 MiB cap; only the bounded WAV upload command
/// may use the larger envelope allowance. The Host independently caps decoded audio at 10 MiB.
pub const MAX_STANDARD_REQUEST_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IpcError {
    pub code: &'static str,
    pub message: String,
    pub recoverable: bool,
}

impl IpcError {
    pub fn new(code: &'static str, message: &str, recoverable: bool) -> Self {
        Self {
            code,
            message: message.into(),
            recoverable,
        }
    }
}

/// Owned request envelope. It is intentionally not Clone because payloads may contain secrets.
#[derive(Debug)]
pub struct CommandRequest {
    pub request_id: String,
    pub command: String,
    pub payload: Map<String, Value>,
    pub character_id: Option<String>,
}

const REQUEST_FIELDS: [&str; 5] = [
    "protocol_version",
    "request_id",
    "command",
    "payload",
    "character_id",
];

/// `request_id` for the error response when it could be read, else empty.
pub fn parse_request(raw: &str, reg: &Registry) -> Result<CommandRequest, (String, IpcError)> {
    let bad =
        |id: &str, msg: &str| Err((id.to_string(), IpcError::new("invalid_request", msg, false)));
    if raw.len() > MAX_REQUEST_BYTES {
        return bad("", "request too large");
    }
    let Ok(Value::Object(mut obj)) = serde_json::from_str::<Value>(raw) else {
        return bad("", "request must be a JSON object");
    };
    let id = obj
        .get("request_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.chars().count() <= 256);
    let echo = id.unwrap_or("");
    if obj.get("protocol_version").and_then(Value::as_i64) != Some(PROTOCOL_VERSION) {
        return bad(echo, "unsupported protocol version");
    }
    if let Some(k) = obj.keys().find(|k| !REQUEST_FIELDS.contains(&k.as_str())) {
        return bad(echo, &format!("unknown field {k}"));
    }
    let Some(request_id) = id else {
        return bad("", "invalid request_id");
    };
    let Some(command) = obj.get("command").and_then(Value::as_str) else {
        return bad(echo, "missing command");
    };    if raw.len() > MAX_STANDARD_REQUEST_BYTES && command != "voice.transcribe_file" {
        return bad(echo, "request too large");
    }
    if !reg.has_command(command) {
        return bad(echo, "unknown command");
    }
    let Some(payload) = obj.get("payload").and_then(Value::as_object) else {
        return bad(echo, "payload must be an object");
    };
    let character_id = match obj.get("character_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= 128 => Some(s.clone()),
        _ => return bad(echo, "invalid character_id"),
    };
    // Disagreement between transport scope and payload scope is rejected, never resolved.
    if let (Some(a), Some(Value::String(b))) = (&character_id, payload.get("character_id")) {
        if a != b {
            return bad(echo, "character_id mismatch");
        }
    }
    let request_id = request_id.to_owned();
    let command = command.to_owned();
    let Some(Value::Object(payload)) = obj.remove("payload") else {
        return bad(&request_id, "payload must be an object");
    };
    Ok(CommandRequest {
        request_id,
        command,
        payload,
        character_id,
    })
}

pub fn ok_response(request_id: &str, payload: Value) -> Value {
    json!({"protocol_version": PROTOCOL_VERSION, "request_id": request_id, "ok": true, "payload": payload})
}

pub fn error_response(request_id: &str, e: &IpcError) -> Value {
    json!({
        "protocol_version": PROTOCOL_VERSION, "request_id": request_id, "ok": false, "payload": {},
        "error": {"code": e.code, "message": e.message, "recoverable": e.recoverable}
    })
}

/// Event/stream scope. An event reaches a subscriber only when every scope the subscriber
/// pinned matches; an unscoped event never reaches a scoped subscriber.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Scope {
    pub character_id: Option<String>,
    pub session_id: Option<String>,
}

pub fn scope_allows(subscriber: &Scope, event: &Scope) -> bool {
    let ok = |want: &Option<String>, have: &Option<String>| want.is_none() || want == have;
    ok(&subscriber.character_id, &event.character_id)
        && ok(&subscriber.session_id, &event.session_id)
}

pub fn event_envelope(
    reg: &Registry,
    event_id: &str,
    event_type: &str,
    ts: &str,
    scope: &Scope,
    payload: Value,
) -> Result<Value, IpcError> {
    if !reg.has_event(event_type) {
        return Err(IpcError::new(
            "invalid_request",
            "unregistered event type",
            false,
        ));
    }
    let mut v = json!({"protocol_version": PROTOCOL_VERSION, "event_id": event_id, "event_type": event_type, "timestamp": ts, "payload": payload});
    if let Some(m) = v.as_object_mut() {
        if let Some(c) = &scope.character_id {
            m.insert("character_id".into(), c.clone().into());
        }
        if let Some(s) = &scope.session_id {
            m.insert("session_id".into(), s.clone().into());
        }
    }
    Ok(v)
}
