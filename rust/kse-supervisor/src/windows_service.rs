//! Windows Service Control Manager integration for the independent KSE supervisor.
//!
//! The service exposes authenticated health, candidate activation, rollback and
//! health-report operations over one local named pipe. Activation requires an
//! elevated Administrators client token; arbitrary execution and direct restore
//! remain disabled.

use crate::{
    deployment::DeploymentPhase,
    supervisor::serve_named_pipe_with_audit_journal_and_actions,
    windows_audit::{open_protected_audit_journal, open_protected_deployment_state},
    windows_pipe::AuthenticatedPipeClient,
    windows_deployment::WindowsDeploymentStore,
    Result, SupervisorError,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    env,
    ffi::{c_void, OsString},
    path::PathBuf,
    ptr::null_mut,
    sync::{
        atomic::{AtomicIsize, Ordering},
        OnceLock,
    },
    mem::size_of,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::{
        Services::{
            CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx,
            RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW,
            SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS,
            SERVICE_STATUS_PROCESS, SERVICE_ACCEPT_SHUTDOWN,
            SERVICE_ACCEPT_STOP, SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP,
            SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STATUS_HANDLE,
            SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_TABLE_ENTRYW,
            SERVICE_WIN32_OWN_PROCESS,
        },
        Threading::{CreateEventW, SetEvent, WaitForSingleObject},
    },
};

const SERVICE_NAME: [u16; 23] = [
    75, 105, 114, 97, 82, 101, 99, 111, 118, 101, 114, 121, 83, 117, 112, 101, 114, 118, 105,
    115, 111, 114, 0,
];

// A fixed pipe suffix is not treated as a credential. The protected DACL,
// remote-client rejection, token SID verification and authenticated IPC are
// the security controls. A same-user process can still cause local DoS.
pub const SERVICE_PIPE_NAME: &str = "kse-4b69726153757065727669736f724950";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CandidateHealthReport {
    bundle_id: String,
    source_commit: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CandidateActivationRequest {
    bundle_id: String,
}

static SERVICE_CONFIG: OnceLock<ServiceConfig> = OnceLock::new();
static SERVICE_STATUS_HANDLE_VALUE: AtomicIsize = AtomicIsize::new(0);
static SERVICE_STOP_EVENT: AtomicIsize = AtomicIsize::new(0);

struct ServiceConfig {
    client_sid: String,
    service_sid: String,
    audit_root: PathBuf,
}

/// Query the SCM for the service PID, then authenticate its named-pipe endpoint
/// and request the only enabled operation. This is the launcher-facing health API.
pub fn query_service_health() -> Result<serde_json::Value> {
    let manager = unsafe { OpenSCManagerW(null_mut(), null_mut(), SC_MANAGER_CONNECT) };
    if manager.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let manager_guard = OwnedServiceHandle(manager);

    let service = unsafe {
        OpenServiceW(
            manager_guard.0,
            SERVICE_NAME.as_ptr(),
            SERVICE_QUERY_STATUS,
        )
    };
    if service.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let service_guard = OwnedServiceHandle(service);

    let mut status = SERVICE_STATUS_PROCESS::default();
    let mut bytes_needed = 0_u32;
    let queried = unsafe {
        QueryServiceStatusEx(
            service_guard.0,
            SC_STATUS_PROCESS_INFO,
            &mut status as *mut SERVICE_STATUS_PROCESS as *mut u8,
            size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut bytes_needed,
        )
    };
    if queried == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if status.dwCurrentState != SERVICE_RUNNING || status.dwProcessId == 0 {
        return Err(SupervisorError::ProfileUnavailable(
            "KSE recovery service is not running",
        ));
    }

    let mut client = AuthenticatedPipeClient::connect(SERVICE_PIPE_NAME, status.dwProcessId)?;
    let response = client.request("launcher-health", "health", serde_json::json!({}))?;
    if response["result"]["status"] != "READY"
        || response["result"]["process_execution"] != "DISABLED"
        || response["result"]["deployment_activation"] != "OWNER_ADMIN_ONLY"
    {
        return Err(SupervisorError::IntegrityFailure(
            "KSE service health response does not match the fail-closed profile",
        ));
    }
    drop(service_guard);
    drop(manager_guard);
    Ok(response)
}

fn connect_to_running_service() -> Result<AuthenticatedPipeClient> {
    let manager = unsafe { OpenSCManagerW(null_mut(), null_mut(), SC_MANAGER_CONNECT) };
    if manager.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let manager_guard = OwnedServiceHandle(manager);
    let service = unsafe {
        OpenServiceW(
            manager_guard.0,
            SERVICE_NAME.as_ptr(),
            SERVICE_QUERY_STATUS,
        )
    };
    if service.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let service_guard = OwnedServiceHandle(service);
    let mut status = SERVICE_STATUS_PROCESS::default();
    let mut bytes_needed = 0_u32;
    let queried = unsafe {
        QueryServiceStatusEx(
            service_guard.0,
            SC_STATUS_PROCESS_INFO,
            &mut status as *mut SERVICE_STATUS_PROCESS as *mut u8,
            size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut bytes_needed,
        )
    };
    if queried == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if status.dwCurrentState != SERVICE_RUNNING || status.dwProcessId == 0 {
        return Err(SupervisorError::ProfileUnavailable(
            "KSE recovery service is not running",
        ));
    }
    let client = AuthenticatedPipeClient::connect(SERVICE_PIPE_NAME, status.dwProcessId)?;
    drop(service_guard);
    drop(manager_guard);
    Ok(client)
}

/// Activate a staged recovery bundle. The service independently checks that
/// the connecting process has an enabled Administrators token before dispatch.
pub fn request_service_activation(bundle_id: &str) -> Result<Value> {
    let mut client = connect_to_running_service()?;
    let response = client.request(
        "launcher-activate",
        "deployment.activate",
        json!({"bundle_id": bundle_id}),
    )?;
    if response["result"]["status"] != "ACTIVATED" {
        return Err(SupervisorError::IntegrityFailure(
            "KSE supervisor did not confirm owner-authorized activation",
        ));
    }
    Ok(response)
}

/// Ask the supervisor to roll back only to its already journaled known-good version.
pub fn request_service_rollback() -> Result<Value> {
    let mut client = connect_to_running_service()?;
    let response = client.request(
        "launcher-rollback",
        "deployment.rollback",
        json!({}),
    )?;
    if response["result"]["status"] != "ROLLED_BACK"
        && response["result"]["status"] != "NO_PENDING_CANDIDATE"
    {
        return Err(SupervisorError::IntegrityFailure(
            "KSE supervisor did not confirm rollback or stable state",
        ));
    }
    Ok(response)
}

/// Commit a candidate as HEALTHY only after the launcher has observed its
/// authenticated Kira startup signal and crash-window policy.
pub fn report_service_candidate_healthy(bundle_id: &str, source_commit: &str) -> Result<Value> {
    let mut client = connect_to_running_service()?;
    let response = client.request(
        "launcher-report-health",
        "deployment.report-health",
        json!({
            "bundle_id": bundle_id,
            "source_commit": source_commit
        }),
    )?;
    if response["result"]["status"] != "HEALTHY" {
        return Err(SupervisorError::IntegrityFailure(
            "KSE supervisor rejected the candidate health report",
        ));
    }
    Ok(response)
}

struct OwnedServiceHandle(windows_sys::Win32::System::Services::SC_HANDLE);

impl Drop for OwnedServiceHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = CloseServiceHandle(self.0);
            }
        }
    }
}

