//! OS-enforced, network-denied Windows worker boundary.
//!
//! A worker runs in a per-invocation AppContainer with no capabilities and a
//! kill-on-close Job Object. Only the task workspace is granted to the package
//! SID. The worker inherits only an explicit NUL stdin handle and bounded
//! stdout/stderr pipe handles; no ambient handles or environment are inherited.
//! This is a bounded low-risk worker profile, not a VM or Tier-C substitute.

use crate::{
    path_policy::{canonical_directory, canonical_file_under, validate_relative_path},
    recovery::{ProtectedVerifiedRecoveryBundle, MAX_RECOVERY_BYTES},
    Result, SupervisorError,
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, RawHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    os::windows::fs::MetadataExt,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, LocalFree, SetHandleInformation, HANDLE, INVALID_HANDLE_VALUE,
        ERROR_BROKEN_PIPE, GENERIC_READ, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Security::{
        FreeSid, GetSecurityDescriptorDacl, ACL, PSID, PSECURITY_DESCRIPTOR,
        SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES, DACL_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION,
    },
    Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW,
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        GetSecurityInfo, SetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
    },
    Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG},
    Security::Isolation::{CreateAppContainerProfile, DeleteAppContainerProfile},
    Storage::FileSystem::{
        READ_CONTROL, WRITE_DAC,
        CreateDirectoryW, CreateFileW, GetFileInformationByHandle, ReadFile,
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    },
    System::{
        Pipes::CreatePipe,
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject,
            TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
            JOB_OBJECT_LIMIT_JOB_MEMORY, JOB_OBJECT_LIMIT_JOB_TIME,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        },
        Threading::{
            CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
            InitializeProcThreadAttributeList, ResumeThread, TerminateProcess,
            UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW,
            CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
        },
    },
};

const ALL_APPLICATION_PACKAGES_SID: &str = "S-1-15-2-1";
const WORKER_PARENT_SERVICE_ACCESS: u32 = 0x0012_00A0;
const WORKER_ROOT_SERVICE_ACCESS: u32 = 0x0012_00E4;
const WORKER_ROOT_APP_TRAVERSE: u32 = 0x0010_0020;
const WORKSPACE_PACKAGE_ACCESS: u32 = 0x0013_00EF;
const MAX_WORKER_ARGUMENTS: usize = 32;
const MAX_WORKER_ARGUMENT_UNITS: usize = 4_096;
const MAX_WORKER_COMMAND_UNITS: usize = 32_000;
const MAX_WORKER_EXECUTABLE_BYTES: u64 = 134_217_728;
const MAX_WORKER_OUTPUT_BYTES: usize = 1_048_576;
const MAX_WORKER_WORKSPACE_BYTES: u64 = 536_870_912;
const MAX_WORKER_WORKSPACE_FILES: usize = 10_000;
const MAX_WORKER_WALL_MS: u32 = 30_000;
const MAX_WORKER_CPU_100NS: i64 = 150_000_000;
const MAX_WORKER_MEMORY_BYTES: usize = 536_870_912;
const WORKER_EXIT_TIMEOUT: u32 = 0xC000_013A;

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0) };
        }
    }
}

struct SendHandle(HANDLE);

unsafe impl Send for SendHandle {}

impl Drop for SendHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0) };
        }
    }
}

struct LocalAllocation(PSECURITY_DESCRIPTOR);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0) };
        }
    }
}

struct AttributeList {
    pointer: windows_sys::Win32::System::Threading::LPPROC_THREAD_ATTRIBUTE_LIST,
    storage: Vec<usize>,
}

impl AttributeList {
    fn new(capacity: u32) -> Result<Self> {
        let mut bytes = 0_usize;
        unsafe {
            let _ = InitializeProcThreadAttributeList(null_mut(), capacity, 0, &mut bytes);
        }
        if bytes == 0 || bytes > 65_536 {
            return Err(SupervisorError::ProfileUnavailable(
                "Windows could not size the worker process attribute list",
            ));
        }
        let mut storage = vec![0_usize; bytes.div_ceil(std::mem::size_of::<usize>())];
        let pointer = storage.as_mut_ptr()
            as windows_sys::Win32::System::Threading::LPPROC_THREAD_ATTRIBUTE_LIST;
        let initialized = unsafe {
            InitializeProcThreadAttributeList(pointer, capacity, 0, &mut bytes)
        };
        if initialized == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(Self { pointer, storage })
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.pointer) };
        let _ = self.storage.len();
    }
}

