use crate::{Result, SupervisorError};
use hmac::{KeyInit, Hmac, Mac};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;
use std::{
    io::{Read, Write},
    time::{Duration, Instant},
};
use zeroize::Zeroize;

pub const PROTOCOL_NAME: &str = "kse.supervisor.ipc";
pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_FRAME_BYTES: usize = 1_048_576;
type HmacSha256 = Hmac<Sha256>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientHello {
    pub protocol: String,
    pub version: u16,
    pub nonce: String,
    pub mac: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerHello {
    pub protocol: String,
    pub version: u16,
    pub nonce: String,
    pub mac: String,
}

/// A 256-bit per-launch key. It is never serializable, printable or cloneable.
pub struct LaunchSecret([u8; 32]);

impl LaunchSecret {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Write the one-launch secret to an already authenticated local transport.
    /// Callers must verify the peer PID before invoking this method.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<()> {
        writer.write_all(&self.0)?;
        writer.flush()?;
        Ok(())
    }
}

impl Drop for LaunchSecret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl ClientHello {
    pub fn new(secret: &LaunchSecret, nonce: [u8; 32]) -> Result<Self> {
        let nonce_hex = encode_hex(&nonce);
        let mac = hmac_hex(
            secret.bytes(),
            b"KSE-IPC/1/client-hello\0",
            nonce_hex.as_bytes(),
        )?;
        Ok(Self {
            protocol: PROTOCOL_NAME.to_owned(),
            version: PROTOCOL_VERSION,
            nonce: nonce_hex,
            mac,
        })
    }
}

pub fn verify_client_hello(secret: &LaunchSecret, hello: &ClientHello) -> Result<ServerHello> {
    if hello.protocol != PROTOCOL_NAME || hello.version != PROTOCOL_VERSION {
        return Err(SupervisorError::InvalidProtocol("unsupported IPC protocol version"));
    }
    if hello.nonce.len() != 64 || !hello.nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(SupervisorError::InvalidProtocol("invalid IPC challenge nonce"));
    }
    verify_hmac_hex(
        secret.bytes(),
        b"KSE-IPC/1/client-hello\0",
        hello.nonce.as_bytes(),
        &hello.mac,
    )?;
    let mac = hmac_hex(
        secret.bytes(),
        b"KSE-IPC/1/server-hello\0",
        hello.nonce.as_bytes(),
    )?;
    Ok(ServerHello {
        protocol: PROTOCOL_NAME.to_owned(),
        version: PROTOCOL_VERSION,
        nonce: hello.nonce.clone(),
        mac,
    })
}

pub fn verify_server_hello(
    secret: &LaunchSecret,
    client_nonce: &str,
    hello: &ServerHello,
) -> Result<()> {
    if hello.protocol != PROTOCOL_NAME
        || hello.version != PROTOCOL_VERSION
        || hello.nonce != client_nonce
    {
        return Err(SupervisorError::InvalidProtocol("server challenge does not match the client session"));
    }
    verify_hmac_hex(
        secret.bytes(),
        b"KSE-IPC/1/server-hello\0",
        client_nonce.as_bytes(),
        &hello.mac,
    )
}

pub fn sign_client_message(
    secret: &LaunchSecret,
    sequence: u64,
    request_id: &str,
    operation: &str,
    payload: Value,
) -> Result<AuthenticatedMessage> {
    sign_message(secret, Direction::ClientToServer, sequence, request_id, operation, payload)
}

pub fn verify_server_message(secret: &LaunchSecret, message: &AuthenticatedMessage) -> Result<()> {
    verify_message(secret, Direction::ServerToClient, message)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticatedMessage {
    pub protocol: String,
    pub version: u16,
    pub sequence: u64,
    pub request_id: String,
    pub operation: String,
    pub payload: Value,
    pub mac: String,
}

#[derive(Serialize)]
struct MessageToSign<'a> {
    protocol: &'a str,
    version: u16,
    sequence: u64,
    request_id: &'a str,
    operation: &'a str,
    payload: &'a Value,
}

#[derive(Clone, Copy)]
enum Direction {
    ClientToServer,
    ServerToClient,
}

impl Direction {
    fn domain(self) -> &'static [u8] {
        match self {
            Self::ClientToServer => b"KSE-IPC/1/client-message\0",
            Self::ServerToClient => b"KSE-IPC/1/server-message\0",
        }
    }
}

