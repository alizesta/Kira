//! Application-owned credential vault contract.
//! Concrete operating-system APIs belong to Host; this module contains no platform code.

use std::fmt;
pub use kira_core::credentials::{
    SecretBufferError, SecretBytes, SecretLease, MAX_CREDENTIAL_BYTES,
};

/// Canonical, validated OS-vault target. Callers cannot inject arbitrary target names.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CredentialTarget(String);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuiltinCredentialKind {
    Google,
    Tavily,
    OpenAi,
    Anthropic,
}

impl BuiltinCredentialKind {
    fn id(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Tavily => "tavily",
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
        }
    }
}

impl CredentialTarget {
    pub fn provider(provider_id: &str) -> Result<Self, CredentialVaultError> {
        let normalized = provider_id.to_ascii_lowercase();
        if normalized.is_empty()
            || normalized.len() > 128
            || !normalized.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || byte == b'-'
                    || byte == b'_'
            })
        {
            return Err(CredentialVaultError::InvalidTarget);
        }
        Ok(Self(format!("kira:provider:{normalized}")))
    }

    pub fn builtin(kind: BuiltinCredentialKind) -> Self {
        match kind {
            BuiltinCredentialKind::Tavily => Self("kira:tavily".to_owned()),
            BuiltinCredentialKind::Google => Self("kira:provider:google".to_owned()),
            BuiltinCredentialKind::OpenAi => Self("kira:provider:openai".to_owned()),
            BuiltinCredentialKind::Anthropic => Self("kira:provider:anthropic".to_owned()),
        }
    }

    /// The target contains only a validated provider identifier, never credential material.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CredentialVaultError {
    NotFound,
    AccessDenied,
    Unreadable,
    Unavailable,
    InvalidTarget,
    EmptySecret,
    TooLarge,
}

impl CredentialVaultError {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::AccessDenied => "access_denied",
            Self::Unreadable => "unreadable",
            Self::Unavailable => "unavailable",
            Self::InvalidTarget => "invalid_target",
            Self::EmptySecret => "empty_secret",
            Self::TooLarge => "too_large",
        }
    }
}

impl fmt::Display for CredentialVaultError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.code())
    }
}

impl std::error::Error for CredentialVaultError {}

/// One credential owner for the application. Implementations must make remove idempotent,
/// return bounded data, and never put plaintext in diagnostics or error strings.
pub trait CredentialVault: Send + Sync {
    fn store(
        &self,
        target: &CredentialTarget,
        secret: SecretBytes,
    ) -> Result<(), CredentialVaultError>;

    fn read(
        &self,
        target: &CredentialTarget,
    ) -> Result<SecretLease, CredentialVaultError>;

    fn remove(&self, target: &CredentialTarget) -> Result<(), CredentialVaultError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_targets_are_validated_and_namespaced() {
        assert_eq!(
            CredentialTarget::provider("My-Provider_2").unwrap().as_str(),
            "kira:provider:my-provider_2"
        );
        assert_eq!(
            CredentialTarget::builtin(BuiltinCredentialKind::Tavily).as_str(),
            "kira:tavily"
        );
        for invalid in ["", "../escape", "has/slash", "has space"] {
            assert_eq!(
                CredentialTarget::provider(invalid),
                Err(CredentialVaultError::InvalidTarget)
            );
        }
        let too_long = "x".repeat(129);
        assert_eq!(
            CredentialTarget::provider(&too_long),
            Err(CredentialVaultError::InvalidTarget)
        );
    }

    #[test]
    fn access_denied_has_a_distinct_safe_error_code() {
        assert_eq!(CredentialVaultError::AccessDenied.code(), "access_denied");
        assert!(!CredentialVaultError::AccessDenied.to_string().contains("secret"));
    }

    #[test]
    fn secret_buffers_are_redacted_in_debug() {
        let bytes = SecretBytes::new(b"secret-canary".to_vec()).unwrap();
        let lease = SecretLease::new(b"secret-canary".to_vec()).unwrap();
        assert!(!format!("{bytes:?}").contains("secret-canary"));
        assert!(!format!("{lease:?}").contains("secret-canary"));
    }

    #[test]
    fn secret_buffers_expose_borrowed_bytes_only() {
        let bytes = SecretBytes::new(b"credential".to_vec()).unwrap();
        let lease = SecretLease::new(bytes.as_bytes().to_vec()).unwrap();
        assert_eq!(bytes.as_bytes(), b"credential");
        assert_eq!(lease.as_bytes(), b"credential");
    }
}
