//! Worker-thread speech-band VAD, hysteretic endpointing and optional segment denoising.
//! The defaults intentionally mirror kira/vad.py; calibration and audio processing
//! happen outside CPAL callbacks.
use crate::{AudioError, AudioFrame, AudioResult, SampleFormat, VadEngine, VadResult};
use std::f32::consts::PI;

// Six 32 ms blocks expose a pause early enough to overlap ASR with the
// existing 420/520 ms endpoint. This signal never changes endpoint policy.
const SPECULATIVE_PAUSE_BLOCKS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VadConfig {
    pub sample_rate_hz: u32,
    pub block_samples: usize,
    pub sensitivity: u16,
    pub calibration_blocks: usize,
    pub onset_blocks: usize,
    pub pre_roll_blocks: usize,
    pub tail_blocks: usize,
    pub min_voiced_ms: u32,
    pub max_segment_ms: u32,
    pub barge_calibration_blocks: usize,
    pub barge_blocks: usize,
    pub noise_reduction_enabled: bool,
}
impl Default for VadConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: 16_000,
            block_samples: 512,
            sensitivity: 100,
            calibration_blocks: 12,
            onset_blocks: 3,
            pre_roll_blocks: 12,
            tail_blocks: 6,
            min_voiced_ms: 300,
            max_segment_ms: 25_000,
            barge_calibration_blocks: 14,
            barge_blocks: 12,
            noise_reduction_enabled: false,
        }
    }
}
impl VadConfig {
    pub fn validate(self) -> AudioResult<Self> {
        if self.sample_rate_hz == 0 || self.block_samples == 0 {
            return Err(AudioError::InvalidConfiguration("VAD sample rate and block size must be positive"));
        }
        if self.block_samples != 512 {
            return Err(AudioError::InvalidConfiguration("VAD currently preserves the Python 512-sample block contract"));
        }
        if self.calibration_blocks == 0 || self.onset_blocks == 0 || self.pre_roll_blocks == 0
            || self.barge_calibration_blocks == 0 || self.barge_blocks == 0 || self.max_segment_ms == 0
        {
            return Err(AudioError::InvalidConfiguration("VAD block counts and segment duration must be positive"));
        }
        if self.calibration_blocks > 256 || self.pre_roll_blocks > 64
            || self.onset_blocks > 64 || self.tail_blocks > 64
            || self.barge_calibration_blocks > 256 || self.barge_blocks > 256
            || self.max_segment_ms > 25_000 || self.min_voiced_ms > self.max_segment_ms
        {
            return Err(AudioError::InvalidConfiguration("VAD configuration exceeds safe memory or duration limits"));
        }
        if !(8_000..=192_000).contains(&self.sample_rate_hz) {
            return Err(AudioError::InvalidConfiguration("VAD sample rate must be between 8 kHz and 192 kHz"));
        }
        if self.min_voiced_ms == 0 {
            return Err(AudioError::InvalidConfiguration("minimum voiced duration must be positive"));
        }
        let max_samples = (u128::from(self.sample_rate_hz) * u128::from(self.max_segment_ms)) / 1_000;
        if max_samples > usize::MAX as u128 {
            return Err(AudioError::InvalidConfiguration("VAD segment capacity overflows address space"));
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechEventKind { Started, BargeIn, Segment, RejectedNoise }

#[derive(Debug)]
pub enum SpeechEvent<'a> {
    Started { barge_in: bool },
    Segment { samples: &'a [f32], voiced_samples: usize, denoised: bool },
    RejectedNoise,
}
impl<'a> SpeechEvent<'a> {
    pub fn kind(&self) -> SpeechEventKind {
        match self {
            Self::Started { barge_in: true } => SpeechEventKind::BargeIn,
            Self::Started { barge_in: false } => SpeechEventKind::Started,
            Self::Segment { .. } => SpeechEventKind::Segment,
            Self::RejectedNoise => SpeechEventKind::RejectedNoise,
        }
    }
}

struct BandLevelMeter {
    block: usize,
    window: Box<[f32]>,
    cos: Box<[f32]>,
    sin: Box<[f32]>,
    band_start: usize,
    band_end: usize,
}
impl BandLevelMeter {
    fn new(rate: u32, block: usize) -> AudioResult<Self> {
        let bins = block / 2 + 1;
        let entries = bins.checked_mul(block)
            .ok_or(AudioError::InvalidConfiguration("VAD spectrum lookup size overflow"))?;
        let mut window = vec![0.0f32; block].into_boxed_slice();
        let mut cos = vec![0.0f32; entries].into_boxed_slice();
        let mut sin = vec![0.0f32; entries].into_boxed_slice();
        let denominator = (block.saturating_sub(1)).max(1) as f32;
        for n in 0..block {
            window[n] = 0.5 - 0.5 * (2.0 * PI * n as f32 / denominator).cos();
        }
        for k in 0..bins {
            for n in 0..block {
                let angle = 2.0 * PI * (k as f32 * n as f32) / block as f32;
                cos[k * block + n] = angle.cos();
                sin[k * block + n] = angle.sin();
            }
        }
        let low = ((100u64 * block as u64 + u64::from(rate) - 1) / u64::from(rate)) as usize;
        let high = ((4_000u64 * block as u64) / u64::from(rate)).min((bins - 1) as u64) as usize;
        if low > high {
            return Err(AudioError::InvalidConfiguration("VAD speech band is empty for this rate and block size"));
        }
        Ok(Self { block, window, cos, sin, band_start: low, band_end: high })
    }

    fn level(&self, block: &[f32]) -> AudioResult<f32> {
        if block.len() != self.block {
            return Err(AudioError::InvalidBuffer("VAD received a block with the wrong sample count"));
        }
        let mean = block.iter().map(|v| if v.is_finite() { f64::from(*v) } else { 0.0 }).sum::<f64>() / self.block as f64;
        let rms = (block.iter().map(|v| {
            let value = (if v.is_finite() { f64::from(*v) } else { 0.0 }) - mean;
            value * value
        }).sum::<f64>() / self.block as f64).sqrt();
        if rms < 1e-6 { return Ok(0.0); }

        let bins = self.block / 2 + 1;
        let mut total = 0.0f64;
        let mut band = 0.0f64;
        for k in 0..bins {
            let mut real = 0.0f64;
            let mut imaginary = 0.0f64;
            let offset = k * self.block;
            for n in 0..self.block {
                let sample = ((if block[n].is_finite() { f64::from(block[n]) } else { 0.0 }) - mean)
                    * f64::from(self.window[n]);
                real += sample * f64::from(self.cos[offset + n]);
                imaginary -= sample * f64::from(self.sin[offset + n]);
            }
            let power = real * real + imaginary * imaginary;
            total += power;
            if k >= self.band_start && k <= self.band_end { band += power; }
        }
        let fraction = band / total.max(1e-12);
        Ok((rms * fraction.sqrt()) as f32)
    }
}

#[derive(Clone, Copy, Default)]
struct Complex { re: f32, im: f32 }
impl Complex {
    fn multiply(self, other: Self) -> Self {
        Self { re: self.re * other.re - self.im * other.im, im: self.re * other.im + self.im * other.re }
    }
}

fn fft(values: &mut [Complex], inverse: bool) {
    let n = values.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j ^= bit;
        if i < j { values.swap(i, j); }
    }
    let mut length = 2usize;
    while length <= n {
        let angle = if inverse { 2.0 * PI / length as f32 } else { -2.0 * PI / length as f32 };
        let root = Complex { re: angle.cos(), im: angle.sin() };
        for start in (0..n).step_by(length) {
            let mut factor = Complex { re: 1.0, im: 0.0 };
            for offset in 0..(length / 2) {
                let even = values[start + offset];
                let odd = values[start + offset + length / 2].multiply(factor);
                values[start + offset] = Complex { re: even.re + odd.re, im: even.im + odd.im };
                values[start + offset + length / 2] = Complex { re: even.re - odd.re, im: even.im - odd.im };
                factor = factor.multiply(root);
            }
        }
        length <<= 1;
    }
    if inverse {
        let scale = 1.0 / n as f32;
        for value in values { value.re *= scale; value.im *= scale; }
    }
}

/// Conservative, segment-wise spectral subtraction. It mirrors the Python
/// reducer's 512/256 STFT, quiet-frame median, soft floor and temporal mask
/// smoothing. It is not used in the device callback and is disabled by default.
pub struct SpectralNoiseReducer {
    frame_size: usize,
    hop_size: usize,
    window: Box<[f32]>,
    frame: Box<[Complex]>,
    noise_profile: Box<[f32]>,
    previous_gain: Box<[f32]>,
    magnitude: Box<[f32]>,
    calibration: Vec<Box<[f32]>>,
    calibration_attempts: usize,
    calibration_blocks: usize,
    calibrated: bool,
    strength: f32,
    floor_gain: f32,
    noise_update: f32,
    output: Vec<f32>,
    weight: Vec<f32>,
    padded: Vec<f32>,
}
impl SpectralNoiseReducer {
    pub fn new(max_segment_samples: usize, calibration_blocks: usize) -> AudioResult<Self> {
        let frame_size = 512usize;
        let hop_size = frame_size / 2;
        let bins = frame_size / 2 + 1;
        if max_segment_samples > 5_760_000 || calibration_blocks == 0 || calibration_blocks > 256 {
            return Err(AudioError::InvalidConfiguration("denoiser capacity or calibration exceeds safe limits"));
        }
        let scratch_len = max_segment_samples.checked_add(frame_size * 2)
            .ok_or(AudioError::InvalidConfiguration("denoiser scratch size overflow"))?;
        let mut window = vec![0.0f32; frame_size].into_boxed_slice();
        for (index, value) in window.iter_mut().enumerate() {
            *value = 0.5 - 0.5 * (2.0 * PI * index as f32 / (frame_size - 1) as f32).cos();
        }
        Ok(Self {
            frame_size, hop_size, window,
            frame: vec![Complex::default(); frame_size].into_boxed_slice(),
            noise_profile: vec![0.0; bins].into_boxed_slice(),
            previous_gain: vec![1.0; bins].into_boxed_slice(),
            magnitude: vec![0.0; bins].into_boxed_slice(),
            calibration: Vec::with_capacity(calibration_blocks),
            calibration_attempts: 0,
            calibration_blocks: calibration_blocks.max(1),
            calibrated: false,
            strength: 0.78,
            floor_gain: 0.22,
            noise_update: 0.002,
            output: vec![0.0; scratch_len],
            weight: vec![0.0; scratch_len],
            padded: vec![0.0; scratch_len],
        })
    }

    fn spectrum_magnitudes(&mut self, block: &[f32]) -> AudioResult<()> {
        if block.len() != self.frame_size {
            return Err(AudioError::InvalidBuffer("denoiser calibration block has the wrong size"));
        }
        let mean = block.iter().map(|v| f64::from(if v.is_finite() { *v } else { 0.0 })).sum::<f64>() / block.len() as f64;
        for index in 0..self.frame_size {
            let sample = if block[index].is_finite() { block[index] } else { 0.0 };
            self.frame[index] = Complex { re: (sample - mean as f32) * self.window[index], im: 0.0 };
        }
        fft(&mut self.frame, false);
        for index in 0..self.magnitude.len() {
            let value = self.frame[index];
            self.magnitude[index] = (value.re * value.re + value.im * value.im).sqrt();
        }
        Ok(())
    }

    pub fn calibrate_block(&mut self, block: &[f32], quiet: bool) -> AudioResult<bool> {
        if self.calibrated { return Ok(true); }
        self.calibration_attempts += 1;
        if quiet {
            self.spectrum_magnitudes(block)?;
            self.calibration.push(self.magnitude.to_vec().into_boxed_slice());
        }
        if self.calibration_attempts < self.calibration_blocks { return Ok(false); }
        self.calibrated = true;
        if self.calibration.len() >= self.calibration_blocks.min(4) {
            // Calibration runs on the VAD worker, never the device callback.
            // Reuse one bounded workspace so the configured calibration window
            // (up to 256 blocks) is represented fully in the per-bin median.
            let mut values = Vec::with_capacity(self.calibration.len());
            for bin in 0..self.noise_profile.len() {
                values.clear();
                for spectrum in &self.calibration {
                    if let Some(value) = spectrum.get(bin) {
                        values.push(*value);
                    }
                }
                values.sort_by(f32::total_cmp);
                let count = values.len();
                if count > 0 {
                    self.noise_profile[bin] = if count % 2 == 0 {
                        (values[count / 2 - 1] + values[count / 2]) * 0.5
                    } else { values[count / 2] };
                }
            }
        }
        self.calibration.clear();
        Ok(true)
    }

    pub fn update_noise(&mut self, block: &[f32]) -> AudioResult<()> {
        if !self.calibrated || self.noise_update <= 0.0 { return Ok(()); }
        self.spectrum_magnitudes(block)?;
        for (noise, observed) in self.noise_profile.iter_mut().zip(self.magnitude.iter().copied()) {
            *noise = *noise * (1.0 - self.noise_update) + observed * self.noise_update;
        }
        Ok(())
    }

    pub fn process(&mut self, input: &[f32], output: &mut [f32]) -> AudioResult<usize> {
        if output.len() < input.len() {
            return Err(AudioError::InvalidBuffer("denoiser output is too small"));
        }
        if input.is_empty() { return Ok(0); }
        let has_profile = self.calibrated && self.noise_profile.iter().any(|value| *value > 1e-7);
        if !has_profile || input.len() < self.frame_size || !input.iter().any(|value| *value != 0.0) {
            for (dst, src) in output.iter_mut().zip(input.iter().copied()) {
                *dst = if src.is_finite() { src.clamp(-1.0, 1.0) } else { 0.0 };
            }
            return Ok(input.len());
        }
        let half = self.frame_size / 2;
        let needed = input.len().checked_add(half * 2)
            .ok_or(AudioError::InvalidBuffer("denoiser padded segment size overflow"))?;
        if needed > self.padded.len() || needed > self.output.len() || needed > self.weight.len() {
            return Err(AudioError::InvalidBuffer("segment exceeds configured denoiser capacity"));
        }
        self.padded[..half].fill(0.0);
        for (destination, source) in self.padded[half..half + input.len()].iter_mut().zip(input.iter().copied()) {
            *destination = if source.is_finite() { source.clamp(-1.0, 1.0) } else { 0.0 };
        }
        self.padded[half + input.len()..needed].fill(0.0);
        // Match numpy's reflect padding (the edge sample itself is not repeated).
        if input.len() > 1 {
            for index in 0..half {
                self.padded[index] = input[(half - index).min(input.len() - 1)];
                self.padded[half + input.len() + index] = input[input.len().saturating_sub(2 + index).min(input.len() - 1)];
            }
        }
        self.output[..needed].fill(0.0);
        self.weight[..needed].fill(0.0);
        self.previous_gain.fill(1.0);
        let frame_count = ((needed.saturating_sub(self.frame_size) + self.hop_size - 1) / self.hop_size) + 1;
        let required = (frame_count - 1) * self.hop_size + self.frame_size;
        if required > self.padded.len() {
            return Err(AudioError::InvalidBuffer("denoiser frame padding exceeds scratch capacity"));
        }
        self.padded[needed..required].fill(0.0);
        for frame_index in 0..frame_count {
            let start = frame_index * self.hop_size;
            for index in 0..self.frame_size {
                let sample = self.padded[start + index];
                self.frame[index] = Complex { re: sample * self.window[index], im: 0.0 };
            }
            fft(&mut self.frame, false);
            let bins = self.noise_profile.len();
            // Magnitudes are taken before any gain is applied, so smoothing sees the input.
            for (magnitude, value) in self.magnitude.iter_mut().zip(self.frame.iter()) {
                *magnitude = (value.re * value.re + value.im * value.im).sqrt();
            }
            for index in 0..bins {
                let magnitude = self.magnitude[index];
                let estimate = self.strength * self.noise_profile[index];
                let raw_gain = (1.0 - estimate / magnitude.max(1e-8)).max(self.floor_gain);
                let left = if index == 0 { 0.0 } else { (1.0 - self.strength * self.noise_profile[index - 1] / self.magnitude[index - 1].max(1e-8)).max(self.floor_gain) };
                let right = if index + 1 == bins { 0.0 } else { (1.0 - self.strength * self.noise_profile[index + 1] / self.magnitude[index + 1].max(1e-8)).max(self.floor_gain) };
                let smoothed = (0.2 * left + 0.6 * raw_gain + 0.2 * right).max(self.floor_gain);
                let gain = (0.68 * self.previous_gain[index] + 0.32 * smoothed).clamp(self.floor_gain, 1.0);
                self.previous_gain[index] = gain;
                self.frame[index].re *= gain;
                self.frame[index].im *= gain;
                if index > 0 && index < self.frame_size / 2 {
                    let mirrored = self.frame_size - index;
                    self.frame[mirrored].re *= gain;
                    self.frame[mirrored].im *= gain;
                }
            }
            fft(&mut self.frame, true);
            for index in 0..self.frame_size {
                let position = start + index;
                let window = self.window[index];
                self.output[position] += self.frame[index].re * window;
                self.weight[position] += window * window;
            }
        }
        for index in 0..input.len() {
            let value = self.output[half + index] / self.weight[half + index].max(1e-7);
            output[index] = if value.is_finite() { value.clamp(-1.0, 1.0) } else if input[index].is_finite() { input[index].clamp(-1.0, 1.0) } else { 0.0 };
        }
        Ok(input.len())
    }
}

pub struct VadSegmenter {
    config: VadConfig,
    meter: BandLevelMeter,
    denoiser: SpectralNoiseReducer,
    noise_reduction_enabled: bool,
    min_start: f32,
    min_stay: f32,
    factor: f32,
    noise: f32,
    calibration: Vec<f32>,
    calibration_seen: usize,
    pre_roll: Box<[f32]>,
    pre_roll_blocks: usize,
    pre_roll_cursor: usize,
    segment: Vec<f32>,
    processed: Vec<f32>,
    segment_blocks: usize,
    speaking: bool,
    onset: usize,
    silence: usize,
    voiced: usize,
    last_voiced_blocks: usize,
    voiced_average: f32,
    playback_speaking: bool,
    playback_level: f32,
    last_segment_len: usize,
    last_segment_denoised: bool,
    paused: bool,
    pause_transition: Option<bool>,
    rejected_segment: bool,
    active_turn_epoch: Option<u64>,
    expected_next_sample_index: Option<u64>,
    barge_cal_count: usize,
    barge_mic_sum: f32,
    barge_output_sum: f32,
    barge_mic_max: f32,
    barge_loud: usize,
}
impl VadSegmenter {
    pub fn new(config: VadConfig) -> AudioResult<Self> {
        let config = config.validate()?;
        let meter = BandLevelMeter::new(config.sample_rate_hz, config.block_samples)?;
        let max_samples = (u64::from(config.sample_rate_hz) * u64::from(config.max_segment_ms) / 1_000) as usize;
        let pre_capacity = config.pre_roll_blocks.checked_mul(config.block_samples)
            .ok_or(AudioError::InvalidConfiguration("VAD pre-roll capacity overflow"))?;
        let reserve = max_samples
            .checked_add(pre_capacity)
            .and_then(|v| v.checked_add(config.block_samples))
            .ok_or(AudioError::InvalidConfiguration("VAD segment buffer capacity overflow"))?;
        let segment = Vec::with_capacity(reserve);
        let processed = vec![0.0; reserve];
        let denoiser = SpectralNoiseReducer::new(reserve, config.calibration_blocks)?;
        let sensitivity = f32::from(config.sensitivity.clamp(50, 200));
        let factor = 100.0 / sensitivity;
        Ok(Self {
            config, meter, denoiser,
            noise_reduction_enabled: config.noise_reduction_enabled,
            min_start: 0.014 * factor, min_stay: 0.008 * factor, factor,
            noise: 0.003, calibration: Vec::with_capacity(config.calibration_blocks),
            calibration_seen: 0,
            pre_roll: vec![0.0; pre_capacity].into_boxed_slice(),
            pre_roll_blocks: 0, pre_roll_cursor: 0,
            segment, processed, segment_blocks: 0,
            speaking: false, onset: 0, silence: 0, voiced: 0,
            last_voiced_blocks: 0, voiced_average: 0.0,
            playback_speaking: false, playback_level: 0.0,
            last_segment_len: 0, last_segment_denoised: false,
            paused: false, pause_transition: None, rejected_segment: false,
            active_turn_epoch: None, expected_next_sample_index: None,
            barge_cal_count: 0, barge_mic_sum: 0.0, barge_output_sum: 0.0,
            barge_mic_max: 0.0, barge_loud: 0,
        })
    }

    pub fn block_samples(&self) -> usize { self.config.block_samples }
    pub fn captured_samples(&self) -> usize { self.segment.len() }
    pub fn snapshot(&self) -> Vec<f32> { self.segment.clone() }

    pub fn is_calibrating(&self) -> bool { self.calibration_seen < self.config.calibration_blocks }
    pub fn is_speaking(&self) -> bool { self.speaking }
    pub fn is_paused(&self) -> bool { self.paused }
    /// Consume the latest pause transition: `Some(true)` means pause began,
    /// `Some(false)` means speech resumed. It is independent of endpointing.
    pub fn take_pause_transition(&mut self) -> Option<bool> {
        self.pause_transition.take()
    }
    /// Consume the notification that a short/noisy utterance was rejected.
    pub fn take_rejected_segment(&mut self) -> bool {
        std::mem::take(&mut self.rejected_segment)
    }
    /// Snapshot only through the last voiced block, excluding trailing silence.
    pub fn draft_snapshot(&self) -> Vec<f32> {
        let min_voiced_samples =
            (u64::from(self.config.sample_rate_hz) * u64::from(self.config.min_voiced_ms) / 1_000) as usize;
        if self.voiced.saturating_mul(self.config.block_samples) < min_voiced_samples {
            return Vec::new();
        }
        let end = self.last_voiced_blocks.saturating_mul(self.config.block_samples).min(self.segment.len());
        self.segment[..end].to_vec()
    }
    pub fn noise_floor(&self) -> f32 { self.noise }
    pub fn set_noise_reduction_enabled(&mut self, enabled: bool) { self.noise_reduction_enabled = enabled; }

    /// Move an active utterance to a new playback generation without discarding
    /// its captured speech. Used when a barge-in invalidates stale TTS frames.
    pub fn advance_turn_epoch(&mut self, turn_epoch: u64) {
        self.active_turn_epoch = Some(turn_epoch);
    }

    /// Update the output reference before processing the next input frame.
    /// The value must use the same normalized amplitude scale as the microphone.
    pub fn set_playback_reference(&mut self, speaking: bool, output_level: f32) {
        self.playback_speaking = speaking;
        self.playback_level = if output_level.is_finite() { output_level.max(0.0) } else { 0.0 };
    }

    /// Borrow the most recently completed segment. It remains valid until the
    /// next segment begins or the segmenter is reset.
    pub fn last_segment(&self) -> Option<&[f32]> {
        if self.last_segment_len == 0 { return None; }
        if self.last_segment_denoised {
            Some(&self.processed[..self.last_segment_len])
        } else {
            Some(&self.segment[..self.last_segment_len])
        }
    }

    pub fn calibrate(&mut self, block: &[f32]) -> AudioResult<bool> {
        if !self.is_calibrating() { return Ok(false); }
        let level = self.meter.level(block)?;
        let quiet = level < (self.min_start * 2.0).max(self.noise * 4.0);
        self.denoiser.calibrate_block(block, quiet)?;
        self.calibration.push(level);
        self.calibration_seen += 1;
        if !self.is_calibrating() {
            self.calibration.sort_by(f32::total_cmp);
            self.noise = self.calibration[self.calibration.len() / 2].clamp(0.001, 0.05);
            self.calibration.clear();
            return Ok(false);
        }
        Ok(true)
    }

    fn start_threshold(&self) -> f32 { self.min_start.max(self.noise * 3.5 * self.factor) }
    fn stay_threshold(&self) -> f32 { self.min_stay.max((self.noise * 2.0 * self.factor).max(0.15 * self.voiced_average)) }

    fn push_pre_roll(&mut self, block: &[f32]) {
        let capacity = self.config.block_samples;
        let start = self.pre_roll_cursor * capacity;
        self.pre_roll[start..start + capacity].copy_from_slice(block);
        self.pre_roll_cursor = (self.pre_roll_cursor + 1) % self.config.pre_roll_blocks;
        self.pre_roll_blocks = (self.pre_roll_blocks + 1).min(self.config.pre_roll_blocks);
    }

    fn append_segment(&mut self, block: &[f32]) -> AudioResult<()> {
        let remaining = self.segment.capacity().saturating_sub(self.segment.len());
        if block.len() > remaining {
            return Err(AudioError::InvalidBuffer("VAD segment reached its configured buffer capacity"));
        }
        self.segment.extend_from_slice(block);
        self.segment_blocks += 1;
        Ok(())
    }

    fn reset_barge_watch(&mut self) {
        self.barge_cal_count = 0;
        self.barge_mic_sum = 0.0;
        self.barge_output_sum = 0.0;
        self.barge_mic_max = 0.0;
        self.barge_loud = 0;
    }

    fn begin(&mut self) {
        self.last_segment_len = 0;
        self.last_segment_denoised = false;
        self.speaking = true;
        self.paused = false;
        self.pause_transition = None;
        self.segment.clear();
        self.segment_blocks = 0;
        let blocks = self.pre_roll_blocks;
        if blocks > 0 {
            let oldest = if self.pre_roll_blocks == self.config.pre_roll_blocks { self.pre_roll_cursor } else { 0 };
            for offset in 0..blocks {
                let index = (oldest + offset) % self.config.pre_roll_blocks;
                let start = index * self.config.block_samples;
                let block = &self.pre_roll[start..start + self.config.block_samples];
                if self.segment.len() + block.len() <= self.segment.capacity() {
                    self.segment.extend_from_slice(block);
                    self.segment_blocks += 1;
                }
            }
        }
        self.pre_roll_blocks = 0;
        self.pre_roll_cursor = 0;
        self.silence = 0;
        self.voiced = self.onset.max(self.config.onset_blocks);
        self.last_voiced_blocks = self.segment_blocks.max(1);
        self.voiced_average = self.start_threshold() * 1.5;
        self.onset = 0;
        self.reset_barge_watch();
    }

    fn check_barge(&mut self, level: f32, output_level: f32) -> bool {
        if self.barge_cal_count < self.config.barge_calibration_blocks {
            self.barge_cal_count += 1;
            self.barge_mic_sum += level;
            self.barge_output_sum += output_level.max(0.0);
            self.barge_mic_max = self.barge_mic_max.max(level);
            return false;
        }
        let echo = if self.barge_output_sum >= 1.0 {
            (self.barge_mic_sum / self.barge_output_sum) * output_level.max(0.0)
        } else { self.barge_mic_max };
        let threshold = (self.start_threshold() * 1.5).max(echo * 2.0 + self.noise * 2.0);
        if level > threshold { self.barge_loud += 1; } else { self.barge_loud = self.barge_loud.saturating_sub(1); }
        self.barge_loud >= self.config.barge_blocks
    }

    fn finish(&mut self) -> AudioResult<SpeechEvent<'_>> {
        let tail = self.config.tail_blocks.saturating_mul(self.config.block_samples);
        let end = self.segment.len().min(self.last_voiced_blocks.saturating_mul(self.config.block_samples).saturating_add(tail));
        let voiced_samples = self.voiced.saturating_mul(self.config.block_samples);
        self.last_segment_len = 0;
        self.last_segment_denoised = false;
        self.speaking = false;
        self.paused = false;
        self.pause_transition = None;
        self.rejected_segment = false;
        self.onset = 0;
        self.silence = 0;
        self.voiced = 0;
        self.last_voiced_blocks = 0;
        self.voiced_average = 0.0;
        self.reset_barge_watch();
        if voiced_samples >= (u64::from(self.config.sample_rate_hz) * u64::from(self.config.min_voiced_ms) / 1_000) as usize
            && end > 0
        {
            if self.noise_reduction_enabled {
                self.denoiser.process(&self.segment[..end], &mut self.processed[..end])?;
                self.last_segment_len = end;
                self.last_segment_denoised = true;
                Ok(SpeechEvent::Segment { samples: &self.processed[..end], voiced_samples, denoised: true })
            } else {
                self.last_segment_len = end;
                Ok(SpeechEvent::Segment { samples: &self.segment[..end], voiced_samples, denoised: false })
            }
        } else {
            self.rejected_segment = true;
            Ok(SpeechEvent::RejectedNoise)
        }
    }

    /// Feed one mono F32 block. During playback, supply the CPAL output-level tap
    /// normalized to the same units as the microphone band level. Barge-in only
    /// emits an event; it never mutes capture or enables echo cancellation.
    pub fn feed(&mut self, block: &[f32], aone_speaking: bool, aone_output_level: f32) -> AudioResult<Option<SpeechEvent<'_>>> {
        if self.is_calibrating() {
            return Err(AudioError::InvalidState("VAD must complete calibration before feed"));
        }
        let level = self.meter.level(block)?;
        if !self.speaking {
            self.push_pre_roll(block);
            if aone_speaking {
                if self.check_barge(level, aone_output_level) {
                    self.begin();
                    return Ok(Some(SpeechEvent::Started { barge_in: true }));
                }
                return Ok(None);
            }
            self.reset_barge_watch();
            if level < self.start_threshold() {
                self.denoiser.update_noise(block)?;
                let alpha = if level < self.noise { 0.1 } else { 0.005 };
                self.noise = ((1.0 - alpha) * self.noise + alpha * level).clamp(0.001, 0.05);
                self.onset = 0;
                return Ok(None);
            }
            self.onset += 1;
            if self.onset >= self.config.onset_blocks {
                self.begin();
                return Ok(Some(SpeechEvent::Started { barge_in: false }));
            }
            return Ok(None);
        }

        self.append_segment(block)?;
        if level > self.stay_threshold() {
            if self.paused {
                self.paused = false;
                self.pause_transition = Some(false);
            }
            self.silence = 0;
            self.voiced += 1;
            self.last_voiced_blocks = self.segment_blocks;
            self.voiced_average = if self.voiced_average == 0.0 { level } else { 0.9 * self.voiced_average + 0.1 * level };
        } else {
            self.silence += 1;
            if !self.paused && self.silence >= SPECULATIVE_PAUSE_BLOCKS {
                self.paused = true;
                self.pause_transition = Some(true);
            }
        }
        let voiced_ms = self.voiced as u64 * self.config.block_samples as u64 * 1_000 / u64::from(self.config.sample_rate_hz);
        let end_ms: u64 = 420 + if voiced_ms < 1_000 { 100 } else { 0 };
        let silence_blocks = ((u64::from(end_ms) * u64::from(self.config.sample_rate_hz)) / 1_000
            / self.config.block_samples as u64) as usize;
        let max_blocks = (u64::from(self.config.max_segment_ms) * u64::from(self.config.sample_rate_hz)
            / 1_000 / self.config.block_samples as u64) as usize;
        if self.silence >= silence_blocks.max(1) || self.segment_blocks > max_blocks {
            return self.finish().map(Some);
        }
        Ok(None)
    }

