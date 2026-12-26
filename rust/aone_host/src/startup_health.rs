//! Optional nonce-bound startup health and clean-shutdown acknowledgement.
//!
//! Tauri calls `mark_healthy` after its first event-loop health point and
//! `mark_clean_shutdown` after Runtime teardown. A launcher activates the external
//! handshake only by supplying all `KIRA_STARTUP_*` environment values. The standard
//! `start_aone.bat` launcher supplies none and does not wait for a health file; in that
//! supported path these calls only advance the in-process lifecycle and return `false`.

use aone_app::Service;
use aone_core::boundary::IntoEnvelope;
use serde::Serialize;
use std::fs::{self, OpenOptions};
#[cfg(unix)]
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const NONCE_ENV: &str = "KIRA_STARTUP_NONCE";
const REVISION_ENV: &str = "KIRA_STARTUP_REVISION";
const GUARD_DIR_ENV: &str = "KIRA_STARTUP_GUARD_DIR";
const HEALTH_FILE_ENV: &str = "KIRA_STARTUP_HEALTH_FILE";

#[derive(Clone, Debug)]
pub struct StartupGuard {
    guard_dir: PathBuf,
    health_file: PathBuf,
    nonce: String,
    revision: String,
}

impl StartupGuard {
    pub fn new(
        guard_dir: impl Into<PathBuf>,
        health_file: impl Into<PathBuf>,
        nonce: impl Into<String>,
        revision: impl Into<String>,
    ) -> Result<Self, StartupHealthError> {
        let guard_dir: PathBuf = guard_dir.into();
        let health_file: PathBuf = health_file.into();
        let guard_dir = PathBuf::from(guard_dir.to_string_lossy().trim());
        let health_file = PathBuf::from(health_file.to_string_lossy().trim());
        let nonce: String = nonce.into();
        let nonce = nonce.trim().to_owned();
        let revision: String = revision.into();
        let revision = revision.trim().to_ascii_lowercase();
        if !is_hex(&nonce, 32) || !is_hex(&revision, 40) {
            return Err(StartupHealthError::InvalidEnvironment);
        }
        let guard_dir = canonical_guard_dir(&guard_dir)?;
        validate_health_target(&guard_dir, &health_file)?;
        Ok(Self { guard_dir, health_file, nonce, revision })
    }

    fn from_environment() -> Result<Option<Self>, StartupHealthError> {
        let values = [
            std::env::var(HEALTH_FILE_ENV).ok(),
            std::env::var(GUARD_DIR_ENV).ok(),
            std::env::var(NONCE_ENV).ok(),
            std::env::var(REVISION_ENV).ok(),
        ];
        if values.iter().all(Option::is_none) {
            return Ok(None);
        }
        let [Some(health_file), Some(guard_dir), Some(nonce), Some(revision)] = values else {
            return Err(StartupHealthError::InvalidEnvironment);
        };
        Self::new(guard_dir, health_file, nonce, revision).map(Some)
    }

    fn write_healthy(&self) -> Result<(), StartupHealthError> {
        validate_health_target(&self.guard_dir, &self.health_file)?;
        let pid = std::process::id();
        let parent_pid = required_parent_pid(parent_process_id())?;
        let payload = HealthyAcknowledgement {
            status: "healthy",
            nonce: &self.nonce,
            revision: &self.revision,
            pid,
            parent_pid,
            timestamp: rfc3339_now(),
        };
        let bytes = serde_json::to_vec(&payload).map_err(|_| StartupHealthError::Serialization)?;
        let temporary = self.guard_dir.join(format!(".HEALTHY.{pid}.{}.tmp", self.nonce));
        write_and_replace(&temporary, &self.health_file, &bytes)?;
        Ok(())
    }

    fn write_clean_shutdown(&self) -> Result<(), StartupHealthError> {
        ensure_safe_directory(&self.guard_dir)?;
        let target = self.guard_dir.join("CLOSED.txt");
        ensure_safe_target(&target)?;
        let temporary = self.guard_dir.join(format!(
            ".CLOSED.{}.{}.tmp",
            std::process::id(),
            self.nonce
        ));
        write_and_replace(&temporary, &target, self.nonce.as_bytes())?;
        Ok(())
    }
}

