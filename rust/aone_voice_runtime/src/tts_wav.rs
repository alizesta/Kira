//! PCM-WAV adapters for the sentence synthesis contract.
//!
//! The adapters keep model/runtime hosting outside the device owner. Piper,
//! Kitten and cloud integrations provide a WAV backend; this module validates
//! and converts its output to the active CPAL F32 device specification.

use crate::{
    AudioBuffer, AudioError, AudioFrame, AudioResult, AudioSpec, FrameMetadata,
    LinearResampler, SampleFormat, TtsCancellationToken, TtsEngine, TtsEngineKind,
    TtsProfileSnapshot, TtsRequest, TtsSynthesis, resampled_frame_count,
};

const MAX_WAV_BYTES: usize = 64 * 1024 * 1024;
const MAX_TTS_OUTPUT_BYTES: u128 = 64 * 1024 * 1024;
const MAX_WAV_SECONDS: u32 = 120;
const MAX_WAV_CHANNELS: u16 = 8;
const MIN_WAV_SAMPLE_RATE: u32 = 8_000;
const MAX_WAV_SAMPLE_RATE: u32 = 192_000;

#[derive(Debug, Clone, Copy)]
struct WavFormat {
    tag: u16,
    channels: u16,
    sample_rate: u32,
    block_align: u16,
    bits_per_sample: u16,
}

pub trait WavSynthesisBackend: Send + 'static {
    /// Returns one completed WAV sentence. Implementations should check the
    /// token during long network/process operations and terminate promptly.
    fn synthesize_wav(
        &mut self,
        request: &TtsRequest,
        sentence_index: u32,
        profile: &TtsProfileSnapshot,
        cancellation: &TtsCancellationToken,
    ) -> AudioResult<Vec<u8>>;
}

pub struct PiperWavAdapter<B> {
    backend: B,
    output_spec: AudioSpec,
}
pub struct KittenWavAdapter<B> {
    backend: B,
    output_spec: AudioSpec,
}
pub struct CloudWavAdapter<B> {
    backend: B,
    output_spec: AudioSpec,
}

/// One scheduler can route immutable per-character snapshots to all configured
/// WAV engines without creating a second playback queue or device owner.
pub struct RoutedWavTtsEngine {
    piper: Option<Box<dyn WavSynthesisBackend>>,
    kitten: Option<Box<dyn WavSynthesisBackend>>,
    cloud: Option<Box<dyn WavSynthesisBackend>>,
    output_spec: AudioSpec,
}

impl RoutedWavTtsEngine {
    pub fn new(
        output_spec: AudioSpec,
        piper: Option<Box<dyn WavSynthesisBackend>>,
        kitten: Option<Box<dyn WavSynthesisBackend>>,
        cloud: Option<Box<dyn WavSynthesisBackend>>,
    ) -> AudioResult<Self> {
        validate_output_spec(output_spec)?;
        if piper.is_none() && kitten.is_none() && cloud.is_none() {
            return Err(AudioError::InvalidConfiguration("no TTS synthesis backend is configured"));
        }
        Ok(Self { piper, kitten, cloud, output_spec })
    }

    pub fn supports(&self, engine: TtsEngineKind) -> bool {
        match engine {
            TtsEngineKind::Piper => self.piper.is_some(),
            TtsEngineKind::Kitten => self.kitten.is_some(),
            TtsEngineKind::CloudWav => self.cloud.is_some(),
        }
    }
}

impl TtsEngine for RoutedWavTtsEngine {
    fn synthesize(
        &mut self,
        request: &TtsRequest,
        sentence_index: u32,
        profile: &TtsProfileSnapshot,
        cancellation: &TtsCancellationToken,
    ) -> AudioResult<Vec<AudioFrame>> {
        let (backend, kind) = match profile.engine {
            TtsEngineKind::Piper => (self.piper.as_deref_mut(), TtsEngineKind::Piper),
            TtsEngineKind::Kitten => (self.kitten.as_deref_mut(), TtsEngineKind::Kitten),
            TtsEngineKind::CloudWav => (self.cloud.as_deref_mut(), TtsEngineKind::CloudWav),
        };
        let backend = backend.ok_or(match kind {
            TtsEngineKind::Kitten => AudioError::InvalidConfiguration(
                "Kitten TTS has no native Rust inference backend in this build",
            ),
            TtsEngineKind::CloudWav => AudioError::InvalidConfiguration(
                "Gemini Cloud TTS backend is not configured",
            ),
            TtsEngineKind::Piper => AudioError::InvalidConfiguration(
                "Piper TTS backend is not configured",
            ),
        })?;
        render_backend(
            backend,
            kind,
            self.output_spec,
            request,
            sentence_index,
            profile,
            cancellation,
        )
    }
}