    /// Clear the current utterance while preserving the learned room-noise floor.
    pub fn reset(&mut self) {
        self.speaking = false;
        self.paused = false;
        self.pause_transition = None;
        self.rejected_segment = false;
        self.segment.clear();
        self.segment_blocks = 0;
        self.pre_roll_blocks = 0;
        self.pre_roll_cursor = 0;
        self.onset = 0;
        self.silence = 0;
        self.voiced = 0;
        self.last_voiced_blocks = 0;
        self.voiced_average = 0.0;
        self.last_segment_len = 0;
        self.last_segment_denoised = false;
        self.active_turn_epoch = None;
        self.expected_next_sample_index = None;
        self.playback_speaking = false;
        self.playback_level = 0.0;
        self.reset_barge_watch();
    }
}

impl VadEngine for VadSegmenter {
    fn process(&mut self, frame: &AudioFrame) -> AudioResult<VadResult> {
        if frame.spec.sample_rate_hz() != self.config.sample_rate_hz
            || frame.spec.channels() != 1
            || frame.spec.format() != SampleFormat::F32
        {
            return Err(AudioError::UnsupportedFormat("VAD requires mono F32 input at its configured sample rate"));
        }
        let samples = frame.buffer.f32()?;
        if samples.len() != self.config.block_samples {
            return Err(AudioError::InvalidBuffer("VAD runtime frame does not match the configured block size"));
        }
        let frame_end = frame.metadata.first_sample_index
            .checked_add(samples.len() as u64)
            .ok_or(AudioError::InvalidBuffer("VAD sample index overflow"))?;

        let discontinuity = self.active_turn_epoch
            .map(|epoch| epoch != frame.metadata.turn_epoch)
            .unwrap_or(false)
            || self.expected_next_sample_index
                .map(|expected| expected != frame.metadata.first_sample_index)
                .unwrap_or(false);
        if discontinuity {
            // Do not join audio across dropped capture frames or a cancelled turn.
            // Keep the room calibration and the current output reference.
            let playback_speaking = self.playback_speaking;
            let playback_level = self.playback_level;
            self.reset();
            self.set_playback_reference(playback_speaking, playback_level);
        }
        self.active_turn_epoch = Some(frame.metadata.turn_epoch);
        self.expected_next_sample_index = Some(frame_end);

        if self.is_calibrating() {
            self.calibrate(samples)?;
            return Ok(VadResult::Silence);
        }

        let event_kind = self.feed(samples, self.playback_speaking, self.playback_level)?.map(|event| event.kind());
        match event_kind {
            Some(SpeechEventKind::BargeIn) => {
                Ok(VadResult::SpeechBargeIn { sample_index: frame.metadata.first_sample_index })
            }
            Some(SpeechEventKind::Started) => {
                Ok(VadResult::SpeechStarted { sample_index: frame.metadata.first_sample_index })
            }
            Some(SpeechEventKind::Segment) => Ok(VadResult::SpeechEnded { sample_index: frame_end }),
            Some(SpeechEventKind::RejectedNoise) => Ok(VadResult::Silence),
            None if self.is_speaking() => Ok(VadResult::SpeechOngoing),
            None => Ok(VadResult::Silence),
        }
    }

