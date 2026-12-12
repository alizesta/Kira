//! Narrow, read-only KSE Supervisor client surface for the unprivileged Kira Host.
//! Mutating operations intentionally remain behind the KRP-019 authorization/broker path.

use kira_capability::authorize::Args;
use kira_capability::broker::{Adapter, AdapterError};
use kira_capability::catalogue::{ArgSpec, ArgType, Capability, Catalogue, CatalogueError, Permission};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const SUPERVISOR_BACKEND: &str = "kse_supervisor";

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

/// Register KSE maintenance operations in the same Catalogue/Authorizer/Broker
/// used by Kode. Every state-changing operation is Protected and intent-gated.
pub fn register_capabilities(catalogue: &mut Catalogue) -> Result<(), CatalogueError> {
    let mut health = Capability::new("supervisor.health", Permission::Read, SUPERVISOR_BACKEND);
    health.domain = "supervisor".into();
    health.timeout = Duration::from_secs(15);
    health.max_output = 4_096;
    catalogue.register(health)?;

    let mut rollback = Capability::new("supervisor.rollback", Permission::Protected, SUPERVISOR_BACKEND);
    rollback.domain = "supervisor".into();
    rollback.intent_keywords = vec!["rollback".into(), "restore".into(), "revert".into()];
    rollback.verifies = true;
    rollback.timeout = Duration::from_secs(30);
    rollback.max_output = 4_096;
    catalogue.register(rollback)?;

    let mut report = Capability::new(
        "supervisor.report_health",
        Permission::Protected,
        SUPERVISOR_BACKEND,
    );
    report.domain = "supervisor".into();
    report.intent_keywords = vec![
        "mark healthy".into(),
        "report healthy".into(),
        "confirm healthy".into(),
    ];
    report.verifies = true;
    let mut bundle = ArgSpec::new("bundle_id", ArgType::Str, true);
    bundle.max_len = 128;
    let mut commit = ArgSpec::new("source_commit", ArgType::Str, true);
    commit.max_len = 64;
    report.args = vec![bundle.clone(), commit];
    report.timeout = Duration::from_secs(30);
    report.max_output = 4_096;
    catalogue.register(report)?;

    let mut activate = Capability::new("supervisor.activate", Permission::Protected, SUPERVISOR_BACKEND);
    activate.domain = "supervisor".into();
    activate.intent_keywords = vec!["activate".into(), "deploy".into()];
    activate.verifies = true;
    activate.args = vec![bundle];
    activate.timeout = Duration::from_secs(30);
    activate.max_output = 4_096;
    catalogue.register(activate)?;
    Ok(())
}

fn validate_action_response(
    response: &Value,
    operation: &str,
    accepted_statuses: &[&str],
) -> Result<String, AdapterError> {
    let result = response
        .get("result")
        .ok_or_else(|| AdapterError::Failed("Supervisor response is missing its result".into()))?;
    let status = result
        .get("status")
        .and_then(Value::as_str)
        .ok_or_else(|| AdapterError::Failed("Supervisor response status is invalid".into()))?;
    let audit = response
        .get("audit_event")
        .ok_or_else(|| AdapterError::Failed("Supervisor response is missing its audit event".into()))?;
    if audit.get("event_type").and_then(Value::as_str) != Some("SUPERVISOR_DECISION")
        || audit.get("operation").and_then(Value::as_str) != Some(operation)
        || audit.get("outcome").and_then(Value::as_str) != Some("ALLOWED")
        || !accepted_statuses.contains(&status)
    {
        return Err(AdapterError::Failed(
            "Supervisor transition did not satisfy the audited success contract".into(),
        ));
    }
    Ok(json!({"operation": operation, "status": status}).to_string())
}

pub struct SupervisorAdapter;

impl Adapter for SupervisorAdapter {
    fn execute(
        &self,
        capability: &str,
        args: &Args,
        cancel: &AtomicBool,
    ) -> Result<String, AdapterError> {
        if cancel.load(Ordering::Acquire) {
            return Err(AdapterError::Failed("cancelled".into()));
        }
        match capability {
            "supervisor.health" => {
                let snapshot = health_snapshot();
                if snapshot.get("available").and_then(Value::as_bool) != Some(true) {
                    return Err(AdapterError::Unavailable);
                }
                serde_json::to_string(&snapshot)
                    .map_err(|_| AdapterError::Failed("Supervisor health serialization failed".into()))
            }
            "supervisor.rollback" => request_rollback(),
            "supervisor.report_health" => {
                let bundle_id = validated_bundle_id(args)?;
                let source_commit = args
                    .get("source_commit")
                    .and_then(Value::as_str)
                    .filter(|value| {
                        (40..=64).contains(&value.len())
                            && value.bytes().all(|byte| byte.is_ascii_hexdigit())
                    })
                    .ok_or_else(|| AdapterError::Failed("invalid source commit".into()))?;
                request_report_health(bundle_id, source_commit)
            }
            "supervisor.activate" => request_activate(validated_bundle_id(args)?),
            _ => Err(AdapterError::Unavailable),
        }
    }
}

fn validated_bundle_id(args: &Args) -> Result<&str, AdapterError> {
    args.get("bundle_id")
        .and_then(Value::as_str)
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 128
                && value.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
                })
        })
        .ok_or_else(|| AdapterError::Failed("invalid bundle identifier".into()))
}

