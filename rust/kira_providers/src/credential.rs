//! Distinct credential states (SEC-001). One enum, separate error codes and bilingual
//! messages that name the provider. Messages never contain keys, URLs or response bodies.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialState {
    NotConfigured,
    Configured,
    UnreadableForThisUser,
    RejectedByProvider,
    ProviderUnreachable,
}

/// Secret text whose owned buffer is overwritten when it leaves scope.
/// Debug output is always redacted; callers should expose only as_str() to a transport.
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn trimmed(self) -> Self {
        Self(self.0.trim().to_owned())
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretString([REDACTED])")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        // SAFETY: this type exclusively owns the String buffer and does not
        // expose mutable aliases. Volatile writes prevent dead-store removal.
        let bytes = unsafe { self.0.as_mut_vec() };
        for byte in bytes {
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
    }
}

pub const KIND_NOT_CONFIGURED: &str = "credential_not_configured";
pub const KIND_UNREADABLE: &str = "credential_unreadable";
pub const KIND_REJECTED: &str = "credential_rejected";
pub const KIND_UNREACHABLE: &str = "provider_unreachable";

impl CredentialState {
    /// Stable machine code (also the settings/UI state name).
    pub fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Configured => "configured",
            Self::UnreadableForThisUser => "unreadable_for_this_user",
            Self::RejectedByProvider => "rejected_by_provider",
            Self::ProviderUnreachable => "provider_unreachable",
        }
    }

    /// `ProviderError::kind` for failing states; `None` for `Configured`.
    pub fn error_kind(self) -> Option<&'static str> {
        match self {
            Self::Configured => None,
            Self::NotConfigured => Some(KIND_NOT_CONFIGURED),
            Self::UnreadableForThisUser => Some(KIND_UNREADABLE),
            Self::RejectedByProvider => Some(KIND_REJECTED),
            Self::ProviderUnreachable => Some(KIND_UNREACHABLE),
        }
    }

    pub fn message_en(self, provider: &str) -> String {
        match self {
            Self::Configured => format!("The {provider} key is saved."),
            Self::NotConfigured => format!("No API key is set for {provider}."),
            Self::UnreadableForThisUser => format!(
                "The saved {provider} key cannot be read by this Windows user; enter it again."
            ),
            Self::RejectedByProvider => format!("{provider} rejected the saved API key."),
            Self::ProviderUnreachable => format!("{provider} could not be reached."),
        }
    }

    pub fn message_fa(self, provider: &str) -> String {
        match self {
            Self::Configured => format!("کلید {provider} ذخیره شده است."),
            Self::NotConfigured => format!("برای {provider} هنوز کلید API وارد نشده است."),
            Self::UnreadableForThisUser => format!(
                "کلید ذخیره‌شدهٔ {provider} با این کاربر ویندوز قابل خواندن نیست؛ دوباره وارد کنید."
            ),
            Self::RejectedByProvider => format!("{provider} کلید API ذخیره‌شده را نپذیرفت."),
            Self::ProviderUnreachable => format!("اتصال به {provider} برقرار نشد."),
        }
    }

    pub fn into_error(self, provider: &str) -> Option<kira_chat::retry::ProviderError> {
        let kind = self.error_kind()?;
        let retryable = matches!(self, Self::ProviderUnreachable);
        Some(kira_chat::retry::ProviderError::new(kind, &self.message_en(provider), retryable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_string_debug_output_is_redacted() {
        let secret = SecretString::new("credential-value".to_owned());
        assert_eq!(secret.as_str(), "credential-value");
        assert!(!format!("{secret:?}").contains("credential-value"));
    }

    const ALL: [CredentialState; 5] = [
        CredentialState::NotConfigured,
        CredentialState::Configured,
        CredentialState::UnreadableForThisUser,
        CredentialState::RejectedByProvider,
        CredentialState::ProviderUnreachable,
    ];

    #[test]
    fn every_state_has_distinct_code_and_names_the_provider() {
        let mut codes: Vec<_> = ALL.iter().map(|s| s.code()).collect();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), ALL.len());
        for s in ALL {
            assert!(s.message_en("Acme").contains("Acme"));
            assert!(s.message_fa("Acme").contains("Acme"));
            assert_ne!(s.code(), "auth");
        }
    }

    #[test]
    fn failing_states_map_to_distinct_error_kinds() {
        assert!(CredentialState::Configured.into_error("A").is_none());
        let kinds: Vec<_> = ALL.iter().filter_map(|s| s.error_kind()).collect();
        assert_eq!(kinds.len(), 4);
        let mut d = kinds.clone();
        d.sort();
        d.dedup();
        assert_eq!(d.len(), 4);
        assert!(!kinds.contains(&"auth"));
        let e = CredentialState::ProviderUnreachable.into_error("A").unwrap_or_else(|| unreachable!());
        assert!(e.retryable);
        let e = CredentialState::UnreadableForThisUser.into_error("A").unwrap_or_else(|| unreachable!());
        assert!(!e.retryable);
    }
}