impl<B> PiperWavAdapter<B> {
    pub fn new(backend: B, output_spec: AudioSpec) -> AudioResult<Self> {
        validate_output_spec(output_spec)?;
        Ok(Self { backend, output_spec })
    }
}
impl<B> KittenWavAdapter<B> {
    pub fn new(backend: B, output_spec: AudioSpec) -> AudioResult<Self> {
        validate_output_spec(output_spec)?;
        Ok(Self { backend, output_spec })
    }
}
impl<B> CloudWavAdapter<B> {
    pub fn new(backend: B, output_spec: AudioSpec) -> AudioResult<Self> {
        validate_output_spec(output_spec)?;
        Ok(Self { backend, output_spec })
    }
}

fn validate_output_spec(spec: AudioSpec) -> AudioResult<()> {
    if spec.format() != SampleFormat::F32 {
        return Err(AudioError::UnsupportedFormat("TTS WAV adapters require an F32 device output specification"));
    }
    Ok(())
}

fn contains_arabic_script(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(
            character as u32,
            0x0600..=0x06ff
                | 0x0750..=0x077f
                | 0x08a0..=0x08ff
                | 0xfb50..=0xfdff
                | 0xfe70..=0xfeff
        )
    })
}

fn render_backend<B: WavSynthesisBackend + ?Sized>(
    backend: &mut B,
    expected_engine: TtsEngineKind,
    output_spec: AudioSpec,
    request: &TtsRequest,
    sentence_index: u32,
    profile: &TtsProfileSnapshot,
    cancellation: &TtsCancellationToken,
) -> AudioResult<Vec<AudioFrame>> {
    profile.validate()?;
    if profile.engine != expected_engine || request.character_id != profile.character_id {
        return Err(AudioError::InvalidConfiguration("TTS adapter does not match the immutable character profile"));
    }
    if cancellation.is_cancelled() {
        return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
    }
    if expected_engine == TtsEngineKind::Kitten && contains_arabic_script(&request.text) {
        return Err(AudioError::InvalidConfiguration("Kitten TTS does not accept Persian or Arabic text"));
    }
    let clauses = if expected_engine == TtsEngineKind::CloudWav {
        vec![request.text.trim().to_owned()]
    } else {
        split_tts_clauses(&request.text)
    };
    if clauses.is_empty() {
        return Err(AudioError::InvalidBuffer("TTS sentence contains no speakable clauses"));
    }
    // Pauses are added here; the backend must not append its own sentence silence on top.
    let mut backend_profile = profile.clone();
    backend_profile.prosody.sentence_pause_ms = 0;
    let mut output_frames = Vec::new();
    let mut next_sample_index = 0u64;
    let mut next_sequence = 0u64;

    if sentence_index > 0 {
        append_silence(
            &mut output_frames, output_spec, request.turn_epoch,
            &mut next_sample_index, &mut next_sequence, profile.prosody.sentence_pause_ms,
        )?;
    }
    for (clause_index, clause) in clauses.iter().enumerate() {
        if cancellation.is_cancelled() {
            return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
        }
        let mut clause_request = request.clone();
        clause_request.text = clause.clone();
        let payload = backend.synthesize_wav(&clause_request, sentence_index, &backend_profile, cancellation)?;
        if cancellation.is_cancelled() {
            return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
        }
        let source_frames = decode_pcm_wav(&payload, request.turn_epoch)?;
        let mut converted = convert_to_output_spec(source_frames, output_spec)?;
        apply_profile_volume(&mut converted, profile.volume_milli)?;
        append_frames(
            &mut output_frames, converted, request.turn_epoch,
            &mut next_sample_index, &mut next_sequence,
        )?;
        if clause_index + 1 < clauses.len() {
            append_silence(
                &mut output_frames, output_spec, request.turn_epoch,
                &mut next_sample_index, &mut next_sequence, profile.prosody.comma_pause_ms,
            )?;
        }
    }
    if cancellation.is_cancelled() {
        return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
    }
    Ok(output_frames)
}