/// Bounded result returned by an isolated worker. Stdout and stderr are
/// combined and capped; no other process handles or streams are exposed.
pub struct WorkerResult {
    pub exit_code: u32,
    pub output: Vec<u8>,
}

/// One isolated workspace. The package SID can access only this directory.
/// Dropping the workspace closes its Job Object descendants, removes the
/// workspace and deletes the per-run AppContainer profile.
pub struct AppContainerWorkspace {
    workspace: PathBuf,
    profile_name: Vec<u16>,
    package_sid: PSID,
    _ancestor_handles: Vec<OwnedHandle>,
    _root_handle: OwnedHandle,
    workspace_handle: Option<OwnedHandle>,
    materialized_files: BTreeSet<String>,
    poisoned: bool,
    launched: bool,
}

impl AppContainerWorkspace {
    /// Create a unique per-run AppContainer identity and task directory.
    /// The worker root must be provisioned by the trusted installer.
    pub fn create(
        worker_root: &Path,
        service_sid: &str,
        client_sid: &str,
    ) -> Result<Self> {
        crate::windows_audit::validate_service_sid(service_sid)?;
        crate::windows_audit::ensure_service_sid_is_enabled(service_sid)?;
        crate::windows_deployment::validate_interactive_sid(client_sid)?;
        let root = canonical_directory(worker_root)?;
        if root.file_name().is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case("Workers")) {
            return Err(SupervisorError::UnsafePath);
        }
        let state_root = root.parent().ok_or(SupervisorError::UnsafePath)?;
        if state_root.file_name().is_none_or(|name| !name.to_string_lossy().eq_ignore_ascii_case("KiraKSE")) {
            return Err(SupervisorError::UnsafePath);
        }
        let state_root = canonical_directory(state_root)?;
        let recovery_root = canonical_directory(&state_root.join("Recovery"))?;
        let state_handle = open_directory_handle(
            &state_root,
            READ_CONTROL | FILE_READ_ATTRIBUTES,
        )?;
        let recovery_handle = open_directory_handle(
            &recovery_root,
            READ_CONTROL | FILE_READ_ATTRIBUTES,
        )?;
        let expected_parent_dacl = worker_parent_sddl(service_sid, client_sid);
        if read_handle_dacl_sddl(state_handle.0)? != expected_parent_dacl
            || read_handle_dacl_sddl(recovery_handle.0)? != expected_parent_dacl
        {
            return Err(SupervisorError::IntegrityFailure(
                "worker ancestor DACLs do not match the installer-provisioned traverse-only policy",
            ));
        }
        let root_handle = open_directory_handle(&root, READ_CONTROL | FILE_READ_ATTRIBUTES)?;
        if read_handle_dacl_sddl(root_handle.0)? != worker_root_sddl(service_sid) {
            return Err(SupervisorError::IntegrityFailure(
                "worker root DACL does not match the installer-provisioned policy",
            ));
        }
        let ancestor_handles = vec![state_handle, recovery_handle];

