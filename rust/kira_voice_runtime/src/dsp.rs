//! Worker-side PCM conversion, channel mixing, linear resampling and framing.
use crate::{AudioBuffer, AudioError, AudioFrame, AudioResult, AudioSpec, Resampler, SampleFormat};

/// Replace NaN and infinities with zero and clamp finite PCM to the normalized range.
pub fn normalize_f32(input: &[f32], output: &mut [f32]) -> AudioResult<usize> {
    if output.len() < input.len() {
        return Err(AudioError::InvalidBuffer("normalization output is too small"));
    }
    for (dst, src) in output.iter_mut().zip(input.iter().copied()) {
        *dst = if src.is_finite() { src.clamp(-1.0, 1.0) } else { 0.0 };
    }
    Ok(input.len())
}

/// Convert signed 16-bit PCM to normalized F32 without allocating.
pub fn i16_to_f32(input: &[i16], output: &mut [f32]) -> AudioResult<usize> {
    if output.len() < input.len() {
        return Err(AudioError::InvalidBuffer("F32 conversion output is too small"));
    }
    for (destination, sample) in output.iter_mut().zip(input.iter().copied()) {
        *destination = f32::from(sample) / 32_768.0;
    }
    Ok(input.len())
}

/// Convert normalized F32 PCM to signed 16-bit PCM with finite-value handling.
pub fn f32_to_i16(input: &[f32], output: &mut [i16]) -> AudioResult<usize> {
    if output.len() < input.len() {
        return Err(AudioError::InvalidBuffer("I16 conversion output is too small"));
    }
    for (destination, sample) in output.iter_mut().zip(input.iter().copied()) {
        let normalized = if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
        *destination = (normalized * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16;
    }
    Ok(input.len())
}

/// Average interleaved channels into a mono destination without allocating.
pub fn mix_to_mono(input: &[f32], channels: u16, output: &mut [f32]) -> AudioResult<usize> {
    let count = usize::from(channels);
    if count == 0 || input.len() % count != 0 {
        return Err(AudioError::InvalidBuffer("input is not channel aligned"));
    }
    let frames = input.len() / count;
    if output.len() < frames {
        return Err(AudioError::InvalidBuffer("mono output is too small"));
    }
    for (frame, dst) in input.chunks_exact(count).zip(output.iter_mut()) {
        let sum = frame.iter().map(|sample| {
            if sample.is_finite() { f64::from(*sample) } else { 0.0 }
        }).sum::<f64>();
        *dst = (sum / count as f64).clamp(-1.0, 1.0) as f32;
    }
    Ok(frames)
}

/// Duplicate mono samples into an interleaved multi-channel destination.
pub fn duplicate_mono(input: &[f32], channels: u16, output: &mut [f32]) -> AudioResult<usize> {
    let count = usize::from(channels);
    if count == 0 {
        return Err(AudioError::InvalidConfiguration("channel count must be positive"));
    }
    let samples = input.len().checked_mul(count)
        .ok_or(AudioError::InvalidBuffer("channel expansion overflow"))?;
    if output.len() < samples {
        return Err(AudioError::InvalidBuffer("expanded output is too small"));
    }
    for (frame, sample) in output[..samples].chunks_exact_mut(count).zip(input.iter().copied()) {
        let value = if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
        frame.fill(value);
    }
    Ok(samples)
}

/// Number of output frames used by the existing Python linear-resampling convention.
pub fn resampled_frame_count(input_frames: usize, source_rate: u32, target_rate: u32) -> AudioResult<usize> {
    if source_rate == 0 || target_rate == 0 {
        return Err(AudioError::InvalidConfiguration("sample rates must be positive"));
    }
    if input_frames == 0 { return Ok(0); }
    let numerator = (input_frames as u128)
        .checked_mul(u128::from(target_rate))
        .ok_or(AudioError::InvalidBuffer("resampled frame count overflow"))?;
    let divisor = u128::from(source_rate);
    let quotient = numerator / divisor;
    let remainder = numerator % divisor;
    let twice_remainder = remainder * 2;
    // Python round() uses ties-to-even; retain that frame-count contract.
    let rounded = if twice_remainder < divisor {
        quotient
    } else if twice_remainder > divisor || quotient % 2 == 1 {
        quotient + 1
    } else {
        quotient
    };
    usize::try_from(rounded.max(1)).map_err(|_| AudioError::InvalidBuffer("resampled frame count exceeds address space"))
}

/// Linear interpolation matching kira/local_voice.py::_resample_mono_float32.
/// Positions are i * source_rate / target_rate; values beyond the last input
/// sample repeat that final sample, as numpy.interp does.
pub fn resample_linear(input: &[f32], source_rate: u32, target_rate: u32, output: &mut [f32]) -> AudioResult<usize> {
    if source_rate == 0 || target_rate == 0 {
        return Err(AudioError::InvalidConfiguration("sample rates must be positive"));
    }
    if input.is_empty() { return Ok(0); }
    let count = resampled_frame_count(input.len(), source_rate, target_rate)?;
    if output.len() < count {
        return Err(AudioError::InvalidBuffer("resampling output is too small"));
    }
    for (index, dst) in output.iter_mut().take(count).enumerate() {
        let position = (index as f64 * f64::from(source_rate)) / f64::from(target_rate);
        let left = (position.floor() as usize).min(input.len() - 1);
        let right = (left + 1).min(input.len() - 1);
        let fraction = (position - left as f64).clamp(0.0, 1.0) as f32;
        let a = if input[left].is_finite() { input[left] } else { 0.0 };
        let b = if input[right].is_finite() { input[right] } else { 0.0 };
        *dst = (a + (b - a) * fraction).clamp(-1.0, 1.0);
    }
    Ok(count)
}

/// Reusable fixed-size framer. The callback runs on the caller's worker thread;
/// the framer performs no allocation after construction.
pub struct PcmFramer {
    frame: Box<[f32]>,
    filled: usize,
    first_sample_index: u64,
    emitted_frames: u64,
}
impl PcmFramer {
    pub fn new(frame_samples: usize, first_sample_index: u64) -> AudioResult<Self> {
        if frame_samples == 0 {
            return Err(AudioError::InvalidConfiguration("frame size must be positive"));
        }
        Ok(Self {
            frame: vec![0.0; frame_samples].into_boxed_slice(),
            filled: 0,
            first_sample_index,
            emitted_frames: 0,
        })
    }

    pub fn frame_samples(&self) -> usize { self.frame.len() }
    pub fn pending_samples(&self) -> usize { self.filled }
    pub fn emitted_frames(&self) -> u64 { self.emitted_frames }
    pub fn next_sample_index(&self) -> u64 { self.first_sample_index }

    pub fn push<F>(&mut self, mut input: &[f32], mut on_frame: F) -> AudioResult<usize>
    where F: FnMut(&[f32], u64) {
        let mut emitted = 0usize;
        while !input.is_empty() {
            let count = (self.frame.len() - self.filled).min(input.len());
            self.frame[self.filled..self.filled + count].copy_from_slice(&input[..count]);
            self.filled += count;
            input = &input[count..];
            if self.filled == self.frame.len() {
                let index = self.first_sample_index;
                on_frame(&self.frame, index);
                self.first_sample_index = self.first_sample_index.checked_add(self.frame.len() as u64)
                    .ok_or(AudioError::InvalidBuffer("framer sample index overflow"))?;
                self.emitted_frames = self.emitted_frames.checked_add(1)
                    .ok_or(AudioError::InvalidBuffer("framer sequence overflow"))?;
                self.filled = 0;
                emitted += 1;
            }
        }
        Ok(emitted)
    }
}

/// Linear resampler for F32/I16 interleaved frames. Channel-count changes are
/// deterministic: equal layouts pass through, mono is duplicated, and other
/// layouts are averaged to mono before expansion.
pub struct LinearResampler {
    input: AudioSpec,
    output: AudioSpec,
}
impl LinearResampler {
    pub fn new(input: AudioSpec, output: AudioSpec) -> Self { Self { input, output } }

    /// Build a complete output frame without allocating; timestamps, sequence
    /// and turn epoch are preserved while the sample index is rescaled.
    pub fn process_frame(&mut self, input: &AudioFrame, mut output: AudioBuffer) -> AudioResult<AudioFrame> {
        let written = self.process(input, &mut output)?;
        let channels = usize::from(self.output.channels());
        if written % channels != 0 {
            return Err(AudioError::InvalidBuffer("resampler produced an unaligned frame"));
        }
        let scaled_index = (u128::from(input.metadata.first_sample_index)
            * u128::from(self.output.sample_rate_hz())
            + u128::from(self.input.sample_rate_hz()) / 2)
            / u128::from(self.input.sample_rate_hz());
        let first_sample_index = u64::try_from(scaled_index)
            .map_err(|_| AudioError::InvalidBuffer("resampled sample index overflow"))?;
        let metadata = crate::FrameMetadata {
            sequence: input.metadata.sequence,
            first_sample_index,
            captured_at_ns: input.metadata.captured_at_ns,
            turn_epoch: input.metadata.turn_epoch,
        };
        AudioFrame::new(self.output, metadata, output)
    }

    fn sample_at(frame: &AudioFrame, index: usize) -> f32 {
        match &frame.buffer {
            AudioBuffer::F32 { samples, .. } => {
                let value = samples[index];
                if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 }
            }
            AudioBuffer::I16 { samples, .. } => f32::from(samples[index]) / 32768.0,
        }
    }
}
impl Resampler for LinearResampler {
    fn input_spec(&self) -> AudioSpec { self.input }
    fn output_spec(&self) -> AudioSpec { self.output }

