//! KSE independent recovery supervisor prototype.
//!
//! Authenticated health, rollback and candidate-health reporting are available
//! through the protected service. Candidate activation requires an elevated
//! Administrators token. Arbitrary execution, direct restore, network egress and
//! secret leasing remain fail-closed pending Windows runtime verification.

pub mod audit;
pub mod deployment;
pub mod ipc;
pub mod path_policy;
pub mod recovery;
pub mod supervisor;
#[cfg(windows)]
pub mod windows_pipe;
#[cfg(windows)]
pub mod windows_audit;
#[cfg(windows)]
pub mod windows_service;
#[cfg(windows)]
pub mod windows_sandbox;
#[cfg(windows)]
pub mod windows_deployment;

use std::io;

pub type Result<T> = std::result::Result<T, SupervisorError>;

#[derive(Debug)]
pub enum SupervisorError {
    Io(io::Error),
    Json(serde_json::Error),
    InvalidProtocol(&'static str),
    AuthenticationFailed,
    SequenceViolation,
    FrameTooLarge,
    InvalidInput(&'static str),
    UnsafePath,
    IntegrityFailure(&'static str),
    ProfileUnavailable(&'static str),
}

impl std::fmt::Display for SupervisorError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(_) => formatter.write_str("supervisor I/O failure"),
            Self::Json(_) => formatter.write_str("supervisor protocol serialization failure"),
            Self::InvalidProtocol(message) => write!(formatter, "invalid supervisor protocol: {message}"),
            Self::AuthenticationFailed => formatter.write_str("supervisor peer authentication failed"),
            Self::SequenceViolation => formatter.write_str("supervisor message sequence violation"),
            Self::FrameTooLarge => formatter.write_str("supervisor frame exceeds the configured limit"),
            Self::InvalidInput(message) => write!(formatter, "invalid supervisor input: {message}"),
            Self::UnsafePath => formatter.write_str("supervisor rejected an unsafe path"),
            Self::IntegrityFailure(message) => write!(formatter, "supervisor integrity check failed: {message}"),
            Self::ProfileUnavailable(message) => write!(formatter, "supervisor profile unavailable: {message}"),
        }
    }
}

impl std::error::Error for SupervisorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for SupervisorError {
    fn from(error: io::Error) -> Self { Self::Io(error) }
}

impl From<serde_json::Error> for SupervisorError {
    fn from(error: serde_json::Error) -> Self { Self::Json(error) }
}