#[derive(Serialize)]
struct HealthyAcknowledgement<'a> {
    status: &'static str,
    nonce: &'a str,
    revision: &'a str,
    pid: u32,
    parent_pid: u32,
    timestamp: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartupHealthPhase {
    Built,
    Ready,
    Healthy,
    RuntimeStopped,
    HealthyRuntimeStopped,
    Closed,
}

struct StartupHealthState {
    phase: StartupHealthPhase,
    guard: Option<StartupGuard>,
}

#[derive(Clone)]
pub struct StartupHealthHandle {
    state: Arc<Mutex<StartupHealthState>>,
}

impl StartupHealthHandle {
    pub fn phase(&self) -> Result<StartupHealthPhase, StartupHealthError> {
        self.state.lock()
            .map(|state| state.phase)
            .map_err(|_| StartupHealthError::LockPoisoned)
    }

    /// Returns false when no startup guard was supplied by the launcher.
    pub fn mark_healthy(&self) -> Result<bool, StartupHealthError> {
        let mut state = self.state.lock().map_err(|_| StartupHealthError::LockPoisoned)?;
        if state.phase != StartupHealthPhase::Ready {
            return Err(StartupHealthError::InvalidState);
        }
        if let Some(guard) = &state.guard {
            guard.write_healthy()?;
            state.phase = StartupHealthPhase::Healthy;
            Ok(true)
        } else {
            state.phase = StartupHealthPhase::Healthy;
            Ok(false)
        }
    }

    /// Must be called by the host after Runtime shutdown has completed.
    /// Returns false when running without the Windows startup guard.
    pub fn mark_clean_shutdown(&self) -> Result<bool, StartupHealthError> {
        let mut state = self.state.lock().map_err(|_| StartupHealthError::LockPoisoned)?;
        if state.phase != StartupHealthPhase::HealthyRuntimeStopped {
            return Err(StartupHealthError::InvalidState);
        }
        if let Some(guard) = &state.guard {
            guard.write_clean_shutdown()?;
            state.phase = StartupHealthPhase::Closed;
            Ok(true)
        } else {
            state.phase = StartupHealthPhase::Closed;
            Ok(false)
        }
    }
}

pub struct StartupHealthRuntimeService {
    state: Arc<Mutex<StartupHealthState>>,
    configured_guard: Option<StartupGuard>,
    read_environment: bool,
}

impl StartupHealthRuntimeService {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(StartupHealthState {
                phase: StartupHealthPhase::Built,
                guard: None,
            })),
            configured_guard: None,
            read_environment: true,
        }
    }

    pub fn with_guard(guard: Option<StartupGuard>) -> Self {
        Self {
            state: Arc::new(Mutex::new(StartupHealthState {
                phase: StartupHealthPhase::Built,
                guard: None,
            })),
            configured_guard: guard,
            read_environment: false,
        }
    }

    pub fn handle(&self) -> StartupHealthHandle {
        StartupHealthHandle { state: Arc::clone(&self.state) }
    }
}

impl Default for StartupHealthRuntimeService {
    fn default() -> Self { Self::new() }
}

impl Service for StartupHealthRuntimeService {
    fn name(&self) -> &'static str { "startup_health" }

    fn recover(&mut self) -> Result<(), String> {
        let guard = if self.read_environment {
            StartupGuard::from_environment().map_err(|error| error.to_string())?
        } else {
            self.configured_guard.clone()
        };
        let mut state = self.state.lock().map_err(|_| "startup health state lock is poisoned".to_owned())?;
        if state.phase != StartupHealthPhase::Built {
            return Err("startup health service cannot recover from its current phase".to_owned());
        }
        state.guard = guard;
        state.phase = StartupHealthPhase::Ready;
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        let state = self.state.lock().map_err(|_| "startup health state lock is poisoned".to_owned())?;
        if state.phase == StartupHealthPhase::Ready {
            Ok(())
        } else {
            Err("startup health service must recover before start".to_owned())
        }
    }

    fn stop(&mut self) {
        let mut state = self.state.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.phase = match state.phase {
            StartupHealthPhase::Ready => StartupHealthPhase::RuntimeStopped,
            StartupHealthPhase::Healthy => StartupHealthPhase::HealthyRuntimeStopped,
            phase => phase,
        };
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartupHealthError {
    InvalidEnvironment,
    UnsafePath,
    Persistence,
    ParentProcessUnavailable,
    Serialization,
    InvalidState,
    LockPoisoned,
}

impl std::fmt::Display for StartupHealthError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidEnvironment => "startup guard environment is invalid",
            Self::UnsafePath => "startup health target path is unsafe",
            Self::Persistence => "startup health acknowledgement could not be persisted",
            Self::ParentProcessUnavailable => "startup parent process could not be identified",
            Self::Serialization => "startup health acknowledgement could not be serialized",
            Self::InvalidState => "startup health acknowledgement is not valid in this lifecycle phase",
            Self::LockPoisoned => "startup health state is unavailable",
        })
    }
}