    fn reset(&mut self) { VadSegmenter::reset(self); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioBuffer, AudioSpec, FrameMetadata, VadEngine};

    fn runtime_frame(block: &[f32], sample_index: u64) -> AudioFrame {
        runtime_frame_for_turn(block, sample_index, 1)
    }

    fn runtime_frame_for_turn(block: &[f32], sample_index: u64, turn_epoch: u64) -> AudioFrame {
        let spec = AudioSpec::new(16_000, 1, SampleFormat::F32).expect("spec");
        let mut buffer = AudioBuffer::new(SampleFormat::F32, block.len());
        buffer.f32_capacity_mut().expect("F32 storage").copy_from_slice(block);
        buffer.set_valid_samples(block.len()).expect("valid sample count");
        let metadata = FrameMetadata {
            sequence: sample_index / block.len() as u64,
            first_sample_index: sample_index,
            captured_at_ns: sample_index * 1_000_000_000 / 16_000,
            turn_epoch,
        };
        AudioFrame::new(spec, metadata, buffer).expect("audio frame")
    }

    fn tone_block(amplitude: f32, offset: usize) -> Vec<f32> {
        (0..512).map(|i| amplitude * (2.0 * PI * 440.0 * (offset + i) as f32 / 16_000.0).sin()).collect()
    }