        let mut random = [0_u8; 16];
        let random_status = unsafe {
            BCryptGenRandom(
                null_mut(),
                random.as_mut_ptr(),
                random.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if random_status != 0 {
            return Err(SupervisorError::ProfileUnavailable(
                "system RNG is unavailable for worker isolation",
            ));
        }
        let suffix = encode_hex(&random);
        let profile = format!("KiraKSE-{suffix}");
        let profile_name: Vec<u16> = profile.encode_utf16().chain(std::iter::once(0)).collect();
        let display_name: Vec<u16> = "Kira isolated worker".encode_utf16().chain(std::iter::once(0)).collect();
        let description: Vec<u16> = "Per-task network-denied KSE worker".encode_utf16().chain(std::iter::once(0)).collect();

        let mut package_sid: PSID = null_mut();
        let created = unsafe {
            CreateAppContainerProfile(
                profile_name.as_ptr(),
                display_name.as_ptr(),
                description.as_ptr(),
                null(),
                0,
                &mut package_sid,
            )
        };
        if created < 0 || package_sid.is_null() {
            return Err(SupervisorError::ProfileUnavailable(
                "Windows AppContainer profile creation failed; worker execution is denied",
            ));
        }

        let workspace = root.join(format!("worker-{suffix}"));
        let wide_workspace: Vec<u16> = workspace.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let directory_created = unsafe { CreateDirectoryW(wide_workspace.as_ptr(), null()) };
        if directory_created == 0 {
            unsafe {
                let _ = DeleteAppContainerProfile(profile_name.as_ptr());
                let _ = FreeSid(package_sid);
            }
            return Err(std::io::Error::last_os_error().into());
        }

        let workspace_handle = match open_directory_handle(
            &workspace,
            READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES,
        ) {
            Ok(handle) => handle,
            Err(error) => {
                let _ = fs::remove_dir(&workspace);
                unsafe {
                    let _ = DeleteAppContainerProfile(profile_name.as_ptr());
                    let _ = FreeSid(package_sid);
                }
                return Err(error);
            }
        };
        if let Err(error) = apply_workspace_dacl(workspace_handle.0, service_sid, package_sid) {
            drop(workspace_handle);
            let _ = fs::remove_dir(&workspace);
            unsafe {
                let _ = DeleteAppContainerProfile(profile_name.as_ptr());
                let _ = FreeSid(package_sid);
            }
            return Err(error);
        }

        Ok(Self {
            workspace,
            profile_name,
            package_sid,
            _ancestor_handles: ancestor_handles,
            _root_handle: root_handle,
            workspace_handle: Some(workspace_handle),
            materialized_files: BTreeSet::new(),
            poisoned: false,
            launched: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.workspace
    }

    /// Copy only files carried by the opaque protected-verification proof.
    /// Each source file is opened without following its final reparse point,
    /// held without write/delete sharing, and hashed while copied from that
    /// same handle. Any mismatch poisons the workspace.
    pub fn materialize_verified_bundle(
        &mut self,
        source_root: &Path,
        verified: &ProtectedVerifiedRecoveryBundle,
    ) -> Result<()> {
        if self.poisoned || self.launched || !self.materialized_files.is_empty() {
            return Err(SupervisorError::SequenceViolation);
        }
        let source_root = canonical_directory(source_root)?;
        let mut total_bytes = 0_u64;
        for entry in verified.files() {
            let relative = validate_relative_path(&entry.path)?;
            total_bytes = total_bytes
                .checked_add(entry.length)
                .ok_or(SupervisorError::IntegrityFailure("materialized bundle size overflow"))?;
            if total_bytes > MAX_RECOVERY_BYTES || total_bytes > MAX_WORKER_WORKSPACE_BYTES {
                self.poisoned = true;
                return Err(SupervisorError::IntegrityFailure(
                    "materialized bundle exceeds the recovery byte ceiling",
                ));
            }
            let source_path = canonical_file_under(&source_root, &relative)?;
            let source_handle = open_readonly_source_file(&source_path, entry.length)?;
            let raw = source_handle.0;
            let file_handle = unsafe { File::from_raw_handle(raw as RawHandle) };
            std::mem::forget(source_handle);

            let destination = self.workspace.join(relative.replace('/', std::path::MAIN_SEPARATOR_STR));
            if let Some(parent) = destination.parent() {
                if let Err(error) = fs::create_dir_all(parent) {
                    self.poisoned = true;
                    return Err(error.into());
                }
            }
            let mut output = match OpenOptions::new().write(true).create_new(true).open(&destination) {
                Ok(file) => file,
                Err(error) => {
                    self.poisoned = true;
                    return Err(error.into());
                }
            };

            let copied = copy_and_verify(file_handle, &mut output, entry.length, &entry.sha256);
            if let Err(error) = copied {
                self.poisoned = true;
                let _ = fs::remove_file(&destination);
                return Err(error);
            }
            if let Err(error) = output.flush().and_then(|_| output.sync_all()) {
                self.poisoned = true;
                let _ = fs::remove_file(&destination);
                return Err(error.into());
            }
            self.materialized_files.insert(relative);
        }
        let workspace_usage = match scan_workspace_usage(&self.workspace) {
            Ok(value) => value,
            Err(error) => {
                self.poisoned = true;
                return Err(error);
            }
        };
        if self.materialized_files.len() != verified.files().len()
            || workspace_usage > MAX_WORKER_WORKSPACE_BYTES
        {
            self.poisoned = true;
            return Err(SupervisorError::IntegrityFailure(
                "materialized workspace does not match the verified manifest or resource ceiling",
            ));
        }
        Ok(())
    }

    /// Execute one manifest-listed executable with no inherited handles,
    /// no ambient environment, no AppContainer capabilities (therefore no
    /// network entitlement), one-process Job Object and fixed resource caps.
    /// This API is intentionally not exposed through supervisor IPC yet.
    pub fn run(&mut self, executable_relative_path: &str, arguments: &[String]) -> Result<WorkerResult> {
        if self.poisoned || self.launched || self.materialized_files.is_empty() {
            return Err(SupervisorError::SequenceViolation);
        }
        let executable_relative_path = validate_relative_path(executable_relative_path)?;
        if !self.materialized_files.contains(&executable_relative_path) {
            return Err(SupervisorError::UnsafePath);
        }
        if arguments.len() > MAX_WORKER_ARGUMENTS
            || arguments.iter().any(|value| {
                value.contains('\0') || value.encode_utf16().count() > MAX_WORKER_ARGUMENT_UNITS
            })
        {
            return Err(SupervisorError::InvalidInput(
                "worker argument count or length exceeds the fixed limit",
            ));
        }
        self.launched = true;

        let executable = canonical_file_under(&self.workspace, &executable_relative_path)?;
        let executable_handle = open_readonly_source_file(
            &executable,
            MAX_WORKER_EXECUTABLE_BYTES,
        )?;
        let executable_wide: Vec<u16> = executable.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let working_directory: Vec<u16> = self.workspace.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut command_line = build_command_line(&executable, arguments)?;
        let mut environment = minimal_environment_block()?;

        let job = unsafe { CreateJobObjectW(null(), null()) };
        if job.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let job_handle = OwnedHandle(job);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_JOB_TIME
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_JOB_MEMORY;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        limits.BasicLimitInformation.PerJobUserTimeLimit = MAX_WORKER_CPU_100NS;
        limits.ProcessMemoryLimit = MAX_WORKER_MEMORY_BYTES;
        limits.JobMemoryLimit = MAX_WORKER_MEMORY_BYTES;
        let limits_set = unsafe {
            SetInformationJobObject(
                job_handle.0,
                JobObjectExtendedLimitInformation,
                &mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION as *mut c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if limits_set == 0 {
            return Err(std::io::Error::last_os_error().into());
        }

        let mut attributes = AttributeList::new(2)?;
        let capabilities = SECURITY_CAPABILITIES {
            AppContainerSid: self.package_sid,
            Capabilities: null_mut(),
            CapabilityCount: 0,
            Reserved: 0,
        };
        let attribute_set = unsafe {
            UpdateProcThreadAttribute(
                attributes.pointer,
                0,
                PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
                &capabilities as *const SECURITY_CAPABILITIES as *const c_void,
                std::mem::size_of::<SECURITY_CAPABILITIES>(),
                null_mut(),
                null(),
            )
        };
        if attribute_set == 0 {
            return Err(std::io::Error::last_os_error().into());
        }

        let (output_read, output_write, null_input) = create_worker_stdio()?;
        let inherited_handles = [output_write.0, null_input.0];
        let handles_set = unsafe {
            UpdateProcThreadAttribute(
                attributes.pointer,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                inherited_handles.as_ptr() as *const c_void,
                std::mem::size_of_val(&inherited_handles),
                null_mut(),
                null(),
            )
        };
        if handles_set == 0 {
            return Err(std::io::Error::last_os_error().into());
        }

        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo = STARTUPINFOW::default();
        startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags |= STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = null_input.0;
        startup.StartupInfo.hStdOutput = output_write.0;
        startup.StartupInfo.hStdError = output_write.0;
        startup.lpAttributeList = attributes.pointer;
        let mut process = PROCESS_INFORMATION::default();
        let flags = CREATE_SUSPENDED
            | CREATE_UNICODE_ENVIRONMENT
            | EXTENDED_STARTUPINFO_PRESENT
            | CREATE_NO_WINDOW;
        let created = unsafe {
            CreateProcessW(
                executable_wide.as_ptr(),
                command_line.as_mut_ptr(),
                null(),
                null(),
                1,
                flags,
                environment.as_mut_ptr() as *const c_void,
                working_directory.as_ptr(),
                &startup.StartupInfo,
                &mut process,
            )
        };
        if created == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let process_handle = OwnedHandle(process.hProcess);
        let thread_handle = OwnedHandle(process.hThread);
        drop(output_write);
        drop(null_input);

        let assigned = unsafe { AssignProcessToJobObject(job_handle.0, process_handle.0) };
        if assigned == 0 {
            let error = std::io::Error::last_os_error();
            unsafe { TerminateProcess(process_handle.0, 1) };
            let _ = unsafe { WaitForSingleObject(process_handle.0, 5_000) };
            return Err(error.into());
        }
        let resumed = unsafe { ResumeThread(thread_handle.0) };
        if resumed == u32::MAX {
            let error = std::io::Error::last_os_error();
            unsafe { TerminateJobObject(job_handle.0, 1) };
            let _ = unsafe { WaitForSingleObject(process_handle.0, 5_000) };
            return Err(error.into());
        }

        let output_overflow = Arc::new(AtomicBool::new(false));
        let reader_overflow = Arc::clone(&output_overflow);
        let raw_output_read = output_read.0;
        std::mem::forget(output_read);
        // Wrap before spawning: a raw HANDLE cannot be captured across threads.
        let output_pipe = SendHandle(raw_output_read);
        let output_reader = thread::spawn(move || read_worker_output(output_pipe, reader_overflow));

        let started = Instant::now();
        loop {
            let workspace_usage = match scan_workspace_usage(&self.workspace) {
                Ok(value) => value,
                Err(error) => {
                    unsafe { TerminateJobObject(job_handle.0, 1) };
                    let _ = unsafe { WaitForSingleObject(process_handle.0, 5_000) };
                    let _ = output_reader.join();
                    return Err(error);
                }
            };
            if workspace_usage > MAX_WORKER_WORKSPACE_BYTES {
                unsafe { TerminateJobObject(job_handle.0, 1) };
                let _ = unsafe { WaitForSingleObject(process_handle.0, 5_000) };
                let _ = output_reader.join();
                return Err(SupervisorError::ProfileUnavailable(
                    "AppContainer worker exceeded its workspace storage ceiling",
                ));
            }
            if output_overflow.load(Ordering::Acquire) {
                unsafe { TerminateJobObject(job_handle.0, 1) };
                let _ = unsafe { WaitForSingleObject(process_handle.0, 5_000) };
                let _ = output_reader.join();
                return Err(SupervisorError::FrameTooLarge);
            }
            let waited = unsafe { WaitForSingleObject(process_handle.0, 25) };
            if waited == WAIT_OBJECT_0 {
                break;
            }
            if waited != WAIT_TIMEOUT {
                let error = std::io::Error::last_os_error();
                unsafe { TerminateJobObject(job_handle.0, 1) };
                let _ = unsafe { WaitForSingleObject(process_handle.0, 5_000) };
                let _ = output_reader.join();
                return Err(error.into());
            }
            if started.elapsed() >= Duration::from_millis(MAX_WORKER_WALL_MS as u64) {
                unsafe { TerminateJobObject(job_handle.0, WORKER_EXIT_TIMEOUT) };
                let _ = unsafe { WaitForSingleObject(process_handle.0, 5_000) };
                let _ = output_reader.join();
                return Err(SupervisorError::ProfileUnavailable(
                    "AppContainer worker exceeded its wall-clock deadline and was terminated",
                ));
            }
        }
        let output = match output_reader.join() {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                return Err(SupervisorError::ProfileUnavailable(
                    "worker output collector terminated unexpectedly",
                ));
            }
        };
        if output_overflow.load(Ordering::Acquire) {
            return Err(SupervisorError::FrameTooLarge);
        }
        let mut exit_code = 0_u32;
        let exit_read = unsafe { GetExitCodeProcess(process_handle.0, &mut exit_code) };
        if exit_read == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        drop(executable_handle);
        drop(thread_handle);
        drop(process_handle);
        drop(job_handle);
        environment.clear();
        Ok(WorkerResult { exit_code, output })
    }
}

impl Drop for AppContainerWorkspace {
    fn drop(&mut self) {
        self.workspace_handle.take();
        let _ = fs::remove_dir_all(&self.workspace);
        unsafe {
            let _ = DeleteAppContainerProfile(self.profile_name.as_ptr());
            let _ = FreeSid(self.package_sid);
        }
    }
}

fn create_worker_stdio() -> Result<(OwnedHandle, OwnedHandle, OwnedHandle)> {
    let mut security = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let mut read_pipe: HANDLE = null_mut();
    let mut write_pipe: HANDLE = null_mut();
    let created = unsafe {
        CreatePipe(&mut read_pipe, &mut write_pipe, &mut security, 0)
    };
    if created == 0 || read_pipe.is_null() || write_pipe.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let read_handle = OwnedHandle(read_pipe);
    let write_handle = OwnedHandle(write_pipe);
    let read_noninheritable = unsafe {
        SetHandleInformation(read_handle.0, HANDLE_FLAG_INHERIT, 0)
    };
    if read_noninheritable == 0 {
        return Err(std::io::Error::last_os_error().into());
    }

    let nul_path: Vec<u16> = "NUL".encode_utf16().chain(std::iter::once(0)).collect();
    let nul = unsafe {
        CreateFileW(
            nul_path.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &mut security,
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if nul == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok((read_handle, write_handle, OwnedHandle(nul)))
}

fn read_worker_output(pipe: SendHandle, overflow: Arc<AtomicBool>) -> Result<Vec<u8>> {
    let mut output = Vec::with_capacity(64 * 1024);
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        let mut read = 0_u32;
        let result = unsafe {
            ReadFile(
                pipe.0,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut read,
                null_mut(),
            )
        };
        if result == 0 {
            let error = unsafe { GetLastError() };
            if error == ERROR_BROKEN_PIPE {
                break;
            }
            return Err(std::io::Error::from_raw_os_error(error as i32).into());
        }
        if read == 0 {
            break;
        }
        if output.len().saturating_add(read as usize) > MAX_WORKER_OUTPUT_BYTES {
            overflow.store(true, Ordering::Release);
        } else if !overflow.load(Ordering::Acquire) {
            output.extend_from_slice(&buffer[..read as usize]);
        }
    }
    Ok(output)
}

fn scan_workspace_usage(root: &Path) -> Result<u64> {
    let mut pending = vec![root.to_path_buf()];
    let mut total = 0_u64;
    let mut files = 0_usize;
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(SupervisorError::UnsafePath);
            }
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                files = files.saturating_add(1);
                if files > MAX_WORKER_WORKSPACE_FILES {
                    return Err(SupervisorError::ProfileUnavailable(
                        "AppContainer worker exceeded the workspace file-count ceiling",
                    ));
                }
                total = total
                    .checked_add(metadata.len())
                    .ok_or(SupervisorError::IntegrityFailure("worker workspace size overflow"))?;
                if total > MAX_WORKER_WORKSPACE_BYTES {
                    return Ok(total);
                }
            } else {
                return Err(SupervisorError::UnsafePath);
            }
        }
    }
    Ok(total)
}

fn open_directory_handle(path: &Path, access: u32) -> Result<OwnedHandle> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let guard = OwnedHandle(handle);
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let read = unsafe { GetFileInformationByHandle(guard.0, &mut information) };
    if read == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
        || information.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(SupervisorError::UnsafePath);
    }
    Ok(guard)
}

