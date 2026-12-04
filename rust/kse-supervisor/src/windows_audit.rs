//! Windows protected-file opener for the supervisor audit journal.
//!
//! The helper only secures the journal file itself. Its directory and every
//! ancestor must already be provisioned by the trusted installer with ACLs
//! that exclude untrusted users. The helper does not create that directory,
//! verify its ACL, or install a Windows service.

use crate::{
    audit::AuditJournal,
    path_policy::canonical_directory,
    Result, SupervisorError,
};
use std::{
    fs::File,
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, RawHandle},
    },
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, LocalFree, HANDLE, INVALID_HANDLE_VALUE,
    },
    Security::{
        GetSecurityDescriptorDacl, PACL, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
        DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    },
    Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SetSecurityInfo,
        SDDL_REVISION_1, SE_FILE_OBJECT,
    },
    Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_WRITE_THROUGH, FILE_SHARE_READ, OPEN_ALWAYS,
    },
};

/// Fixed filename: callers cannot select an arbitrary path or alternate stream.
pub const PROTECTED_AUDIT_FILENAME: &str = "supervisor-audit.ksej";

/// Explicit service access: data + EA/attributes, READ_CONTROL, WRITE_DAC,
/// and SYNCHRONIZE. No delete, WRITE_OWNER, or parent-directory access.
pub const PROTECTED_AUDIT_SERVICE_ACCESS: u32 = 0x0016_019B;

const SECURITY_DESCRIPTOR_DACL_FLAGS: u32 =
    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;

/// Open or create the audit journal under an installer-provisioned protected root.
///
/// The service SID must be obtained by the trusted service launcher/installer,
/// not supplied by model output or user-controlled repository content. The
/// returned file is held with FILE_SHARE_READ only, preventing a second writer
/// and denying delete/rename while this handle remains open.
///
/// For an existing file, the DACL is replaced through the opened handle; the
/// path is never reopened to set security. The final component is opened as a
/// reparse point and rejected if it is a link or directory.
pub fn open_protected_audit_journal(
    protected_directory: &Path,
    service_sid: &str,
) -> Result<AuditJournal> {
    validate_service_sid(service_sid)?;
    let root = canonical_directory(protected_directory)?;
    let path = root.join(PROTECTED_AUDIT_FILENAME);
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();

    let sddl = protected_audit_sddl(service_sid);
    let wide_sddl: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide_sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    };
    if converted == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if descriptor.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a null audit security descriptor",
        ));
    }
    let descriptor_guard = LocalAllocation(descriptor);

    let mut dacl_present = 0;
    let mut dacl: PACL = null_mut();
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
            "Windows did not return the protected audit DACL",
        ));
    }

    let mut security_attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor_guard.0,
        bInheritHandle: 0,
    };

    let handle = unsafe {
        CreateFileW(
            wide_path.as_ptr(),
            PROTECTED_AUDIT_SERVICE_ACCESS,
            FILE_SHARE_READ,
            &mut security_attributes,
            OPEN_ALWAYS,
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

    // CreateFileW ignores SECURITY_ATTRIBUTES for an existing file. Always
    // replace the DACL through this already-open handle, then close inheritance.
    let security_result = unsafe {
        SetSecurityInfo(
            handle_guard.0,
            SE_FILE_OBJECT,
            SECURITY_DESCRIPTOR_DACL_FLAGS,
            null_mut(),
            null_mut(),
            dacl,
            null_mut(),
        )
    };
    if security_result != 0 {
        return Err(std::io::Error::from_raw_os_error(security_result as i32).into());
    }

    let raw_handle = handle_guard.release();
    // SAFETY: CreateFileW returned a valid synchronous file handle; ownership is
    // transferred exactly once to std::fs::File.
    let file = unsafe { File::from_raw_handle(raw_handle as RawHandle) };
    AuditJournal::from_file(file)
}

fn protected_audit_sddl(service_sid: &str) -> String {
    // OWNER RIGHTS replaces the owner's implicit READ_CONTROL/WRITE_DAC grant
    // with an explicit read-only mask. The service SID ACE separately grants
    // the journal writer the access required for durable appends and DACL setup.
    format!("D:P(A;;0x0016019B;;;{service_sid})(A;;GA;;;SY)(A;;0x00120089;;;OW)")
}

fn validate_service_sid(value: &str) -> Result<()> {
    if value.len() < 7
        || value.len() > 184
        || !value.starts_with("S-1-")
        || !value.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-')
        || value.split('-').any(str::is_empty)
    {
        return Err(SupervisorError::InvalidInput("service SID is invalid"));
    }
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

struct OwnedFileHandle(HANDLE);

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
            "D:P(A;;0x0016019B;;;S-1-5-80-123456789-123456789-123456789-123456789-123456789)(A;;GA;;;SY)(A;;0x00120089;;;OW)"
        );
        assert!(sddl.starts_with("D:P"));
        assert!(sddl.contains("(A;;0x00120089;;;OW)"));
        assert!(!sddl.contains("WD"));
        assert!(!sddl.contains("AU"));
    }

    #[test]
    fn service_sid_validation_rejects_sddl_injection() {
        assert!(validate_service_sid("S-1-5-80-123-456-789").is_ok());
        assert!(validate_service_sid("S-1-5-21-1-2-3-1001").is_ok());
        assert!(validate_service_sid("S-1-5-21)(A;;GA;;;WD").is_err());
        assert!(validate_service_sid("S-1--5").is_err());
        assert!(validate_service_sid("Everyone").is_err());
    }

    #[test]
    fn audit_file_name_is_fixed_and_not_user_supplied() {
        assert_eq!(PROTECTED_AUDIT_FILENAME, "supervisor-audit.ksej");
        assert!(PROTECTED_AUDIT_SERVICE_ACCESS & 0x0001_0000 == 0);
        assert!(PROTECTED_AUDIT_SERVICE_ACCESS & 0x0008_0000 == 0);
    }
}
