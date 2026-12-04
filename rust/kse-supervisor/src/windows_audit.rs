//! Windows protected-file opener for the supervisor audit journal.
//!
//! The helper validates the audit directory's exact protected DACL and secures
//! the journal file itself. The directory's ancestors must still be provisioned
//! by the trusted installer with ACLs that exclude untrusted users. This module
//! does not create the directory or install a Windows service.

use crate::{
    audit::AuditJournal,
    deployment::{DeploymentJournal, ACTIVE_VERSION_POINTER_FILE_BYTES},
    path_policy::{canonical_directory, valid_sha256},
    Result, SupervisorError,
};
use std::{
    fs::File,
    io::Read,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, RawHandle},
    },
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, LocalFree, HANDLE, INVALID_HANDLE_VALUE,
    },
    Security::{
        CheckTokenMembership, GetSecurityDescriptorDacl, ACL, PSID, PSECURITY_DESCRIPTOR,
        TOKEN_QUERY, DACL_SECURITY_INFORMATION,
    },
    Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertStringSidToSidW,
        GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
    Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_WRITE_THROUGH,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, READ_CONTROL,
    },
};

/// Fixed filename: callers cannot select an arbitrary path or alternate stream.
pub const PROTECTED_AUDIT_FILENAME: &str = "supervisor-audit.ksej";

/// Fixed installer-provisioned digest file for recovery-manifest trust.
pub const PROTECTED_RECOVERY_TRUST_ANCHOR_FILENAME: &str = "recovery-manifest.sha256";
/// Owner-pinned Ed25519 public keys and release-channel policy.
pub const PROTECTED_RECOVERY_TRUST_POLICY_FILENAME: &str = "recovery-trust-policy.json";

/// Fixed deployment journal and active-version pointer; neither is user-selected.
pub const PROTECTED_DEPLOYMENT_JOURNAL_FILENAME: &str = "deployment-journal.ksej";
pub const PROTECTED_ACTIVE_VERSION_FILENAME: &str = "active-version.txt";

/// Explicit service access: data + EA/attributes, READ_CONTROL and SYNCHRONIZE.
/// DACL mutation, delete and ownership changes are deliberately excluded.
pub const PROTECTED_AUDIT_SERVICE_ACCESS: u32 = 0x0012_019B;