fn open_readonly_source_file(path: &Path, max_bytes: u64) -> Result<OwnedHandle> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ,
            null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let guard = OwnedHandle(handle);
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let read = unsafe { GetFileInformationByHandle(guard.0, &mut information) };
    if read == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || information.nNumberOfLinks != 1
        || information.nFileSizeHigh != 0
        || information.nFileSizeLow as u64 > max_bytes
    {
        return Err(SupervisorError::UnsafePath);
    }
    Ok(guard)
}

fn copy_and_verify(
    mut source: File,
    destination: &mut File,
    expected_length: u64,
    expected_sha256: &str,
) -> Result<()> {
    let mut digest = Sha256::new();
    let mut copied = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = source.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        copied = copied
            .checked_add(read as u64)
            .ok_or(SupervisorError::IntegrityFailure("materialized file length overflow"))?;
        if copied > expected_length || copied > MAX_RECOVERY_BYTES {
            return Err(SupervisorError::IntegrityFailure(
                "source file grew beyond its verified manifest length",
            ));
        }
        digest.update(&buffer[..read]);
        destination.write_all(&buffer[..read])?;
    }
    let actual_digest = encode_hex(&digest.finalize());
    if copied != expected_length || !constant_time_ascii_eq(&actual_digest, expected_sha256) {
        return Err(SupervisorError::IntegrityFailure(
            "source file changed or no longer matches the protected recovery manifest",
        ));
    }
    Ok(())
}