macro_rules! impl_wav_tts_engine {
    ($adapter:ident, $kind:expr) => {
        impl<B: WavSynthesisBackend> TtsEngine for $adapter<B> {
            fn synthesize(
                &mut self,
                request: &TtsRequest,
                sentence_index: u32,
                profile: &TtsProfileSnapshot,
                cancellation: &TtsCancellationToken,
            ) -> AudioResult<Vec<AudioFrame>> {
                render_backend(
                    &mut self.backend,
                    $kind,
                    self.output_spec,
                    request,
                    sentence_index,
                    profile,
                    cancellation,
                )
            }
        }
    };
}
impl_wav_tts_engine!(PiperWavAdapter, TtsEngineKind::Piper);
impl_wav_tts_engine!(KittenWavAdapter, TtsEngineKind::Kitten);
impl_wav_tts_engine!(CloudWavAdapter, TtsEngineKind::CloudWav);

fn split_tts_clauses(text: &str) -> Vec<String> {
    let mut clauses = Vec::new();
    let mut current = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        // "1,000" is one number, not two clauses.
        let in_number = current.chars().last().is_some_and(char::is_numeric)
            && characters.peek().is_some_and(|next| next.is_numeric());
        current.push(character);
        if matches!(character, ',' | '،' | ';' | '؛') && !in_number {
            let clause = current.trim().to_owned();
            if !clause.is_empty() { clauses.push(clause); }
            current.clear();
        }
    }
    let tail = current.trim();
    if !tail.is_empty() { clauses.push(tail.to_owned()); }
    clauses
}

fn apply_profile_volume(frames: &mut [AudioFrame], volume_milli: u16) -> AudioResult<()> {
    let gain = f32::from(volume_milli) / 1000.0;
    for frame in frames {
        let valid_samples = frame.buffer.valid_samples();
        let samples = frame.buffer.f32_capacity_mut()?;
        if valid_samples > samples.len() {
            return Err(AudioError::InvalidBuffer("TTS output valid sample count exceeds its buffer"));
        }
        for sample in samples.iter_mut().take(valid_samples) {
            if !sample.is_finite() {
                return Err(AudioError::InvalidBuffer("TTS output contains a non-finite sample"));
            }
            *sample = (*sample * gain).clamp(-1.0, 1.0);
        }
    }
    Ok(())
}

fn append_frames(
    output: &mut Vec<AudioFrame>,
    frames: Vec<AudioFrame>,
    turn_epoch: u64,
    next_sample_index: &mut u64,
    next_sequence: &mut u64,
) -> AudioResult<()> {
    for mut frame in frames {
        if frame.metadata.turn_epoch != turn_epoch || frame.spec.format() != SampleFormat::F32 {
            return Err(AudioError::InvalidBuffer("TTS adapter frame has the wrong epoch or sample format"));
        }
        frame.metadata.first_sample_index = *next_sample_index;
        frame.metadata.sequence = *next_sequence;
        frame.metadata.captured_at_ns = ((*next_sample_index as u128) * 1_000_000_000u128
            / u128::from(frame.spec.sample_rate_hz())).min(u128::from(u64::MAX)) as u64;
        let next_index = next_sample_index.checked_add(frame.frame_count() as u64)
            .ok_or(AudioError::InvalidBuffer("TTS output sample clock overflow"))?;
        let output_bytes = u128::from(next_index)
            .checked_mul(u128::from(frame.spec.channels()))
            .and_then(|samples| samples.checked_mul(4))
            .ok_or(AudioError::InvalidBuffer("TTS output byte count overflow"))?;
        if output_bytes > MAX_TTS_OUTPUT_BYTES {
            return Err(AudioError::InvalidBuffer("TTS sentence exceeds the 64 MiB output limit"));
        }
        *next_sample_index = next_index;
        *next_sequence = next_sequence.checked_add(1)
            .ok_or(AudioError::InvalidBuffer("TTS output sequence overflow"))?;
        output.push(frame);
    }
    Ok(())
}

