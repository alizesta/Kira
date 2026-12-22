//! Windows local named-pipe transport for the KSE supervisor.
//!
//! The pipe is created with a protected DACL for one expected client SID,
//! rejects remote clients, reserves the first pipe instance, and verifies the
//! connected client PID and actual process-token SID before returning the
//! stream. A trusted service may omit PID pinning but never SID validation.

use crate::{
    ipc::{
        read_frame_with_deadline, sign_client_message, verify_server_hello, verify_server_message,
        write_frame_with_deadline, AuthenticatedMessage, ClientHello, IoDeadlineControl,
        LaunchSecret, ServerHello,
    },
    Result, SupervisorError,
};
use serde_json::Value;
use std::{
    io::{self, Read, Write},
    mem::size_of,
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroize;
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, LocalFree, ERROR_BROKEN_PIPE, ERROR_IO_PENDING,
        ERROR_OPERATION_ABORTED, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
    },
    Security::{
        CheckTokenMembership, EqualSid, GetTokenInformation, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
        TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    Security::{
        Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
            SDDL_REVISION_1,
        },
        Cryptography::BCryptGenRandom,
    },
    Storage::FileSystem::{
        CreateFileW, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
        OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
    },
    System::{
        IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, WaitNamedPipeW, PIPE_READMODE_BYTE,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
        },
        Threading::{CreateEventW, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

const PIPE_BUFFER_BYTES: u32 = 4_096;
const PIPE_DEFAULT_TIMEOUT_MS: u32 = 1_000;
const PIPE_CONNECT_TIMEOUT_MS: u32 = 10_000;
const PIPE_IO_TIMEOUT_MS: u32 = 10_000;
const PIPE_FRAME_TIMEOUT: Duration = Duration::from_secs(30);
const BCRYPT_USE_SYSTEM_PREFERRED_RNG_FLAG: u32 = 0x0000_0002;
// Explicit read/write data and metadata rights. GENERIC_WRITE expands to
// FILE_APPEND_DATA == FILE_CREATE_PIPE_INSTANCE for named pipes.
const PIPE_CLIENT_ACCESS_MASK: u32 = 0x0012_019B;

/// Generate a fresh private pipe suffix using the Windows system-preferred CNG RNG.
pub fn generate_private_pipe_name() -> Result<String> {
    let mut random = system_random_bytes::<16>()?;
    let mut output = String::with_capacity(36);
    output.push_str("kse-");
    for byte in random {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    random.zeroize();
    Ok(output)
}

/// Generate an ephemeral 256-bit IPC secret from the Windows system-preferred RNG.
pub fn generate_launch_secret() -> Result<LaunchSecret> {
    let mut bytes = system_random_bytes::<32>()?;
    let secret = LaunchSecret::from_bytes(bytes);
    bytes.zeroize();
    Ok(secret)
}

fn system_random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0_u8; N];
    let status = unsafe {
        BCryptGenRandom(
            null_mut(),
            bytes.as_mut_ptr(),
            N as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG_FLAG,
        )
    };
    if status != 0 {
        bytes.zeroize();
        return Err(SupervisorError::IntegrityFailure(
            "Windows system-preferred cryptographic RNG failed",
        ));
    }
    Ok(bytes)
}

/// Fully authenticated client for the supervisor's Windows named-pipe transport.
///
/// The server PID is checked before a random launch secret is sent. Every request
/// and response is then MAC-verified and sequence/request-bound.
pub struct AuthenticatedPipeClient {
    stream: OverlappedPipeStream,
    secret: LaunchSecret,
    next_request_sequence: u64,
    next_response_sequence: u64,
}

impl AuthenticatedPipeClient {
    pub fn connect(pipe_name: &str, expected_server_pid: u32) -> Result<Self> {
        let mut stream = connect_expected_server(pipe_name, expected_server_pid)?;
        let secret = generate_launch_secret()?;
        stream.set_io_deadline(Some(Instant::now() + PIPE_FRAME_TIMEOUT));
        let secret_write = secret.write_to(&mut stream);
        stream.set_io_deadline(None);
        secret_write?;

        let nonce = system_random_bytes::<32>()?;
        let hello = ClientHello::new(&secret, nonce)?;
        write_frame_with_deadline(&mut stream, &hello, PIPE_FRAME_TIMEOUT)?;

        let server_hello: ServerHello = read_frame_with_deadline(&mut stream, PIPE_FRAME_TIMEOUT)?
            .ok_or(SupervisorError::InvalidProtocol("supervisor closed before server hello"))?;
        verify_server_hello(&secret, &hello.nonce, &server_hello)?;

        Ok(Self {
            stream,
            secret,
            next_request_sequence: 1,
            next_response_sequence: 1,
        })
    }