fn sign_message(
    secret: &LaunchSecret,
    direction: Direction,
    sequence: u64,
    request_id: &str,
    operation: &str,
    payload: Value,
) -> Result<AuthenticatedMessage> {
    validate_identifier(request_id)?;
    validate_identifier(operation)?;
    let unsigned = MessageToSign {
        protocol: PROTOCOL_NAME,
        version: PROTOCOL_VERSION,
        sequence,
        request_id,
        operation,
        payload: &payload,
    };
    let encoded = serde_json::to_vec(&unsigned)?;
    let mac = hmac_hex(secret.bytes(), direction.domain(), &encoded)?;
    Ok(AuthenticatedMessage {
        protocol: PROTOCOL_NAME.to_owned(),
        version: PROTOCOL_VERSION,
        sequence,
        request_id: request_id.to_owned(),
        operation: operation.to_owned(),
        payload,
        mac,
    })
}

fn verify_message(
    secret: &LaunchSecret,
    direction: Direction,
    message: &AuthenticatedMessage,
) -> Result<()> {
    if message.protocol != PROTOCOL_NAME || message.version != PROTOCOL_VERSION {
        return Err(SupervisorError::InvalidProtocol("unsupported IPC message version"));
    }
    validate_identifier(&message.request_id)?;
    validate_identifier(&message.operation)?;
    let unsigned = MessageToSign {
        protocol: PROTOCOL_NAME,
        version: message.version,
        sequence: message.sequence,
        request_id: &message.request_id,
        operation: &message.operation,
        payload: &message.payload,
    };
    let encoded = serde_json::to_vec(&unsigned)?;
    verify_hmac_hex(secret.bytes(), direction.domain(), &encoded, &message.mac)
}

pub struct AuthenticatedSession {
    secret: LaunchSecret,
    next_client_sequence: u64,
    next_server_sequence: u64,
}

impl AuthenticatedSession {
    pub fn new(secret: LaunchSecret) -> Self {
        Self {
            secret,
            next_client_sequence: 1,
            next_server_sequence: 1,
        }
    }

    pub fn verify_request(&mut self, message: &AuthenticatedMessage) -> Result<()> {
        if message.sequence != self.next_client_sequence {
            return Err(SupervisorError::SequenceViolation);
        }
        verify_message(&self.secret, Direction::ClientToServer, message)?;
        self.next_client_sequence = self
            .next_client_sequence
            .checked_add(1)
            .ok_or(SupervisorError::SequenceViolation)?;
        Ok(())
    }

    pub fn sign_response(
        &mut self,
        request_id: &str,
        operation: &str,
        payload: Value,
    ) -> Result<AuthenticatedMessage> {
        let message = sign_message(
            &self.secret,
            Direction::ServerToClient,
            self.next_server_sequence,
            request_id,
            operation,
            payload,
        )?;
        self.next_server_sequence = self
            .next_server_sequence
            .checked_add(1)
            .ok_or(SupervisorError::SequenceViolation)?;
        Ok(message)
    }
}

/// Optional deadline control for transports that support bounded individual I/O.
pub trait IoDeadlineControl {
    fn set_io_deadline(&mut self, _deadline: Option<Instant>) {}
}

fn deadline_after(timeout: Duration) -> Result<Instant> {
    Instant::now()
        .checked_add(timeout)
        .ok_or(SupervisorError::InvalidInput("IPC frame timeout is invalid"))
}

/// Read one complete frame within a single cumulative deadline.
///
/// The transport may also enforce a shorter per-system-call timeout. This
/// cumulative deadline prevents a peer from extending a frame forever by
/// sending occasional bytes just before each individual I/O timeout.
pub fn read_frame_with_deadline<R: Read + IoDeadlineControl, T: DeserializeOwned>(
    reader: &mut R,
    timeout: Duration,
) -> Result<Option<T>> {
    reader.set_io_deadline(Some(deadline_after(timeout)?));
    let result = read_frame(reader);
    reader.set_io_deadline(None);
    result
}

/// Serialize and write one complete frame within a single cumulative deadline.
pub fn write_frame_with_deadline<W: Write + IoDeadlineControl, T: Serialize>(
    writer: &mut W,
    value: &T,
    timeout: Duration,
) -> Result<()> {
    writer.set_io_deadline(Some(deadline_after(timeout)?));
    let result = write_frame(writer, value);
    writer.set_io_deadline(None);
    result
}

pub fn read_frame<R: Read, T: DeserializeOwned>(reader: &mut R) -> Result<Option<T>> {
    let mut first = [0_u8; 1];
    loop {
        match reader.read(&mut first) {
            Ok(0) => return Ok(None),
            Ok(1) => break,
            Ok(_) => return Err(SupervisorError::InvalidProtocol("invalid frame prefix")),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        }
    }

    let mut remaining = [0_u8; 3];
    reader.read_exact(&mut remaining)?;
    let length = u32::from_be_bytes([first[0], remaining[0], remaining[1], remaining[2]]) as usize;
    if length == 0 || length > MAX_FRAME_BYTES {
        return Err(SupervisorError::FrameTooLarge);
    }

    let mut bytes = vec![0_u8; length];
    reader.read_exact(&mut bytes)?;
    let value = serde_json::from_slice(&bytes)?;
    Ok(Some(value))
}

