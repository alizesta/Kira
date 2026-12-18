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

impl CredentialTarget {
    /// One Google API key per Credential Manager entry.
    pub fn google_key_slot(index: usize) -> Result<Self, CredentialVaultError> {
        if !(1..=1024).contains(&index) { return Err(CredentialVaultError::InvalidTarget); }
        Ok(Self(format!("kira:provider:google:key:{index:04}")))
    }
    pub fn google_keyset_marker() -> Self {
        Self("kira:provider:google:keyset:v1".to_owned())
    }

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

    /// Resolve a supported Settings credential field to its canonical OS-vault target.
    /// Arbitrary Settings keys are never accepted as Credential Manager target names.
    pub fn for_settings_field(field: &str) -> Result<Self, CredentialVaultError> {
        if field == "tavily_api_key" {
            return Ok(Self::builtin(BuiltinCredentialKind::Tavily));
        }
        if field == "google_api_key" {
            return Ok(Self::builtin(BuiltinCredentialKind::Google));
        }
        let provider_id = field
            .strip_prefix("providers.")
            .and_then(|value| value.strip_suffix(".api_key"))
            .ok_or(CredentialVaultError::InvalidTarget)?;
        Self::provider(provider_id)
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
    fn settings_fields_resolve_only_to_canonical_targets() {
        assert_eq!(
            CredentialTarget::for_settings_field("tavily_api_key")
                .expect("Tavily target").as_str(),
            "kira:tavily"
        );
        assert_eq!(
            CredentialTarget::for_settings_field("google_api_key")
                .expect("Google target").as_str(),
            "kira:provider:google"
        );
        assert_eq!(
            CredentialTarget::for_settings_field("providers.My-Provider.api_key")
                .expect("provider target").as_str(),
            "kira:provider:my-provider"
        );
        assert_eq!(
            CredentialTarget::for_settings_field("providers.other.secret"),
            Err(CredentialVaultError::InvalidTarget)
        );
        assert_eq!(
            CredentialTarget::for_settings_field("settings.api_key"),
            Err(CredentialVaultError::InvalidTarget)
        );
    }

    #[test]
    fn google_key_slots_are_independent_bounded_targets() {
        assert_eq!(
            CredentialTarget::google_key_slot(1).unwrap().as_str(),
            "kira:provider:google:key:0001"
        );
        assert_eq!(
            CredentialTarget::google_key_slot(1024).unwrap().as_str(),
            "kira:provider:google:key:1024"
        );
        assert_eq!(
            CredentialTarget::google_keyset_marker().as_str(),
            "kira:provider:google:keyset:v1"
        );
        assert_eq!(CredentialTarget::google_key_slot(0), Err(CredentialVaultError::InvalidTarget));
        assert_eq!(CredentialTarget::google_key_slot(1025), Err(CredentialVaultError::InvalidTarget));
    }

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