    #[test]
    fn rejects_unsafe_vad_configuration_before_allocating() {
        let config = VadConfig { sample_rate_hz: u32::MAX, ..VadConfig::default() };
        assert!(config.validate().is_err());
        let config = VadConfig { pre_roll_blocks: usize::MAX, ..VadConfig::default() };
        assert!(config.validate().is_err());
        let config = VadConfig { min_voiced_ms: 0, ..VadConfig::default() };
        assert!(config.validate().is_err());
        let config = VadConfig { max_segment_ms: 25_001, ..VadConfig::default() };
        assert!(config.validate().is_err());
    }

    #[test]
    fn runtime_trait_reports_boundaries_and_exposes_completed_audio() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        let silence = vec![0.0; 512];
        for index in 0..12 {
            let frame = runtime_frame(&silence, index * 512);
            assert_eq!(VadEngine::process(&mut vad, &frame).expect("calibration"), VadResult::Silence);
        }

        let mut boundary = None;
        for index in 0..3 {
            let tone = tone_block(0.1, index * 512);
            let frame = runtime_frame(&tone, ((12 + index) * 512) as u64);
            boundary = Some(VadEngine::process(&mut vad, &frame).expect("onset"));
        }
        assert!(matches!(boundary, Some(VadResult::SpeechStarted { .. })));

