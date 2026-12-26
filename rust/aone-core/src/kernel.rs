//! Small shared Kernel contract (KRP-011): typed opaque IDs, injectable clocks and deadlines,
//! a stable error envelope and an immutable event envelope. Domain-neutral; no I/O, no globals.

use crate::{CharacterId, CoreError};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn valid_opaque(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
}

macro_rules! opaque_id {
    ($(#[$meta:meta])* $name:ident, $max:expr) => {
        $(#[$meta])*
        #[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Maximum accepted length for this identifier.
            pub const MAX_LEN: usize = $max;

            pub fn new(value: impl Into<String>) -> Result<Self, CoreError> {
                let value = value.into();
                if !valid_opaque(&value, Self::MAX_LEN) {
                    return Err(CoreError::InvalidContract(concat!("invalid ", stringify!($name))));
                }
                Ok(Self(value))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

opaque_id!(/// One request lifecycle; matches IPC v1 `request_id` (≤256).
    RequestId, 256);
opaque_id!(/// One live interaction session; matches IPC v1 `session_id` (≤128).
    SessionId, 128);
opaque_id!(/// One durable Harness execution.
    RunId, 128);
opaque_id!(/// One durable conversation; never interchangeable with a session.
    ConversationId, 128);
opaque_id!(/// A Harness profile (chat, background, plan, kode...).
    ProfileId, 80);
opaque_id!(/// One model/action turn inside a Run.
    TurnId, 128);
opaque_id!(/// One capability invocation.
    InvocationId, 128);
opaque_id!(/// Joins diagnostics and events across a wider operation.
    CorrelationId, 256);
opaque_id!(/// One emitted event; supports deduplication.
    EventId, 256);

/// Wall-clock time for persisted UTC timestamps. Never use it for timeouts.
pub trait Clock: Send + Sync {
    fn unix_seconds(&self) -> i64;
}

/// Monotonic time for in-process timeouts. Never serialize it.
pub trait MonotonicClock: Send + Sync {
    fn now(&self) -> Duration;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn unix_seconds(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
}

#[derive(Clone, Debug)]
pub struct SystemMonotonic(Instant);

impl SystemMonotonic {
    pub fn new() -> Self {
        Self(Instant::now())
    }
}

impl Default for SystemMonotonic {
    fn default() -> Self {
        Self::new()
    }
}

impl MonotonicClock for SystemMonotonic {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
}

/// Deterministic clock for tests; time moves only when advanced.
#[derive(Clone, Debug, Default)]
pub struct ManualClock {
    wall: Arc<AtomicU64>,
    mono_ms: Arc<AtomicU64>,
}

impl ManualClock {
    pub fn new(unix_seconds: i64) -> Self {
        Self {
            wall: Arc::new(AtomicU64::new(unix_seconds.max(0) as u64)),
            mono_ms: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn advance(&self, by: Duration) {
        self.mono_ms
            .fetch_add(by.as_millis() as u64, Ordering::SeqCst);
        self.wall.fetch_add(by.as_secs(), Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn unix_seconds(&self) -> i64 {
        self.wall.load(Ordering::SeqCst) as i64
    }
}

impl MonotonicClock for ManualClock {
    fn now(&self) -> Duration {
        Duration::from_millis(self.mono_ms.load(Ordering::SeqCst))
    }
}

/// A monotonic deadline; propagate it instead of re-deriving timeouts per layer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Deadline {
    at: Duration,
}

impl Deadline {
    pub fn after(clock: &dyn MonotonicClock, budget: Duration) -> Self {
        Self {
            at: clock.now().saturating_add(budget),
        }
    }

    pub fn remaining(&self, clock: &dyn MonotonicClock) -> Duration {
        self.at.saturating_sub(clock.now())
    }

    pub fn expired(&self, clock: &dyn MonotonicClock) -> bool {
        self.remaining(clock).is_zero()
    }

    /// The earlier of two deadlines, so a child can never outlive its parent.
    pub fn min(self, other: Self) -> Self {
        if self.at <= other.at {
            self
        } else {
            other
        }
    }
}

/// Stable, serializable error: bounded code, safe message, retryability. Source errors stay private.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ErrorEnvelope {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<CorrelationId>,
}

impl ErrorEnvelope {
    pub const MAX_CODE: usize = 64;
    pub const MAX_MESSAGE: usize = 512;

    pub fn new(
        code: &str,
        message: &str,
        retryable: bool,
        correlation_id: Option<CorrelationId>,
    ) -> Result<Self, CoreError> {
        let code_ok = !code.is_empty()
            && code.len() <= Self::MAX_CODE
            && code
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.');
        if !code_ok {
            return Err(CoreError::InvalidContract("invalid error code"));
        }
        if message.len() > Self::MAX_MESSAGE || message.chars().any(|c| c.is_control()) {
            return Err(CoreError::InvalidContract("invalid error message"));
        }
        Ok(Self {
            code: code.to_owned(),
            message: message.to_owned(),
            retryable,
            correlation_id,
        })
    }
}

/// Immutable event envelope. Domain payloads stay in their owning crate; telemetry stays separate.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EventEnvelope<P> {
    pub event_id: EventId,
    pub event_type: String,
    pub contract_version: u32,
    pub occurred_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_id: Option<CharacterId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<CorrelationId>,
    pub payload: P,
}

impl<P> EventEnvelope<P> {
    pub const SUPPORTED_VERSION: u32 = 1;
    pub const MAX_TYPE: usize = 96;

    pub fn new(
        event_id: EventId,
        event_type: &str,
        occurred_at: i64,
        character_id: Option<CharacterId>,
        correlation_id: Option<CorrelationId>,
        payload: P,
    ) -> Result<Self, CoreError> {
        Self::validated(Self {
            event_id,
            event_type: event_type.to_owned(),
            contract_version: Self::SUPPORTED_VERSION,
            occurred_at,
            character_id,
            correlation_id,
            payload,
        })
    }

    fn validated(self) -> Result<Self, CoreError> {
        if self.contract_version != Self::SUPPORTED_VERSION {
            return Err(CoreError::InvalidContract(
                "unsupported event contract version",
            ));
        }
        let t = &self.event_type;
        if t.is_empty()
            || t.len() > Self::MAX_TYPE
            || !t
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
        {
            return Err(CoreError::InvalidContract("invalid event type"));
        }
        crate::validate_unix_timestamp(self.occurred_at)?;
        Ok(self)
    }
}

impl<'de, P: Deserialize<'de>> Deserialize<'de> for EventEnvelope<P> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw<P> {
            event_id: EventId,
            event_type: String,
            contract_version: u32,
            occurred_at: i64,
            #[serde(default)]
            character_id: Option<CharacterId>,
            #[serde(default)]
            correlation_id: Option<CorrelationId>,
            payload: P,
        }
        let r = Raw::<P>::deserialize(deserializer)?;
        EventEnvelope {
            event_id: r.event_id,
            event_type: r.event_type,
            contract_version: r.contract_version,
            occurred_at: r.occurred_at,
            character_id: r.character_id,
            correlation_id: r.correlation_id,
            payload: r.payload,
        }
        .validated()
        .map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_validate_bounds_and_on_deserialize() {
        assert!(RequestId::new("req-1").is_ok());
        assert!(RequestId::new("a".repeat(256)).is_ok());
        assert!(RequestId::new("a".repeat(257)).is_err());
        assert!(SessionId::new("a".repeat(129)).is_err());
        assert!(RunId::new("bad id").is_err());
        assert!(EventId::new("").is_err());
        assert!(ConversationId::new("c".repeat(129)).is_err());
        assert!(
            ProfileId::new("chat").is_ok()
                && TurnId::new("t-1").is_ok()
                && InvocationId::new("i:1").is_ok()
        );
        assert!(serde_json::from_str::<SessionId>("\"ok_1\"").is_ok());
        assert!(serde_json::from_str::<SessionId>("\"bad/id\"").is_err());
        assert_eq!(
            serde_json::to_string(&RunId::new("r1").unwrap()).unwrap(),
            "\"r1\""
        );
    }

    #[test]
    fn manual_clock_and_deadlines_are_deterministic() {
        let clock = ManualClock::new(1_000);
        let d = Deadline::after(&clock, Duration::from_secs(5));
        assert!(!d.expired(&clock));
        clock.advance(Duration::from_secs(3));
        assert_eq!(d.remaining(&clock), Duration::from_secs(2));
        assert_eq!(clock.unix_seconds(), 1_003);
        let child = Deadline::after(&clock, Duration::from_secs(60)).min(d);
        assert_eq!(child, d);
        clock.advance(Duration::from_secs(2));
        assert!(d.expired(&clock));
        assert!(SystemClock.unix_seconds() > 0);
    }

    #[test]
    fn error_envelope_is_bounded_and_round_trips() {
        let e = ErrorEnvelope::new("run.cancelled", "Run was cancelled", false, None).unwrap();
        let back: ErrorEnvelope =
            serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(e, back);
        assert!(ErrorEnvelope::new("Bad Code", "x", false, None).is_err());
        assert!(ErrorEnvelope::new("ok", &"x".repeat(513), false, None).is_err());
        assert!(ErrorEnvelope::new("ok", "line\nbreak", false, None).is_err());
    }

    #[test]
    fn event_envelope_rejects_bad_version_type_and_time() {
        let ev = EventEnvelope::new(
            EventId::new("e1").unwrap(),
            "run.started",
            10,
            Some(CharacterId::new("kira").unwrap()),
            None,
            serde_json::json!({"n": 1}),
        )
        .unwrap();
        let text = serde_json::to_string(&ev).unwrap();
        assert_eq!(
            serde_json::from_str::<EventEnvelope<serde_json::Value>>(&text).unwrap(),
            ev
        );
        let v2 = text.replace("\"contract_version\":1", "\"contract_version\":2");
        assert!(serde_json::from_str::<EventEnvelope<serde_json::Value>>(&v2).is_err());
        let bad_type = text.replace("run.started", "Run Started");
        assert!(serde_json::from_str::<EventEnvelope<serde_json::Value>>(&bad_type).is_err());
        assert!(EventEnvelope::new(EventId::new("e").unwrap(), "x", -1, None, None, 0u8).is_err());
    }
}
