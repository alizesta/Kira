//! Versioned transport contracts shared by the Rust Runtime and Tauri adapters.
//!
//! Command-specific payload validation and authorization are deliberately owned by
//! the Runtime command catalogue, not by this transport module.

use crate::CharacterId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const IPC_PROTOCOL_VERSION: u16 = 1;

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-'))
}

fn valid_rfc3339(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 20 || bytes.len() > 64
        || bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || !matches!(bytes.get(10), Some(b'T' | b't'))
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| {
        bytes.get(range).is_some_and(|part| part.iter().all(u8::is_ascii_digit))
    };
    if !digits(0..4) || !digits(5..7) || !digits(8..10)
        || !digits(11..13) || !digits(14..16) || !digits(17..19)
    {
        return false;
    }
    let number = |start: usize, end: usize| {
        std::str::from_utf8(&bytes[start..end]).ok().and_then(|part| part.parse::<u32>().ok())
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        number(0, 4), number(5, 7), number(8, 10),
        number(11, 13), number(14, 16), number(17, 19),
    ) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    if day == 0 || day > month_days || hour > 23 || minute > 59 || second > 60 {
        return false;
    }
    let mut index = 19;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if index == start {
            return false;
        }
    }
    match bytes.get(index) {
        Some(b'Z' | b'z') => index + 1 == bytes.len(),
        Some(b'+' | b'-') => {
            if bytes.len() != index + 6 || bytes.get(index + 3) != Some(&b':')
                || !bytes.get(index + 1..index + 3).is_some_and(|part| part.iter().all(u8::is_ascii_digit))
                || !bytes.get(index + 4..index + 6).is_some_and(|part| part.iter().all(u8::is_ascii_digit))
            {
                return false;
            }
            let (Some(offset_hour), Some(offset_minute)) = (
                number(index + 1, index + 3), number(index + 4, index + 6),
            ) else {
                return false;
            };
            offset_hour <= 23 && offset_minute <= 59
        }
        _ => false,
    }
}

fn valid_dotted_name(value: &str) -> bool {
    if value.len() < 3 || value.len() > 128 {
        return false;
    }
    let mut segments = value.split('.');
    segments.all(|segment| {
        let mut bytes = segment.bytes();
        matches!(bytes.next(), Some(first) if first.is_ascii_lowercase())
            && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    }) && value.contains('.')
}

/// Explicit identity carried across IPC. Command policy decides which fields are required.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdentityScope {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_id: Option<CharacterId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invocation_id: Option<String>,
}