fn append_silence(
    output: &mut Vec<AudioFrame>,
    spec: AudioSpec,
    turn_epoch: u64,
    next_sample_index: &mut u64,
    next_sequence: &mut u64,
    duration_ms: u16,
) -> AudioResult<()> {
    let total_frames = (u64::from(spec.sample_rate_hz()) * u64::from(duration_ms) / 1000) as usize;
    let packet_frames = (spec.sample_rate_hz() as usize / 50).max(1);
    let channels = usize::from(spec.channels());
    let mut remaining = total_frames;
    while remaining > 0 {
        let count = packet_frames.min(remaining);
        let next_index = next_sample_index.checked_add(count as u64)
            .ok_or(AudioError::InvalidBuffer("TTS pause sample clock overflow"))?;
        let output_bytes = u128::from(next_index)
            .checked_mul(u128::from(spec.channels()))
            .and_then(|samples| samples.checked_mul(4))
            .ok_or(AudioError::InvalidBuffer("TTS pause byte count overflow"))?;
        if output_bytes > MAX_TTS_OUTPUT_BYTES {
            return Err(AudioError::InvalidBuffer("TTS sentence exceeds the 64 MiB output limit"));
        }
        let sample_count = count.checked_mul(channels)
            .ok_or(AudioError::InvalidBuffer("TTS pause sample count overflow"))?;
        let mut buffer = AudioBuffer::new(SampleFormat::F32, sample_count);
        buffer.f32_capacity_mut()?.fill(0.0);
        buffer.set_valid_samples(sample_count)?;
        let timestamp = ((*next_sample_index as u128) * 1_000_000_000u128
            / u128::from(spec.sample_rate_hz())).min(u128::from(u64::MAX)) as u64;
        output.push(AudioFrame::new(
            spec,
            FrameMetadata {
                sequence: *next_sequence,
                first_sample_index: *next_sample_index,
                captured_at_ns: timestamp,
                turn_epoch,
            },
            buffer,
        )?);
        *next_sample_index = next_index;
        *next_sequence = next_sequence.checked_add(1)
            .ok_or(AudioError::InvalidBuffer("TTS pause sequence overflow"))?;
        remaining -= count;
    }
    Ok(())
}

/// Decode a user-provided WAV and prepare it for the active CPAL output.
pub fn decode_wav_for_output(
    payload: &[u8],
    output_spec: AudioSpec,
    turn_epoch: u64,
    volume_milli: u16,
) -> AudioResult<(Vec<AudioFrame>, Vec<f32>)> {
    validate_output_spec(output_spec)?;
    let source = decode_pcm_wav(payload, turn_epoch)?;
    let mut frames = convert_to_output_spec(source, output_spec)?;
    apply_profile_volume(&mut frames, volume_milli)?;
    let synthesis = TtsSynthesis::from_frames(frames, turn_epoch)?;
    Ok(synthesis.into_parts())
}