impl std::error::Error for StartupHealthError {}

impl IntoEnvelope for StartupHealthError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidEnvironment => "startup.invalid_environment",
            Self::UnsafePath => "startup.unsafe_path",
            Self::Persistence => "startup.persistence",
            Self::ParentProcessUnavailable => "startup.parent_process_unavailable",
            Self::Serialization => "startup.serialization",
            Self::InvalidState => "startup.invalid_state",
            Self::LockPoisoned => "startup.state_unavailable",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidEnvironment => "The startup guard context is invalid.",
            Self::UnsafePath => "The startup health target is not a trusted path.",
            Self::Persistence | Self::Serialization => "The startup health acknowledgement could not be written.",
            Self::ParentProcessUnavailable => "The startup parent process could not be verified.",
            Self::InvalidState => "The startup health handshake is not valid in this lifecycle phase.",
            Self::LockPoisoned => "The startup health handshake is temporarily unavailable.",
        }
    }
}

fn required_parent_pid(parent_pid: Option<u32>) -> Result<u32, StartupHealthError> {
    match parent_pid {
        Some(pid) if pid > 0 => Ok(pid),
        _ => Err(StartupHealthError::ParentProcessUnavailable),
    }
}

fn is_hex(value: &str, expected_len: usize) -> bool {
    value.len() == expected_len && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn canonical_guard_dir(path: &Path) -> Result<PathBuf, StartupHealthError> {
    ensure_safe_directory(path)?;
    let canonical = path.canonicalize().map_err(|_| StartupHealthError::UnsafePath)?;
    if !canonical.is_dir() {
        return Err(StartupHealthError::UnsafePath);
    }
    Ok(canonical)
}

fn validate_health_target(guard_dir: &Path, health_file: &Path) -> Result<(), StartupHealthError> {
    if health_file.file_name().and_then(|name| name.to_str()) != Some("HEALTHY.json") {
        return Err(StartupHealthError::UnsafePath);
    }
    let parent = health_file.parent().ok_or(StartupHealthError::UnsafePath)?;
    let canonical_parent = parent.canonicalize().map_err(|_| StartupHealthError::UnsafePath)?;
    if canonical_parent != guard_dir {
        return Err(StartupHealthError::UnsafePath);
    }
    ensure_safe_target(health_file)
}

fn ensure_safe_directory(path: &Path) -> Result<(), StartupHealthError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| StartupHealthError::UnsafePath)?;
    if metadata.file_type().is_symlink() || is_reparse_point(&metadata) || !metadata.is_dir() {
        return Err(StartupHealthError::UnsafePath);
    }
    Ok(())
}

fn ensure_safe_target(path: &Path) -> Result<(), StartupHealthError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || is_reparse_point(&metadata) => {
            Err(StartupHealthError::UnsafePath)
        }
        Ok(metadata) if metadata.file_type().is_file() => Ok(()),
        Ok(_) => Err(StartupHealthError::UnsafePath),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(StartupHealthError::UnsafePath),
    }
}

#[cfg(windows)]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_metadata: &std::fs::Metadata) -> bool { false }

fn write_and_replace(temporary: &Path, target: &Path, bytes: &[u8]) -> Result<(), StartupHealthError> {
    ensure_safe_target(target)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)
        .map_err(|_| StartupHealthError::Persistence)?;
    if file.write_all(bytes).and_then(|_| file.sync_all()).is_err() {
        let _ = fs::remove_file(temporary);
        return Err(StartupHealthError::Persistence);
    }
    drop(file);
    if replace_file_atomically(temporary, target).is_err() {
        let _ = fs::remove_file(temporary);
        return Err(StartupHealthError::Persistence);
    }
    sync_parent(target.parent().unwrap_or_else(|| Path::new(".")))?;
    Ok(())
}

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn MoveFileExW(existing_name: *const u16, new_name: *const u16, flags: u32) -> i32;
}

