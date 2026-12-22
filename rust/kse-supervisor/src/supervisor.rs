use crate::{
    audit::AuditJournal,
    ipc::{
        read_frame_with_deadline, verify_client_hello,
        write_frame_with_deadline, AuthenticatedMessage, AuthenticatedSession, ClientHello,
        IoDeadlineControl, LaunchSecret, ServerHello,
    },
    Result, SupervisorError,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{io::{Read, Write}, path::Path};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zeroize::Zeroize;

const IPC_FRAME_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct DeploymentHealthRequest {
    bundle_id: String,
    source_commit: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct DeploymentActivationRequest {
    bundle_id: String,
}

fn now_unix_ms() -> Result<u128> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .map_err(|_| SupervisorError::IntegrityFailure("system clock predates Unix epoch"))
}

/// Serve over inherited anonymous stdin/stdout pipes only.
///
/// This compatibility entry point returns audit events in the authenticated response
/// but does not persist them. Use [serve_stdio_with_audit_journal] when the launcher
/// can provide a journal handle opened from supervisor-owned, ACL-protected storage.
pub fn serve_stdio<R: Read, W: Write>(
    input: &mut R,
    output: &mut W,
) -> Result<()> {
    let mut stream = DuplexIo { input, output };
    serve_duplex_inner(&mut stream, None, None, None, false)
}

/// Serve IPC and durably append each decision before acknowledging it to the client.
///
/// If the journal append or sync fails, the connection is terminated without sending
/// the corresponding response. The caller must open the journal from trusted storage;
/// this function does not create or validate Windows ACLs.
pub fn serve_stdio_with_audit_journal<R: Read, W: Write>(
    input: &mut R,
    output: &mut W,
    journal: &mut AuditJournal,
) -> Result<()> {
    let mut stream = DuplexIo { input, output };
    serve_duplex_inner(&mut stream, Some(journal), None, None, false)
}

struct DuplexIo<'a, R: Read, W: Write> {
    input: &'a mut R,
    output: &'a mut W,
}

impl<R: Read, W: Write> Read for DuplexIo<'_, R, W> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.input.read(buffer)
    }
}

impl<R: Read, W: Write> Write for DuplexIo<'_, R, W> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.output.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.output.flush()
    }
}

impl<R: Read, W: Write> IoDeadlineControl for DuplexIo<'_, R, W> {}

/// Serve the authenticated protocol over a Windows named pipe bound to an
/// expected client SID and process ID. The client sends the 32-byte per-launch
/// secret as the first bytes on the pipe, followed by IPC v1 frames.
#[cfg(windows)]
pub fn serve_named_pipe(
    pipe_name: &str,
    expected_client_pid: u32,
    expected_client_sid: &str,
) -> Result<()> {
    let mut pipe = crate::windows_pipe::accept_expected_client(
        pipe_name,
        expected_client_pid,
        expected_client_sid,
    )?;
    let client_is_admin = pipe.client_is_admin();
    serve_duplex_inner(&mut pipe, None, None, None, client_is_admin)
}

/// Windows named pipes are unavailable on non-Windows targets.
#[cfg(not(windows))]
pub fn serve_named_pipe(
    _pipe_name: &str,
    _expected_client_pid: u32,
    _expected_client_sid: &str,
) -> Result<()> {
    Err(SupervisorError::ProfileUnavailable(
        "Windows named-pipe transport is available only on Windows",
    ))
}

/// Serve over a Windows named pipe and persist each decision before replying.
///
/// The journal handle must come from supervisor-owned, ACL-protected storage.
#[cfg(windows)]
pub fn serve_named_pipe_with_audit_journal(
    pipe_name: &str,
    expected_client_pid: u32,
    expected_client_sid: &str,
    journal: &mut AuditJournal,
) -> Result<()> {
    let mut pipe = crate::windows_pipe::accept_expected_client(
        pipe_name,
        expected_client_pid,
        expected_client_sid,
    )?;
    let client_is_admin = pipe.client_is_admin();
    serve_duplex_inner(&mut pipe, Some(journal), None, None, client_is_admin)
}