pub fn decode_pcm_wav(payload: &[u8], turn_epoch: u64) -> AudioResult<Vec<AudioFrame>> {
    if payload.len() < 12 || payload.len() > MAX_WAV_BYTES
        || &payload[0..4] != b"RIFF" || &payload[8..12] != b"WAVE"
    {
        return Err(AudioError::InvalidBuffer("TTS output is not a bounded RIFF/WAVE file"));
    }
    let riff_size = read_u32(payload, 4)? as usize;
    let riff_end = riff_size.checked_add(8)
        .ok_or(AudioError::InvalidBuffer("WAV RIFF length overflow"))?;
    if riff_end > payload.len() || riff_end < 12 {
        return Err(AudioError::InvalidBuffer("WAV RIFF length exceeds the payload"));
    }

    let mut format = None;
    let mut data_range = None;
    let mut cursor = 12usize;
    while cursor.checked_add(8).is_some_and(|end| end <= riff_end) {
        let chunk_id = &payload[cursor..cursor + 4];
        let chunk_len = read_u32(payload, cursor + 4)? as usize;
        let chunk_start = cursor + 8;
        let chunk_end = chunk_start.checked_add(chunk_len)
            .ok_or(AudioError::InvalidBuffer("WAV chunk length overflow"))?;
        if chunk_end > riff_end {
            return Err(AudioError::InvalidBuffer("WAV chunk exceeds the RIFF container"));
        }
        if chunk_id == b"fmt " {
            if format.is_some() || chunk_len < 16 {
                return Err(AudioError::InvalidBuffer("WAV format chunk is duplicated or truncated"));
            }
            format = Some(WavFormat {
                tag: read_u16(payload, chunk_start)?,
                channels: read_u16(payload, chunk_start + 2)?,
                sample_rate: read_u32(payload, chunk_start + 4)?,
                block_align: read_u16(payload, chunk_start + 12)?,
                bits_per_sample: read_u16(payload, chunk_start + 14)?,
            });
        } else if chunk_id == b"data" {
            if data_range.is_some() {
                return Err(AudioError::InvalidBuffer("multiple WAV data chunks are unsupported"));
            }
            data_range = Some(chunk_start..chunk_end);
        }
        cursor = chunk_end.checked_add(chunk_len & 1)
            .ok_or(AudioError::InvalidBuffer("WAV padding offset overflow"))?;
    }

    let format = format.ok_or(AudioError::InvalidBuffer("WAV format chunk is missing"))?;
    let data_range = data_range.ok_or(AudioError::InvalidBuffer("WAV data chunk is missing"))?;
    if !(1..=MAX_WAV_CHANNELS).contains(&format.channels)
        || !(MIN_WAV_SAMPLE_RATE..=MAX_WAV_SAMPLE_RATE).contains(&format.sample_rate)
    {
        return Err(AudioError::InvalidConfiguration("WAV channel count or sample rate is outside supported bounds"));
    }
    let bytes_per_sample = match (format.tag, format.bits_per_sample) {
        (1, 16) | (3, 32) => usize::from(format.bits_per_sample / 8),
        _ => return Err(AudioError::UnsupportedFormat("TTS WAV supports PCM16 or IEEE-float32 only")),
    };
    let expected_align = usize::from(format.channels).checked_mul(bytes_per_sample)
        .ok_or(AudioError::InvalidBuffer("WAV block alignment overflow"))?;
    if usize::from(format.block_align) != expected_align {
        return Err(AudioError::InvalidBuffer("WAV block alignment does not match its format"));
    }
    let data = &payload[data_range];
    if data.is_empty() || data.len() % expected_align != 0 {
        return Err(AudioError::InvalidBuffer("WAV data is empty or not frame-aligned"));
    }
    let frame_count = data.len() / expected_align;
    let max_frames = (format.sample_rate as usize)
        .checked_mul(MAX_WAV_SECONDS as usize)
        .ok_or(AudioError::InvalidBuffer("WAV duration limit overflow"))?;
    if frame_count > max_frames {
        return Err(AudioError::InvalidBuffer("TTS WAV exceeds the 120-second limit"));
    }

    let spec = AudioSpec::new(format.sample_rate, format.channels, SampleFormat::F32)?;
    let frames_per_packet = (format.sample_rate as usize / 50).max(1);
    let mut output = Vec::with_capacity((frame_count + frames_per_packet - 1) / frames_per_packet);
    let mut first_frame = 0usize;
    while first_frame < frame_count {
        let packet_frames = frames_per_packet.min(frame_count - first_frame);
        let sample_count = packet_frames.checked_mul(usize::from(format.channels))
            .ok_or(AudioError::InvalidBuffer("WAV packet sample count overflow"))?;
        let mut buffer = AudioBuffer::new(SampleFormat::F32, sample_count);
        let samples = buffer.f32_capacity_mut()?;
        let sample_start = first_frame * usize::from(format.channels);
        for (index, destination) in samples.iter_mut().enumerate() {
            let byte_offset = (sample_start + index) * bytes_per_sample;
            *destination = match (format.tag, format.bits_per_sample) {
                (1, 16) => {
                    let raw = i16::from_le_bytes([data[byte_offset], data[byte_offset + 1]]);
                    f32::from(raw) / 32768.0
                }
                (3, 32) => {
                    let raw = f32::from_le_bytes([
                        data[byte_offset], data[byte_offset + 1],
                        data[byte_offset + 2], data[byte_offset + 3],
                    ]);
                    if !raw.is_finite() {
                        return Err(AudioError::InvalidBuffer("WAV float sample is not finite"));
                    }
                    raw.clamp(-1.0, 1.0)
                }
                _ => return Err(AudioError::UnsupportedFormat("unsupported WAV encoding")),
            };
        }
        buffer.set_valid_samples(sample_count)?;
        let sample_index = first_frame as u64;
        let captured_at_ns = ((sample_index as u128) * 1_000_000_000u128
            / u128::from(format.sample_rate)).min(u128::from(u64::MAX)) as u64;
        output.push(AudioFrame::new(
            spec,
            FrameMetadata {
                sequence: output.len() as u64,
                first_sample_index: sample_index,
                captured_at_ns,
                turn_epoch,
            },
            buffer,
        )?);
        first_frame += packet_frames;
    }
    Ok(output)
}

