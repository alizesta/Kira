//! Profile error type and its IPC envelope mapping.

#[allow(unused_imports)]
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    InvalidDefaultProfile,
    NotReady,
    LockPoisoned,
    InvalidProfile,
    UnknownProfile,
    CannotDeleteBuiltIn,
    CorruptRegistry,
    FutureSchema,
    ConcurrentUpdate,
    BackupVerification,
    AtomicReplace,
    Persistence,
    Serialization,
    CleanupPending,
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidDefaultProfile => "default character profile is invalid",
            Self::NotReady => "character profile service is not ready",
            Self::LockPoisoned => "character profile service lock is unavailable",
            Self::InvalidProfile => "character profile is invalid",
            Self::UnknownProfile => "character profile is not available",
            Self::CannotDeleteBuiltIn => "built-in character profile cannot be deleted",
            Self::CorruptRegistry => "character profile registry is corrupt",
            Self::FutureSchema => "character profile registry is newer than this application",
            Self::ConcurrentUpdate => "character profiles changed concurrently",
            Self::BackupVerification => "character profile backup verification failed",
            Self::AtomicReplace => "character profile replacement failed",
            Self::Persistence => "character profile persistence failed",
            Self::Serialization => "character profile serialization failed",
            Self::CleanupPending => "character profile data cleanup is pending",
        })
    }
}

impl std::error::Error for ProfileError {}

impl IntoEnvelope for ProfileError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidProfile | Self::InvalidDefaultProfile => "character.invalid",
            Self::NotReady => "app.not_ready",
            Self::LockPoisoned => "internal_error",
            Self::UnknownProfile => "character.not_found",
            Self::CannotDeleteBuiltIn => "character.protected",
            Self::CorruptRegistry | Self::FutureSchema => "character.registry",
            Self::ConcurrentUpdate => "character.conflict",
            Self::CleanupPending => "character.cleanup_pending",
            _ => "character.persistence",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidProfile | Self::InvalidDefaultProfile => {
                "The character profile is invalid."
            }
            Self::NotReady => "Character profiles are not ready yet.",
            Self::LockPoisoned => "Character profiles are temporarily unavailable.",
            Self::UnknownProfile => "The requested character profile is not available.",
            Self::CannotDeleteBuiltIn => "The built-in character cannot be deleted.",
            Self::CorruptRegistry => "Character profiles could not be loaded safely.",
            Self::FutureSchema => "Character profiles were created by a newer application version.",
            Self::ConcurrentUpdate => {
                "Character profiles changed in another operation; reload before retrying."
            }
            Self::CleanupPending => "The profile was removed; its private data cleanup is pending.",
            _ => "Character profiles could not be saved safely.",
        }
    }
}