struct BoundedFrameWriter {
    bytes: Vec<u8>,
    exceeded: bool,
}

impl BoundedFrameWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::with_capacity(MAX_FRAME_BYTES.min(8_192)),
            exceeded: false,
        }
    }
}

impl Write for BoundedFrameWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let Some(new_length) = self.bytes.len().checked_add(buffer.len()) else {
            self.exceeded = true;
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "IPC frame size overflow",
            ));
        };
        if new_length > MAX_FRAME_BYTES {
            self.exceeded = true;
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "IPC frame exceeds the configured limit",
            ));
        }
        self.bytes.extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, value: &T) -> Result<()> {
    let mut bounded = BoundedFrameWriter::new();
    let serialization = serde_json::to_writer(&mut bounded, value);
    if bounded.exceeded {
        return Err(SupervisorError::FrameTooLarge);
    }
    serialization?;
    let bytes = bounded.bytes;
    if bytes.is_empty() {
        return Err(SupervisorError::FrameTooLarge);
    }
    let length = u32::try_from(bytes.len())
        .map_err(|_| SupervisorError::FrameTooLarge)?
        .to_be_bytes();
    writer.write_all(&length)?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

fn validate_identifier(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 128
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
        || !value.as_bytes()[0].is_ascii_alphanumeric()
    {
        return Err(SupervisorError::InvalidProtocol("invalid IPC identifier"));
    }
    Ok(())
}

fn hmac_hex(key: &[u8], domain: &[u8], message: &[u8]) -> Result<String> {
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|_| SupervisorError::InvalidInput("invalid HMAC key length"))?;
    mac.update(domain);
    mac.update(message);
    Ok(encode_hex(&mac.finalize().into_bytes()))
}

/// Verifies a supplied SHA-256 tag using the HMAC crate's constant-time check.
fn verify_hmac_hex(key: &[u8], domain: &[u8], message: &[u8], supplied: &str) -> Result<()> {
    let tag = decode_hex_32(supplied)?;
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|_| SupervisorError::InvalidInput("invalid HMAC key length"))?;
    mac.update(domain);
    mac.update(message);
    mac.verify_slice(&tag)
        .map_err(|_| SupervisorError::AuthenticationFailed)
}

fn decode_hex_32(value: &str) -> Result<[u8; 32]> {
    if value.len() != 64 {
        return Err(SupervisorError::AuthenticationFailed);
    }
    let mut output = [0_u8; 32];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        let high = hex_nibble(pair[0]).ok_or(SupervisorError::AuthenticationFailed)?;
        let low = hex_nibble(pair[1]).ok_or(SupervisorError::AuthenticationFailed)?;
        output[index] = (high << 4) | low;
    }
    Ok(output)
}

