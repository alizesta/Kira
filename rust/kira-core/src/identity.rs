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
    #[cfg(feature = "sqlite")]
    Sqlite(rusqlite::Error),
    #[cfg(feature = "sqlite")]
    Io(std::io::Error),
    #[cfg(feature = "sqlite")]
    Integrity(String),
    #[cfg(feature = "sqlite")]
    SchemaVersion {
        found: i64,
        supported: i64,
    },
    #[cfg(feature = "sqlite")]
    JournalMode {
        expected: String,
        actual: String,
    },
    #[cfg(feature = "sqlite")]
    CharacterMismatch {
        expected: String,
        actual: String,
    },
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCharacterId(_) => f.write_str("InvalidId"),
            Self::InvalidTimestamp(message) => f.write_str(message),
            Self::InvalidContract(message) => f.write_str(message),
            #[cfg(feature = "sqlite")]
            Self::Sqlite(error) => write!(f, "SQLite error: {error}"),
            #[cfg(feature = "sqlite")]
            Self::Io(error) => write!(f, "filesystem error: {error}"),
            #[cfg(feature = "sqlite")]
            Self::Integrity(message) => write!(f, "SQLite integrity check failed: {message}"),
            #[cfg(feature = "sqlite")]
            Self::SchemaVersion { found, supported } => write!(
                f,
                "database schema version {found} is newer than supported version {supported}"
            ),
            #[cfg(feature = "sqlite")]
            Self::JournalMode { expected, actual } => write!(
                f,
                "SQLite journal mode mismatch: expected {expected}, found {actual}"
            ),
            #[cfg(feature = "sqlite")]
            Self::CharacterMismatch { expected, actual } => write!(
                f,
                "database character mismatch: expected {expected}, found {actual}"
            ),
        }
    }
}

impl std::error::Error for CoreError {}

#[cfg(feature = "sqlite")]
impl From<rusqlite::Error> for CoreError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sqlite(value)
    }
}

#[cfg(feature = "sqlite")]
impl From<std::io::Error> for CoreError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}
