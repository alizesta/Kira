//! `diagnostics.snapshot`: a fresh read-only health run; the envelope is redacted downstream.
use kira_app::diagnostics::DiagnosticsHandle;
use kira_ipc::dispatch::Dispatcher;
use kira_core::telemetry;
use kira_ipc::envelope::IpcError;
use serde_json::json;

pub fn register(d: &mut Dispatcher, h: DiagnosticsHandle) -> Result<(), String> {
    d.register(
        "diagnostics.snapshot",
        Box::new(move |r| {
            let run = h.check_health(Some(&r.request_id)).map_err(|_| {
                IpcError::new("diagnostics_unavailable", "diagnostics are not ready", true)
            })?;
            let snapshot = serde_json::to_value(&run.snapshot).map_err(|_| {
                IpcError::new("internal_error", "snapshot could not be encoded", false)
            })?;
            Ok(json!({"snapshot": snapshot}))
        }),
    )?;
    d.register(
        "telemetry.status",
        Box::new(|_| {
            Ok(json!({
                "dropped_events": telemetry::dropped_events(),
                "sink_failures": telemetry::sink_failures()
            }))
        }),
    )?;
    d.register(
        "telemetry.flush",
        Box::new(|_| {
            let flushed = telemetry::flush(std::time::Duration::from_secs(2));
            Ok(json!({
                "flushed": flushed,
                "dropped_events": telemetry::dropped_events(),
                "sink_failures": telemetry::sink_failures()
            }))
        }),
    )?;
    d.register(
        "supervisor.status",
        Box::new(|_| Ok(crate::supervisor::health_snapshot())),
    )
}