fn apply_workspace_dacl(handle: HANDLE, service_sid: &str, package_sid: PSID) -> Result<()> {
    let package_name = sid_to_string(package_sid)?;
    let sddl = format!(
        "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{service_sid})(A;OICI;0x{WORKSPACE_PACKAGE_ACCESS:08X};;;{package_name})(A;;RC;;;OW)"
    );
    let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    };
    if converted == 0 || descriptor.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let descriptor_guard = LocalAllocation(descriptor);
    let mut present = 0;
    let mut dacl: *mut ACL = null_mut();
    let mut defaulted = 0;
    let got_dacl = unsafe {
        GetSecurityDescriptorDacl(descriptor_guard.0, &mut present, &mut dacl, &mut defaulted)
    };
    if got_dacl == 0 || present == 0 || dacl.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "worker workspace DACL could not be constructed",
        ));
    }
    let set = unsafe {
        SetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            dacl,
            null_mut(),
        )
    };
    if set != 0 {
        return Err(std::io::Error::from_raw_os_error(set as i32).into());
    }
    if read_handle_dacl_sddl(handle)? != sddl {
        return Err(SupervisorError::IntegrityFailure(
            "worker workspace DACL did not persist exactly as requested",
        ));
    }
    Ok(())
}

fn read_handle_dacl_sddl(handle: HANDLE) -> Result<String> {
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    let result = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        )
    };
    if result != 0 {
        return Err(std::io::Error::from_raw_os_error(result as i32).into());
    }
    if descriptor.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a null worker security descriptor",
        ));
    }
    let descriptor_guard = LocalAllocation(descriptor);
    let mut present = 0;
    let mut dacl: *mut ACL = null_mut();
    let mut defaulted = 0;
    let got_dacl = unsafe {
        GetSecurityDescriptorDacl(descriptor_guard.0, &mut present, &mut dacl, &mut defaulted)
    };
    if got_dacl == 0 || present == 0 || dacl.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "worker storage has no explicit DACL",
        ));
    }
    let mut text_pointer: *mut u16 = null_mut();
    let mut length = 0_u32;
    let converted = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor_guard.0,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut text_pointer,
            &mut length,
        )
    };
    if converted == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if text_pointer.is_null() || length == 0 || length > 4_096 {
        if !text_pointer.is_null() {
            unsafe { LocalFree(text_pointer as _) };
        }
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned an invalid worker DACL representation",
        ));
    }
    let text_guard = LocalAllocation(text_pointer as PSECURITY_DESCRIPTOR);
    let units = unsafe { std::slice::from_raw_parts(text_pointer, length as usize) };
    let actual_length = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
    let value = String::from_utf16(&units[..actual_length])
        .map_err(|_| SupervisorError::IntegrityFailure("worker DACL is not valid UTF-16"))?;
    drop(text_guard);
    Ok(value)
}