impl IdentityScope {
    pub fn validate(&self) -> Result<(), &'static str> {
        for value in [
            self.session_id.as_deref(),
            self.conversation_id.as_deref(),
            self.run_id.as_deref(),
            self.turn_id.as_deref(),
            self.invocation_id.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !valid_id(value) {
                return Err("scope contains an invalid identifier");
            }
        }
        if (self.session_id.is_some() || self.conversation_id.is_some() || self.run_id.is_some())
            && self.character_id.is_none()
        {
            return Err("session, conversation and run scope require character_id");
        }
        if self.turn_id.is_some() && self.conversation_id.is_none() {
            return Err("turn scope requires conversation_id");
        }
        if self.invocation_id.is_some() && self.run_id.is_none() {
            return Err("invocation scope requires run_id");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandRequest<P> {
    pub protocol_version: u16,
    pub request_id: String,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<IdentityScope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deadline_ms: Option<u32>,
    pub payload: P,
}

impl<P> CommandRequest<P> {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.protocol_version != IPC_PROTOCOL_VERSION {
            return Err("unsupported IPC protocol version");
        }
        if !valid_id(&self.request_id) || !valid_dotted_name(&self.command) {
            return Err("invalid request identifier or command name");
        }
        if self.deadline_ms.is_some_and(|deadline| !(1..=300_000).contains(&deadline)) {
            return Err("deadline_ms must be within 1..=300000");
        }
        if let Some(scope) = &self.scope {
            scope.validate()?;
        }
        Ok(())
    }
}

/// Stable, transport-level error taxonomy. Domain errors are translated at the adapter edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IpcErrorCode {
    InvalidInput,
    UnsupportedVersion,
    NotFound,
    Conflict,
    Unauthorized,
    Forbidden,
    ApprovalRequired,
    Cancelled,
    DeadlineExceeded,
    Unavailable,
    RateLimited,
    Internal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IpcDetailValue {
    Text(String),
    Number(f64),
    Boolean(bool),
    Null(()),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IpcError {
    pub code: IpcErrorCode,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
    /// Safe scalar metadata only. Never put secrets, user content or raw tool output here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<BTreeMap<String, IpcDetailValue>>,
}

impl IpcError {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.message.trim().is_empty() || self.message.chars().count() > 512 {
            return Err("IPC error message must contain 1..=512 characters");
        }
        if self.correlation_id.as_deref().is_some_and(|id| !valid_id(id)) {
            return Err("invalid error correlation_id");
        }
        if self.details.as_ref().is_some_and(|details| {
            details.values().any(|value| matches!(value, IpcDetailValue::Number(number) if !number.is_finite()))
        }) {
            return Err("error details cannot contain non-finite numbers");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CommandResponse<T> {
    Ok {
        protocol_version: u16,
        request_id: String,
        result: T,
    },
    Error {
        protocol_version: u16,
        request_id: String,
        error: IpcError,
    },
}

impl<T> CommandResponse<T> {
    pub fn validate(&self) -> Result<(), &'static str> {
        let (version, request_id) = match self {
            Self::Ok { protocol_version, request_id, .. }
            | Self::Error { protocol_version, request_id, .. } => (*protocol_version, request_id),
        };
        if version != IPC_PROTOCOL_VERSION {
            return Err("unsupported IPC protocol version");
        }
        if !valid_id(request_id) {
            return Err("invalid response request_id");
        }
        if let Self::Error { error, .. } = self {
            error.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventEnvelope<P> {
    pub protocol_version: u16,
    pub event_id: String,
    pub event_name: String,
    pub occurred_at: String,
    pub scope: IdentityScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
    pub payload: P,
}

impl<P> EventEnvelope<P> {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.protocol_version != IPC_PROTOCOL_VERSION {
            return Err("unsupported IPC protocol version");
        }
        if !valid_id(&self.event_id) || !valid_dotted_name(&self.event_name) {
            return Err("invalid event identifier or name");
        }
        if !valid_rfc3339(&self.occurred_at) {
            return Err("occurred_at must be a valid RFC 3339 timestamp");
        }
        self.scope.validate()?;
        if self.request_id.as_deref().is_some_and(|id| !valid_id(id))
            || self.correlation_id.as_deref().is_some_and(|id| !valid_id(id))
        {
            return Err("invalid event correlation identifier");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamFrameKind {
    Chunk,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamFrame<P> {
    pub protocol_version: u16,
    pub stream_id: String,
    pub request_id: String,
    pub sequence: u64,
    pub kind: StreamFrameKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<P>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<IpcError>,
}

impl<P> StreamFrame<P> {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.protocol_version != IPC_PROTOCOL_VERSION {
            return Err("unsupported IPC protocol version");
        }
        if !valid_id(&self.stream_id) || !valid_id(&self.request_id) {
            return Err("invalid stream or request identifier");
        }
        match self.kind {
            StreamFrameKind::Chunk if self.payload.is_some() && self.error.is_none() => Ok(()),
            StreamFrameKind::Failed if self.payload.is_none() && self.error.is_some() => {
                self.error.as_ref().map_or(Ok(()), IpcError::validate)
            }
            StreamFrameKind::Completed | StreamFrameKind::Cancelled
                if self.payload.is_none() && self.error.is_none() => Ok(()),
            _ => Err("stream frame fields do not match frame kind"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelRequest {
    pub protocol_version: u16,
    pub request_id: String,
    pub target_request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl CancelRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.protocol_version != IPC_PROTOCOL_VERSION {
            return Err("unsupported IPC protocol version");
        }
        if !valid_id(&self.request_id) || !valid_id(&self.target_request_id) {
            return Err("invalid cancellation identifier");
        }
        if self.reason.as_ref().is_some_and(|reason| reason.chars().count() > 256) {
            return Err("cancellation reason exceeds 256 characters");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelResponse {
    pub protocol_version: u16,
    pub request_id: String,
    pub target_request_id: String,
    pub accepted: bool,
}

impl CancelResponse {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.protocol_version != IPC_PROTOCOL_VERSION {
            return Err("unsupported IPC protocol version");
        }
        if !valid_id(&self.request_id) || !valid_id(&self.target_request_id) {
            return Err("invalid cancellation response identifier");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn character() -> CharacterId {
        CharacterId::new("kira").unwrap_or_else(|error| panic!("valid test character: {error}"))
    }

    #[test]
    fn identity_scope_requires_parent_identity() {
        let scope = IdentityScope {
            session_id: Some("session-1".into()),
            ..IdentityScope::default()
        };
        assert!(scope.validate().is_err());
    }

    #[test]
    fn identity_scope_requires_conversation_for_turn_and_run_for_invocation() {
        let turn = IdentityScope {
            character_id: Some(character()),
            turn_id: Some("turn-1".into()),
            ..IdentityScope::default()
        };
        assert!(turn.validate().is_err());
        let invocation = IdentityScope {
            character_id: Some(character()),
            invocation_id: Some("invoke-1".into()),
            ..IdentityScope::default()
        };
        assert!(invocation.validate().is_err());
    }

    #[test]
    fn request_rejects_bad_command_version_and_deadline() {
        let request = CommandRequest {
            protocol_version: IPC_PROTOCOL_VERSION,
            request_id: "req-1".into(),
            command: "Chat.submit".into(),
            scope: None,
            deadline_ms: Some(0),
            payload: (),
        };
        assert!(request.validate().is_err());
    }

    #[test]
    fn stream_frame_shape_is_bound_to_kind() {
        let frame: StreamFrame<()> = StreamFrame {
            protocol_version: IPC_PROTOCOL_VERSION,
            stream_id: "stream-1".into(),
            request_id: "req-1".into(),
            sequence: 0,
            kind: StreamFrameKind::Completed,
            payload: Some(()),
            error: None,
        };
        assert!(frame.validate().is_err());
    }

    #[test]
    fn error_messages_are_bounded_and_nonempty() {
        let error = IpcError {
            code: IpcErrorCode::Internal,
            message: " ".into(),
            retryable: false,
            correlation_id: None,
            details: None,
        };
        assert!(error.validate().is_err());
    }

    #[test]
    fn event_timestamp_requires_rfc3339_date_time() {
        assert!(valid_rfc3339("2026-12-08T10:15:30Z"));
        assert!(valid_rfc3339("2024-02-29T10:15:30.123+03:30"));
        assert!(!valid_rfc3339("2025-02-29T10:15:30Z"));
        assert!(!valid_rfc3339("not-a-date"));
    }
}