#[cfg(windows)]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination_wide: Vec<u16> = destination.as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe {
        MoveFileExW(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(not(windows))]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> Result<(), StartupHealthError> {
    File::open(path)
        .and_then(|directory| directory.sync_all())
        .map_err(|_| StartupHealthError::Persistence)
}

#[cfg(not(unix))]
fn sync_parent(_path: &Path) -> Result<(), StartupHealthError> { Ok(()) }

fn rfc3339_now() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = now.as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_epoch + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    if month <= 2 { year += 1; }
    (year, month, day)
}

#[cfg(windows)]
fn parent_process_id() -> Option<u32> {
    use std::ffi::c_void;
    #[repr(C)]
    struct ProcessBasicInformation {
        reserved1: *mut c_void,
        peb_base_address: *mut c_void,
        reserved2: [*mut c_void; 2],
        unique_process_id: usize,
        inherited_from_unique_process_id: usize,
    }
    #[link(name = "Kernel32")]
    extern "system" { fn GetCurrentProcess() -> *mut c_void; }
    #[link(name = "ntdll")]
    extern "system" {
        fn NtQueryInformationProcess(
            process: *mut c_void,
            information_class: u32,
            information: *mut c_void,
            information_length: u32,
            return_length: *mut u32,
        ) -> i32;
    }
    let mut information = ProcessBasicInformation {
        reserved1: std::ptr::null_mut(),
        peb_base_address: std::ptr::null_mut(),
        reserved2: [std::ptr::null_mut(); 2],
        unique_process_id: 0,
        inherited_from_unique_process_id: 0,
    };
    let status = unsafe {
        NtQueryInformationProcess(
            GetCurrentProcess(),
            0,
            (&mut information as *mut ProcessBasicInformation).cast(),
            std::mem::size_of::<ProcessBasicInformation>() as u32,
            std::ptr::null_mut(),
        )
    };
    (status >= 0).then_some(information.inherited_from_unique_process_id as u32)
}

#[cfg(unix)]
fn parent_process_id() -> Option<u32> {
    unsafe extern "C" { fn getppid() -> i32; }
    let parent = unsafe { getppid() };
    (parent > 0).then_some(parent as u32)
}

#[cfg(not(any(windows, unix)))]
fn parent_process_id() -> Option<u32> { None }

#[cfg(test)]
mod tests {
    use super::*;
    use aone_app::RuntimeBuilder;

    fn guard(directory: &Path) -> StartupGuard {
        fs::create_dir_all(directory).expect("guard directory");
        StartupGuard::new(
            directory,
            directory.join("HEALTHY.json"),
            "0123456789abcdef0123456789abcdef",
            "0123456789abcdef0123456789abcdef01234567",
        ).expect("valid guard")
    }

