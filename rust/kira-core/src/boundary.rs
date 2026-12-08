//! Application/domain boundary vocabulary (KRP-012): the bounded contexts, the error-translation
//! rule and the repository port every domain store implements. Pure contracts: no I/O, no globals.

use crate::kernel::{CorrelationId, ErrorEnvelope};
use crate::{CharacterId, CoreError};
use serde::{Deserialize, Serialize};

/// The bounded contexts of the Rust core. Each has one owner; cross-context calls go through ports.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundedContext {
    Identity,
    Settings,
    Chat,
    Harness,
    Capabilities,
    Memory,
    Emotion,
    Voice,
    Vision,
    Research,
    Kode,
    Diagnostics,
}

impl BoundedContext {
    pub const ALL: [BoundedContext; 12] = [
        Self::Identity,
        Self::Settings,
        Self::Chat,
        Self::Harness,
        Self::Capabilities,
        Self::Memory,
        Self::Emotion,
        Self::Voice,
        Self::Vision,
        Self::Research,
        Self::Kode,
        Self::Diagnostics,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Settings => "settings",
            Self::Chat => "chat",
            Self::Harness => "harness",
            Self::Capabilities => "capabilities",
            Self::Memory => "memory",
            Self::Emotion => "emotion",
            Self::Voice => "voice",
            Self::Vision => "vision",
            Self::Research => "research",
            Self::Kode => "kode",
            Self::Diagnostics => "diagnostics",
        }
    }

    /// Whether data in this context is partitioned per character (Kira/Ren/Mika never share rows).
    pub const fn character_scoped(self) -> bool {
        matches!(
            self,
            Self::Chat | Self::Memory | Self::Emotion | Self::Voice | Self::Vision | Self::Research
        )
    }
}

/// Error translation rule: every domain/adapter error becomes a stable `ErrorEnvelope` at the boundary.
/// Source details stay private; only the code, safe message and retryability cross.
pub trait IntoEnvelope {
    fn code(&self) -> &'static str;
    fn safe_message(&self) -> &'static str;
    fn retryable(&self) -> bool {
        false
    }
    fn to_envelope(&self, correlation: Option<CorrelationId>) -> ErrorEnvelope {
        ErrorEnvelope::new(
            self.code(),
            self.safe_message(),
            self.retryable(),
            correlation,
        )
        .unwrap_or(ErrorEnvelope {
            code: "internal".into(),
            message: "internal error".into(),
            retryable: false,
            correlation_id: None,
        })
    }
}

impl IntoEnvelope for CoreError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidCharacterId(_) => "invalid_character_id",
            Self::InvalidTimestamp(_) => "invalid_timestamp",
            Self::InvalidContract(_) => "invalid_contract",
            #[cfg(feature = "sqlite")]
            _ => "storage",
        }
    }
    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidCharacterId(_) => "The character identifier is not valid.",
            Self::InvalidTimestamp(_) => "The timestamp is not valid.",
            Self::InvalidContract(_) => "The request does not satisfy the contract.",
            #[cfg(feature = "sqlite")]
            _ => "A storage operation failed.",
        }
    }
    fn retryable(&self) -> bool {
        #[cfg(feature = "sqlite")]
        if matches!(self, Self::Sqlite(_) | Self::Io(_)) {
            return true;
        }
        false
    }
}

/// A key that always carries its character; there is no way to build one from "the active tab".
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct ScopedKey<K> {
    pub character: CharacterId,
    pub key: K,
}

impl<K> ScopedKey<K> {
    pub fn new(character: CharacterId, key: K) -> Self {
        Self { character, key }
    }
}

/// Repository port implemented by outer adapters (SQLite etc.). Domain code depends only on this.
pub trait Repository<K, V> {
    type Error: IntoEnvelope;
    fn get(&self, key: &ScopedKey<K>) -> Result<Option<V>, Self::Error>;
    fn put(&mut self, key: ScopedKey<K>, value: V) -> Result<(), Self::Error>;
    fn remove(&mut self, key: &ScopedKey<K>) -> Result<bool, Self::Error>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Mem(HashMap<(String, u32), String>);

    impl Repository<u32, String> for Mem {
        type Error = CoreError;
        fn get(&self, k: &ScopedKey<u32>) -> Result<Option<String>, CoreError> {
            Ok(self.0.get(&(k.character.to_string(), k.key)).cloned())
        }
        fn put(&mut self, k: ScopedKey<u32>, v: String) -> Result<(), CoreError> {
            self.0.insert((k.character.to_string(), k.key), v);
            Ok(())
        }
        fn remove(&mut self, k: &ScopedKey<u32>) -> Result<bool, CoreError> {
            Ok(self.0.remove(&(k.character.to_string(), k.key)).is_some())
        }
    }

    #[test]
    fn characters_never_share_rows_through_the_port() {
        let (kira, ren) = (
            CharacterId::new("kira").unwrap(),
            CharacterId::new("ren").unwrap(),
        );
        let mut repo = Mem::default();
        repo.put(ScopedKey::new(kira.clone(), 1), "k".into())
            .unwrap();
        assert_eq!(repo.get(&ScopedKey::new(ren.clone(), 1)).unwrap(), None);
        assert_eq!(
            repo.get(&ScopedKey::new(kira.clone(), 1))
                .unwrap()
                .as_deref(),
            Some("k")
        );
        assert!(repo.remove(&ScopedKey::new(kira, 1)).unwrap());
    }

    #[test]
    fn errors_translate_to_safe_envelopes_without_leaking_the_source() {
        let e = CoreError::InvalidCharacterId("../secret".into()).to_envelope(None);
        assert_eq!(e.code, "invalid_character_id");
        assert!(!e.message.contains("secret"));
        assert!(!e.retryable);
    }

    #[test]
    fn contexts_are_unique_and_scoped_where_they_hold_character_data() {
        let names: std::collections::HashSet<_> =
            BoundedContext::ALL.iter().map(|c| c.as_str()).collect();
        assert_eq!(names.len(), BoundedContext::ALL.len());
        assert!(BoundedContext::Memory.character_scoped());
        assert!(!BoundedContext::Settings.character_scoped());
        assert_eq!(
            serde_json::to_string(&BoundedContext::Kode).unwrap(),
            "\"kode\""
        );
    }

    #[test]
    fn kernel_manifest_has_no_forbidden_dependencies() {
        let manifest = include_str!("../Cargo.toml");
        let deps = manifest.split("[dev-dependencies]").next().unwrap_or("");
        for forbidden in [
            "tauri",
            "reqwest",
            "pyo3",
            "tokio",
            "hyper",
            "windows",
            "kira_",
            "kira-emotional",
            "kira-memory",
        ] {
            assert!(
                !deps.contains(&format!("\n{forbidden}")),
                "kernel must not depend on {forbidden}"
            );
        }
    }
}