    /// Send one authenticated request and return its authenticated response payload.
    pub fn request(
        &mut self,
        request_id: &str,
        operation: &str,
        payload: Value,
    ) -> Result<Value> {
        let request = sign_client_message(
            &self.secret,
            self.next_request_sequence,
            request_id,
            operation,
            payload,
        )?;
        write_frame_with_deadline(&mut self.stream, &request, PIPE_FRAME_TIMEOUT)?;
        self.next_request_sequence = self
            .next_request_sequence
            .checked_add(1)
            .ok_or(SupervisorError::SequenceViolation)?;

        let response: AuthenticatedMessage =
            read_frame_with_deadline(&mut self.stream, PIPE_FRAME_TIMEOUT)?
                .ok_or(SupervisorError::InvalidProtocol("supervisor closed before response"))?;
        verify_server_message(&self.secret, &response)?;
        if response.sequence != self.next_response_sequence
            || response.request_id != request_id
            || response.operation != operation
        {
            return Err(SupervisorError::SequenceViolation);
        }
        self.next_response_sequence = self
            .next_response_sequence
            .checked_add(1)
            .ok_or(SupervisorError::SequenceViolation)?;
        Ok(response.payload)
    }
}

/// Connect to a supervisor pipe and verify its server PID before returning an overlapped stream with bounded I/O.
///
/// The server PID must come from the trusted process handle used by the launcher.
pub fn connect_expected_server(
    pipe_name: &str,
    expected_server_pid: u32,
) -> Result<OverlappedPipeStream> {
    validate_pipe_name(pipe_name)?;
    if expected_server_pid == 0 {
        return Err(SupervisorError::InvalidInput("expected server PID must be nonzero"));
    }

    let full_name = format!(r"\\.\pipe\{pipe_name}");
    let wide_name: Vec<u16> = full_name.encode_utf16().chain(std::iter::once(0)).collect();
    let connect_deadline = Instant::now() + Duration::from_secs(10);
    let handle = loop {
        let candidate = unsafe {
            CreateFileW(
                wide_name.as_ptr(),
                PIPE_CLIENT_ACCESS_MASK,
                0,
                null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                null_mut(),
            )
        };
        if candidate != INVALID_HANDLE_VALUE {
            break candidate;
        }

        let error = unsafe { GetLastError() };
        if error != windows_sys::Win32::Foundation::ERROR_PIPE_BUSY
            && error != windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND
        {
            return Err(io::Error::from_raw_os_error(error as i32).into());
        }

        let remaining = connect_deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "KSE supervisor pipe was not available before the connection deadline",
            ).into());
        }
        let wait_ms = remaining.as_millis().clamp(1, 1_000) as u32;
        let waited = unsafe { WaitNamedPipeW(wide_name.as_ptr(), wait_ms) };
        if waited == 0 {
            let wait_error = unsafe { GetLastError() };
            if wait_error != windows_sys::Win32::Foundation::ERROR_SEM_TIMEOUT
                && wait_error != windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND
                && wait_error != windows_sys::Win32::Foundation::ERROR_PIPE_BUSY
            {
                return Err(io::Error::from_raw_os_error(wait_error as i32).into());
            }
            thread::sleep(Duration::from_millis(25));
        }
    };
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

    Ok(OverlappedPipeStream { handle: handle_guard, io_deadline: None, client_is_admin: false })
}