/// Serve the authenticated health operation with supervisor-derived active
/// version metadata. The metadata is static for this IPC session; owner
/// activation is exposed only through the elevated action handler.
#[cfg(windows)]
pub fn serve_named_pipe_with_audit_journal_and_health_metadata(
    pipe_name: &str,
    expected_client_pid: u32,
    expected_client_sid: &str,
    journal: &mut AuditJournal,
    health_metadata: Value,
) -> Result<()> {
    let mut pipe = crate::windows_pipe::accept_expected_client(
        pipe_name,
        expected_client_pid,
        expected_client_sid,
    )?;
    let client_is_admin = pipe.client_is_admin();
    serve_duplex_inner(&mut pipe, Some(journal), Some(&health_metadata), None, client_is_admin)
}

/// Serve the authenticated health and deployment recovery operations.
/// The only mutating operation exposed is rollback to the already journaled
/// known-good version. Candidate activation requires an elevated Administrators token.
#[cfg(windows)]
pub fn serve_named_pipe_with_audit_journal_and_actions(
    pipe_name: &str,
    expected_client_pid: u32,
    expected_client_sid: &str,
    journal: &mut AuditJournal,
    health_metadata: Value,
    action_handler: &mut dyn FnMut(&str, Value) -> Result<Value>,
) -> Result<()> {
    let mut pipe = crate::windows_pipe::accept_expected_client(
        pipe_name,
        expected_client_pid,
        expected_client_sid,
    )?;
    let client_is_admin = pipe.client_is_admin();
    serve_duplex_inner(
        &mut pipe,
        Some(journal),
        Some(&health_metadata),
        Some(action_handler),
        client_is_admin,
    )
}

#[cfg(not(windows))]
pub fn serve_named_pipe_with_audit_journal(
    _pipe_name: &str,
    _expected_client_pid: u32,
    _expected_client_sid: &str,
    _journal: &mut AuditJournal,
) -> Result<()> {
    Err(SupervisorError::ProfileUnavailable(
        "Windows named-pipe transport is available only on Windows",
    ))
}

/// Open the protected Windows audit file and serve IPC using durable audit.
///
/// The supplied directory and its ancestors must already be protected by the
/// trusted installer. The caller must pass the actual service SID from its
/// trusted service token, never a value derived from client/model input.
#[cfg(windows)]
pub fn serve_named_pipe_with_protected_audit(
    pipe_name: &str,
    expected_client_pid: u32,
    expected_client_sid: &str,
    protected_audit_directory: &Path,
    service_sid: &str,
) -> Result<()> {
    let mut journal = crate::windows_audit::open_protected_audit_journal(
        protected_audit_directory,
        service_sid,
    )?;
    serve_named_pipe_with_audit_journal(
        pipe_name,
        expected_client_pid,
        expected_client_sid,
        &mut journal,
    )
}

#[cfg(not(windows))]
pub fn serve_named_pipe_with_protected_audit(
    _pipe_name: &str,
    _expected_client_pid: u32,
    _expected_client_sid: &str,
    _protected_audit_directory: &Path,
    _service_sid: &str,
) -> Result<()> {
    Err(SupervisorError::ProfileUnavailable(
        "protected Windows audit storage is available only on Windows",
    ))
}

