use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

const CAPACITY: usize = 512;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quantiles {
    pub samples: u64,
    pub p50_ns: u64,
    pub p95_ns: u64,
    pub p99_ns: u64,
    pub max_ns: u64,
}

struct Slot {
    sequence: AtomicU64,
    value: AtomicU64,
}

struct Ring {
    next: AtomicU64,
    slots: Box<[Slot]>,
}

impl Default for Ring {
    fn default() -> Self {
        let slots = (0..CAPACITY)
            .map(|_| Slot {
                sequence: AtomicU64::new(0),
                value: AtomicU64::new(0),
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self { next: AtomicU64::new(0), slots }
    }
}

impl Ring {
    fn record(&self, value_ns: u64) {
        let sequence = self.next.fetch_add(1, Ordering::Relaxed);
        let slot = &self.slots[(sequence % CAPACITY as u64) as usize];
        slot.sequence.store(sequence.wrapping_mul(2).wrapping_add(1), Ordering::Release);
        slot.value.store(value_ns, Ordering::Relaxed);
        slot.sequence.store(sequence.wrapping_mul(2).wrapping_add(2), Ordering::Release);
    }

    fn samples(&self) -> Vec<u64> {
        let end = self.next.load(Ordering::Acquire);
        let start = end.saturating_sub(CAPACITY as u64);
        let mut values = Vec::with_capacity((end - start) as usize);
        for sequence in start..end {
            let expected = sequence.wrapping_mul(2).wrapping_add(2);
            let slot = &self.slots[(sequence % CAPACITY as u64) as usize];
            let before = slot.sequence.load(Ordering::Acquire);
            if before != expected { continue; }
            let value = slot.value.load(Ordering::Relaxed);
            if before == slot.sequence.load(Ordering::Acquire) {
                values.push(value);
            }
        }
        values
    }

    fn quantiles(&self) -> Quantiles {
        let mut values = self.samples();
        if values.is_empty() { return Quantiles::default(); }
        values.sort_unstable();
        let percentile = |numerator: usize| {
            let rank = values.len().saturating_mul(numerator).saturating_add(99) / 100;
            values[rank.saturating_sub(1).min(values.len() - 1)]
        };
        Quantiles {
            samples: values.len() as u64,
            p50_ns: percentile(50),
            p95_ns: percentile(95),
            p99_ns: percentile(99),
            max_ns: values[values.len() - 1],
        }
    }
}

#[derive(Clone, Copy)]
pub enum Stage {
    NormalizeFa,
    NormalizeTts,
    NumberExpansion,
    SpeechCleanup,
    TranscriptCleanup,
    SentenceSplit,
    Prosody,
    PitchPcm,
    PitchWav,
    WavAssembly,
    WavSilence,
    ClauseSplit,
}

impl Stage {
    pub const ALL: [Self; 12] = [
        Self::NormalizeFa,
        Self::NormalizeTts,
        Self::NumberExpansion,
        Self::SpeechCleanup,
        Self::TranscriptCleanup,
        Self::SentenceSplit,
        Self::Prosody,
        Self::PitchPcm,
        Self::PitchWav,
        Self::WavAssembly,
        Self::WavSilence,
        Self::ClauseSplit,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::NormalizeFa => "normalize_fa",
            Self::NormalizeTts => "normalize_tts",
            Self::NumberExpansion => "number_expansion",
            Self::SpeechCleanup => "speech_cleanup",
            Self::TranscriptCleanup => "transcript_cleanup",
            Self::SentenceSplit => "sentence_split",
            Self::Prosody => "prosody",
            Self::PitchPcm => "pitch_pcm",
            Self::PitchWav => "pitch_wav",
            Self::WavAssembly => "wav_assembly",
            Self::WavSilence => "wav_silence",
            Self::ClauseSplit => "clause_split",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::NormalizeFa => 0,
            Self::NormalizeTts => 1,
            Self::NumberExpansion => 2,
            Self::SpeechCleanup => 3,
            Self::TranscriptCleanup => 4,
            Self::SentenceSplit => 5,
            Self::Prosody => 6,
            Self::PitchPcm => 7,
            Self::PitchWav => 8,
            Self::WavAssembly => 9,
            Self::WavSilence => 10,
            Self::ClauseSplit => 11,
        }
    }
}

struct Telemetry {
    rings: [Ring; 12],
}

impl Default for Telemetry {
    fn default() -> Self {
        Self { rings: std::array::from_fn(|_| Ring::default()) }
    }
}

static TELEMETRY: OnceLock<Telemetry> = OnceLock::new();

fn telemetry() -> &'static Telemetry {
    TELEMETRY.get_or_init(Telemetry::default)
}

pub fn measure<R>(stage: Stage, operation: impl FnOnce() -> R) -> R {
    let started = Instant::now();
    let result = operation();
    telemetry().rings[stage.index()].record(
        started.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64,
    );
    result
}

pub fn snapshot() -> Vec<(&'static str, Quantiles, Vec<u64>)> {
    let metrics = telemetry();
    Stage::ALL.iter().copied().map(|stage| {
        let ring = &metrics.rings[stage.index()];
        (stage.name(), ring.quantiles(), ring.samples())
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_keep_a_bounded_window_and_percentiles() {
        let ring = Ring::default();
        for sample in 1..=100 {
            ring.record(sample);
        }
        let metrics = ring.quantiles();
        assert_eq!(metrics.samples, 100);
        assert_eq!(metrics.p50_ns, 50);
        assert_eq!(metrics.p95_ns, 95);
        assert_eq!(metrics.p99_ns, 99);
        assert_eq!(metrics.max_ns, 100);
    }

    #[test]
    fn metrics_snapshot_includes_every_named_stage() {
        let names = Stage::ALL.map(Stage::name);
        assert!(names.contains(&"normalize_fa"));
        assert!(names.contains(&"clause_split"));
        assert!(names.contains(&"pitch_wav"));
        assert!(names.contains(&"wav_silence"));
    }
}