#[cfg(windows)]
fn request_rollback() -> Result<String, AdapterError> {
    let response = kse_supervisor::windows_service::request_service_rollback()
        .map_err(|_| AdapterError::Failed("KSE Supervisor rollback request failed".into()))?;
    validate_action_response(
        &response,
        "deployment.rollback",
        &["ROLLED_BACK", "NO_PENDING_CANDIDATE"],
    )
}

#[cfg(not(windows))]
fn request_rollback() -> Result<String, AdapterError> {
    Err(AdapterError::Unavailable)
}

#[cfg(windows)]
fn request_report_health(bundle_id: &str, source_commit: &str) -> Result<String, AdapterError> {
    let response = kse_supervisor::windows_service::report_service_candidate_healthy(
        bundle_id,
        source_commit,
    )
    .map_err(|_| AdapterError::Failed("KSE Supervisor health report failed".into()))?;
    validate_action_response(&response, "deployment.report-health", &["HEALTHY"])
}

#[cfg(not(windows))]
fn request_report_health(_bundle_id: &str, _source_commit: &str) -> Result<String, AdapterError> {
    Err(AdapterError::Unavailable)
}

#[cfg(windows)]
fn request_activate(bundle_id: &str) -> Result<String, AdapterError> {
    let response = kse_supervisor::windows_service::request_service_activation(bundle_id)
        .map_err(|_| AdapterError::Failed("KSE Supervisor activation request failed".into()))?;
    validate_action_response(&response, "deployment.activate", &["ACTIVATED"])
}

#[cfg(not(windows))]
fn request_activate(_bundle_id: &str) -> Result<String, AdapterError> {
    Err(AdapterError::Unavailable)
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
    fn supervisor_mutations_are_protected_and_intent_gated() {
        let mut catalogue = Catalogue::new();
        register_capabilities(&mut catalogue).unwrap();

        for id in ["supervisor.rollback", "supervisor.report_health", "supervisor.activate"] {
            let capability = catalogue.get(id).unwrap();
            assert_eq!(capability.permission, Permission::Protected);
            assert!(!capability.intent_keywords.is_empty());
            assert!(!capability.needs_workspace);
            assert_eq!(capability.backends, vec![SUPERVISOR_BACKEND.to_owned()]);
        }
        assert_eq!(
            catalogue.get("supervisor.health").unwrap().permission,
            Permission::Read
        );
    }

    #[test]
    fn supervisor_transition_results_require_matching_persisted_audit() {
        let success = json!({
            "result": {"status": "ROLLED_BACK"},
            "audit_event": {
                "event_type": "SUPERVISOR_DECISION",
                "operation": "deployment.rollback",
                "outcome": "ALLOWED"
            }
        });
        assert!(validate_action_response(
            &success,
            "deployment.rollback",
            &["ROLLED_BACK"]
        ).is_ok());
        assert!(validate_action_response(
            &success,
            "deployment.activate",
            &["ROLLED_BACK"]
        ).is_err());

        let mut missing_audit = success.clone();
        missing_audit.as_object_mut().unwrap().remove("audit_event");
        assert!(validate_action_response(
            &missing_audit,
            "deployment.rollback",
            &["ROLLED_BACK"]
        ).is_err());

        let mut denied = success.clone();
        denied["audit_event"]["outcome"] = json!("DENIED");
        assert!(validate_action_response(
            &denied,
            "deployment.rollback",
            &["ROLLED_BACK"]
        ).is_err());
    }

    #[test]
    fn supervisor_rollback_requires_current_intent_and_one_shot_owner_approval() {
        use kira_capability::authorize::{AuthContext, Authorizer, Decision, Deny};

        let mut catalogue = Catalogue::new();
        register_capabilities(&mut catalogue).unwrap();
        let authorizer = Authorizer::new(catalogue, 1);
        let mut context = AuthContext {
            character_id: "kira".into(),
            session_id: "session-1".into(),
            run_id: "run-1".into(),
            workspace: None,
            user_text: "check the system status".into(),
        };
        let args = Args::new();

        assert_eq!(
            authorizer.authorize(&context, "supervisor.rollback", &args),
            Decision::Deny(Deny::IntentRequired)
        );

        context.user_text = "rollback the staged deployment".into();
        let digest = match authorizer.authorize(&context, "supervisor.rollback", &args) {
            Decision::RequireApproval { digest, .. } => digest,
            other => panic!("expected owner approval, got {other:?}"),
        };
        authorizer.grant("session-1", &digest);
        assert!(matches!(
            authorizer.authorize(&context, "supervisor.rollback", &args),
            Decision::Allow(_)
        ));
        assert!(matches!(
            authorizer.authorize(&context, "supervisor.rollback", &args),
            Decision::RequireApproval { .. }
        ));
    }

    #[test]
    fn supervisor_bundle_and_commit_arguments_are_strict() {
        let valid: Args = serde_json::from_value(json!({"bundle_id":"bundle-2026.12"})).unwrap();
        assert_eq!(validated_bundle_id(&valid).unwrap(), "bundle-2026.12");
        let invalid: Args = serde_json::from_value(json!({"bundle_id":"../other"})).unwrap();
        assert!(validated_bundle_id(&invalid).is_err());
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
