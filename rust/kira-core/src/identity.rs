use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

/// A validated, stable character scope shared by all Rust domains.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize)]
#[serde(transparent)]
pub struct CharacterId(String);

impl<'de> Deserialize<'de> for CharacterId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

impl CharacterId {
    /// Accepts the existing emotion-domain contract: 1–80 safe ASCII characters.
    /// Memory's narrower kira/ren/mika allowlist remains enforced by MemoryStore.
    pub fn new(value: impl Into<String>) -> Result<Self, CoreError> {
        let value = value.into();
        let valid = !value.is_empty()
            && value.len() <= 80
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        if !valid {
            return Err(CoreError::InvalidCharacterId(value));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CharacterId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug)]
pub enum CoreError {
    InvalidCharacterId(String),
    InvalidTimestamp(&'static str),
    InvalidContract(&'static str),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCharacterId(_) => f.write_str("InvalidId"),
            Self::InvalidTimestamp(message) => f.write_str(message),
            Self::InvalidContract(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for CoreError {}

