//! Best-effort, bounded telemetry transport for native Kira components.
//!
//! Producers only perform a non-blocking queue send. A dedicated worker invokes
//! the installed sink, keeping Python/GIL work and log persistence off decision paths.
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Mutex, OnceLock};

const QUEUE_CAPACITY: usize = 1024;

#[derive(Clone, Debug)]
pub struct RuntimeEvent {
    pub component: String,
    pub operation: String,
    pub status: String,
    pub duration_ms: Option<f64>,
    pub trace_id: Option<String>,
    pub details: Vec<(String, String)>,
}

static SENDER: OnceLock<SyncSender<RuntimeEvent>> = OnceLock::new();
static INSTALL_LOCK: Mutex<()> = Mutex::new(());
static DROPPED_EVENTS: AtomicU64 = AtomicU64::new(0);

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
                let _ = catch_unwind(AssertUnwindSafe(|| sink(event)));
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
    if let Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) =
        sender.try_send(event)
    {
        DROPPED_EVENTS.fetch_add(1, Ordering::Relaxed);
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

/// Number of native diagnostic events discarded because the bounded queue was unavailable.
pub fn dropped_events() -> u64 {
    DROPPED_EVENTS.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        record(RuntimeEvent {
            component: "test".to_owned(),
            operation: "no_sink".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        });
    }
}
