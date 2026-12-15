//! Shared zeroizing credential buffers.
//!
//! This module is deliberately below Application and Provider so both domains and the Host
//! adapters use one move-only plaintext representation.

use std::fmt;
use zeroize::Zeroizing;

/// Windows Credential Manager generic-credential blob limit, in bytes.
pub const MAX_CREDENTIAL_BYTES: usize = 2_560;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecretBufferError {
    Empty,
    TooLarge,
}

impl fmt::Display for SecretBufferError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "credential is empty",
            Self::TooLarge => "credential exceeds the 2560-byte limit",
        })
    }
}

impl std::error::Error for SecretBufferError {}

fn validate_secret_length(length: usize) -> Result<(), SecretBufferError> {
    if length == 0 {
        Err(SecretBufferError::Empty)
    } else if length > MAX_CREDENTIAL_BYTES {
        Err(SecretBufferError::TooLarge)
    } else {
        Ok(())
    }
}

/// Plaintext staged for one vault write. It cannot be cloned or serialized and is zeroized on drop.
pub struct SecretBytes(Zeroizing<Vec<u8>>);

impl SecretBytes {
    pub fn new(bytes: Vec<u8>) -> Result<Self, SecretBufferError> {
        // Wrap first so rejected/oversized input is zeroized on every early-return path.
        let bytes = Zeroizing::new(bytes);
        validate_secret_length(bytes.len())?;
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_slice()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretBytes([REDACTED])")
    }
}

/// Plaintext returned for one operation/request. It cannot be cloned or serialized and is
/// zeroized on drop. Vault adapters must enforce the same 2560-byte bound before construction.
pub struct SecretLease(Zeroizing<Vec<u8>>);

impl SecretLease {
    pub fn new(bytes: Vec<u8>) -> Result<Self, SecretBufferError> {
        // Wrap first so rejected/oversized input is zeroized on every early-return path.
        let bytes = Zeroizing::new(bytes);
        validate_secret_length(bytes.len())?;
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_slice()
    }

    pub fn as_str(&self) -> Result<&str, std::str::Utf8Error> {
        std::str::from_utf8(self.as_bytes())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretLease([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_buffers_are_redacted_and_bounded_in_bytes() {
        let bytes = SecretBytes::new(vec![0xC3; MAX_CREDENTIAL_BYTES]).unwrap();
        let lease = SecretLease::new(vec![0xC3; MAX_CREDENTIAL_BYTES]).unwrap();
        assert_eq!(bytes.len(), MAX_CREDENTIAL_BYTES);
        assert_eq!(lease.len(), MAX_CREDENTIAL_BYTES);
        assert!(!format!("{bytes:?}").contains("C3"));
        assert!(!format!("{lease:?}").contains("C3"));
        assert_eq!(
            SecretBytes::new(vec![b'x'; MAX_CREDENTIAL_BYTES + 1]).unwrap_err(),
            SecretBufferError::TooLarge
        );
        assert_eq!(
            SecretLease::new(vec![b'x'; MAX_CREDENTIAL_BYTES + 1]).unwrap_err(),
            SecretBufferError::TooLarge
        );
        assert_eq!(SecretBytes::new(Vec::new()).unwrap_err(), SecretBufferError::Empty);
        assert_eq!(SecretLease::new(Vec::new()).unwrap_err(), SecretBufferError::Empty);
    }

    #[test]
    fn secret_lease_exposes_borrowed_utf8_without_creating_a_string_copy() {
        let lease = SecretLease::new(b"credential-value".to_vec()).unwrap();
        assert_eq!(lease.as_bytes(), b"credential-value");
        assert_eq!(lease.as_str(), Ok("credential-value"));
    }
}
