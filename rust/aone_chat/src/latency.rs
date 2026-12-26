//! OPT-064: per-request latency clocks. Every value is a number of milliseconds measured from the
//! end of the user's speech, plus an opaque request id. No transcript, frame, element name or tool
//! name is ever stored, so a line can be written to the local telemetry file as it is.
//! Line format: `docs/LATENCY_JSONL_SCHEMA.md`.
use crate::fastpath::{LatencyRecorder, LatencySummary};
use serde_json::{json, Value};
use std::time::Duration;

pub const SCHEMA_VERSION: u32 = 1;
const MAX_ID_LEN: usize = 64;

/// Time spent inside one action, in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActionClock {
    pub transport_ms: f64,
    pub inference_ms: f64,
    pub dispatch_ms: f64,
    pub app_response_ms: f64,
}

/// Clocks of one request, in milliseconds from the end of speech. `None` means "did not happen".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RequestClocks {
    request_id: String,
    pub turn_endpoint_ms: Option<f64>,
    pub first_feedback_ms: Option<f64>,
    pub first_action_ack_ms: Option<f64>,
    pub done_ms: Option<f64>,
    pub actions: Vec<ActionClock>,
}

impl RequestClocks {
    /// The id is opaque: only ASCII letters, digits, `-` and `_` survive, at most 64 characters.
    pub fn new(request_id: &str) -> Self {
        let id: String = request_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(MAX_ID_LEN)
            .collect();
        Self {
            request_id: if id.is_empty() { "unknown".to_owned() } else { id },
            ..Self::default()
        }
    }

    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    /// One JSON object, no trailing newline. Non-finite or negative values become `null`.
    pub fn to_json_line(&self) -> String {
        let clock = |value: Option<f64>| -> Value {
            match value {
                Some(v) if v.is_finite() && v >= 0.0 => json!((v * 1000.0).round() / 1000.0),
                _ => Value::Null,
            }
        };
        let actions: Vec<Value> = self
            .actions
            .iter()
            .enumerate()
            .map(|(index, action)| {
                json!({
                    "index": index,
                    "transport_ms": clock(Some(action.transport_ms)),
                    "inference_ms": clock(Some(action.inference_ms)),
                    "dispatch_ms": clock(Some(action.dispatch_ms)),
                    "app_response_ms": clock(Some(action.app_response_ms)),
                })
            })
            .collect();
        json!({
            "schema_version": SCHEMA_VERSION,
            "request_id": self.request_id,
            "turn_endpoint_ms": clock(self.turn_endpoint_ms),
            "first_feedback_ms": clock(self.first_feedback_ms),
            "first_action_ack_ms": clock(self.first_action_ack_ms),
            "done_ms": clock(self.done_ms),
            "actions": actions,
        })
        .to_string()
    }
}

/// Percentiles (nearest rank) of one clock over many requests; `None` when no request has it.
pub fn summarize(
    requests: &[RequestClocks],
    clock: impl Fn(&RequestClocks) -> Option<f64>,
) -> Option<LatencySummary> {
    let mut recorder = LatencyRecorder::default();
    for value in requests.iter().filter_map(clock) {
        if value.is_finite() && value >= 0.0 {
            recorder.record(Duration::from_secs_f64(value / 1000.0));
        }
    }
    recorder.summary()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_id_is_sanitized_and_bounded() {
        assert_eq!(RequestClocks::new("req-1_A").request_id(), "req-1_A");
        assert_eq!(RequestClocks::new("سلام hello!").request_id(), "hello");
        assert_eq!(RequestClocks::new("   ").request_id(), "unknown");
        assert_eq!(RequestClocks::new(&"x".repeat(200)).request_id().len(), 64);
    }

    #[test]
    fn missing_negative_and_non_finite_clocks_become_null() {
        let mut clocks = RequestClocks::new("r");
        clocks.turn_endpoint_ms = Some(-1.0);
        clocks.first_feedback_ms = Some(f64::NAN);
        clocks.done_ms = Some(12.3456);
        let value: Value = serde_json::from_str(&clocks.to_json_line()).unwrap();
        assert!(value["turn_endpoint_ms"].is_null());
        assert!(value["first_feedback_ms"].is_null());
        assert!(value["first_action_ack_ms"].is_null());
        assert_eq!(value["done_ms"], json!(12.346));
        assert_eq!(value["schema_version"], json!(1));
    }

    #[test]
    fn per_action_clocks_are_indexed_and_numeric() {
        let mut clocks = RequestClocks::new("r");
        clocks.actions.push(ActionClock {
            transport_ms: 1.0,
            inference_ms: 2.0,
            dispatch_ms: 3.0,
            app_response_ms: 4.0,
        });
        let value: Value = serde_json::from_str(&clocks.to_json_line()).unwrap();
        assert_eq!(value["actions"][0]["index"], json!(0));
        assert_eq!(value["actions"][0]["app_response_ms"], json!(4.0));
    }

    #[test]
    fn summary_uses_nearest_rank_over_present_values_only() {
        let requests: Vec<RequestClocks> = (1..=100)
            .map(|i| {
                let mut c = RequestClocks::new("r");
                c.done_ms = Some(i as f64);
                c
            })
            .chain(std::iter::once(RequestClocks::new("none")))
            .collect();
        let summary = summarize(&requests, |c| c.done_ms).unwrap();
        assert_eq!(summary.count, 100);
        assert_eq!(summary.p50, Duration::from_millis(50));
        assert_eq!(summary.p99, Duration::from_millis(99));
        assert!(summarize(&requests, |c| c.first_feedback_ms).is_none());
    }
}
