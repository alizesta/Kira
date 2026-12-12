//! Narrow, read-only KSE Supervisor client surface for the unprivileged Kira Host.
//! Mutating operations intentionally remain behind the KRP-019 authorization/broker path.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SupervisorHealth {
    pub status: String,
    pub protocol: String,
    pub protocol_version: u16,
    pub capabilities: Vec<String>,
    pub process_execution: String,
    pub deployment_activation: String,
    pub active_version: Value,
    pub deployment_phase: String,
}

#[derive(Debug, Deserialize)]
struct SupervisorAuditEvent {
    event_type: String,
    operation: String,
    outcome: String,
}

/// Validate both the typed health payload and the persisted-before-ack audit envelope.
fn validate_health_response(response: &Value) -> Result<SupervisorHealth, &'static str> {
    let health: SupervisorHealth = serde_json::from_value(
        response.get("result").cloned().ok_or("missing supervisor result")?,
    )
    .map_err(|_| "invalid supervisor health payload")?;
    let audit: SupervisorAuditEvent = serde_json::from_value(
        response.get("audit_event").cloned().ok_or("missing supervisor audit event")?,
    )
    .map_err(|_| "invalid supervisor audit event")?;

    if health.status != "READY"
        || health.protocol != "kse.supervisor.ipc"
        || health.protocol_version != 1
        || !health.capabilities.iter().any(|capability| capability == "health")
        || health.process_execution != "DISABLED"
        || health.deployment_activation != "OWNER_ADMIN_ONLY"
        || audit.event_type != "SUPERVISOR_DECISION"
        || audit.operation != "health"
        || audit.outcome != "ALLOWED"
    {
        return Err("supervisor health or audit contract did not match the fail-closed profile");
    }
    Ok(health)
}

/// Return only the allowlisted supervisor health fields. Connection and validation
/// failures are deliberately collapsed to a safe unavailable state.
pub fn health_snapshot() -> Value {
    #[cfg(windows)]
    {
        let response = match kse_supervisor::windows_service::query_service_health() {
            Ok(response) => response,
            Err(_) => {
                return json!({
                    "available": false,
                    "status": "UNAVAILABLE",
                    "safe_message": "KSE Supervisor health is unavailable"
                });
            }
        };
        return match validate_health_response(&response) {
            Ok(health) => json!({
                "available": true,
                "status": health.status,
                "protocol_version": health.protocol_version,
                "capabilities": health.capabilities,
                "process_execution": health.process_execution,
                "deployment_activation": health.deployment_activation,
                "active_version": health.active_version,
                "deployment_phase": health.deployment_phase
            }),
            Err(_) => json!({
                "available": false,
                "status": "UNTRUSTED",
                "safe_message": "KSE Supervisor health response failed validation"
            }),
        };
    }

    #[cfg(not(windows))]
    {
        json!({
            "available": false,
            "status": "UNAVAILABLE",
            "safe_message": "KSE Supervisor service is Windows-only"
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn valid_response() -> Value {
        json!({
            "result": {
                "status": "READY",
                "protocol": "kse.supervisor.ipc",
                "protocol_version": 1,
                "capabilities": ["health", "deployment.rollback", "deployment.report-health"],
                "process_execution": "DISABLED",
                "deployment_activation": "OWNER_ADMIN_ONLY",
                "active_version": null,
                "deployment_phase": "UNKNOWN"
            },
            "audit_event": {
                "schema_version": "1.0",
                "event_type": "SUPERVISOR_DECISION",
                "request_id": "launcher-health",
                "correlation_id": "launcher-health",
                "operation": "health",
                "outcome": "ALLOWED",
                "occurred_at_unix_ms": 1
            }
        })
    }

    #[test]
    fn supervisor_health_requires_authenticated_audit_and_fail_closed_capabilities() {
        let health = validate_health_response(&valid_response()).unwrap();
        assert_eq!(health.status, "READY");
        assert_eq!(health.deployment_activation, "OWNER_ADMIN_ONLY");

        let mut compromised = valid_response();
        compromised["result"]["process_execution"] = json!("ENABLED");
        assert!(validate_health_response(&compromised).is_err());

        let mut unaudited = valid_response();
        unaudited.as_object_mut().unwrap().remove("audit_event");
        assert!(validate_health_response(&unaudited).is_err());

        let mut wrong_audit = valid_response();
        wrong_audit["audit_event"]["outcome"] = json!("DENIED");
        assert!(validate_health_response(&wrong_audit).is_err());
    }
}