fn sid_to_string(sid: PSID) -> Result<String> {
    let mut pointer: *mut u16 = null_mut();
    let converted = unsafe { ConvertSidToStringSidW(sid, &mut pointer) };
    if converted == 0 || pointer.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut length = 0_usize;
    unsafe {
        while *pointer.add(length) != 0 && length < 256 {
            length += 1;
        }
    }
    if length == 0 || length >= 256 {
        unsafe { LocalFree(pointer as _) };
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned an invalid AppContainer SID string",
        ));
    }
    let result = unsafe { String::from_utf16(std::slice::from_raw_parts(pointer, length)) }
        .map_err(|_| SupervisorError::IntegrityFailure("AppContainer SID is not valid UTF-16"));
    unsafe { LocalFree(pointer as _) };
    result
}

fn worker_parent_sddl(service_sid: &str, client_sid: &str) -> String {
    format!(
        "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x{WORKER_PARENT_SERVICE_ACCESS:08X};;;{service_sid})(A;;0x{WORKER_ROOT_APP_TRAVERSE:08X};;;{ALL_APPLICATION_PACKAGES_SID})(A;;0x{WORKER_ROOT_APP_TRAVERSE:08X};;;{client_sid})"
    )
}

fn worker_root_sddl(service_sid: &str) -> String {
    format!(
        "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x{WORKER_ROOT_SERVICE_ACCESS:08X};;;{service_sid})(A;;0x{WORKER_ROOT_APP_TRAVERSE:08X};;;{ALL_APPLICATION_PACKAGES_SID})"
    )
}