/// Open the installer-preprovisioned audit journal under a protected root.
///
/// The root's final component and exact protected DACL are validated through an
/// opened directory handle before the journal is touched. The service SID must
/// come from the trusted installer, not model output or repository content.
/// The service cannot create a missing journal because its directory ACL omits
/// FILE_ADD_FILE; absence therefore fails closed.
///
/// The returned file is held with FILE_SHARE_READ only, preventing a second
/// writer and denying delete/rename while this handle remains open. For an
/// existing file, the DACL is replaced through that same opened handle.
pub fn open_protected_audit_journal(
    protected_directory: &Path,
    service_sid: &str,
) -> Result<AuditJournal> {
    validate_service_sid(service_sid)?;
    ensure_service_sid_is_enabled(service_sid)?;
    // Keep the directory handle open without FILE_SHARE_DELETE until the
    // fixed journal file has been opened and secured, closing the check/open race.
    let (root, _root_guard) =
        validate_protected_audit_directory(protected_directory, service_sid)?;
    let path = root.join(PROTECTED_AUDIT_FILENAME);
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();

    let handle = unsafe {
        CreateFileW(
            wide_path.as_ptr(),
            PROTECTED_AUDIT_SERVICE_ACCESS,
            FILE_SHARE_READ,
            null_mut(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_WRITE_THROUGH,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let handle_guard = OwnedFileHandle(handle);

    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let info_read = unsafe { GetFileInformationByHandle(handle_guard.0, &mut information) };
    if info_read == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || information.nNumberOfLinks != 1
    {
        return Err(SupervisorError::UnsafePath);
    }

    // The installer provisions this fixed file's DACL. The service account
    // deliberately lacks WRITE_DAC, so mismatched ACLs fail closed rather than
    // being silently repaired at runtime.
    if read_handle_dacl_sddl(handle_guard.0)? != protected_audit_sddl(service_sid) {
        return Err(SupervisorError::IntegrityFailure(
            "audit journal DACL does not match the protected service policy",
        ));
    }

    let raw_handle = handle_guard.release();
    // SAFETY: CreateFileW returned a valid synchronous file handle; ownership is
    // transferred exactly once to std::fs::File.
    let file = unsafe { File::from_raw_handle(raw_handle as RawHandle) };
    AuditJournal::from_file(file)
}

/// Load the installer-provisioned recovery-manifest digest from a fixed,
/// read-only file under the same protected directory policy used by the audit
/// journal. The helper never creates or repairs the trust-anchor file.
pub fn read_protected_recovery_trust_anchor(
    protected_directory: &Path,
    service_sid: &str,
) -> Result<String> {
    validate_service_sid(service_sid)?;
    ensure_service_sid_is_enabled(service_sid)?;
    let (root, _root_guard) =
        validate_protected_audit_directory(protected_directory, service_sid)?;
    let path = root.join(PROTECTED_RECOVERY_TRUST_ANCHOR_FILENAME);
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();

    let handle = unsafe {
        CreateFileW(
            wide_path.as_ptr(),
            PROTECTED_TRUST_ANCHOR_FILE_ACCESS,
            FILE_SHARE_READ,
            null_mut(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let handle_guard = OwnedFileHandle(handle);
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let info_read = unsafe { GetFileInformationByHandle(handle_guard.0, &mut information) };
    if info_read == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.dwFileAttributes
        & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || information.nNumberOfLinks != 1
        || information.nFileSizeHigh != 0
        || information.nFileSizeLow != 64
    {
        return Err(SupervisorError::UnsafePath);
    }

    let actual_sddl = read_handle_dacl_sddl(handle_guard.0)?;
    if actual_sddl != protected_recovery_trust_anchor_sddl(service_sid) {
        return Err(SupervisorError::IntegrityFailure(
            "recovery trust-anchor file DACL does not match the read-only service policy",
        ));
    }

    let raw_handle = handle_guard.release();
    // SAFETY: CreateFileW returned a valid synchronous file handle; ownership is
    // transferred exactly once to std::fs::File.
    let mut file = unsafe { File::from_raw_handle(raw_handle as RawHandle) };
    let mut digest_bytes = [0_u8; 64];
    file.read_exact(&mut digest_bytes)?;
    let mut trailing = [0_u8; 1];
    if file.read(&mut trailing)? != 0 {
        return Err(SupervisorError::IntegrityFailure(
            "recovery trust-anchor file contains trailing data",
        ));
    }
    let digest = std::str::from_utf8(&digest_bytes)
        .map_err(|_| SupervisorError::IntegrityFailure("recovery trust anchor is not ASCII hex"))?
        .to_owned();
    if !valid_sha256(&digest) {
        return Err(SupervisorError::IntegrityFailure(
            "recovery trust anchor is not a SHA-256 digest",
        ));
    }
    Ok(digest)
}


/// Load the bounded owner-pinned release signing policy from the fixed,
/// read-only protected audit directory. The SHA-256 trust anchor is checked by
/// the recovery verifier before any policy field is trusted.
pub fn read_protected_recovery_trust_policy(
    protected_directory: &Path,
    service_sid: &str,
) -> Result<Vec<u8>> {
    validate_service_sid(service_sid)?;
    ensure_service_sid_is_enabled(service_sid)?;
    let (root, _root_guard) =
        validate_protected_audit_directory(protected_directory, service_sid)?;
    let path = root.join(PROTECTED_RECOVERY_TRUST_POLICY_FILENAME);
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();

    let handle = unsafe {
        CreateFileW(
            wide_path.as_ptr(),
            PROTECTED_TRUST_ANCHOR_FILE_ACCESS,
            FILE_SHARE_READ,
            null_mut(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let handle_guard = OwnedFileHandle(handle);
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let info_read = unsafe { GetFileInformationByHandle(handle_guard.0, &mut information) };
    if info_read == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.dwFileAttributes
        & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || information.nNumberOfLinks != 1
        || information.nFileSizeHigh != 0
        || information.nFileSizeLow == 0
        || information.nFileSizeLow > crate::recovery::MAX_TRUST_POLICY_BYTES as u32
    {
        return Err(SupervisorError::UnsafePath);
    }

    if read_handle_dacl_sddl(handle_guard.0)? != protected_recovery_trust_anchor_sddl(service_sid) {
        return Err(SupervisorError::IntegrityFailure(
            "recovery trust-policy file DACL does not match the read-only service policy",
        ));
    }

    let raw_handle = handle_guard.release();
    // SAFETY: CreateFileW returned a valid synchronous file handle; ownership is
    // transferred exactly once to std::fs::File.
    let mut file = unsafe { File::from_raw_handle(raw_handle as RawHandle) };
    let mut bytes = Vec::with_capacity(information.nFileSizeLow as usize);
    file.take(crate::recovery::MAX_TRUST_POLICY_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > crate::recovery::MAX_TRUST_POLICY_BYTES {
        return Err(SupervisorError::IntegrityFailure(
            "recovery trust-policy file exceeds its configured size ceiling",
        ));
    }
    Ok(bytes)
}

/// The service can traverse/list the audit directory and read attributes, but
/// cannot create, remove, rename or change its DACL. The installer pre-creates
/// the fixed journal file; a missing journal therefore fails closed.
const PROTECTED_AUDIT_DIRECTORY_SERVICE_ACCESS: u32 = 0x0012_00A1;

/// Open the configured directory without following its final reparse point and
/// require the exact non-inheriting installer DACL before opening any journal.
pub(crate) fn validate_protected_audit_directory(
    directory: &Path,
    service_sid: &str,
) -> Result<(std::path::PathBuf, OwnedFileHandle)> {
    let root = canonical_directory(directory)?;
    let wide_path: Vec<u16> = root.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide_path.as_ptr(),
            READ_CONTROL | FILE_READ_ATTRIBUTES,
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
    let handle_guard = OwnedFileHandle(handle);

    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let info_read = unsafe { GetFileInformationByHandle(handle_guard.0, &mut information) };
    if info_read == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
        || information.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(SupervisorError::UnsafePath);
    }

    let actual_sddl = read_handle_dacl_sddl(handle_guard.0)?;

    if actual_sddl != protected_audit_directory_sddl(service_sid) {
        return Err(SupervisorError::IntegrityFailure(
            "audit directory DACL does not match the required protected service policy",
        ));
    }

    Ok((root, handle_guard))
}

fn read_handle_dacl_sddl(handle: HANDLE) -> Result<String> {
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    let security_result = unsafe {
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
    if security_result != 0 {
        return Err(std::io::Error::from_raw_os_error(security_result as i32).into());
    }
    if descriptor.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a null protected-storage security descriptor",
        ));
    }
    let descriptor_guard = LocalAllocation(descriptor);

    let mut dacl_present = 0;
    let mut dacl: *mut ACL = null_mut();
    let mut dacl_defaulted = 0;
    let got_dacl = unsafe {
        GetSecurityDescriptorDacl(
            descriptor_guard.0,
            &mut dacl_present,
            &mut dacl,
            &mut dacl_defaulted,
        )
    };
    if got_dacl == 0 || dacl_present == 0 || dacl.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "protected storage has no explicit DACL",
        ));
    }

    let mut sddl_pointer: *mut u16 = null_mut();
    let mut sddl_length = 0_u32;
    let converted = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor_guard.0,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut sddl_pointer,
            &mut sddl_length,
        )
    };
    if converted == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if sddl_pointer.is_null() || sddl_length == 0 || sddl_length > 4_096 {
        if !sddl_pointer.is_null() {
            unsafe { LocalFree(sddl_pointer as _) };
        }
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned an invalid protected-storage DACL representation",
        ));
    }
    let sddl_guard = LocalAllocation(sddl_pointer as PSECURITY_DESCRIPTOR);
    let sddl_units = unsafe { std::slice::from_raw_parts(sddl_pointer, sddl_length as usize) };
    let mut actual_length = 0_usize;
    while actual_length < sddl_units.len() && sddl_units[actual_length] != 0 {
        actual_length += 1;
    }
    let actual_sddl = String::from_utf16(&sddl_units[..actual_length])
        .map_err(|_| SupervisorError::IntegrityFailure("protected-storage DACL is not valid UTF-16"))?;
    drop(sddl_guard);
    Ok(actual_sddl)
}

