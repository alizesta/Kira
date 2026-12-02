use crate::{AudioError, AudioResult};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverflowPolicy { RejectNewest, DropOldestOnWorker }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnderrunPolicy { OutputSilence, RepeatLastFrame, ReportOnly }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeConfig {
    pub capture_queue_capacity: usize, pub playback_queue_capacity: usize,
    pub capture_overflow: OverflowPolicy, pub playback_overflow: OverflowPolicy,
    pub playback_underrun: UnderrunPolicy, pub max_frames_per_buffer: usize, pub max_channels: u16,
}
impl Default for RuntimeConfig {
    fn default() -> Self {
        Self { capture_queue_capacity: 16, playback_queue_capacity: 32, capture_overflow: OverflowPolicy::RejectNewest,
            playback_overflow: OverflowPolicy::RejectNewest, playback_underrun: UnderrunPolicy::OutputSilence,
            max_frames_per_buffer: 2048, max_channels: 2 }
    }
}
impl RuntimeConfig {
    pub fn validate(self) -> AudioResult<Self> {
        if self.capture_queue_capacity < 2 || self.playback_queue_capacity < 2 { return Err(AudioError::InvalidConfiguration("queue capacities must be at least two")); }
        if self.max_frames_per_buffer == 0 || self.max_channels == 0 { return Err(AudioError::InvalidConfiguration("buffer dimensions must be non-zero")); }
        self.max_frames_per_buffer.checked_mul(usize::from(self.max_channels)).ok_or(AudioError::InvalidConfiguration("sample capacity overflow"))?;
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_bounded() {
        let config = RuntimeConfig::default().validate().expect("default config");
        assert_eq!(config.capture_queue_capacity, 16);
        assert_eq!(config.playback_queue_capacity, 32);
        assert_eq!(config.playback_underrun, UnderrunPolicy::OutputSilence);
    }

    #[test]
    fn rejects_invalid_queue_capacity() {
        let config = RuntimeConfig { capture_queue_capacity: 1, ..RuntimeConfig::default() };
        assert!(config.validate().is_err());
    }
}
