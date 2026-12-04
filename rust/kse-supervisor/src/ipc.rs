use crate::{Result, SupervisorError};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use zeroize::Zeroize;
use std::io::{Read, Write};

pub const PROTOCOL_NAME: &str = "kse.supervisor.ipc";
pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_FRAME_BYTES: usize = 1_048_576;
const HMAC_BLOCK_BYTES: usize = 64;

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
}

impl Drop for LaunchSecret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl ClientHello {
    pub fn new(secret: &LaunchSecret, nonce: [u8; 32]) -> Self {
        let nonce_hex = encode_hex(&nonce);
        let mac = hmac_hex(
            secret.bytes(),
            b"KSE-IPC/1/client-hello\0",
            nonce_hex.as_bytes(),
        );
        Self {
            protocol: PROTOCOL_NAME.to_owned(),
            version: PROTOCOL_VERSION,
            nonce: nonce_hex,
            mac,
        }
    }
}

pub fn verify_client_hello(secret: &LaunchSecret, hello: &ClientHello) -> Result<ServerHello> {
    if hello.protocol != PROTOCOL_NAME || hello.version != PROTOCOL_VERSION {
        return Err(SupervisorError::InvalidProtocol("unsupported IPC protocol version"));
    }
    if hello.nonce.len() != 64 || !is_hex(&hello.nonce) {
        return Err(SupervisorError::InvalidProtocol("invalid IPC challenge nonce"));
    }
    let expected = hmac_hex(
        secret.bytes(),
        b"KSE-IPC/1/client-hello\0",
        hello.nonce.as_bytes(),
    );
    if !constant_time_hex_eq(&expected, &hello.mac) {
        return Err(SupervisorError::AuthenticationFailed);
    }
    let mac = hmac_hex(
        secret.bytes(),
        b"KSE-IPC/1/server-hello\0",
        hello.nonce.as_bytes(),
    );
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
    let expected = hmac_hex(
        secret.bytes(),
        b"KSE-IPC/1/server-hello\0",
        client_nonce.as_bytes(),
    );
    if !constant_time_hex_eq(&expected, &hello.mac) {
        return Err(SupervisorError::AuthenticationFailed);
    }
    Ok(())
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
    let mac = hmac_hex(secret.bytes(), direction.domain(), &encoded);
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
    let expected = hmac_hex(secret.bytes(), direction.domain(), &encoded);
    if !constant_time_hex_eq(&expected, &message.mac) {
        return Err(SupervisorError::AuthenticationFailed);
    }
    Ok(())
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

pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.is_empty() || bytes.len() > MAX_FRAME_BYTES {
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

fn hmac_hex(key: &[u8], domain: &[u8], message: &[u8]) -> String {
    let mut key_block = [0_u8; HMAC_BLOCK_BYTES];
    if key.len() > HMAC_BLOCK_BYTES {
        let digest = Sha256::digest(key);
        key_block[..digest.len()].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut inner_pad = [0x36_u8; HMAC_BLOCK_BYTES];
    let mut outer_pad = [0x5c_u8; HMAC_BLOCK_BYTES];
    for index in 0..HMAC_BLOCK_BYTES {
        inner_pad[index] ^= key_block[index];
        outer_pad[index] ^= key_block[index];
    }

    let mut inner = Vec::with_capacity(HMAC_BLOCK_BYTES + domain.len() + message.len());
    inner.extend_from_slice(&inner_pad);
    inner.extend_from_slice(domain);
    inner.extend_from_slice(message);
    let inner_digest = Sha256::digest(&inner);

    let mut outer = Vec::with_capacity(HMAC_BLOCK_BYTES + inner_digest.len());
    outer.extend_from_slice(&outer_pad);
    outer.extend_from_slice(&inner_digest);
    let digest = Sha256::digest(&outer);

    key_block.zeroize();
    inner_pad.zeroize();
    outer_pad.zeroize();
    inner.zeroize();
    outer.zeroize();
    encode_hex(&digest)
}

fn constant_time_hex_eq(expected: &str, supplied: &str) -> bool {
    if expected.len() != supplied.len() || !is_hex(supplied) {
        return false;
    }
    let mut difference = 0_u8;
    for (left, right) in expected.bytes().zip(supplied.bytes()) {
        difference |= left.to_ascii_lowercase() ^ right.to_ascii_lowercase();
    }
    difference == 0
}

fn is_hex(value: &str) -> bool {
    value.bytes().all(|byte| byte.is_ascii_hexdigit())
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
        let actual = hmac_hex(b"Jefe", b"", b"what do ya want for nothing?");
        assert_eq!(
            actual,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn handshake_authenticates_both_endpoints() {
        let secret = LaunchSecret::from_bytes([7_u8; 32]);
        let hello = ClientHello::new(&secret, [9_u8; 32]);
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
}