const PROTECTED_TRUST_ANCHOR_FILE_ACCESS: u32 = 0x0012_0089;

fn protected_recovery_trust_anchor_sddl(service_sid: &str) -> String {
    format!(
        "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x{PROTECTED_TRUST_ANCHOR_FILE_ACCESS:08X};;;{service_sid})(A;;GA;;;SY)"
    )
}

/// Holds the durable deployment journal and its fixed pointer path while
/// keeping the validated protected root handle open.
pub struct ProtectedDeploymentState {
    pub journal: DeploymentJournal,
    pub active_pointer_path: PathBuf,
    _root_guard: OwnedFileHandle,
}

/// Open and validate the installer-provisioned deployment journal and active
/// pointer beneath the same protected root used by the audit journal.
pub fn open_protected_deployment_state(
    protected_directory: &Path,
    service_sid: &str,
) -> Result<ProtectedDeploymentState> {
    validate_service_sid(service_sid)?;
    ensure_service_sid_is_enabled(service_sid)?;
    let (root, root_guard) =
        validate_protected_audit_directory(protected_directory, service_sid)?;

    let journal_path = root.join(PROTECTED_DEPLOYMENT_JOURNAL_FILENAME);
    let journal_file = open_protected_deployment_file(&journal_path, service_sid, 16_777_216)?;
    let journal = DeploymentJournal::from_file(journal_file)?;

    let active_pointer_path = root.join(PROTECTED_ACTIVE_VERSION_FILENAME);
    let active_pointer_file = open_protected_deployment_file(
        &active_pointer_path,
        service_sid,
        ACTIVE_VERSION_POINTER_FILE_BYTES,
    )?;
    drop(active_pointer_file);

    Ok(ProtectedDeploymentState {
        journal,
        active_pointer_path,
        _root_guard: root_guard,
    })
}