fn serve_duplex_inner<S: Read + Write + IoDeadlineControl>(
    stream: &mut S,
    mut journal: Option<&mut AuditJournal>,
    health_metadata: Option<&Value>,
    mut action_handler: Option<&mut (dyn FnMut(&str, Value) -> Result<Value> + '_)>,
    client_is_admin: bool,
) -> Result<()> {
    let mut secret_bytes = [0_u8; 32];
    stream.set_io_deadline(Some(Instant::now() + IPC_FRAME_TIMEOUT));
    let secret_read = stream.read_exact(&mut secret_bytes);
    stream.set_io_deadline(None);
    secret_read?;
    let secret = LaunchSecret::from_bytes(secret_bytes);
    secret_bytes.zeroize();

    let hello: ClientHello = read_frame_with_deadline(stream, IPC_FRAME_TIMEOUT)?
        .ok_or(SupervisorError::InvalidProtocol("client hello is missing"))?;
    let server_hello: ServerHello = verify_client_hello(&secret, &hello)?;
    write_frame_with_deadline(stream, &server_hello, IPC_FRAME_TIMEOUT)?;

    let mut session = AuthenticatedSession::new(secret);
    loop {
        let request: AuthenticatedMessage = match read_frame_with_deadline(stream, IPC_FRAME_TIMEOUT)? {
            Some(message) => message,
            None => break,
        };
        session.verify_request(&request)?;

        let (payload, outcome) = dispatch(
            &request.operation,
            request.payload,
            health_metadata,
            match action_handler {
                Some(ref mut handler) => Some(&mut **handler),
                None => None,
            },
            client_is_admin,
        );
        let audit = AuditEvent {
            schema_version: "1.0".to_owned(),
            event_type: "SUPERVISOR_DECISION".to_owned(),
            request_id: request.request_id.clone(),
            correlation_id: request.request_id.clone(),
            operation: request.operation.clone(),
            outcome: outcome.to_owned(),
            occurred_at_unix_ms: now_unix_ms()?,
        };
        // Persist before acknowledgment. A storage failure stops this session.
        if let Some(journal) = journal.as_mut() {
            journal.append(&audit)?;
        }
        let response_payload = json!({
            "result": payload,
            "audit_event": audit
        });
        let response = session.sign_response(
            &request.request_id,
            &request.operation,
            response_payload,
        )?;
        write_frame_with_deadline(stream, &response, IPC_FRAME_TIMEOUT)?;
    }
    Ok(())
}

fn dispatch(
    operation: &str,
    payload: Value,
    health_metadata: Option<&Value>,
    action_handler: Option<&mut (dyn FnMut(&str, Value) -> Result<Value> + '_)>,
    client_is_admin: bool,
) -> (Value, &'static str) {
    match operation {
        "health" => {
            if serde_json::from_value::<EmptyRequest>(payload).is_err() {
                return (denied("INVALID_REQUEST", "Health request must be empty"), "DENIED");
            }
            let mut capabilities = vec!["health"];
            let deployment_activation = if action_handler.is_some() {
                capabilities.push("deployment.rollback");
                capabilities.push("deployment.report-health");
                if client_is_admin {
                    capabilities.push("deployment.activate");
                }
                "OWNER_ADMIN_ONLY"
            } else {
                "DISABLED"
            };
            let mut health = json!({
                "status": "READY",
                "protocol": "kse.supervisor.ipc",
                "protocol_version": 1,
                "capabilities": capabilities,
                "process_execution": "DISABLED",
                "deployment_activation": deployment_activation,
                "active_version": null,
                "deployment_phase": "UNKNOWN"
            });
            if let Some(metadata) = health_metadata {
                health["active_version"] = metadata["active_version"].clone();
                health["deployment_phase"] = metadata["deployment_phase"].clone();
            }
            (health, "ALLOWED")
        }
        "process.execute" => (
            denied(
                "SANDBOX_UNAVAILABLE",
                "The AppContainer worker backend is not connected to an authorized execution broker",
            ),
            "DENIED",
        ),
        "deployment.rollback" => {
            if serde_json::from_value::<EmptyRequest>(payload.clone()).is_err() {
                return (denied("INVALID_REQUEST", "Rollback request must be empty"), "DENIED");
            }
            match action_handler {
                Some(handler) => match handler("rollback", payload) {
                    Ok(result) => (result, "ALLOWED"),
                    Err(_) => (
                        denied("ROLLBACK_FAILED", "Known-good rollback could not be completed safely"),
                        "DENIED",
                    ),
                },
                None => (
                    denied("ROLLBACK_UNAVAILABLE", "No protected deployment rollback handler is installed"),
                    "DENIED",
                ),
            }
        }
        "deployment.report-health" => {
            if serde_json::from_value::<DeploymentHealthRequest>(payload.clone()).is_err() {
                return (
                    denied("INVALID_REQUEST", "Health report requires a bundle ID and source commit"),
                    "DENIED",
                );
            }
            match action_handler {
                Some(handler) => match handler("report-health", payload) {
                    Ok(result) => (result, "ALLOWED"),
                    Err(_) => (
                        denied("HEALTH_REPORT_REJECTED", "Candidate health report was not accepted"),
                        "DENIED",
                    ),
                },
                None => (
                    denied("HEALTH_REPORT_UNAVAILABLE", "No protected deployment health handler is installed"),
                    "DENIED",
                ),
            }
        }
        "deployment.activate" => {
            if !client_is_admin {
                return (
                    denied("OWNER_ADMIN_REQUIRED", "Deployment activation requires an elevated Administrators token"),
                    "DENIED",
                );
            }
            if serde_json::from_value::<DeploymentActivationRequest>(payload.clone()).is_err() {
                return (
                    denied("INVALID_REQUEST", "Activation request requires a bundle ID"),
                    "DENIED",
                );
            }
            match action_handler {
                Some(handler) => match handler("activate", payload) {
                    Ok(result) => (result, "ALLOWED"),
                    Err(_) => (
                        denied("ACTIVATION_REJECTED", "Owner-authorized candidate activation failed validation"),
                        "DENIED",
                    ),
                },
                None => (
                    denied("ACTIVATION_UNAVAILABLE", "No protected deployment activation handler is installed"),
                    "DENIED",
                ),
            }
        }
        "recovery.restore" => (
            denied(
                "RECOVERY_BOUNDARY_UNAVAILABLE",
                "Deployment activation and restore remain disabled pending owner-authorized orchestration",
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
    use crate::ipc::read_frame;

    #[test]
    fn unsupported_privileged_operations_are_denied() {
        let (process, process_outcome) = dispatch("process.execute", json!({"command":"whoami"}), None, None, false);
        assert_eq!(process["error_code"], "SANDBOX_UNAVAILABLE");
        assert_eq!(process_outcome, "DENIED");

        let (deploy, deploy_outcome) = dispatch("deployment.activate", json!({}), None, None, false);
        assert_eq!(deploy["status"], "DENIED");
        assert_eq!(deploy_outcome, "DENIED");
    }

    #[test]
    fn health_requires_empty_payload_and_execution_capabilities_remain_disabled() {
        let (health, outcome) = dispatch("health", json!({}), None, None, false);
        assert_eq!(health["status"], "READY");
        assert_eq!(health["active_version"], Value::Null);
        assert_eq!(outcome, "ALLOWED");

        let (malformed, malformed_outcome) = dispatch("health", json!({"debug":true}), None, None, false);
        assert_eq!(malformed["error_code"], "INVALID_REQUEST");
        assert_eq!(malformed_outcome, "DENIED");

        let (secret, secret_outcome) = dispatch("secret.lease", json!({"name":"API_KEY"}), None, None, false);
        assert_eq!(secret["status"], "DENIED");
        assert_eq!(secret_outcome, "DENIED");
    }

    #[test]
    fn deployment_activation_requires_an_elevated_admin_client() {
        let request = json!({"bundle_id":"release-1"});
        let (denied_response, denied_outcome) =
            dispatch("deployment.activate", request.clone(), None, None, false);
        assert_eq!(denied_response["error_code"], "OWNER_ADMIN_REQUIRED");
        assert_eq!(denied_outcome, "DENIED");

        let mut handler = |action: &str, payload: Value| -> Result<Value> {
            Ok(json!({"action": action, "payload": payload}))
        };
        let (allowed_response, allowed_outcome) =
            dispatch("deployment.activate", request, None, Some(&mut handler), true);
        assert_eq!(allowed_response["action"], "activate");
        assert_eq!(allowed_outcome, "ALLOWED");
    }

    #[test]
    fn deployment_recovery_actions_require_the_installed_service_handler() {
        let (rollback, rollback_outcome) = dispatch("deployment.rollback", json!({}), None, None, false);
        assert_eq!(rollback["error_code"], "ROLLBACK_UNAVAILABLE");
        assert_eq!(rollback_outcome, "DENIED");

        let report = json!({
            "bundle_id": "release-1",
            "source_commit": "0123456789abcdef0123456789abcdef01234567"
        });
        let (health, health_outcome) =
            dispatch("deployment.report-health", report.clone(), None, None, false);
        assert_eq!(health["error_code"], "HEALTH_REPORT_UNAVAILABLE");
        assert_eq!(health_outcome, "DENIED");

        let mut handler = |action: &str, payload: Value| -> Result<Value> {
            Ok(json!({"action": action, "payload": payload}))
        };
        let (rollback, outcome) =
            dispatch("deployment.rollback", json!({}), None, Some(&mut handler), false);
        assert_eq!(rollback["action"], "rollback");
        assert_eq!(outcome, "ALLOWED");

        let (health, outcome) =
            dispatch("deployment.report-health", report, None, Some(&mut handler), false);
        assert_eq!(health["action"], "report-health");
        assert_eq!(outcome, "ALLOWED");
    }

    #[test]
    fn health_only_exposes_supervisor_supplied_active_version_metadata() {
        let metadata = json!({
            "active_version": {
                "bundle_id": "release-1",
                "source_commit": "0123456789abcdef0123456789abcdef01234567",
                "path": "C:\\ProgramData\\KiraKSE\\Versions\\bundle-abc"
            },
            "deployment_phase": "Reported"
        });
        let (health, outcome) = dispatch("health", json!({}), Some(&metadata), None, false);
        assert_eq!(health["active_version"], metadata["active_version"]);
        assert_eq!(health["deployment_phase"], "Reported");
        assert_eq!(outcome, "ALLOWED");
    }

    #[test]
    fn unknown_operations_fail_closed() {
        let (result, outcome) = dispatch("arbitrary.shell", json!({}), None, None, false);
        assert_eq!(result["error_code"], "UNKNOWN_TOOL");
        assert_eq!(outcome, "DENIED");
    }

    #[test]
    fn audit_event_rejects_unknown_fields() {
        let value = json!({
            "schema_version": "1.0",
            "event_type": "SUPERVISOR_DECISION",
            "request_id": "req-1",
            "correlation_id": "req-1",
            "operation": "health",
            "outcome": "ALLOWED",
            "occurred_at_unix_ms": 1,
            "untrusted_extension": true
        });
        assert!(serde_json::from_value::<AuditEvent>(value).is_err());
    }

    fn authenticated_health_stream(secret_bytes: [u8; 32]) -> Vec<u8> {
        let secret = LaunchSecret::from_bytes(secret_bytes);
        let mut stream = secret_bytes.to_vec();
        let hello = ClientHello::new(&secret, [9_u8; 32]).unwrap();
        crate::ipc::write_frame(&mut stream, &hello).unwrap();
        let request = crate::ipc::sign_client_message(
            &secret,
            1,
            "req-audit-1",
            "health",
            json!({}),
        )
        .unwrap();
        crate::ipc::write_frame(&mut stream, &request).unwrap();
        stream
    }

    #[test]
    fn durable_audit_is_written_before_response() {
        use std::{
            fs::{self, OpenOptions},
            io::Cursor,
            time::{SystemTime, UNIX_EPOCH},
        };

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("kse-supervisor-audit-{nonce}.log"));
        let file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .append(true)
            .open(&path)
            .unwrap();
        let mut journal = AuditJournal::from_file(file).unwrap();
        let request_stream = authenticated_health_stream([42_u8; 32]);

        let mut response_stream = Vec::new();
        serve_stdio_with_audit_journal(
            &mut Cursor::new(request_stream),
            &mut response_stream,
            &mut journal,
        )
        .unwrap();

        assert!(!response_stream.is_empty());
        assert!(fs::metadata(&path).unwrap().len() > 0);
        drop(journal);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn audit_write_failure_suppresses_request_acknowledgment() {
        use std::{
            fs::{self, File},
            io::Cursor,
            time::{SystemTime, UNIX_EPOCH},
        };

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("kse-supervisor-readonly-audit-{nonce}.log"));
        fs::write(&path, []).unwrap();
        let file = File::open(&path).unwrap();
        let mut journal = AuditJournal::from_file(file).unwrap();
        let request_stream = authenticated_health_stream([24_u8; 32]);

        let mut response_stream = Vec::new();
        assert!(serve_stdio_with_audit_journal(
            &mut Cursor::new(request_stream),
            &mut response_stream,
            &mut journal,
        ).is_err());

        let mut response_reader = Cursor::new(response_stream);
        let hello: Option<ServerHello> = read_frame(&mut response_reader).unwrap();
        assert!(hello.is_some());
        let reply: Option<AuthenticatedMessage> = read_frame(&mut response_reader).unwrap();
        assert!(reply.is_none());
        drop(journal);
        fs::remove_file(path).unwrap();
    }
}