fn build_command_line(executable: &Path, arguments: &[String]) -> Result<Vec<u16>> {
    let mut command = quote_windows_argument(&executable.to_string_lossy());
    for argument in arguments {
        command.push(' ');
        command.push_str(&quote_windows_argument(argument));
    }
    let mut encoded: Vec<u16> = command.encode_utf16().collect();
    if encoded.len() > MAX_WORKER_COMMAND_UNITS {
        return Err(SupervisorError::InvalidInput("worker command line exceeds the fixed limit"));
    }
    encoded.push(0);
    Ok(encoded)
}

fn quote_windows_argument(argument: &str) -> String {
    let mut result = String::from("\"");
    let mut backslashes = 0_usize;
    for character in argument.chars() {
        if character == '\\' {
            backslashes += 1;
        } else if character == '"' {
            result.push_str(&"\\".repeat(backslashes * 2 + 1));
            result.push('"');
            backslashes = 0;
        } else {
            result.push_str(&"\\".repeat(backslashes));
            result.push(character);
            backslashes = 0;
        }
    }
    result.push_str(&"\\".repeat(backslashes * 2));
    result.push('"');
    result
}

fn minimal_environment_block() -> Result<Vec<u16>> {
    let system_root = std::env::var_os("SystemRoot")
        .ok_or(SupervisorError::ProfileUnavailable(
            "service SystemRoot is unavailable; ambient environment inheritance is denied",
        ))?;
    let system_root = system_root.to_string_lossy();
    let mut block: Vec<u16> = format!("SystemRoot={system_root}").encode_utf16().collect();
    block.push(0);
    block.extend(format!("WINDIR={system_root}").encode_utf16());
    block.push(0);
    block.push(0);
    Ok(block)
}