const PROTECTED_DEPLOYMENT_FILE_ACCESS: u32 = 0x0012_0083;

fn protected_deployment_file_sddl(service_sid: &str) -> String {
    format!(
        "D:P(A;;RC;;;OW)(A;;0x{PROTECTED_DEPLOYMENT_FILE_ACCESS:08X};;;{service_sid})(A;;GA;;;SY)"
    )
}

fn open_protected_deployment_file(
    path: &Path,
    service_sid: &str,
    max_bytes: u64,
) -> Result<File> {
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide_path.as_ptr(),
            PROTECTED_DEPLOYMENT_FILE_ACCESS,
            FILE_SHARE_READ,
            null_mut(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_WRITE_THROUGH,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error().into());
    }
    let handle_guard = OwnedFileHandle(handle);
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let read = unsafe { GetFileInformationByHandle(handle_guard.0, &mut information) };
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

    if read_handle_dacl_sddl(handle_guard.0)? != protected_deployment_file_sddl(service_sid) {
        return Err(SupervisorError::IntegrityFailure(
            "deployment state file DACL does not match the protected service policy",
        ));
    }

    let raw_handle = handle_guard.release();
    // SAFETY: CreateFileW returned a valid synchronous file handle; ownership is
    // transferred exactly once to std::fs::File.
    Ok(unsafe { File::from_raw_handle(raw_handle as RawHandle) })
}

fn protected_audit_directory_sddl(service_sid: &str) -> String {
    format!(
        "D:P(A;;RC;;;OW)(A;;0x{PROTECTED_AUDIT_DIRECTORY_SERVICE_ACCESS:08X};;;{service_sid})(A;;GA;;;SY)"
    )
}

fn protected_audit_sddl(service_sid: &str) -> String {
    // OW limits the object's owner to READ_CONTROL, removing its implicit
    // WRITE_DAC. The service SID gets WRITE_DAC only through its explicit ACE.
    format!("D:P(A;;RC;;;OW)(A;;0x0012019B;;;{service_sid})(A;;GA;;;SY)")
}