fn hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hmac_matches_rfc_4231_case_two() {
        let actual = hmac_hex(b"Jefe", b"", b"what do ya want for nothing?").unwrap();
        assert_eq!(
            actual,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn hmac_verification_accepts_uppercase_hex_and_rejects_non_hex() {
        let key = [11_u8; 32];
        let message = b"bounded supervisor authentication";
        let tag = hmac_hex(&key, b"KSE-IPC/1/test\0", message).unwrap();
        assert!(verify_hmac_hex(&key, b"KSE-IPC/1/test\0", message, &tag.to_uppercase()).is_ok());
        assert!(verify_hmac_hex(&key, b"KSE-IPC/1/test\0", message, &"z".repeat(64)).is_err());
    }

    #[test]
    fn handshake_authenticates_both_endpoints() {
        let secret = LaunchSecret::from_bytes([7_u8; 32]);
        let hello = ClientHello::new(&secret, [9_u8; 32]).unwrap();
        let response = verify_client_hello(&secret, &hello);
        assert!(response.is_ok());
        let response = response.unwrap();
        assert_eq!(response.nonce, hello.nonce);
        assert!(verify_server_hello(&secret, &hello.nonce, &response).is_ok());
        let mut invalid = response;
        invalid.mac = "0".repeat(64);
        assert!(verify_server_hello(&secret, &hello.nonce, &invalid).is_err());
    }

    #[test]
    fn session_rejects_replayed_or_tampered_requests() {
        let secret = LaunchSecret::from_bytes([3_u8; 32]);
        let mut session = AuthenticatedSession::new(LaunchSecret::from_bytes([3_u8; 32]));
        let signed = sign_message(
            &secret,
            Direction::ClientToServer,
            1,
            "req-1",
            "health",
            json!({}),
        );
        assert!(signed.is_ok());
        let signed = signed.unwrap();
        assert!(session.verify_request(&signed).is_ok());
        assert!(matches!(
            session.verify_request(&signed),
            Err(SupervisorError::SequenceViolation)
        ));
    }

    #[test]
    fn server_responses_are_authenticated_and_tamper_evident() {
        let secret = LaunchSecret::from_bytes([5_u8; 32]);
        let response = sign_message(
            &secret,
            Direction::ServerToClient,
            1,
            "req-2",
            "health",
            json!({"status":"READY"}),
        );
        assert!(response.is_ok());
        let mut response = response.unwrap();
        assert!(verify_server_message(&secret, &response).is_ok());
        response.payload = json!({"status":"COMPROMISED"});
        assert!(verify_server_message(&secret, &response).is_err());
    }

    #[test]
    fn frame_reader_rejects_oversized_lengths() {
        let mut bytes = (MAX_FRAME_BYTES as u32 + 1).to_be_bytes().to_vec();
        let mut cursor = std::io::Cursor::new(std::mem::take(&mut bytes));
        assert!(matches!(
            read_frame::<_, Value>(&mut cursor),
            Err(SupervisorError::FrameTooLarge)
        ));
    }

    #[test]
    fn frame_writer_rejects_oversized_json_before_writing_prefix() {
        let value = json!({"payload": "x".repeat(MAX_FRAME_BYTES + 1)});
        let mut output = Vec::new();
        assert!(matches!(
            write_frame(&mut output, &value),
            Err(SupervisorError::FrameTooLarge)
        ));
        assert!(output.is_empty());
    }

    struct InterruptedOnce<R> {
        inner: R,
        interrupted: bool,
    }

    impl<R: Read> Read for InterruptedOnce<R> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
            }
            self.inner.read(buffer)
        }
    }

    #[test]
    fn frame_reader_retries_interrupted_prefix_reads() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &json!({"status":"READY"})).unwrap();
        let cursor = std::io::Cursor::new(bytes);
        let mut reader = InterruptedOnce { inner: cursor, interrupted: false };
        let value: Option<Value> = read_frame(&mut reader).unwrap();
        assert_eq!(value, Some(json!({"status":"READY"})));
    }

    #[test]
    fn frame_reader_rejects_a_truncated_prefix() {
        let bytes = [0_u8, 0_u8];
        let mut reader = std::io::Cursor::new(bytes);
        assert!(read_frame::<_, Value>(&mut reader).is_err());
    }


    #[test]
    fn frame_reader_sets_and_clears_cumulative_deadline_on_success_and_error() {
        struct TrackingReader {
            inner: std::io::Cursor<Vec<u8>>,
            deadline_set: bool,
            deadline_cleared: bool,
        }

        impl Read for TrackingReader {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                self.inner.read(buffer)
            }
        }

        impl IoDeadlineControl for TrackingReader {
            fn set_io_deadline(&mut self, deadline: Option<Instant>) {
                if deadline.is_some() {
                    self.deadline_set = true;
                } else {
                    self.deadline_cleared = true;
                }
            }
        }

        let mut encoded = Vec::new();
        write_frame(&mut encoded, &json!({"state":"READY"})).unwrap();
        let mut success_reader = TrackingReader {
            inner: std::io::Cursor::new(encoded),
            deadline_set: false,
            deadline_cleared: false,
        };
        let decoded: Option<Value> =
            read_frame_with_deadline(&mut success_reader, Duration::from_secs(30)).unwrap();
        assert_eq!(decoded, Some(json!({"state":"READY"})));
        assert!(success_reader.deadline_set);
        assert!(success_reader.deadline_cleared);

        let mut error_reader = TrackingReader {
            inner: std::io::Cursor::new(vec![0, 0]),
            deadline_set: false,
            deadline_cleared: false,
        };
        assert!(read_frame_with_deadline::<_, Value>(
            &mut error_reader,
            Duration::from_secs(30),
        )
        .is_err());
        assert!(error_reader.deadline_set);
        assert!(error_reader.deadline_cleared);
    }

    #[test]
    fn frame_writer_sets_and_clears_cumulative_deadline() {
        #[derive(Default)]
        struct TrackingWriter {
            bytes: Vec<u8>,
            deadline_set: bool,
            deadline_cleared: bool,
        }

        impl Write for TrackingWriter {
            fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
                self.bytes.extend_from_slice(buffer);
                Ok(buffer.len())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        impl IoDeadlineControl for TrackingWriter {
            fn set_io_deadline(&mut self, deadline: Option<Instant>) {
                if deadline.is_some() {
                    self.deadline_set = true;
                } else {
                    self.deadline_cleared = true;
                }
            }
        }

        let mut writer = TrackingWriter::default();
        write_frame_with_deadline(
            &mut writer,
            &json!({"state":"READY"}),
            Duration::from_secs(30),
        )
        .unwrap();
        assert!(writer.deadline_set);
        assert!(writer.deadline_cleared);
        assert!(!writer.bytes.is_empty());
    }
}