        for index in 15..28 {
            let tone = tone_block(0.1, index * 512);
            let frame = runtime_frame(&tone, index as u64 * 512);
            let result = VadEngine::process(&mut vad, &frame).expect("speech");
            assert!(matches!(result, VadResult::SpeechOngoing));
        }

        let mut ended = false;
        for index in 28..60 {
            let frame = runtime_frame(&silence, index * 512);
            let result = VadEngine::process(&mut vad, &frame).expect("endpoint");
            if matches!(result, VadResult::SpeechEnded { .. }) {
                ended = true;
                break;
            }
        }
        assert!(ended);
        assert!(vad.last_segment().map(|samples| !samples.is_empty()).unwrap_or(false));
    }

    #[test]
    fn runtime_trait_surfaces_barge_in_separately() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        let silence = vec![0.0; 512];
        for index in 0..12 {
            let frame = runtime_frame(&silence, index * 512);
            let _ = VadEngine::process(&mut vad, &frame).expect("calibration");
        }
        vad.set_playback_reference(true, 0.2);
        for index in 12..26 {
            let frame = runtime_frame(&silence, index * 512);
            assert_eq!(VadEngine::process(&mut vad, &frame).expect("barge calibration"), VadResult::Silence);
        }
        let mut barge = false;
        for index in 26..38 {
            let tone = tone_block(0.2, (index - 26) * 512);
            let frame = runtime_frame(&tone, (index * 512) as u64);
            barge |= matches!(VadEngine::process(&mut vad, &frame).expect("barge"), VadResult::SpeechBargeIn { .. });
        }
        assert!(barge);
    }

    #[test]
    fn capture_gaps_and_turn_changes_never_join_unrelated_audio() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        let silence = vec![0.0; 512];
        for index in 0..12 {
            let frame = runtime_frame(&silence, index * 512);
            VadEngine::process(&mut vad, &frame).expect("calibration");
        }

        for index in 12..14 {
            let tone = tone_block(0.1, (index - 12) * 512);
            let frame = runtime_frame(&tone, (index * 512) as u64);
            assert_eq!(VadEngine::process(&mut vad, &frame).expect("onset"), VadResult::Silence);
        }
        // A missing 512-sample block invalidates the partial onset.
        let tone = tone_block(0.1, 2 * 512);
        let frame = runtime_frame(&tone, 15 * 512);
        assert_eq!(VadEngine::process(&mut vad, &frame).expect("gap reset"), VadResult::Silence);
        assert!(!vad.is_speaking());

        // The next two contiguous blocks complete the fresh three-block onset.
        for index in 16..18 {
            let tone = tone_block(0.1, (index - 15) * 512);
            let frame = runtime_frame(&tone, (index * 512) as u64);
            let result = VadEngine::process(&mut vad, &frame).expect("fresh onset");
            if index == 17 {
                assert!(matches!(result, VadResult::SpeechStarted { .. }));
            }
        }
        // A new turn epoch cancels the previous partial segment before audio is appended.
        let frame = runtime_frame_for_turn(&tone, 18 * 512, 2);
        assert_eq!(VadEngine::process(&mut vad, &frame).expect("new turn"), VadResult::Silence);
        assert!(!vad.is_speaking());
    }

    #[test]
    fn calibration_and_onset_and_endpoint_follow_default_contract() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        for index in 0..12 {
            let still_calibrating = vad.calibrate(&vec![0.0; 512]).expect("calibrate");
            assert_eq!(still_calibrating, index < 11);
        }
        for i in 0..3 {
            let block = tone_block(0.1, i * 512);
            let event = vad.feed(&block, false, 0.0).expect("feed");
            assert_eq!(matches!(event, Some(SpeechEvent::Started { barge_in: false })), i == 2);
        }
        assert!(vad.is_speaking());
    }

    #[test]
    fn utterance_finishes_after_hysteresis_and_keeps_only_the_short_tail() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        for _ in 0..12 { vad.calibrate(&vec![0.0; 512]).expect("calibrate"); }
        let mut started = false;
        for index in 0..20 {
            let block = tone_block(0.1, index * 512);
            let event = vad.feed(&block, false, 0.0).expect("speech");
            started |= matches!(event, Some(SpeechEvent::Started { barge_in: false }));
        }
        assert!(started);
        assert!(vad.is_speaking());

        let silence = vec![0.0; 512];
        let mut completed = None;
        for _ in 0..20 {
            let event = vad.feed(&silence, false, 0.0).expect("endpoint");
            if let Some(SpeechEvent::Segment { samples, voiced_samples, denoised }) = event {
                completed = Some((samples.len(), voiced_samples, denoised));
                break;
            }
        }
        let (sample_count, voiced_samples, denoised) = completed.expect("completed segment");
        assert_eq!(sample_count, 26 * 512);
        assert!(voiced_samples >= 4_800);
        assert!(!denoised);
        assert!(!vad.is_speaking());
    }

    #[test]
    fn speculative_pause_and_resume_do_not_change_default_endpoint() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        for _ in 0..12 {
            vad.calibrate(&vec![0.0; 512]).expect("calibrate");
        }
        let tone = tone_block(0.1, 0);
        for _ in 0..20 {
            let _ = vad.feed(&tone, false, 0.0).expect("speech");
        }
        assert!(vad.is_speaking());
        assert_eq!(vad.take_pause_transition(), None);

        let silence = vec![0.0; 512];
        for _ in 0..5 {
            let _ = vad.feed(&silence, false, 0.0).expect("early pause");
            assert_eq!(vad.take_pause_transition(), None);
        }
        let _ = vad.feed(&silence, false, 0.0).expect("pause");
        assert_eq!(vad.take_pause_transition(), Some(true));
        assert!(vad.is_paused());
        let draft = vad.draft_snapshot();
        assert_eq!(draft.len(), 20 * 512, "draft must exclude trailing quiet blocks");

        let _ = vad.feed(&tone, false, 0.0).expect("resume");
        assert_eq!(vad.take_pause_transition(), Some(false));
        assert!(!vad.is_paused());

        for _ in 0..15 {
            let event = vad.feed(&silence, false, 0.0).expect("endpoint grace");
            assert!(event.is_none(), "pause signal must not shorten endpointing");
        }
        let endpoint = vad.feed(&silence, false, 0.0).expect("default endpoint");
        assert!(matches!(endpoint, Some(SpeechEvent::Segment { .. })));
        assert!(!vad.is_speaking());
    }

    #[test]
    fn long_utterance_endpoint_stays_at_thirteen_quiet_blocks() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        for _ in 0..12 {
            vad.calibrate(&vec![0.0; 512]).expect("calibrate");
        }
        let tone = tone_block(0.1, 0);
        for _ in 0..40 {
            let _ = vad.feed(&tone, false, 0.0).expect("speech");
        }
        let silence = vec![0.0; 512];
        for _ in 0..12 {
            let event = vad.feed(&silence, false, 0.0).expect("long endpoint grace");
            assert!(event.is_none(), "speculative pause must not shorten the long-utterance endpoint");
        }
        let endpoint = vad.feed(&silence, false, 0.0).expect("long endpoint");
        assert!(matches!(endpoint, Some(SpeechEvent::Segment { .. })));
    }

    #[test]
    fn out_of_band_hum_and_single_click_do_not_start_speech() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        let hum = |offset: usize| -> Vec<f32> {
            (0..512).map(|index| {
                let t = (offset + index) as f32 / 16_000.0;
                0.02 * (2.0 * PI * 60.0 * t).sin()
            }).collect()
        };
        for index in 0..12 {
            vad.calibrate(&hum(index * 512)).expect("calibrate");
        }
        let mut events = 0usize;
        let mut click = hum(12 * 512);
        for sample in click.iter_mut().take(300).skip(100) {
            *sample += 0.3;
        }
        if vad.feed(&click, false, 0.0).expect("click").is_some() { events += 1; }
        for index in 13..80 {
            if vad.feed(&hum(index * 512), false, 0.0).expect("hum").is_some() { events += 1; }
        }
        assert_eq!(events, 0);
        assert!(!vad.is_speaking());
    }

    #[test]
    fn short_bumps_are_rejected_after_tail_and_silence() {
        let mut config = VadConfig::default();
        config.min_voiced_ms = 300;
        let mut vad = VadSegmenter::new(config).expect("VAD");
        for _ in 0..12 { vad.calibrate(&vec![0.0; 512]).expect("calibrate"); }
        let tone = tone_block(0.1, 0);
        for _ in 0..3 { let _ = vad.feed(&tone, false, 0.0).expect("onset"); }
        let silence = vec![0.0; 512];
        let mut result = None;
        for index in 0..30 {
            result = vad.feed(&silence, false, 0.0).expect("silence")
                .map(|event| event.kind());
            if index == 5 {
                assert!(vad.draft_snapshot().is_empty(), "short noise must not launch speculative ASR");
            }
            if result.is_some() { break; }
        }
        assert_eq!(result, Some(SpeechEventKind::RejectedNoise));
        assert!(vad.take_rejected_segment());
    }

    #[test]
    fn barge_in_requires_calibration_and_persistent_loudness() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        for _ in 0..12 { vad.calibrate(&vec![0.0; 512]).expect("calibrate"); }
        let quiet = vec![0.0; 512];
        for _ in 0..14 { assert!(vad.feed(&quiet, true, 0.0).expect("barge calibration").is_none()); }
        let human = tone_block(0.2, 0);
        let mut started = false;
        for _ in 0..12 {
            started |= matches!(vad.feed(&human, true, 0.0).expect("barge check"), Some(SpeechEvent::Started { barge_in: true }));
        }
        assert!(started);
    }

    #[test]
    fn playback_echo_does_not_trigger_barge_in_but_louder_speech_does() {
        let mut vad = VadSegmenter::new(VadConfig::default()).expect("VAD");
        for _ in 0..12 { vad.calibrate(&vec![0.0; 512]).expect("calibrate"); }
        let echo = tone_block(0.1, 0);
        for _ in 0..14 {
            assert!(vad.feed(&echo, true, 0.1).expect("echo calibration").is_none());
        }
        for _ in 0..12 {
            assert!(vad.feed(&echo, true, 0.1).expect("speaker echo").is_none());
        }

        let human = tone_block(0.3, 0);
        let mut interrupted = false;
        for _ in 0..12 {
            interrupted |= matches!(
                vad.feed(&human, true, 0.1).expect("human interruption"),
                Some(SpeechEvent::Started { barge_in: true }),
            );
        }
        assert!(interrupted);
    }

    #[test]
    fn noise_reduction_is_independently_switchable_and_keeps_length() {
        let mut reducer = SpectralNoiseReducer::new(4096, 12).expect("reducer");
        let quiet = tone_block(0.002, 0);
        for _ in 0..12 { reducer.calibrate_block(&quiet, true).expect("calibrate"); }
        let input = tone_block(0.2, 0).into_iter().chain(vec![0.0; 1024]).collect::<Vec<_>>();
        let mut output = vec![0.0; input.len()];
        assert_eq!(reducer.process(&input, &mut output).expect("process"), input.len());
        assert!(output.iter().all(|sample| sample.is_finite()));
    }
}