pub(crate) fn validate_service_sid(value: &str) -> Result<()> {
    let parts: Vec<&str> = value.split('-').collect();
    if parts.len() != 9
        || parts[0] != "S"
        || parts[1] != "1"
        || parts[2] != "5"
        || parts[3] != "80"
        || parts[4..].iter().any(|part| {
            part.is_empty() || part.len() > 10 || part.parse::<u32>().is_err()
        })
    {
        return Err(SupervisorError::InvalidInput(
            "service SID must use the S-1-5-80 service SID format",
        ));
    }
    Ok(())
}

pub(crate) fn ensure_service_sid_is_enabled(service_sid: &str) -> Result<()> {
    validate_service_sid(service_sid)?;
    let wide_sid: Vec<u16> = service_sid.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sid: PSID = null_mut();
    let converted = unsafe { ConvertStringSidToSidW(wide_sid.as_ptr(), &mut sid) };
    if converted == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if sid.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a null service SID",
        ));
    }
    let sid_guard = LocalAllocation(sid as PSECURITY_DESCRIPTOR);

    let mut token: HANDLE = null_mut();
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if opened == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let token_guard = OwnedFileHandle(token);

    let mut is_member = 0;
    let checked = unsafe { CheckTokenMembership(token_guard.0, sid, &mut is_member) };
    if checked == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if is_member == 0 {
        return Err(SupervisorError::AuthenticationFailed);
    }
    drop(token_guard);
    drop(sid_guard);
    Ok(())
}

struct LocalAllocation(PSECURITY_DESCRIPTOR);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = LocalFree(self.0);
            }
        }
    }
}

pub(crate) struct OwnedFileHandle(HANDLE);

impl OwnedFileHandle {
    fn release(self) -> HANDLE {
        let handle = self.0;
        std::mem::forget(self);
        handle
    }
}

