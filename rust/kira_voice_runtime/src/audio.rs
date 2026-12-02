use crate::{AudioError, AudioResult};
use std::num::{NonZeroU16, NonZeroU32};
use std::time::Instant;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SampleFormat { F32, I16 }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioSpec { sample_rate_hz: NonZeroU32, channels: NonZeroU16, format: SampleFormat }
impl AudioSpec {
    pub fn new(rate: u32, channels: u16, format: SampleFormat) -> AudioResult<Self> {
        Ok(Self {
            sample_rate_hz: NonZeroU32::new(rate).ok_or(AudioError::InvalidConfiguration("sample rate must be positive"))?,
            channels: NonZeroU16::new(channels).ok_or(AudioError::InvalidConfiguration("channel count must be positive"))?,
            format,
        })
    }
    pub const fn sample_rate_hz(self) -> u32 { self.sample_rate_hz.get() }
    pub const fn channels(self) -> u16 { self.channels.get() }
    pub const fn format(self) -> SampleFormat { self.format }
    pub fn samples_for_frames(self, frames: usize) -> AudioResult<usize> {
        frames.checked_mul(usize::from(self.channels())).ok_or(AudioError::InvalidConfiguration("sample count overflow"))
    }
    pub const fn bytes_per_sample(self) -> usize { match self.format { SampleFormat::F32 => 4, SampleFormat::I16 => 2 } }
}
#[derive(Debug)]
pub enum AudioBuffer {
    F32 { samples: Box<[f32]>, valid_samples: usize },
    I16 { samples: Box<[i16]>, valid_samples: usize },
}
impl AudioBuffer {
    pub fn new(format: SampleFormat, capacity: usize) -> Self {
        match format {
            SampleFormat::F32 => Self::F32 { samples: vec![0.0; capacity].into_boxed_slice(), valid_samples: 0 },
            SampleFormat::I16 => Self::I16 { samples: vec![0; capacity].into_boxed_slice(), valid_samples: 0 },
        }
    }
    pub fn format(&self) -> SampleFormat { match self { Self::F32 { .. } => SampleFormat::F32, Self::I16 { .. } => SampleFormat::I16 } }
    pub fn capacity_samples(&self) -> usize { match self { Self::F32 { samples, .. } => samples.len(), Self::I16 { samples, .. } => samples.len() } }
    pub fn valid_samples(&self) -> usize { match self { Self::F32 { valid_samples, .. } | Self::I16 { valid_samples, .. } => *valid_samples } }
    pub fn set_valid_samples(&mut self, count: usize) -> AudioResult<()> {
        if count > self.capacity_samples() { return Err(AudioError::InvalidBuffer("valid sample count exceeds capacity")); }
        match self { Self::F32 { valid_samples, .. } | Self::I16 { valid_samples, .. } => *valid_samples = count }
        Ok(())
    }
    pub fn f32(&self) -> AudioResult<&[f32]> {
        match self { Self::F32 { samples, valid_samples } => Ok(&samples[..*valid_samples]), Self::I16 { .. } => Err(AudioError::UnsupportedFormat("buffer is I16")) }
    }
    pub fn f32_capacity_mut(&mut self) -> AudioResult<&mut [f32]> {
        match self { Self::F32 { samples, .. } => Ok(samples), Self::I16 { .. } => Err(AudioError::UnsupportedFormat("buffer is I16")) }
    }
    pub fn i16(&self) -> AudioResult<&[i16]> {
        match self { Self::I16 { samples, valid_samples } => Ok(&samples[..*valid_samples]), Self::F32 { .. } => Err(AudioError::UnsupportedFormat("buffer is F32")) }
    }
    pub fn i16_capacity_mut(&mut self) -> AudioResult<&mut [i16]> {
        match self { Self::I16 { samples, .. } => Ok(samples), Self::F32 { .. } => Err(AudioError::UnsupportedFormat("buffer is F32")) }
    }
    pub fn clear(&mut self) {
        match self {
            Self::F32 { samples, valid_samples } => { samples.fill(0.0); *valid_samples = 0; }
            Self::I16 { samples, valid_samples } => { samples.fill(0); *valid_samples = 0; }
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameMetadata { pub sequence: u64, pub first_sample_index: u64, pub captured_at_ns: u64, pub turn_epoch: u64 }
#[derive(Debug)]
pub struct AudioFrame { pub spec: AudioSpec, pub metadata: FrameMetadata, pub buffer: AudioBuffer }
impl AudioFrame {
    pub fn new(spec: AudioSpec, metadata: FrameMetadata, buffer: AudioBuffer) -> AudioResult<Self> {
        if spec.format() != buffer.format() { return Err(AudioError::InvalidBuffer("spec and storage formats differ")); }
        if buffer.valid_samples() % usize::from(spec.channels()) != 0 { return Err(AudioError::InvalidBuffer("sample count is not channel aligned")); }
        Ok(Self { spec, metadata, buffer })
    }
    pub fn frame_count(&self) -> usize { self.buffer.valid_samples() / usize::from(self.spec.channels()) }
}
#[derive(Debug)]
pub struct SampleClock { origin: Instant, next_sample_index: u64, next_sequence: u64 }
impl Default for SampleClock { fn default() -> Self { Self::new() } }
impl SampleClock {
    pub fn new() -> Self { Self::with_origin(Instant::now()) }
    pub fn with_origin(origin: Instant) -> Self {
        Self { origin, next_sample_index: 0, next_sequence: 0 }
    }
    pub fn stamp(&mut self, frames: usize, turn_epoch: u64) -> AudioResult<FrameMetadata> {
        let count = u64::try_from(frames).map_err(|_| AudioError::InvalidConfiguration("frame count exceeds clock range"))?;
        let first_sample_index = self.next_sample_index;
        self.next_sample_index = self.next_sample_index.checked_add(count).ok_or(AudioError::InvalidConfiguration("sample clock overflow"))?;
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.checked_add(1).ok_or(AudioError::InvalidConfiguration("sequence overflow"))?;
        let elapsed = self.origin.elapsed().as_nanos().min(u128::from(u64::MAX));
        Ok(FrameMetadata { sequence, first_sample_index, captured_at_ns: elapsed as u64, turn_epoch })
    }
    pub const fn next_sample_index(&self) -> u64 { self.next_sample_index }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spec_and_frame_validate_alignment() {
        let spec = AudioSpec::new(16000, 2, SampleFormat::F32).expect("valid spec");
        let mut buffer = AudioBuffer::new(SampleFormat::F32, 64);
        buffer.set_valid_samples(32).expect("valid length");
        let mut clock = SampleClock::new();
        let metadata = clock.stamp(16, 7).expect("clock stamp");
        let frame = AudioFrame::new(spec, metadata, buffer).expect("aligned frame");
        assert_eq!(frame.frame_count(), 16);
        assert_eq!(clock.next_sample_index(), 16);
    }
    #[test]
    fn rejects_invalid_spec_and_unaligned_frame() {
        assert!(AudioSpec::new(0, 1, SampleFormat::F32).is_err());
        let spec = AudioSpec::new(16000, 2, SampleFormat::F32).expect("valid spec");
        let mut buffer = AudioBuffer::new(SampleFormat::F32, 8);
        buffer.set_valid_samples(3).expect("capacity");
        let meta = FrameMetadata { sequence: 0, first_sample_index: 0, captured_at_ns: 0, turn_epoch: 0 };
        assert!(AudioFrame::new(spec, meta, buffer).is_err());
    }
}