/// Create a private, single-instance pipe and accept only the designated client.
///
/// The pipe_name is the suffix after the Windows named-pipe prefix. The caller
/// supplies the allowed account SID. Set expected_client_pid to the exact PID
/// launched by a trusted launcher, or to zero for a service accepting any
/// process whose actual primary token contains that SID. In both modes the
/// connected PID is obtained from the OS and independently token-checked.
pub fn accept_expected_client(
    pipe_name: &str,
    expected_client_pid: u32,
    expected_client_sid: &str,
) -> Result<OverlappedPipeStream> {
    validate_pipe_name(pipe_name)?;
    validate_sid_string(expected_client_sid)?;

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
    if !client_pid_matches(expected_client_pid, actual_client_pid) {
        return Err(SupervisorError::AuthenticationFailed);
    }
    // The DACL restricts who can connect, while this token check independently
    // verifies that the PID bound to the pipe actually holds the expected SID.
    verify_client_process_sid(actual_client_pid, expected_client_sid)?;
    let client_is_admin = verify_client_process_is_admin(actual_client_pid)?;

    Ok(OverlappedPipeStream {
        handle: handle_guard,
        io_deadline: None,
        client_is_admin,
    })
}

fn connect_pipe_with_timeout(
    pipe: windows_sys::Win32::Foundation::HANDLE,
    timeout_ms: u32,
) -> Result<()> {
    let (mut overlapped, event_guard) = new_overlapped_event()?;
    let connected = unsafe { ConnectNamedPipe(pipe, &mut overlapped) };
    if connected != 0 {
        return Ok(());
    }

    let error = unsafe { GetLastError() };
    if error == ERROR_PIPE_CONNECTED {
        return Ok(());
    }
    if error != ERROR_IO_PENDING {
        return Err(io::Error::from_raw_os_error(error as i32).into());
    }

    let mut transferred = 0_u32;
    wait_for_overlapped(pipe, &overlapped, &mut transferred, timeout_ms)?;
    drop(event_guard);
    Ok(())
}

pub struct OverlappedPipeStream {
    handle: OwnedPipeHandle,
    io_deadline: Option<Instant>,
    client_is_admin: bool,
}

impl OverlappedPipeStream {
    pub fn client_is_admin(&self) -> bool {
        self.client_is_admin
    }
}

impl OverlappedPipeStream {
    fn current_timeout_ms(&self) -> u32 {
        let Some(deadline) = self.io_deadline else {
            return PIPE_IO_TIMEOUT_MS;
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return 0;
        }
        remaining
            .as_millis()
            .max(1)
            .min(u128::from(PIPE_IO_TIMEOUT_MS)) as u32
    }
}

impl IoDeadlineControl for OverlappedPipeStream {
    fn set_io_deadline(&mut self, deadline: Option<Instant>) {
        self.io_deadline = deadline;
    }
}

impl Read for OverlappedPipeStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        read_overlapped(self.handle.0, buffer, self.current_timeout_ms())
    }
}

impl Write for OverlappedPipeStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        write_overlapped(self.handle.0, buffer, self.current_timeout_ms())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn new_overlapped_event() -> io::Result<(OVERLAPPED, OwnedPipeHandle)> {
    let event = unsafe { CreateEventW(null_mut(), 1, 0, null_mut()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    let guard = OwnedPipeHandle(event);
    let mut overlapped = OVERLAPPED::default();
    overlapped.hEvent = guard.0;
    Ok((overlapped, guard))
}

fn read_overlapped(
    handle: windows_sys::Win32::Foundation::HANDLE,
    buffer: &mut [u8],
    timeout_ms: u32,
) -> io::Result<usize> {
    if buffer.is_empty() {
        return Ok(0);
    }
    if timeout_ms == 0 {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "Windows supervisor pipe read deadline expired",
        ));
    }
    let (mut overlapped, _event_guard) = new_overlapped_event()?;
    let mut transferred = 0_u32;
    let read = unsafe {
        ReadFile(
            handle,
            buffer.as_mut_ptr(),
            buffer.len().min(u32::MAX as usize) as u32,
            &mut transferred,
            &mut overlapped,
        )
    };
    if read != 0 {
        return Ok(transferred as usize);
    }

