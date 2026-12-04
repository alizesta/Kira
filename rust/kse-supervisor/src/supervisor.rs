use crate::{
    ipc::{
        read_frame, verify_client_hello, write_frame, AuthenticatedMessage,
        AuthenticatedSession, ClientHello, LaunchSecret, ServerHello,
    },
    Result, SupervisorError,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub schema_version: String,
    pub event_type: String,
    pub request_id: String,
    pub correlation_id: String,
    pub operation: String,
    pub outcome: String,
    pub occurred_at_unix_ms: u128,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyRequest {}

fn now_unix_ms() -> Result<u128> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .map_err(|_| SupervisorError::IntegrityFailure("system clock predates Unix epoch"))
}

/// Serve over inherited anonymous stdin/stdout pipes only.
/// The first 32 bytes on stdin are the one-launch secret; they are not an argv/env value.
pub fn serve_stdio<R: Read, W: Write>(
    input: &mut R,
    output: &mut W,
) -> Result<()> {
    let mut secret_bytes = [0_u8; 32];
    input.read_exact(&mut secret_bytes)?;
    let secret = LaunchSecret::from_bytes(secret_bytes);
    secret_bytes.fill(0);

    let hello: ClientHello = read_frame(input)?
        .ok_or(SupervisorError::InvalidProtocol("client hello is missing"))?;
    let server_hello: ServerHello = verify_client_hello(&secret, &hello)?;
    write_frame(output, &server_hello)?;

    let mut session = AuthenticatedSession::new(secret);
    loop {
        let request: AuthenticatedMessage = match read_frame(input)? {
            Some(message) => message,
            None => break,
        };
        session.verify_request(&request)?;

        let (payload, outcome) = dispatch(&request.operation, request.payload);
        let audit = AuditEvent {
            schema_version: "1.0".to_owned(),
            event_type: "SUPERVISOR_DECISION".to_owned(),
            request_id: request.request_id.clone(),
            correlation_id: request.request_id.clone(),
            operation: request.operation.clone(),
            outcome: outcome.to_owned(),
            occurred_at_unix_ms: now_unix_ms()?,
        };
        let response_payload = json!({
            "result": payload,
            "audit_event": audit
        });
        let response = session.sign_response(
            &request.request_id,
            &request.operation,
            response_payload,
        )?;
        write_frame(output, &response)?;
    }
    Ok(())
}

fn dispatch(operation: &str, payload: Value) -> (Value, &'static str) {
    match operation {
        "health" => {
            if serde_json::from_value::<EmptyRequest>(payload).is_err() {
                return (denied("INVALID_REQUEST", "Health request must be empty"), "DENIED");
            }
            (
                json!({
                    "status": "READY",
                    "protocol": "kse.supervisor.ipc",
                    "protocol_version": 1,
                    "capabilities": ["health"],
                    "process_execution": "DISABLED",
                    "deployment_activation": "DISABLED"
                }),
                "ALLOWED",
            )
        }
        "process.execute" => (
            denied(
                "SANDBOX_UNAVAILABLE",
                "No verified Windows restricted-token and Job Object backend is installed",
            ),
            "DENIED",
        ),
        "deployment.activate" | "recovery.restore" => (
            denied(
                "RECOVERY_BOUNDARY_UNAVAILABLE",
                "Protected Windows recovery storage and activation controls are not installed",
            ),
            "DENIED",
        ),
        "network.egress" | "secret.lease" => (
            denied(
                "POLICY_DENIED",
                "Network egress and secret leases are disabled in this supervisor prototype",
            ),
            "DENIED",
        ),
        _ => (
            denied("UNKNOWN_TOOL", "Supervisor operation is not registered"),
            "DENIED",
        ),
    }
}

fn denied(code: &'static str, message: &'static str) -> Value {
    json!({
        "status": "DENIED",
        "error_code": code,
        "safe_message": message
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unsupported_privileged_operations_are_denied() {
        let (process, process_outcome) = dispatch("process.execute", json!({"command":"whoami"}));
        assert_eq!(process["error_code"], "SANDBOX_UNAVAILABLE");
        assert_eq!(process_outcome, "DENIED");

        let (deploy, deploy_outcome) = dispatch("deployment.activate", json!({}));
        assert_eq!(deploy["status"], "DENIED");
        assert_eq!(deploy_outcome, "DENIED");
    }

    #[test]
    fn health_is_the_only_enabled_operation_and_requires_empty_payload() {
        let (health, outcome) = dispatch("health", json!({}));
        assert_eq!(health["status"], "READY");
        assert_eq!(outcome, "ALLOWED");

        let (malformed, malformed_outcome) = dispatch("health", json!({"debug":true}));
        assert_eq!(malformed["error_code"], "INVALID_REQUEST");
        assert_eq!(malformed_outcome, "DENIED");

        let (secret, secret_outcome) = dispatch("secret.lease", json!({"name":"API_KEY"}));
        assert_eq!(secret["status"], "DENIED");
        assert_eq!(secret_outcome, "DENIED");
    }

    #[test]
    fn unknown_operations_fail_closed() {
        let (result, outcome) = dispatch("arbitrary.shell", json!({}));
        assert_eq!(result["error_code"], "UNKNOWN_TOOL");
        assert_eq!(outcome, "DENIED");
    }
}