    fn process(&mut self, input: &AudioFrame, output: &mut AudioBuffer) -> AudioResult<usize> {
        if input.spec != self.input || output.format() != self.output.format() {
            return Err(AudioError::UnsupportedFormat("resampler input or output spec mismatch"));
        }
        if input.buffer.format() != self.input.format() {
            return Err(AudioError::UnsupportedFormat("resampler input buffer format mismatch"));
        }
        let source_channels = usize::from(self.input.channels());
        let target_channels = usize::from(self.output.channels());
        let input_samples = input.buffer.valid_samples();
        if input_samples % source_channels != 0 {
            return Err(AudioError::InvalidBuffer("resampler input is not channel aligned"));
        }
        let input_frames = input_samples / source_channels;
        let target_frames = resampled_frame_count(input_frames, self.input.sample_rate_hz(), self.output.sample_rate_hz())?;
        let target_samples = target_frames.checked_mul(target_channels)
            .ok_or(AudioError::InvalidBuffer("resampler output size overflow"))?;
        if target_samples > output.capacity_samples() {
            return Err(AudioError::InvalidBuffer("resampler output capacity is too small"));
        }
        let source_value = |frame_index: usize, channel: usize| -> f32 {
            if source_channels == target_channels {
                Self::sample_at(input, frame_index * source_channels + channel)
            } else if source_channels == 1 {
                Self::sample_at(input, frame_index)
            } else {
                let mut sum = 0.0f64;
                for ch in 0..source_channels {
                    sum += f64::from(Self::sample_at(input, frame_index * source_channels + ch));
                }
                (sum / source_channels as f64) as f32
            }
        };
        match output {
            AudioBuffer::F32 { samples, valid_samples } => {
                for out_frame in 0..target_frames {
                    let position = out_frame as f64 * f64::from(self.input.sample_rate_hz()) / f64::from(self.output.sample_rate_hz());
                    let left = (position.floor() as usize).min(input_frames.saturating_sub(1));
                    let right = (left + 1).min(input_frames.saturating_sub(1));
                    let fraction = (position - left as f64).clamp(0.0, 1.0) as f32;
                    for ch in 0..target_channels {
                        let a = source_value(left, ch);
                        let b = source_value(right, ch);
                        samples[out_frame * target_channels + ch] = (a + (b - a) * fraction).clamp(-1.0, 1.0);
                    }
                }
                *valid_samples = target_samples;
            }
            AudioBuffer::I16 { samples, valid_samples } => {
                for out_frame in 0..target_frames {
                    let position = out_frame as f64 * f64::from(self.input.sample_rate_hz()) / f64::from(self.output.sample_rate_hz());
                    let left = (position.floor() as usize).min(input_frames.saturating_sub(1));
                    let right = (left + 1).min(input_frames.saturating_sub(1));
                    let fraction = (position - left as f64).clamp(0.0, 1.0) as f32;
                    for ch in 0..target_channels {
                        let a = source_value(left, ch);
                        let b = source_value(right, ch);
                        let value = (a + (b - a) * fraction).clamp(-1.0, 1.0);
                        samples[out_frame * target_channels + ch] = (value * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
                    }
                }
                *valid_samples = target_samples;
            }
        }
        Ok(target_samples)
    }

    fn reset(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FrameMetadata, SampleFormat};

    #[test]
    fn linear_resampling_matches_python_count_and_endpoint_policy() {
        let mut output = [0.0f32; 4];
        let count = resample_linear(&[0.0, 0.5, 1.0], 24_000, 16_000, &mut output).expect("resample");
        assert_eq!(count, 2);
        assert_eq!(resampled_frame_count(1, 2, 5).expect("ties-to-even"), 2);
        assert_eq!(resampled_frame_count(3, 2, 5).expect("ties-to-even"), 8);
        assert!((output[0] - 0.0).abs() < 1e-6);
        assert!((output[1] - 0.75).abs() < 1e-6);
    }

    #[test]
    fn signed_pcm_conversion_preserves_full_scale_and_sanitizes_non_finite() {
        let mut floats = [0.0f32; 4];
        i16_to_f32(&[i16::MIN, 0, i16::MAX, 16_384], &mut floats).expect("to f32");
        assert_eq!(floats[0], -1.0);
        assert_eq!(floats[1], 0.0);
        assert!(floats[2] < 1.0 && floats[2] > 0.99);
        assert_eq!(floats[3], 0.5);

        let mut integers = [0i16; 4];
        f32_to_i16(&[f32::NEG_INFINITY, -1.0, 0.5, 1.0], &mut integers).expect("to i16");
        assert_eq!(integers, [0, i16::MIN, 16_384, i16::MAX]);
    }

    #[test]
    fn channel_mix_and_normalize_are_bounded() {
        let mut mono = [0.0f32; 2];
        mix_to_mono(&[0.5, -0.5, f32::NAN, 1.0], 2, &mut mono).expect("mix");
        assert_eq!(mono, [0.0, 0.5]);
        let mut normalized = [0.0f32; 2];
        normalize_f32(&[f32::INFINITY, 2.0], &mut normalized).expect("normalize");
        assert_eq!(normalized, [0.0, 1.0]);
    }

    #[test]
    fn frame_assembler_emits_split_input_chunks() {
        let mut framer = PcmFramer::new(4, 10).expect("framer");
        let mut seen = Vec::new();
        framer.push(&[1.0, 2.0], |frame, index| seen.push((frame.to_vec(), index))).expect("first");
        framer.push(&[3.0, 4.0, 5.0, 6.0], |frame, index| seen.push((frame.to_vec(), index))).expect("second");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0], (vec![1.0, 2.0, 3.0, 4.0], 10));
        assert_eq!(framer.pending_samples(), 2);
    }

    #[test]
    fn resampler_preserves_frame_metadata_and_converts_formats() {
        let input_spec = AudioSpec::new(24_000, 1, SampleFormat::I16).expect("input spec");
        let output_spec = AudioSpec::new(16_000, 2, SampleFormat::F32).expect("output spec");
        let metadata = FrameMetadata { sequence: 3, first_sample_index: 24, captured_at_ns: 55, turn_epoch: 7 };
        let mut input_buffer = AudioBuffer::new(SampleFormat::I16, 6);
        input_buffer.i16_capacity_mut().expect("i16")[..3].copy_from_slice(&[0, 16384, 32767]);
        input_buffer.set_valid_samples(3).expect("valid");
        let input = AudioFrame::new(input_spec, metadata, input_buffer).expect("frame");
        let mut resampler = LinearResampler::new(input_spec, output_spec);
        let output = resampler.process_frame(&input, AudioBuffer::new(SampleFormat::F32, 8)).expect("process");
        assert_eq!(output.buffer.valid_samples(), 4);
        assert_eq!(output.metadata.sequence, 3);
        assert_eq!(output.metadata.first_sample_index, 16);
        assert_eq!(output.metadata.captured_at_ns, 55);
        assert_eq!(output.metadata.turn_epoch, 7);
    }
}