/// Enter SCM dispatcher mode. The service image path supplies three installer-
/// controlled arguments: client SID, service SID and protected audit directory.
pub fn run_service_mode() -> Result<()> {
    let mut args = env::args_os();
    let _program = args.next();
    let _command = args.next();
    let client_sid = next_utf8_argument(&mut args)?;
    let service_sid = next_utf8_argument(&mut args)?;
    let audit_root = next_utf8_argument(&mut args)?;
    if args.next().is_some() {
        return Err(SupervisorError::InvalidInput(
            "service-run accepts exactly three installer-controlled arguments",
        ));
    }
    if client_sid.is_empty() || service_sid.is_empty() || audit_root.is_empty() {
        return Err(SupervisorError::InvalidInput("service configuration contains an empty value"));
    }
    SERVICE_CONFIG
        .set(ServiceConfig {
            client_sid,
            service_sid,
            audit_root: PathBuf::from(audit_root),
        })
        .map_err(|_| SupervisorError::InvalidInput("service configuration was already initialized"))?;

    let mut table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: SERVICE_NAME.as_ptr() as *mut u16,
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW {
            lpServiceName: null_mut(),
            lpServiceProc: None,
        },
    ];
    let connected = unsafe { StartServiceCtrlDispatcherW(table.as_mut_ptr()) };
    if connected == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

fn next_utf8_argument(args: &mut impl Iterator<Item = OsString>) -> Result<String> {
    let value = args
        .next()
        .ok_or(SupervisorError::InvalidInput("service configuration argument is missing"))?;
    value
        .into_string()
        .map_err(|_| SupervisorError::InvalidInput("service configuration must use valid UTF-8"))
}