impl Drop for OwnedFileHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_audit_dacl_is_explicit_and_non_inheriting() {
        let sddl = protected_audit_sddl("S-1-5-80-123456789-123456789-123456789-123456789-123456789");
        assert_eq!(
            sddl,
            "D:P(A;;0x0012019B;;;S-1-5-80-123456789-123456789-123456789-123456789-123456789)(A;;GA;;;SY)"
        );
        assert!(sddl.starts_with("D:P(A;;RC;;;OW)"));
        assert!(sddl.contains("(A;;0x0012019B;;;S-1-5-80-"));
        assert!(sddl.ends_with("(A;;GA;;;SY)"));
        assert!(!sddl.contains("(A;;GA;;;OW)"));
        assert!(!sddl.contains("WD"));
        assert!(!sddl.contains("AU"));
    }

    #[test]
    fn protected_active_pointer_accepts_the_dual_slot_format_size() {
        assert_eq!(ACTIVE_VERSION_POINTER_FILE_BYTES, 640);
        assert!(ACTIVE_VERSION_POINTER_FILE_BYTES > 512);
    }

    #[test]
    fn deployment_state_files_have_minimal_write_access() {
        let sid = "S-1-5-80-123456789-123456789-123456789-123456789-123456789";
        assert_eq!(
            protected_deployment_file_sddl(sid),
            "D:P(A;;RC;;;OW)(A;;0x00120083;;;S-1-5-80-123456789-123456789-123456789-123456789-123456789)(A;;GA;;;SY)"
        );
        assert_eq!(PROTECTED_DEPLOYMENT_JOURNAL_FILENAME, "deployment-journal.ksej");
        assert_eq!(PROTECTED_ACTIVE_VERSION_FILENAME, "active-version.txt");
        assert!(PROTECTED_DEPLOYMENT_FILE_ACCESS & 0x0000_0001 != 0); // FILE_READ_DATA
        assert!(PROTECTED_DEPLOYMENT_FILE_ACCESS & 0x0000_0002 != 0); // FILE_WRITE_DATA
        assert!(PROTECTED_DEPLOYMENT_FILE_ACCESS & 0x0002_0000 != 0); // READ_CONTROL
        assert_eq!(PROTECTED_DEPLOYMENT_FILE_ACCESS & 0x0004_0000, 0); // no WRITE_DAC
        assert_eq!(PROTECTED_DEPLOYMENT_FILE_ACCESS & 0x0008_0000, 0); // no WRITE_OWNER
        assert_eq!(PROTECTED_DEPLOYMENT_FILE_ACCESS & 0x0001_0000, 0); // no DELETE
    }

    #[test]
    fn protected_audit_directory_dacl_is_minimal_and_non_inheriting() {
        let sid = "S-1-5-80-123456789-123456789-123456789-123456789-123456789";
        assert_eq!(
            protected_audit_directory_sddl(sid),
            "D:P(A;;RC;;;OW)(A;;0x001200A1;;;S-1-5-80-123456789-123456789-123456789-123456789-123456789)(A;;GA;;;SY)"
        );
        assert!(PROTECTED_AUDIT_DIRECTORY_SERVICE_ACCESS & 0x0000_0001 != 0); // FILE_LIST_DIRECTORY
        assert_eq!(PROTECTED_AUDIT_DIRECTORY_SERVICE_ACCESS & 0x0000_0002, 0); // no FILE_ADD_FILE
        assert!(PROTECTED_AUDIT_DIRECTORY_SERVICE_ACCESS & 0x0000_0020 != 0); // FILE_TRAVERSE
        assert_eq!(PROTECTED_AUDIT_DIRECTORY_SERVICE_ACCESS & 0x0004_0000, 0); // no WRITE_DAC
        assert_eq!(PROTECTED_AUDIT_DIRECTORY_SERVICE_ACCESS & 0x0008_0000, 0); // no WRITE_OWNER
        assert_eq!(PROTECTED_AUDIT_DIRECTORY_SERVICE_ACCESS & 0x0001_0000, 0); // no DELETE
    }

    #[test]
    fn recovery_trust_anchor_is_read_only_to_service_and_fixed_name() {
        let sid = "S-1-5-80-123456789-123456789-123456789-123456789-123456789";
        assert_eq!(
            protected_recovery_trust_anchor_sddl(sid),
            "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;S-1-5-80-123456789-123456789-123456789-123456789-123456789)(A;;GA;;;SY)"
        );
        assert_eq!(PROTECTED_RECOVERY_TRUST_ANCHOR_FILENAME, "recovery-manifest.sha256");
        assert!(PROTECTED_TRUST_ANCHOR_FILE_ACCESS & 0x0000_0001 != 0); // FILE_READ_DATA
        assert_eq!(PROTECTED_TRUST_ANCHOR_FILE_ACCESS & 0x0000_0002, 0); // no FILE_WRITE_DATA
        assert_eq!(PROTECTED_TRUST_ANCHOR_FILE_ACCESS & 0x0004_0000, 0); // no WRITE_DAC
        assert_eq!(PROTECTED_TRUST_ANCHOR_FILE_ACCESS & 0x0008_0000, 0); // no WRITE_OWNER
        assert_eq!(PROTECTED_TRUST_ANCHOR_FILE_ACCESS & 0x0001_0000, 0); // no DELETE
    }

    #[test]
    fn service_sid_validation_rejects_sddl_injection() {
        assert!(validate_service_sid("S-1-5-80-123-456-789-101-112").is_ok());
        assert!(validate_service_sid("S-1-5-21-1-2-3-1001").is_err());
        assert!(validate_service_sid("S-1-5-80-123-456)(A;;GA;;;WD").is_err());
        assert!(validate_service_sid("S-1--5").is_err());
        assert!(validate_service_sid("Everyone").is_err());
    }

    #[test]
    fn audit_file_name_is_fixed_and_not_user_supplied() {
        assert_eq!(PROTECTED_AUDIT_FILENAME, "supervisor-audit.ksej");
        let required = 0x0000_0001 | 0x0000_0002 | 0x0002_0000 | 0x0010_0000;
        let forbidden = 0x0000_0004 | 0x0001_0000 | 0x0004_0000 | 0x0008_0000;
        assert_eq!(PROTECTED_AUDIT_SERVICE_ACCESS & required, required);
        assert_eq!(PROTECTED_AUDIT_SERVICE_ACCESS & forbidden, 0);
    }
}