fn convert_to_output_spec(
    source_frames: Vec<AudioFrame>,
    output_spec: AudioSpec,
) -> AudioResult<Vec<AudioFrame>> {
    validate_output_spec(output_spec)?;
    let Some(first) = source_frames.first() else {
        return Err(AudioError::InvalidBuffer("TTS WAV decoded no frames"));
    };
    let input_spec = first.spec;
    if source_frames.iter().any(|frame| frame.spec != input_spec) {
        return Err(AudioError::InvalidBuffer("decoded WAV frames changed format"));
    }
    if input_spec == output_spec {
        return Ok(source_frames);
    }
    let mut resampler = LinearResampler::new(input_spec, output_spec);
    let mut converted = Vec::with_capacity(source_frames.len());
    for frame in source_frames {
        let target_frames = resampled_frame_count(
            frame.frame_count(),
            input_spec.sample_rate_hz(),
            output_spec.sample_rate_hz(),
        )?.saturating_add(4);
        let capacity_samples = output_spec.samples_for_frames(target_frames)?;
        let output = AudioBuffer::new(SampleFormat::F32, capacity_samples);
        let converted_frame = resampler.process_frame(&frame, output)?;
        if converted_frame.frame_count() > 0 {
            converted.push(converted_frame);
        }
    }
    if converted.is_empty() {
        return Err(AudioError::InvalidBuffer("WAV conversion produced no output frames"));
    }
    Ok(converted)
}

