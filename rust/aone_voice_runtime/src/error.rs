use std::fmt::{Display, Formatter};
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    InvalidConfiguration(&'static str), InvalidBuffer(&'static str), UnsupportedFormat(&'static str),
    DeviceUnavailable(String), DeviceFailure(String), EngineFailure(String),
    QueueFull, QueueEmpty, InvalidState(&'static str), Cancelled { turn_epoch: u64 },
}
pub type AudioResult<T> = Result<T, AudioError>;
impl Display for AudioError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidConfiguration(s) => write!(f, "invalid audio configuration: {s}"),
            Self::InvalidBuffer(s) => write!(f, "invalid audio buffer: {s}"),
            Self::UnsupportedFormat(s) => write!(f, "unsupported audio format: {s}"),
            Self::DeviceUnavailable(s) => write!(f, "audio device unavailable: {s}"),
            Self::DeviceFailure(s) => write!(f, "audio device failure: {s}"),
            Self::EngineFailure(s) => write!(f, "audio engine failure: {s}"),
            Self::QueueFull => f.write_str("audio queue is full"), Self::QueueEmpty => f.write_str("audio queue is empty"),
            Self::InvalidState(s) => write!(f, "invalid runtime state: {s}"),
            Self::Cancelled { turn_epoch } => write!(f, "audio turn {turn_epoch} was cancelled"),
        }
    }
}
impl std::error::Error for AudioError {}