fn constant_time_ascii_eq(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (a, b) in left.bytes().zip(right.bytes()) {
        difference |= a.to_ascii_lowercase() ^ b.to_ascii_lowercase();
    }
    difference == 0
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_quoting_preserves_windows_argument_boundaries() {
        assert_eq!(quote_windows_argument("plain"), "\"plain\"");
        assert_eq!(quote_windows_argument("two words"), "\"two words\"");
        assert_eq!(quote_windows_argument("ends\\"), "\"ends\\\\\"");
        assert_eq!(quote_windows_argument("a\\\"b"), "\"a\\\\\\\"b\"");
    }

    #[test]
    fn worker_root_policy_grants_traverse_but_not_create_to_appcontainers() {
        let sid = "S-1-5-80-123456789-123456789-123456789-123456789-123456789";
        let sddl = worker_root_sddl(sid);
        assert!(sddl.contains("(A;;0x00100020;;;S-1-15-2-1)"));
        assert!(!sddl.contains("(A;;0x00100024;;;S-1-15-2-1)"));
        assert_eq!(WORKSPACE_PACKAGE_ACCESS & 0x0000_0010, 0); // no WRITE_EA
        assert_eq!(WORKSPACE_PACKAGE_ACCESS & 0x0000_0100, 0); // no WRITE_ATTRIBUTES/reparse changes
        assert_eq!(WORKSPACE_PACKAGE_ACCESS & 0x0004_0000, 0); // no WRITE_DAC
        assert_eq!(WORKSPACE_PACKAGE_ACCESS & 0x0008_0000, 0); // no WRITE_OWNER
    }
}
