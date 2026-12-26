//! Evidence for UI stalls: names the Host command that was slow or that waited too long in the
//! dispatch queue. Only the command name (never the payload) is recorded, through the bounded,
//! non-blocking telemetry queue, so the watch itself cannot stall a worker.
use aone_app::telemetry_runtime as telemetry;
use aone_core::telemetry::RuntimeEvent;
use std::time::Duration;

/// A command or queue wait at or above this is worth a telemetry record.
pub const SLOW_THRESHOLD: Duration = Duration::from_millis(750);

/// Safe, bounded command name supplied by the request metadata.
fn safe_command_name(command: Option<&str>) -> String {
    let Some(name) = command else {
        return "unparsed".to_owned();
    };
    let safe = name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if safe {
        name.to_owned()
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
pub fn record_slow_queue_wait(command: Option<&str>, waited: Duration) {
    if is_slow(waited) {
        record(&safe_command_name(command), "slow_queue_wait", waited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_command_metadata_is_bounded_and_payload_free() {
        assert_eq!(safe_command_name(Some("voice.status")), "voice.status");
        assert_eq!(safe_command_name(None), "unparsed");
        assert_eq!(
            safe_command_name(Some("a b; rm")),
            "invalid_command_name"
        );
        assert_eq!(
            safe_command_name(Some(&"a".repeat(65))),
            "invalid_command_name"
        );
    }

    #[test]
    fn only_waits_at_or_above_the_threshold_are_slow() {
        assert!(!is_slow(Duration::from_millis(749)));
        assert!(is_slow(SLOW_THRESHOLD));
        assert!(is_slow(Duration::from_secs(11)));
    }
}