unsafe extern "system" fn service_main(_argument_count: u32, _arguments: *mut *mut u16) {
    let status_handle = unsafe {
        RegisterServiceCtrlHandlerExW(
            SERVICE_NAME.as_ptr(),
            Some(service_control_handler),
            null_mut(),
        )
    };
    if status_handle.is_null() {
        return;
    }
    SERVICE_STATUS_HANDLE_VALUE.store(status_handle as isize, Ordering::Release);
    set_status(SERVICE_START_PENDING, 0, 0, 30_000);

    let stop_event = unsafe { CreateEventW(null_mut(), 1, 0, null_mut()) };
    if stop_event.is_null() {
        set_status(SERVICE_STOPPED, 0, 1, 0);
        return;
    }
    SERVICE_STOP_EVENT.store(stop_event as isize, Ordering::Release);

    let result = run_service_loop(stop_event);
    set_status(SERVICE_STOP_PENDING, 0, 0, 35_000);
    SERVICE_STOP_EVENT.store(0, Ordering::Release);
    unsafe {
        CloseHandle(stop_event);
    }
    set_status(
        SERVICE_STOPPED,
        0,
        if result.is_ok() { 0 } else { 1 },
        0,
    );
}

fn run_service_loop(stop_event: HANDLE) -> Result<()> {
    let config = SERVICE_CONFIG
        .get()
        .ok_or(SupervisorError::InvalidInput("service configuration is unavailable"))?;
    // Opening the journal validates the service token, exact protected-root
    // DACL and journal chain before SCM is told that the service is ready.
    let mut journal = open_protected_audit_journal(&config.audit_root, &config.service_sid)?;
    let mut deployment = open_protected_deployment_state(&config.audit_root, &config.service_sid)?;
    let state_root = config.audit_root
        .parent()
        .and_then(|path| path.parent())
        .ok_or(SupervisorError::UnsafePath)?;
    let versions_root = state_root.join("Versions");
    let deployment_store = WindowsDeploymentStore::open(
        &versions_root,
        &config.audit_root,
        &config.service_sid,
        &config.client_sid,
    )?;
    let recovery = deployment_store.reconcile(
        &mut deployment.journal,
        &deployment.active_pointer_path,
    )?;
    match recovery {
        crate::deployment::DeploymentRecovery::RestoredKnownGood { bundle_id } => {
            eprintln!("KSE deployment recovery restored known-good bundle {bundle_id}.");
        }
        crate::deployment::DeploymentRecovery::UnactivatedCandidate { bundle_id } => {
            eprintln!("KSE deployment recovery abandoned unactivated candidate {bundle_id}.");
        }
        crate::deployment::DeploymentRecovery::KeptKnownGood { bundle_id } => {
            eprintln!("KSE deployment recovery confirmed known-good bundle {bundle_id}.");
        }
        crate::deployment::DeploymentRecovery::Empty => {}
    }
    let mut active_version_cache =
        deployment_store.active_version(&deployment.active_pointer_path)?;
    set_status(SERVICE_RUNNING, SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN, 0, 0);

    loop {
        let stop_requested = unsafe { WaitForSingleObject(stop_event, 0) };
        if stop_requested == WAIT_OBJECT_0 {
            return Ok(());
        }
        let active_metadata = match active_version_cache.as_ref() {
            Some(version) => json!({
                "bundle_id": version.bundle_id,
                "source_commit": version.source_commit,
                "path": version.path.to_string_lossy().to_string()
            }),
            None => Value::Null,
        };
        let deployment_phase = deployment.journal.latest()
            .map(|snapshot| format!("{:?}", snapshot.phase))
            .unwrap_or_else(|| "EMPTY".to_owned());
        let health_metadata = json!({
            "active_version": active_metadata,
            "deployment_phase": deployment_phase
        });
        let mut action_handler = |action: &str, payload: Value| -> Result<Value> {
            match action {
                "activate" => {
                    let request: CandidateActivationRequest = serde_json::from_value(payload)?;
                    let active = deployment_store.activate_staged_candidate(
                        &mut deployment.journal,
                        &deployment.active_pointer_path,
                        &request.bundle_id,
                    )?;
                    *active_version_cache = Some(active.clone());
                    Ok(json!({
                        "status": "ACTIVATED",
                        "active_version": {
                            "bundle_id": active.bundle_id,
                            "source_commit": active.source_commit,
                            "path": active.path.to_string_lossy().to_string()
                        }
                    }))
                }
                "rollback" => {
                    if !payload.as_object().is_some_and(|object| object.is_empty()) {
                        return Err(SupervisorError::InvalidInput("rollback request must be empty"));
                    }
                    let latest_phase = deployment.journal.latest()
                        .map(|snapshot| snapshot.phase.clone());
                    let pending_candidate = matches!(
                        latest_phase,
                        Some(DeploymentPhase::Prepared)
                            | Some(DeploymentPhase::Verified)
                            | Some(DeploymentPhase::Snapshotted)
                            | Some(DeploymentPhase::ActivationPending)
                            | Some(DeploymentPhase::ActiveCandidate)
                            | Some(DeploymentPhase::RollbackPending)
                            | Some(DeploymentPhase::Abandoned)
                    );
                    if !pending_candidate {
                        let active = active_version_cache.as_ref().map(|version| json!({
                            "bundle_id": version.bundle_id,
                            "source_commit": version.source_commit,
                            "path": version.path.to_string_lossy().to_string()
                        }));
                        return Ok(json!({
                            "status": "NO_PENDING_CANDIDATE",
                            "active_version": active
                        }));
                    }
                    let restored_bundle = deployment_store.rollback_to_last_known_good(
                        &mut deployment.journal,
                        &deployment.active_pointer_path,
                    )?;
                    *active_version_cache =
                        deployment_store.active_version(&deployment.active_pointer_path)?;
                    let restored = active_version_cache.as_ref().map(|version| json!({
                        "bundle_id": version.bundle_id,
                        "source_commit": version.source_commit,
                        "path": version.path.to_string_lossy().to_string()
                    }));
                    Ok(json!({
                        "status": "ROLLED_BACK",
                        "bundle_id": restored_bundle,
                        "active_version": restored
                    }))
                }
                "report-health" => {
                    let report: CandidateHealthReport = serde_json::from_value(payload)?;
                    deployment_store.report_candidate_healthy(
                        &mut deployment.journal,
                        &deployment.active_pointer_path,
                        &report.bundle_id,
                        &report.source_commit,
                    )?;
                    Ok(json!({
                        "status": "HEALTHY",
                        "bundle_id": report.bundle_id,
                        "source_commit": report.source_commit
                    }))
                }
                _ => Err(SupervisorError::InvalidInput("unknown deployment action")),
            }
        };
        let session = serve_named_pipe_with_audit_journal_and_actions(
            SERVICE_PIPE_NAME,
            0,
            &config.client_sid,
            &mut journal,
            health_metadata,
            &mut action_handler,
        );
        match session {
            Ok(()) => {}
            Err(SupervisorError::Io(error))
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::BrokenPipe
                        | std::io::ErrorKind::ConnectionReset
                        | std::io::ErrorKind::UnexpectedEof
                ) =>
            {
                // A client disconnected or stalled. Re-open a fresh single pipe
                // instance; a peer must not be able to stop the SCM service by
                // closing an incomplete handshake.
            }
            Err(
                SupervisorError::AuthenticationFailed
                | SupervisorError::InvalidProtocol(_)
                | SupervisorError::SequenceViolation
                | SupervisorError::FrameTooLarge
                | SupervisorError::Json(_),
            ) => {
                // Reject malformed/unauthenticated clients without stopping
                // the service. Audit persistence/integrity errors still stop it.
            }
            Err(error) => return Err(error),
        }
        if unsafe { WaitForSingleObject(stop_event, 250) } == WAIT_OBJECT_0 {
            return Ok(());
        }
    }
}