    let error = unsafe { GetLastError() };
    if error == ERROR_BROKEN_PIPE {
        return Ok(0);
    }
    if error != ERROR_IO_PENDING {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    wait_for_overlapped(handle, &overlapped, &mut transferred, timeout_ms)?;
    Ok(transferred as usize)
}

fn write_overlapped(
    handle: windows_sys::Win32::Foundation::HANDLE,
    buffer: &[u8],
    timeout_ms: u32,
) -> io::Result<usize> {
    if buffer.is_empty() {
        return Ok(0);
    }
    if timeout_ms == 0 {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "Windows supervisor pipe write deadline expired",
        ));
    }
    let (mut overlapped, _event_guard) = new_overlapped_event()?;
    let mut transferred = 0_u32;
    let written = unsafe {
        WriteFile(
            handle,
            buffer.as_ptr(),
            buffer.len().min(u32::MAX as usize) as u32,
            &mut transferred,
            &mut overlapped,
        )
    };
    if written != 0 {
        return Ok(transferred as usize);
    }

    let error = unsafe { GetLastError() };
    if error != ERROR_IO_PENDING {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    wait_for_overlapped(handle, &overlapped, &mut transferred, timeout_ms)?;
    Ok(transferred as usize)
}

/// Waits for overlapped I/O, cancels on timeout, and drains completion before
/// the caller can release its stack-backed OVERLAPPED structure or buffer.
fn wait_for_overlapped(
    handle: windows_sys::Win32::Foundation::HANDLE,
    overlapped: &OVERLAPPED,
    transferred: &mut u32,
    timeout_ms: u32,
) -> io::Result<()> {
    let completed = unsafe {
        GetOverlappedResultEx(handle, overlapped, transferred, timeout_ms, 0)
    };
    if completed != 0 {
        return Ok(());
    }

    let error = unsafe { GetLastError() };
    if error != WAIT_TIMEOUT {
        return Err(io::Error::from_raw_os_error(error as i32));
    }

    // Cancellation is asynchronous: always drain the operation before the
    // stack-backed OVERLAPPED and the caller's buffer go out of scope.
    let _ = unsafe { CancelIoEx(handle, overlapped) };
    let completed_after_cancel = unsafe {
        GetOverlappedResult(handle, overlapped, transferred, 1)
    };
    if completed_after_cancel != 0 {
        return Ok(());
    }

    let completion_error = unsafe { GetLastError() };
    if completion_error == ERROR_OPERATION_ABORTED {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "Windows supervisor pipe I/O timed out",
        ));
    }
    Err(io::Error::from_raw_os_error(completion_error as i32))
}

fn client_pid_matches(expected_client_pid: u32, actual_client_pid: u32) -> bool {
    actual_client_pid != 0
        && (expected_client_pid == 0 || expected_client_pid == actual_client_pid)
}

fn verify_client_process_sid(process_id: u32, expected_sid: &str) -> Result<()> {
    validate_sid_string(expected_sid)?;
    if process_id == 0 {
        return Err(SupervisorError::InvalidInput("expected client PID must be nonzero"));
    }

    let wide_sid: Vec<u16> = expected_sid.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sid: PSID = null_mut();
    let converted = unsafe { ConvertStringSidToSidW(wide_sid.as_ptr(), &mut sid) };
    if converted == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if sid.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a null expected client SID",
        ));
    }
    let sid_guard = LocalAllocation(sid as PSECURITY_DESCRIPTOR);

    let process = unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id)
    };
    if process.is_null() {
        return Err(io::Error::last_os_error().into());
    }
    let process_guard = OwnedPipeHandle(process);

    let mut token = null_mut();
    let opened = unsafe { OpenProcessToken(process_guard.0, TOKEN_QUERY, &mut token) };
    if opened == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let token_guard = OwnedPipeHandle(token);

    // The configured client SID is the exact interactive TokenUser SID,
    // not a group SID. CheckTokenMembership would answer a different question.
    let mut required_bytes = 0_u32;
    unsafe {
        GetTokenInformation(
            token_guard.0,
            TokenUser,
            null_mut(),
            0,
            &mut required_bytes,
        );
    }
    let minimum_bytes = size_of::<TOKEN_USER>() as u32;
    if required_bytes < minimum_bytes || required_bytes > 4_096 {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned an invalid TokenUser buffer size",
        ));
    }

    // TOKEN_USER contains a pointer and requires native pointer alignment.
    let word_count = (required_bytes as usize).div_ceil(size_of::<usize>());
    let mut token_user_buffer = vec![0_usize; word_count];
    let mut returned_bytes = required_bytes;
    let read = unsafe {
        GetTokenInformation(
            token_guard.0,
            TokenUser,
            token_user_buffer.as_mut_ptr().cast(),
            required_bytes,
            &mut returned_bytes,
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if returned_bytes < minimum_bytes || returned_bytes > required_bytes {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a truncated TokenUser result",
        ));
    }

    // SAFETY: the aligned buffer is at least TOKEN_USER-sized and was filled
    // successfully by GetTokenInformation(TokenUser); its SID pointer remains
    // valid for as long as token_user_buffer is alive.
    let token_user = unsafe { token_user_buffer.as_ptr().cast::<TOKEN_USER>().read() };
    if token_user.User.Sid.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a null TokenUser SID",
        ));
    }
    let exact_user_match = unsafe { EqualSid(token_user.User.Sid, sid) };
    if exact_user_match == 0 {
        return Err(SupervisorError::AuthenticationFailed);
    }

    drop(token_user_buffer);
    drop(token_guard);
    drop(process_guard);
    drop(sid_guard);
    Ok(())
}

