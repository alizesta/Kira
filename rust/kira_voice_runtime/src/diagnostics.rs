use std::sync::atomic::{AtomicU64, Ordering};

const RING_CAPACITY: usize = 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MetricQuantiles {
    pub samples: u64,
    pub p50_ns: u64,
    pub p95_ns: u64,
    pub p99_ns: u64,
    pub max_ns: u64,
}

struct RingSlot {
    sequence: AtomicU64,
    value_ns: AtomicU64,
}

pub struct DiagnosticRing {
    next_sequence: AtomicU64,
    slots: Box<[RingSlot]>,
}

impl Default for DiagnosticRing {
    fn default() -> Self {
        let slots = (0..RING_CAPACITY)
            .map(|_| RingSlot {
                sequence: AtomicU64::new(0),
                value_ns: AtomicU64::new(0),
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self { next_sequence: AtomicU64::new(0), slots }
    }
}

impl DiagnosticRing {
    /// Record one nanosecond duration without locking or allocating.
    pub fn record_ns(&self, value_ns: u64) {
        let sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        let index = (sequence % self.slots.len() as u64) as usize;
        let slot = &self.slots[index];
        slot.sequence.store(sequence.wrapping_mul(2).wrapping_add(1), Ordering::Release);
        slot.value_ns.store(value_ns, Ordering::Relaxed);
        slot.sequence.store(sequence.wrapping_mul(2).wrapping_add(2), Ordering::Release);
    }

    /// Copy the most recent stable samples. Call only from a non-real-time thread.
    pub fn samples(&self) -> Vec<u64> {
        let end = self.next_sequence.load(Ordering::Acquire);
        let start = end.saturating_sub(self.slots.len() as u64);
        let mut values = Vec::with_capacity((end - start) as usize);
        for sequence in start..end {
            let expected = sequence.wrapping_mul(2).wrapping_add(2);
            let slot = &self.slots[(sequence % self.slots.len() as u64) as usize];
            let before = slot.sequence.load(Ordering::Acquire);
            if before != expected { continue; }
            let value = slot.value_ns.load(Ordering::Relaxed);
            if before == slot.sequence.load(Ordering::Acquire) {
                values.push(value);
            }
        }
        values
    }

    pub fn quantiles(&self) -> MetricQuantiles {
        let mut samples = self.samples();
        if samples.is_empty() { return MetricQuantiles::default(); }
        samples.sort_unstable();
        let percentile = |numerator: usize| -> u64 {
            let rank = samples.len().saturating_mul(numerator).saturating_add(99) / 100;
            samples[rank.saturating_sub(1).min(samples.len() - 1)]
        };
        MetricQuantiles {
            samples: samples.len() as u64,
            p50_ns: percentile(50),
            p95_ns: percentile(95),
            p99_ns: percentile(99),
            max_ns: samples[samples.len() - 1],
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceDiagnosticRing {
    pub capture_callback_ns: Vec<u64>,
    pub playback_callback_ns: Vec<u64>,
    pub capture_queue_age_ns: Vec<u64>,
    pub playback_queue_age_ns: Vec<u64>,
    pub dsp_processing_ns: Vec<u64>,
}
