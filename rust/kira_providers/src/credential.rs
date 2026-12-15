//! Credential availability, remote validation and request-scoped secret ownership.
//! Local vault state is intentionally independent from provider HTTP validation.

use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialAvailability {
    NotConfigured,
    Available,
    UnreadableForThisUser,
    VaultUnavailable,
}

impl CredentialAvailability {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Available => "available",
            Self::UnreadableForThisUser => "unreadable_for_this_user",
            Self::VaultUnavailable => "vault_unavailable",
        }
    }

    pub fn error_kind(self) -> Option<&'static str> {
        match self {
            Self::Available => None,
            Self::NotConfigured => Some(KIND_NOT_CONFIGURED),
            Self::UnreadableForThisUser => Some(KIND_UNREADABLE),
            Self::VaultUnavailable => Some(KIND_VAULT_UNAVAILABLE),
        }
    }

    pub fn message_en(self, provider: &str) -> String {
        match self {
            Self::NotConfigured => format!("No API key is set for {provider}."),
            Self::Available => format!("The {provider} key is available locally."),
            Self::UnreadableForThisUser => format!(
                "The saved {provider} key cannot be read by this Windows user; enter it again."
            ),
            Self::VaultUnavailable => format!("The local credential vault for {provider} is unavailable."),
        }
    }

    pub fn message_fa(self, provider: &str) -> String {
        match self {
            Self::NotConfigured => format!("برای {provider} هنوز کلید API وارد نشده است."),
            Self::Available => format!("کلید {provider} از مخزن محلی قابل خواندن است."),
            Self::UnreadableForThisUser => format!(
                "کلید ذخیره‌شدهٔ {provider} با این کاربر ویندوز قابل خواندن نیست؛ دوباره وارد کنید."
            ),
            Self::VaultUnavailable => format!("مخزن محلی اعتبارنامهٔ {provider} در دسترس نیست."),
        }
    }

    pub fn into_error(self, provider: &str) -> Option<kira_chat::retry::ProviderError> {
        let kind = self.error_kind()?;
        Some(kira_chat::retry::ProviderError::new(
            kind,
            &self.message_en(provider),
            matches!(self, Self::VaultUnavailable),
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderValidation {
    Unknown,
    Accepted,
    RejectedByProvider,
    RateLimited,
    Unreachable,
}

impl ProviderValidation {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Accepted => "accepted",
            Self::RejectedByProvider => "rejected_by_provider",
            Self::RateLimited => "rate_limited",
            Self::Unreachable => "unreachable",
        }
    }
}

/// Non-Clone, non-serializable plaintext credential valid for one provider request.
/// Its allocation is overwritten when dropped and its Debug output is always redacted.
pub struct SecretLease {
    bytes: Zeroizing<Vec<u8>>,
}

impl SecretLease {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes: Zeroizing::new(bytes) }
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.as_slice()
    }

    pub fn as_str(&self) -> Result<&str, std::str::Utf8Error> {
        std::str::from_utf8(self.as_bytes())
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

impl std::fmt::Debug for SecretLease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretLease([REDACTED])")
    }
}

pub const KIND_NOT_CONFIGURED: &str = "credential_not_configured";
pub const KIND_UNREADABLE: &str = "credential_unreadable";
pub const KIND_VAULT_UNAVAILABLE: &str = "credential_vault_unavailable";
pub const KIND_REJECTED: &str = "credential_rejected";
pub const KIND_UNREACHABLE: &str = "provider_unreachable";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_lease_debug_is_redacted_and_secret_is_borrowed() {
        let lease = SecretLease::new(b"credential-value".to_vec());
        assert_eq!(lease.as_bytes(), b"credential-value");
        assert_eq!(lease.as_str(), Ok("credential-value"));
        assert!(!format!("{lease:?}").contains("credential-value"));
    }

    #[test]
    fn credential_availability_has_distinct_local_codes() {
        let values = [
            CredentialAvailability::NotConfigured,
            CredentialAvailability::Available,
            CredentialAvailability::UnreadableForThisUser,
            CredentialAvailability::VaultUnavailable,
        ];
        let mut codes: Vec<_> = values.iter().map(|value| value.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), values.len());
        for value in values {
            assert!(value.message_en("Acme").contains("Acme"));
            assert!(value.message_fa("Acme").contains("Acme"));
        }
    }

    #[test]
    fn only_local_vault_failures_become_provider_errors() {
        assert!(CredentialAvailability::Available.into_error("Acme").is_none());
        assert_eq!(
            CredentialAvailability::NotConfigured.into_error("Acme").unwrap().kind,
            KIND_NOT_CONFIGURED
        );
        assert_eq!(
            CredentialAvailability::UnreadableForThisUser.into_error("Acme").unwrap().kind,
            KIND_UNREADABLE
        );
        assert!(CredentialAvailability::VaultUnavailable.into_error("Acme").unwrap().retryable);
    }

    #[test]
    fn remote_validation_has_an_independent_state_space() {
        let values = [
            ProviderValidation::Unknown,
            ProviderValidation::Accepted,
            ProviderValidation::RejectedByProvider,
            ProviderValidation::RateLimited,
            ProviderValidation::Unreachable,
        ];
        let mut codes: Vec<_> = values.iter().map(|value| value.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), values.len());
    }
}
