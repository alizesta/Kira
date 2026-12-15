//! Evidence for UI stalls: names the Host command that was slow or that waited too long in the
//! dispatch queue. Only the command name (never the payload) is recorded, through the bounded,
//! non-blocking telemetry queue, so the watch itself cannot stall a worker.
use kira_core::telemetry::{self, RuntimeEvent};
use std::time::Duration;

/// A command or queue wait at or above this is worth a telemetry record.
pub const SLOW_THRESHOLD: Duration = Duration::from_millis(750);

/// Safe, bounded command name from a raw v1 envelope (`unparsed` when it cannot be read).
pub fn command_name(raw: &str) -> String {
    let name = serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .and_then(|value| value["command"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "unparsed".to_owned());
    let safe = name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if safe {
        name
    } else {
        "invalid_command_name".to_owned()
    }
}

pub fn is_slow(elapsed: Duration) -> bool {
    elapsed >= SLOW_THRESHOLD
}

fn record(command: &str, status: &str, elapsed: Duration) {
    telemetry::record(RuntimeEvent {
        component: "host_dispatch".to_owned(),
        operation: command.to_owned(),
        status: status.to_owned(),
        duration_ms: Some(elapsed.as_secs_f64() * 1000.0),
        trace_id: None,
        details: vec![(
            "threshold_ms".to_owned(),
            SLOW_THRESHOLD.as_millis().to_string(),
        )],
    });
}

/// The handler itself ran slowly (a worker was occupied for `elapsed`).
pub fn record_slow_handler(command: &str, elapsed: Duration) {
    if is_slow(elapsed) {
        record(command, "slow_handler", elapsed);
    }
}

/// The request sat in the dispatch queue before a worker picked it up (pool saturation).
pub fn record_slow_queue_wait(raw: &str, waited: Duration) {
    if is_slow(waited) {
        record(&command_name(raw), "slow_queue_wait", waited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_name_is_bounded_and_payload_free() {
        let raw = r#"{"command":"voice.status","payload":{"secret":"x"}}"#;
        assert_eq!(command_name(raw), "voice.status");
        assert_eq!(command_name("not json"), "unparsed");
        assert_eq!(
            command_name(r#"{"command":"a b; rm"}"#),
            "invalid_command_name"
        );
        let long = format!(r#"{{"command":"{}"}}"#, "a".repeat(65));
        assert_eq!(command_name(&long), "invalid_command_name");
    }

    #[test]
    fn only_waits_at_or_above_the_threshold_are_slow() {
        assert!(!is_slow(Duration::from_millis(749)));
        assert!(is_slow(SLOW_THRESHOLD));
        assert!(is_slow(Duration::from_secs(11)));
    }
}
