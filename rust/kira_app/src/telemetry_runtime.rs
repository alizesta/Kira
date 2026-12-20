//! Application/diagnostics telemetry collector (BUG-029/042).
//!
//! The shared kernel keeps only the neutral `RuntimeEvent` contract and redaction.
//! Producers perform a non-blocking queue send; one dedicated worker invokes the installed
//! sink, keeping persistence and other slow work off decision paths.
use kira_core::telemetry::{sanitize_event, RuntimeEvent};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const QUEUE_CAPACITY: usize = 1024;

static SENDER: OnceLock<SyncSender<RuntimeEvent>> = OnceLock::new();
static INSTALL_LOCK: Mutex<()> = Mutex::new(());
static DROPPED_EVENTS: AtomicU64 = AtomicU64::new(0);
static PENDING_EVENTS: AtomicU64 = AtomicU64::new(0);
static SINK_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Counts one failed sink write (used by sink adapters outside the kernel).
pub fn record_sink_failure() {
    SINK_FAILURES.fetch_add(1, Ordering::Relaxed);
}


pub fn sink_failures() -> u64 {
    SINK_FAILURES.load(Ordering::Relaxed)
}

fn dispatch_to_sink<F>(sink: &F, event: RuntimeEvent) -> bool
where
    F: Fn(RuntimeEvent),
{
    let succeeded = catch_unwind(AssertUnwindSafe(|| sink(event))).is_ok();
    if !succeeded {
        SINK_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
    succeeded
}

/// Install one asynchronous event sink for this native extension instance.
pub fn install_sink<F>(sink: F) -> bool
where
    F: Fn(RuntimeEvent) + Send + Sync + 'static,
{
    let Ok(_guard) = INSTALL_LOCK.lock() else {
        return false;
    };
    if SENDER.get().is_some() {
        return false;
    }
    let (sender, receiver) = sync_channel::<RuntimeEvent>(QUEUE_CAPACITY);
    let worker = std::thread::Builder::new()
        .name("KiraRustTelemetry".to_owned())
        .spawn(move || {
            while let Ok(event) = receiver.recv() {
                let _ = dispatch_to_sink(&sink, event);
                PENDING_EVENTS.fetch_sub(1, Ordering::Relaxed);
            }
        });
    if worker.is_err() {
        return false;
    }
    SENDER.set(sender).is_ok()
}

/// Enqueue a diagnostic event without waiting for the consumer or touching disk.
pub fn record(event: RuntimeEvent) {
    let Some(sender) = SENDER.get() else {
        return;
    };
    PENDING_EVENTS.fetch_add(1, Ordering::Relaxed);
    let dropped_before = DROPPED_EVENTS.swap(0, Ordering::Relaxed);
    let mut event = event;
    if dropped_before > 0 {
        if event.details.len() >= 32 {
            event.details.truncate(31);
        }
        event.details.push((
            "dropped_diagnostic_events_before_this_record".to_owned(),
            dropped_before.to_string(),
        ));
    }
    let event = sanitize_event(event);
    if let Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) = sender.try_send(event)
    {
        PENDING_EVENTS.fetch_sub(1, Ordering::Relaxed);
        DROPPED_EVENTS.fetch_add(dropped_before + 1, Ordering::Relaxed);
    }
}

/// Measure a native API operation while preserving its exact result.
pub fn measure_result<T, E, F>(
    component: &str,
    operation: &str,
    trace_id: Option<&str>,
    details: Vec<(String, String)>,
    action: F,
) -> Result<T, E>
where
    F: FnOnce() -> Result<T, E>,
{
    let started = std::time::Instant::now();
    let result = action();
    record(RuntimeEvent {
        component: component.to_owned(),
        operation: operation.to_owned(),
        status: if result.is_ok() { "success" } else { "error" }.to_owned(),
        duration_ms: Some(started.elapsed().as_secs_f64() * 1_000.0),
        trace_id: trace_id.map(str::to_owned),
        details,
    });
    result
}

/// Wait for queued events to reach the Python sink. Intended only for shutdown paths.
pub fn flush(timeout: Duration) -> bool {
    let started = Instant::now();
    loop {
        if PENDING_EVENTS.load(Ordering::Relaxed) == 0 {
            return true;
        }
        let remaining = timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return false;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(1)));
    }
}

/// Number of native diagnostic events discarded because the bounded queue was unavailable.
pub fn dropped_events() -> u64 {
    DROPPED_EVENTS.load(Ordering::Relaxed)
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    use std::time::Duration;

    #[test]
    fn flush_accepts_maximum_duration_without_deadline_overflow() {
        assert!(flush(Duration::MAX));
    }

    #[test]
    fn measurement_preserves_success_and_error_results() {
        let success: Result<u32, &'static str> =
            measure_result("test", "success", None, Vec::new(), || Ok(7));
        let failure: Result<u32, &'static str> =
            measure_result("test", "failure", None, Vec::new(), || Err("unchanged"));
        assert_eq!(success, Ok(7));
        assert_eq!(failure, Err("unchanged"));
    }

    #[test]
    fn record_without_sink_is_a_noop() {
        assert!(flush(Duration::from_millis(1)));
        record(RuntimeEvent {
            component: "test".to_owned(),
            operation: "no_sink".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        });
    }
    #[test]
    fn telemetry_sink_panic_isolated_and_counted_before_next_event() {
        let calls = AtomicU64::new(0);
        let delivered = AtomicU64::new(0);
        let sink = |_: RuntimeEvent| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("simulated telemetry sink panic");
            }
            delivered.fetch_add(1, Ordering::SeqCst);
        };
        let make_event = || RuntimeEvent {
            component: "test".to_owned(),
            operation: "dispatch".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        };

        let before = sink_failures();
        assert!(!dispatch_to_sink(&sink, make_event()));
        assert!(dispatch_to_sink(&sink, make_event()));
        assert_eq!(delivered.load(Ordering::SeqCst), 1);
        assert_eq!(sink_failures(), before + 1);
    }
}

