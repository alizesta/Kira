//! Explicit errors for storage, validation, and recovery.
use std::{fmt, io};

#[derive(Debug)]
pub enum MemoryError {
    InvalidCharacterId(String),
    InvalidFactId,
    FactNotFound(String),
    InvalidInput(&'static str),
    CharacterMismatch { expected: String, actual: String },
    SchemaVersion { found: i64, supported: i64 },
    CorruptDatabase(String),
    RecoveryUnavailable(String),
    JournalMode { expected: String, actual: String },
    Sqlite(rusqlite::Error),
    Io(io::Error),
    Json(serde_json::Error),
    Regex(String),
    LockPoisoned,
}

impl fmt::Display for MemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCharacterId(value) => write!(f, "invalid character id: {value}"),
            Self::InvalidFactId => f.write_str("invalid fact id"),
            Self::FactNotFound(id) => write!(f, "memory fact not found: {id}"),
            Self::InvalidInput(message) => write!(f, "invalid memory input: {message}"),
            Self::CharacterMismatch { expected, actual } => write!(
                f,
                "memory database character mismatch: expected {expected}, found {actual}"
            ),
            Self::SchemaVersion { found, supported } => write!(
                f,
                "unsupported memory schema version {found}; supported version is {supported}"
            ),
            Self::CorruptDatabase(message) => write!(f, "memory database is corrupt: {message}"),
            Self::RecoveryUnavailable(message) => {
                write!(f, "memory recovery unavailable: {message}")
            }
            Self::JournalMode { expected, actual } => write!(
                f,
                "SQLite journal mode mismatch: expected {expected}, found {actual}"
            ),
            Self::Sqlite(error) => write!(f, "memory SQLite error: {error}"),
            Self::Io(error) => write!(f, "memory filesystem error: {error}"),
            Self::Json(error) => write!(f, "memory JSON error: {error}"),
            Self::Regex(error) => write!(f, "memory extraction pattern error: {error}"),
            Self::LockPoisoned => f.write_str("memory writer lock is poisoned"),
        }
    }
}

impl std::error::Error for MemoryError {}
impl From<rusqlite::Error> for MemoryError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sqlite(value)
    }
}

impl From<io::Error> for MemoryError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<regex::Error> for MemoryError {
    fn from(value: regex::Error) -> Self {
        Self::Regex(value.to_string())
    }
}

impl From<serde_json::Error> for MemoryError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

impl From<kira_core::CoreError> for MemoryError {
    fn from(value: kira_core::CoreError) -> Self {
        match value {
            kira_core::CoreError::InvalidCharacterId(id) => Self::InvalidCharacterId(id),
            kira_core::CoreError::InvalidTimestamp(message) => Self::InvalidInput(message),
            kira_core::CoreError::InvalidContract(message) => Self::InvalidInput(message),
            kira_core::CoreError::Sqlite(error) => Self::Sqlite(error),
            kira_core::CoreError::Io(error) => Self::Io(error),
            kira_core::CoreError::Integrity(message) => Self::CorruptDatabase(message),
            kira_core::CoreError::SchemaVersion { found, supported } => {
                Self::SchemaVersion { found, supported }
            }
            kira_core::CoreError::CharacterMismatch { expected, actual } => {
                Self::CharacterMismatch { expected, actual }
            }
            kira_core::CoreError::JournalMode { expected, actual } => {
                Self::JournalMode { expected, actual }
            }
        }
    }
}
