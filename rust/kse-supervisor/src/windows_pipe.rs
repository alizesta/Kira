//! Windows local named-pipe transport for the KSE supervisor.
//!
//! The pipe is created with a protected DACL for one expected client SID,
//! rejects remote clients, reserves the first pipe instance, and verifies the
//! connected client PID before returning the stream. This module does not
//! install a Windows service or create protected audit/recovery storage.

use crate::{Result, SupervisorError};
use std::{
    fs::File,
    io,
    mem::size_of,
    os::windows::io::{FromRawHandle, RawHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, LocalFree, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
    },
    Security::{
        PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    },
    Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
        PIPE_ACCESS_DUPLEX,
    },
    System::{
        IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PIPE_READMODE_BYTE,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
        },
        Threading::CreateEventW,
    },
};

const PIPE_BUFFER_BYTES: u32 = 4_096;
const PIPE_DEFAULT_TIMEOUT_MS: u32 = 1_000;
const PIPE_CONNECT_TIMEOUT_MS: u32 = 10_000;
const ERROR_IO_PENDING_CODE: u32 = 997;
const ERROR_OPERATION_ABORTED_CODE: u32 = 995;
const ERROR_NOT_FOUND_CODE: u32 = 1_168;
const WAIT_TIMEOUT_CODE: u32 = 258;
// Explicit read/write data and metadata rights. GENERIC_WRITE expands to
// FILE_APPEND_DATA == FILE_CREATE_PIPE_INSTANCE for named pipes.
const PIPE_CLIENT_ACCESS_MASK: u32 = 0x0012_019B;

/// Connect to a supervisor pipe and verify its server PID before returning the stream.
///
/// The server PID must come from the trusted process handle used by the launcher.
pub fn connect_expected_server(
    pipe_name: &str,
    expected_server_pid: u32,
) -> Result<File> {
    validate_pipe_name(pipe_name)?;
    if expected_server_pid == 0 {
        return Err(SupervisorError::InvalidInput("expected server PID must be nonzero"));
    }

    let full_name = format!(r"\\.\pipe\{pipe_name}");
    let wide_name: Vec<u16> = full_name.encode_utf16().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide_name.as_ptr(),
            PIPE_CLIENT_ACCESS_MASK,
            0,
            null_mut(),
            OPEN_EXISTING,
            SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error().into());
    }
    let handle_guard = OwnedPipeHandle(handle);

    let mut actual_server_pid = 0_u32;
    let pid_read = unsafe {
        windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId(
            handle_guard.0,
            &mut actual_server_pid,
        )
    };
    if pid_read == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if actual_server_pid != expected_server_pid {
        return Err(SupervisorError::AuthenticationFailed);
    }

    let raw_handle = handle_guard.release();
    // SAFETY: the successful CreateFileW pipe handle is now owned by File.
    Ok(unsafe { File::from_raw_handle(raw_handle as RawHandle) })
}

/// Create a private, single-instance pipe and accept only the designated client.
///
/// The pipe_name is the suffix after the Windows named-pipe prefix. The caller
/// must pass the exact PID and account SID of the client process it launched.
/// A different process, even under the same account, is rejected after connection.
pub fn accept_expected_client(
    pipe_name: &str,
    expected_client_pid: u32,
    expected_client_sid: &str,
) -> Result<File> {
    validate_pipe_name(pipe_name)?;
    validate_sid_string(expected_client_sid)?;
    if expected_client_pid == 0 {
        return Err(SupervisorError::InvalidInput("expected client PID must be nonzero"));
    }

    let full_name = format!(r"\\.\pipe\{pipe_name}");
    let wide_name: Vec<u16> = full_name.encode_utf16().chain(std::iter::once(0)).collect();

    // Do not use SDDL GW / FILE_GENERIC_WRITE for a pipe client:
    // FILE_APPEND_DATA (0x4) aliases FILE_CREATE_PIPE_INSTANCE for named pipes.
    // 0x0012019B grants READ_CONTROL, SYNCHRONIZE, read/write data, EA and
    // attributes while deliberately excluding FILE_CREATE_PIPE_INSTANCE,
    // WRITE_DAC and WRITE_OWNER.
    let sddl = pipe_security_descriptor_sddl(expected_client_sid);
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
        return Err(io::Error::last_os_error().into());
    }
    if descriptor.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a null pipe security descriptor",
        ));
    }
    let descriptor_guard = LocalAllocation(descriptor);

    let mut security_attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };

    let handle = unsafe {
        CreateNamedPipeW(
            wide_name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            PIPE_BUFFER_BYTES,
            PIPE_BUFFER_BYTES,
            PIPE_DEFAULT_TIMEOUT_MS,
            &mut security_attributes,
        )
    };
    drop(descriptor_guard);
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error().into());
    }
    let handle_guard = OwnedPipeHandle(handle);

    connect_pipe_with_timeout(handle_guard.0, PIPE_CONNECT_TIMEOUT_MS)?;

    let mut actual_client_pid = 0_u32;
    let pid_read = unsafe {
        GetNamedPipeClientProcessId(handle_guard.0, &mut actual_client_pid)
    };
    if pid_read == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if actual_client_pid != expected_client_pid {
        return Err(SupervisorError::AuthenticationFailed);
    }

    let raw_handle = handle_guard.release();
    // SAFETY: the successful CreateNamedPipeW handle is now owned by File.
    Ok(unsafe { File::from_raw_handle(raw_handle as RawHandle) })
}