    #[test]
    fn startup_health_and_clean_shutdown_match_launcher_contract() {
        let directory = std::env::temp_dir().join(format!(
            "aone-startup-health-{}",
            std::process::id()
        ));
        let service = StartupHealthRuntimeService::with_guard(Some(guard(&directory)));
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().expect("runtime");
        runtime.start().expect("start");
        assert!(handle.mark_healthy().expect("healthy ack"));
        let healthy: serde_json::Value = serde_json::from_slice(
            &fs::read(directory.join("HEALTHY.json")).expect("health file")
        ).expect("health JSON");
        assert_eq!(healthy["status"], "healthy");
        assert_eq!(healthy["nonce"], "0123456789abcdef0123456789abcdef");
        assert_eq!(healthy["revision"], "0123456789abcdef0123456789abcdef01234567");
        assert_eq!(healthy["pid"], std::process::id());
        assert_eq!(
            healthy["parent_pid"].as_u64(),
            parent_process_id().map(u64::from)
        );
        assert!(healthy["timestamp"].as_str().is_some_and(|value| value.ends_with('Z')));
        assert_eq!(
            handle.mark_clean_shutdown(),
            Err(StartupHealthError::InvalidState)
        );
        runtime.shutdown();
        assert_eq!(handle.phase().expect("phase"), StartupHealthPhase::HealthyRuntimeStopped);
        assert!(handle.mark_clean_shutdown().expect("clean shutdown"));
        assert_eq!(
            handle.mark_healthy(),
            Err(StartupHealthError::InvalidState)
        );
        assert_eq!(
            fs::read_to_string(directory.join("CLOSED.txt")).expect("closed marker"),
            "0123456789abcdef0123456789abcdef"
        );
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn startup_atomic_write_preserves_stale_temp_and_previous_target_on_collision() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "aone-startup-temp-collision-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).expect("temporary test directory");
        let temporary = directory.join(".HEALTHY.stale.tmp");
        let target = directory.join("HEALTHY.json");
        fs::write(&temporary, b"stale temporary data").expect("stale temp fixture");
        fs::write(&target, b"previous healthy marker").expect("previous target fixture");

        assert_eq!(
            write_and_replace(&temporary, &target, b"new healthy marker"),
            Err(StartupHealthError::Persistence)
        );
        assert_eq!(
            fs::read(&temporary).expect("stale temp retained"),
            b"stale temporary data"
        );
        assert_eq!(
            fs::read(&target).expect("previous target retained"),
            b"previous healthy marker"
        );
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn startup_atomic_write_rejects_directory_targets_before_creating_temp() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "aone-startup-directory-target-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).expect("test directory");
        let temporary = directory.join(".HEALTHY.tmp");
        let target_directory = directory.join("HEALTHY.json");
        fs::create_dir(&target_directory).expect("directory target");

        assert_eq!(
            write_and_replace(&temporary, &target_directory, b"healthy"),
            Err(StartupHealthError::UnsafePath)
        );
        assert!(!temporary.exists());
        assert!(target_directory.is_dir());
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn startup_health_errors_translate_to_safe_envelopes() {
        let cases = [
            (StartupHealthError::InvalidEnvironment, "startup.invalid_environment"),
            (StartupHealthError::UnsafePath, "startup.unsafe_path"),
            (StartupHealthError::Persistence, "startup.persistence"),
            (StartupHealthError::ParentProcessUnavailable, "startup.parent_process_unavailable"),
            (StartupHealthError::Serialization, "startup.serialization"),
            (StartupHealthError::InvalidState, "startup.invalid_state"),
            (StartupHealthError::LockPoisoned, "startup.state_unavailable"),
        ];

        for (error, expected_code) in cases {
            let envelope = error.to_envelope(None);
            assert_eq!(envelope.code, expected_code);
            assert!(!envelope.message.contains("A:"));
            assert!(!envelope.message.contains('/'));
            assert!(!envelope.message.contains("ntdll"));
        }
    }

    #[test]
    fn parent_process_lookup_failure_fails_closed() {
        assert_eq!(
            required_parent_pid(None),
            Err(StartupHealthError::ParentProcessUnavailable)
        );
        assert_eq!(
            required_parent_pid(Some(0)),
            Err(StartupHealthError::ParentProcessUnavailable)
        );
        assert_eq!(required_parent_pid(Some(42)), Ok(42));
    }

    #[test]
    fn startup_without_healthy_ack_cannot_write_clean_shutdown() {
        let service = StartupHealthRuntimeService::with_guard(None);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().expect("runtime");
        runtime.start().expect("start");
        runtime.shutdown();
        assert_eq!(handle.phase().expect("phase"), StartupHealthPhase::RuntimeStopped);
        assert_eq!(
            handle.mark_clean_shutdown(),
            Err(StartupHealthError::InvalidState)
        );
    }

    #[test]
    fn startup_acknowledgement_fails_closed_for_invalid_nonce_revision_and_target() {
        let directory = std::env::temp_dir().join(format!(
            "aone-startup-invalid-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).expect("guard directory");
        assert_eq!(
            StartupGuard::new(&directory, directory.join("HEALTHY.json"), "bad", "0123456789abcdef0123456789abcdef01234567").err(),
            Some(StartupHealthError::InvalidEnvironment)
        );
        assert_eq!(
            StartupGuard::new(&directory, directory.join("other.json"), "0123456789abcdef0123456789abcdef", "0123456789abcdef0123456789abcdef01234567").err(),
            Some(StartupHealthError::UnsafePath)
        );
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn missing_launcher_environment_is_a_safe_disabled_mode() {
        let service = StartupHealthRuntimeService::with_guard(None);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().expect("runtime");
        runtime.start().expect("start");
        assert!(!handle.mark_healthy().expect("disabled healthy"));
        runtime.shutdown();
        assert_eq!(handle.mark_healthy(), Err(StartupHealthError::InvalidState));
        assert!(!handle.mark_clean_shutdown().expect("disabled clean shutdown"));
    }
}
