//! Credential availability, remote validation and request-scoped secret ownership.
//! Local vault state is intentionally independent from provider HTTP validation.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialAvailability {
    NotConfigured,
    Available,
    UnreadableForThisUser,
    NeedsReentry,
    VaultUnavailable,
}

impl CredentialAvailability {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Available => "available",
            Self::UnreadableForThisUser => "unreadable_for_this_user",
            Self::NeedsReentry => "needs_reentry",
            Self::VaultUnavailable => "vault_unavailable",
        }
    }

    pub fn error_kind(self) -> Option<&'static str> {
        match self {
            Self::Available => None,
            Self::NotConfigured => Some(KIND_NOT_CONFIGURED),
            Self::UnreadableForThisUser => Some(KIND_UNREADABLE),
            Self::NeedsReentry => Some(KIND_REENTRY_REQUIRED),
            Self::VaultUnavailable => Some(KIND_VAULT_UNAVAILABLE),
        }
    }

    pub fn message_en(self, provider: &str) -> String {
        match self {
            Self::NotConfigured => format!("No API key is set for {provider}."),
            Self::Available => format!("The {provider} key is available locally."),
            Self::UnreadableForThisUser => format!(
                "The saved {provider} credential is unreadable by the current Windows user."
            ),
            Self::NeedsReentry => format!(
                "The saved {provider} key is still in the retired DPAPI Settings format and was not migrated into Windows Credential Manager; enter it again."
            ),
            Self::VaultUnavailable => format!("The local credential vault for {provider} is unavailable."),
        }
    }

    pub fn message_fa(self, provider: &str) -> String {
        match self {
            Self::NotConfigured => format!("برای {provider} هنوز کلید API وارد نشده است."),
            Self::Available => format!("کلید {provider} از مخزن محلی قابل خواندن است."),
            Self::UnreadableForThisUser => format!(
                "اعتبارنامهٔ {provider} در مخزن ویندوز با حساب فعلی قابل خواندن نیست."
            ),
            Self::NeedsReentry => format!(
                "کلید قدیمی {provider} هنوز با قالب DPAPI در تنظیمات است و به Windows Credential Manager منتقل نشده؛ آن را دوباره وارد کنید."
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

/// Shared move-only, zeroizing request lease used by App, Host and Provider adapters.
pub use kira_core::credentials::SecretLease;

pub const KIND_NOT_CONFIGURED: &str = "credential_not_configured";
pub const KIND_UNREADABLE: &str = "credential_unreadable";
pub const KIND_REENTRY_REQUIRED: &str = "credential_reentry_required";
pub const KIND_VAULT_UNAVAILABLE: &str = "credential_vault_unavailable";
pub const KIND_REJECTED: &str = "credential_rejected";
pub const KIND_UNREACHABLE: &str = "provider_unreachable";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_lease_debug_is_redacted_and_secret_is_borrowed() {
        let lease = SecretLease::new(b"credential-value".to_vec()).unwrap();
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
            CredentialAvailability::NeedsReentry,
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
        assert_eq!(
            CredentialAvailability::NeedsReentry.into_error("Acme").unwrap().kind,
            KIND_REENTRY_REQUIRED
        );
        assert!(!CredentialAvailability::NeedsReentry.into_error("Acme").unwrap().retryable);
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