fn connect_pipe_with_timeout(
    pipe: windows_sys::Win32::Foundation::HANDLE,
    timeout_ms: u32,
) -> Result<()> {
    // ConnectNamedPipe requires a valid manual-reset event when the handle is
    // opened for overlapped I/O.
    let event = unsafe { CreateEventW(null_mut(), 1, 0, null_mut()) };
    if event.is_null() {
        return Err(io::Error::last_os_error().into());
    }
    let event_guard = OwnedPipeHandle(event);
    let mut overlapped = OVERLAPPED::default();
    overlapped.hEvent = event_guard.0;

    let connected = unsafe { ConnectNamedPipe(pipe, &mut overlapped) };
    if connected != 0 {
        return Ok(());
    }

    let connect_error = unsafe { GetLastError() };
    if connect_error == ERROR_PIPE_CONNECTED {
        return Ok(());
    }
    if connect_error != ERROR_IO_PENDING_CODE {
        return Err(io::Error::from_raw_os_error(connect_error as i32).into());
    }

    let mut transferred = 0_u32;
    let completed = unsafe {
        GetOverlappedResultEx(pipe, &overlapped, &mut transferred, timeout_ms, 0)
    };
    if completed != 0 {
        return Ok(());
    }

    let wait_error = unsafe { GetLastError() };
    if wait_error != WAIT_TIMEOUT_CODE {
        return Err(io::Error::from_raw_os_error(wait_error as i32).into());
    }

    // Cancellation is asynchronous. Keep OVERLAPPED and its event alive until
    // GetOverlappedResult confirms completion; the request may win the race.
    let cancel_result = unsafe { CancelIoEx(pipe, &overlapped) };
    let cancel_error = if cancel_result == 0 {
        unsafe { GetLastError() }
    } else {
        0
    };
    if cancel_result == 0 && cancel_error != ERROR_NOT_FOUND_CODE {
        // Even if cancellation itself fails, drain the operation before the
        // stack-backed OVERLAPPED structure is released.
    }

    let completed_after_cancel = unsafe {
        GetOverlappedResult(pipe, &overlapped, &mut transferred, 1)
    };
    if completed_after_cancel != 0 {
        return Ok(());
    }

    let completion_error = unsafe { GetLastError() };
    if completion_error != ERROR_OPERATION_ABORTED_CODE {
        return Err(io::Error::from_raw_os_error(completion_error as i32).into());
    }

    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "Windows supervisor named-pipe connection timed out",
    )
    .into())
}

fn pipe_security_descriptor_sddl(client_sid: &str) -> String {
    // OW is the object-owner SID (the service identity that created the pipe).
    // SY retains OS service management access; the client gets data/metadata only.
    format!("D:P(A;;GA;;;OW)(A;;GA;;;SY)(A;;0x0012019B;;;{client_sid})")
}

fn validate_pipe_name(value: &str) -> Result<()> {
    // Require a random 128-bit suffix to make local pipe-name preemption
    // less predictable; the DACL and client-PID check remain the real controls.
    if value.len() != 36
        || !value.starts_with("kse-")
        || !value[4..].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(SupervisorError::InvalidInput(
            "named-pipe suffix must be kse- followed by 32 hexadecimal characters",
        ));
    }
    Ok(())
}

fn validate_sid_string(value: &str) -> Result<()> {
    if value.len() < 7
        || value.len() > 184
        || !value.starts_with("S-1-")
        || !value.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-')
        || value.split('-').any(str::is_empty)
    {
        return Err(SupervisorError::InvalidInput("expected client SID string is invalid"));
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

struct OwnedPipeHandle(windows_sys::Win32::Foundation::HANDLE);

impl OwnedPipeHandle {
    fn release(self) -> windows_sys::Win32::Foundation::HANDLE {
        let handle = self.0;
        std::mem::forget(self);
        handle
    }
}

impl Drop for OwnedPipeHandle {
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
    fn pipe_name_requires_a_128_bit_hex_suffix() {
        assert!(validate_pipe_name("kse-0123456789abcdef0123456789abcdef").is_ok());
        assert!(validate_pipe_name("kse-short").is_err());
        assert!(validate_pipe_name("kse-0123456789abcdef0123456789abcdeg").is_err());
        assert!(validate_pipe_name(r"kse-0123456789abcdef0123456789abcdef\\evil").is_err());
    }

    #[test]
    fn pipe_dacl_excludes_pipe_instance_creation_and_acl_mutation() {
        let sddl = pipe_security_descriptor_sddl("S-1-5-21-100-200-300-1001");
        assert_eq!(
            sddl,
            "D:P(A;;GA;;;OW)(A;;GA;;;SY)(A;;0x0012019B;;;S-1-5-21-100-200-300-1001)"
        );
        assert!(!sddl.contains("GRGW"));
        assert!(!sddl.contains("GW"));
        assert!(!sddl.contains("0x0012019F"));
        assert_eq!(PIPE_CLIENT_ACCESS_MASK, 0x0012_019B);
    }

    #[test]
    fn sid_validation_rejects_sddl_injection_and_malformed_values() {
        assert!(validate_sid_string("S-1-5-21-100-200-300-1001").is_ok());
        assert!(validate_sid_string("S-1-5-18").is_ok());
        assert!(validate_sid_string("S-1-5-21)(A;;GA;;;WD").is_err());
        assert!(validate_sid_string("S-1--5").is_err());
        assert!(validate_sid_string("Everyone").is_err());
    }
}
