//! `supervisor.status`: reports whether the independent KSE recovery service is reachable.
//! Windows delegates to kse-supervisor's authenticated service client. Other platforms report
//! UNSUPPORTED_PLATFORM; no status is invented.
use kira_ipc::dispatch::Dispatcher;
use serde_json::json;

pub fn register(d: &mut Dispatcher) -> Result<(), String> {
    d.register("supervisor.status", Box::new(move |_r| Ok(status_payload())))?;
    Ok(())
}

#[cfg(windows)]
fn status_payload() -> serde_json::Value {
    match kse_supervisor::windows_service::query_service_health() {
        Ok(health) => json!({"status": "CONNECTED", "health": health}),
        Err(error) => json!({"status": "DISCONNECTED", "reason": error.to_string()}),
    }
}

#[cfg(not(windows))]
fn status_payload() -> serde_json::Value {
    json!({"status": "UNSUPPORTED_PLATFORM"})
}

#[cfg(test)]
mod tests {
    #[cfg(not(windows))]
    #[test]
    fn non_windows_reports_unsupported_platform() {
        assert_eq!(super::status_payload()["status"], "UNSUPPORTED_PLATFORM");
    }
}