unsafe extern "system" fn service_control_handler(
    control: u32,
    _event_type: u32,
    _event_data: *mut c_void,
    _context: *mut c_void,
) -> u32 {
    if control == SERVICE_CONTROL_STOP || control == SERVICE_CONTROL_SHUTDOWN {
        set_status(SERVICE_STOP_PENDING, 0, 0, 35_000);
        let event = SERVICE_STOP_EVENT.load(Ordering::Acquire);
        if event != 0 {
            let _ = unsafe { SetEvent(event as HANDLE) };
        }
    }
    0
}

fn set_status(state: u32, controls: u32, exit_code: u32, wait_hint: u32) {
    let handle = SERVICE_STATUS_HANDLE_VALUE.load(Ordering::Acquire);
    if handle == 0 {
        return;
    }
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: controls,
        dwWin32ExitCode: exit_code,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: wait_hint,
    };
    unsafe {
        let _ = SetServiceStatus(handle as SERVICE_STATUS_HANDLE, &status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_pipe_name_is_a_valid_fixed_suffix() {
        assert_eq!(SERVICE_PIPE_NAME, "kse-4b69726153757065727669736f724950");
        assert_eq!(SERVICE_PIPE_NAME.len(), 36);
        assert!(SERVICE_PIPE_NAME[4..].bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn service_name_is_null_terminated() {
        assert_eq!(SERVICE_NAME.len(), 23);
        assert_eq!(SERVICE_NAME.last(), Some(&0));
    }
}