fn read_u16(bytes: &[u8], offset: usize) -> AudioResult<u16> {
    let end = offset.checked_add(2)
        .ok_or(AudioError::InvalidBuffer("WAV integer offset overflow"))?;
    let raw = bytes.get(offset..end)
        .ok_or(AudioError::InvalidBuffer("WAV integer field is truncated"))?;
    Ok(u16::from_le_bytes([raw[0], raw[1]]))
}
fn read_u32(bytes: &[u8], offset: usize) -> AudioResult<u32> {
    let end = offset.checked_add(4)
        .ok_or(AudioError::InvalidBuffer("WAV integer offset overflow"))?;
    let raw = bytes.get(offset..end)
        .ok_or(AudioError::InvalidBuffer("WAV integer field is truncated"))?;
    Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn pcm16_wav(channels: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
        let data_bytes = (samples.len() * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        let byte_rate = rate * u32::from(channels) * 2;
        wav.extend_from_slice(&byte_rate.to_le_bytes());
        wav.extend_from_slice(&(channels * 2).to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for sample in samples {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        wav
    }

    #[test]
    fn decodes_pcm16_and_keeps_turn_and_sample_clock_metadata() {
        let wav = pcm16_wav(1, 24_000, &[0, 16_384, -16_384, 32_767]);
        let frames = decode_pcm_wav(&wav, 9).expect("decode WAV");
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].metadata.turn_epoch, 9);
        assert_eq!(frames[0].metadata.first_sample_index, 0);
        assert_eq!(frames[0].spec.sample_rate_hz(), 24_000);
        assert_eq!(frames[0].buffer.f32().expect("F32 samples"), &[0.0, 0.5, -0.5, 32_767.0 / 32_768.0]);
    }

    #[test]
    fn rejects_truncated_or_oversized_wav_and_unsupported_sample_format() {
        assert!(decode_pcm_wav(b"RIFF", 1).is_err());
        let mut wav = pcm16_wav(1, 16_000, &[0, 1]);
        wav[34..36].copy_from_slice(&24u16.to_le_bytes());
        assert!(decode_pcm_wav(&wav, 1).is_err());
        assert!(decode_pcm_wav(&vec![0; MAX_WAV_BYTES + 1], 1).is_err());
    }

    struct FixtureBackend {
        calls: Arc<AtomicUsize>,
        payload: Vec<u8>,
    }
    impl WavSynthesisBackend for FixtureBackend {
        fn synthesize_wav(
            &mut self,
            _request: &TtsRequest,
            _sentence_index: u32,
            _profile: &TtsProfileSnapshot,
            cancellation: &TtsCancellationToken,
        ) -> AudioResult<Vec<u8>> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            if cancellation.is_cancelled() {
                return Err(AudioError::Cancelled { turn_epoch: 1 });
            }
            Ok(self.payload.clone())
        }
    }


    fn profile(engine: TtsEngineKind) -> TtsProfileSnapshot {
        TtsProfileSnapshot {
            character_id: "kira".to_owned(),
            engine,
            voice_id: Some("mana".to_owned()),
            model_id: Some("mana.onnx".to_owned()),
            rate_milli: 1000,
            volume_milli: 1000,
            prosody: crate::TtsProsodySnapshot::default(),
        }
    }
    fn request() -> TtsRequest {
        TtsRequest {
            request_id: 1,
            turn_epoch: 1,
            character_id: "kira".to_owned(),
            text: "سلام".to_owned(),
            voice_id: Some("mana".to_owned()),
            model_id: Some("mana.onnx".to_owned()),
            rate_milli: 1000,
            volume_milli: 1000,
        }
    }

    #[test]
    fn piper_adapter_applies_sentence_and_comma_pauses_on_the_rust_worker_path() {
        let wav = pcm16_wav(1, 24_000, &[0; 480]);
        let output_spec = AudioSpec::new(48_000, 2, SampleFormat::F32).expect("output spec");
        let calls = Arc::new(AtomicUsize::new(0));
        let backend = FixtureBackend { calls: Arc::clone(&calls), payload: wav };
        let mut piper = PiperWavAdapter::new(backend, output_spec).expect("Piper adapter");
        let mut request = request();
        request.text = "سلام، خوبی".to_owned();
        let mut profile = profile(TtsEngineKind::Piper);
        profile.prosody.comma_pause_ms = 100;
        profile.prosody.sentence_pause_ms = 200;
        let token = TtsCancellationToken::new();
        let frames = piper.synthesize(&request, 1, &profile, &token).expect("synthesize clauses");
        let total_frames = frames.iter().map(|frame| frame.frame_count()).sum::<usize>();
        assert_eq!(calls.load(Ordering::Acquire), 2);
        assert_eq!(total_frames, 16_320);
        let mut expected = 0u64;
        for frame in &frames {
            assert_eq!(frame.metadata.first_sample_index, expected);
            expected += frame.frame_count() as u64;
        }
    }

    #[test]
    fn clause_split_keeps_grouped_numbers_together() {
        assert_eq!(split_tts_clauses("1,000 تا, بله"), ["1,000 تا,", "بله"]);
    }

    #[test]
    fn kitten_rejects_persian_arabic_but_accepts_latin_diacritics() {
        let wav = pcm16_wav(1, 24_000, &[0; 480]);
        let output_spec = AudioSpec::new(48_000, 2, SampleFormat::F32).expect("output spec");
        let calls = Arc::new(AtomicUsize::new(0));
        let backend = FixtureBackend { calls: Arc::clone(&calls), payload: wav };
        let mut kitten = KittenWavAdapter::new(backend, output_spec).expect("Kitten adapter");
        assert!(kitten.synthesize(&request(), 0, &profile(TtsEngineKind::Kitten), &TtsCancellationToken::new()).is_err());
        assert_eq!(calls.load(Ordering::Acquire), 0);
        let mut accented_english = request();
        accented_english.text = "Café au lait".into();
        assert!(kitten.synthesize(
            &accented_english,
            0,
            &profile(TtsEngineKind::Kitten),
            &TtsCancellationToken::new(),
        ).is_ok());
        assert_eq!(calls.load(Ordering::Acquire), 1);
    }

    #[test]
    fn routed_engine_dispatches_each_immutable_profile_through_one_tts_engine() {
        let wav = pcm16_wav(1, 24_000, &[0; 480]);
        let output_spec = AudioSpec::new(48_000, 2, SampleFormat::F32).expect("output spec");
        let piper_calls = Arc::new(AtomicUsize::new(0));
        let kitten_calls = Arc::new(AtomicUsize::new(0));
        let cloud_calls = Arc::new(AtomicUsize::new(0));
        let engine = RoutedWavTtsEngine::new(
            output_spec,
            Some(Box::new(FixtureBackend {
                calls: Arc::clone(&piper_calls),
                payload: wav.clone(),
            })),
            Some(Box::new(FixtureBackend {
                calls: Arc::clone(&kitten_calls),
                payload: wav.clone(),
            })),
            Some(Box::new(FixtureBackend {
                calls: Arc::clone(&cloud_calls),
                payload: wav,
            })),
        ).expect("routed engine");
        assert!(engine.supports(TtsEngineKind::Piper));
        assert!(engine.supports(TtsEngineKind::Kitten));
        assert!(engine.supports(TtsEngineKind::CloudWav));
        let mut engine = engine;
        let token = TtsCancellationToken::new();
        for kind in [TtsEngineKind::Piper, TtsEngineKind::Kitten, TtsEngineKind::CloudWav] {
            let mut selected_request = request();
            if kind == TtsEngineKind::Kitten {
                selected_request.text = "Hello there".into();
            }
            let frames = engine.synthesize(&selected_request, 0, &profile(kind), &token)
                .expect("selected engine synthesis");
            assert_eq!(frames[0].spec, output_spec);
        }
        assert_eq!(piper_calls.load(Ordering::Acquire), 1);
        assert_eq!(kitten_calls.load(Ordering::Acquire), 1);
        assert_eq!(cloud_calls.load(Ordering::Acquire), 1);
    }

    #[test]
    fn routed_engine_fails_closed_when_a_character_engine_is_not_configured() {
        let output_spec = AudioSpec::new(48_000, 2, SampleFormat::F32).expect("output spec");
        let engine = RoutedWavTtsEngine::new(output_spec, None, None, None);
        assert!(engine.is_err());
    }

    #[test]
    fn piper_kitten_and_cloud_wav_adapters_share_the_checked_output_conversion() {
        let wav = pcm16_wav(1, 24_000, &[0; 480]);
        let output_spec = AudioSpec::new(48_000, 2, SampleFormat::F32).expect("output spec");
        let calls = Arc::new(AtomicUsize::new(0));
        let backend = FixtureBackend { calls: Arc::clone(&calls), payload: wav.clone() };
        let mut piper = PiperWavAdapter::new(backend, output_spec).expect("Piper adapter");
        let token = TtsCancellationToken::new();
        let piper_frames = piper.synthesize(&request(), 0, &profile(TtsEngineKind::Piper), &token)
            .expect("Piper adapter synthesis");
        assert_eq!(piper_frames[0].spec, output_spec);

        let backend = FixtureBackend { calls: Arc::clone(&calls), payload: wav.clone() };
        let mut kitten = KittenWavAdapter::new(backend, output_spec).expect("Kitten adapter");
        let mut english_request = request();
        english_request.text = "Hello there".into();
        let kitten_frames = kitten.synthesize(&english_request, 0, &profile(TtsEngineKind::Kitten), &token)
            .expect("Kitten adapter synthesis");
        assert_eq!(kitten_frames[0].spec, output_spec);

        let backend = FixtureBackend { calls: Arc::clone(&calls), payload: wav };
        let mut cloud = CloudWavAdapter::new(backend, output_spec).expect("cloud adapter");
        let cloud_frames = cloud.synthesize(&request(), 0, &profile(TtsEngineKind::CloudWav), &token)
            .expect("cloud adapter synthesis");
        assert_eq!(cloud_frames[0].spec, output_spec);
        assert_eq!(calls.load(Ordering::Acquire), 3);
    }
}