fn verify_client_process_is_admin(process_id: u32) -> Result<bool> {
    if process_id == 0 {
        return Err(SupervisorError::InvalidInput("client PID must be nonzero"));
    }
    let admin_sid_text = "S-1-5-32-544";
    let wide_sid: Vec<u16> = admin_sid_text.encode_utf16().chain(std::iter::once(0)).collect();
    let mut admin_sid: PSID = null_mut();
    let converted = unsafe { ConvertStringSidToSidW(wide_sid.as_ptr(), &mut admin_sid) };
    if converted == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if admin_sid.is_null() {
        return Err(SupervisorError::IntegrityFailure(
            "Windows returned a null Administrators SID",
        ));
    }
    let sid_guard = LocalAllocation(admin_sid as PSECURITY_DESCRIPTOR);
    let process = unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id)
    };
    if process.is_null() {
        return Err(io::Error::last_os_error().into());
    }
    let process_guard = OwnedPipeHandle(process);
    let mut token = null_mut();
    let opened = unsafe { OpenProcessToken(process_guard.0, TOKEN_QUERY, &mut token) };
    if opened == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let token_guard = OwnedPipeHandle(token);
    let mut is_member = 0;
    let checked = unsafe { CheckTokenMembership(token_guard.0, sid_guard.0 as PSID, &mut is_member) };
    if checked == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(is_member != 0)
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
    fn windows_rng_generates_private_pipe_names_and_launch_secrets() {
        let first = generate_private_pipe_name().unwrap();
        let second = generate_private_pipe_name().unwrap();
        assert!(validate_pipe_name(&first).is_ok());
        assert!(validate_pipe_name(&second).is_ok());
        assert_ne!(first, second);

        let secret = generate_launch_secret().unwrap();
        let mut bytes = Vec::new();
        secret.write_to(&mut bytes).unwrap();
        assert_eq!(bytes.len(), 32);
        bytes.zeroize();
    }

    #[test]
    fn pipe_name_requires_a_128_bit_hex_suffix() {
        assert!(validate_pipe_name("kse-0123456789abcdef0123456789abcdef").is_ok());
        assert!(validate_pipe_name("kse-short").is_err());
        assert!(validate_pipe_name("kse-0123456789abcdef0123456789abcdeg").is_err());
        assert!(validate_pipe_name(r"kse-0123456789abcdef0123456789abcdef\\evil").is_err());
    }

    #[test]
    fn optional_service_pid_pinning_never_skips_actual_pid_or_sid_checks() {
        assert!(client_pid_matches(0, 100));
        assert!(client_pid_matches(100, 100));
        assert!(!client_pid_matches(100, 101));
        assert!(!client_pid_matches(0, 0));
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
    fn accept_expected_client_times_out_without_a_connection() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(1);
        let pipe_name = format!("kse-{nonce:032x}");
        let result = accept_expected_client(
            &pipe_name,
            std::process::id(),
            "S-1-5-18",
        );
        assert!(matches!(
            result,
            Err(SupervisorError::Io(ref error))
                if error.kind() == io::ErrorKind::TimedOut
        ));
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
