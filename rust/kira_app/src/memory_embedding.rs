//! Explicit provider boundary for Memory vector indexing and bounded semantic retrieval.
//!
//! The Memory domain never reads provider settings or credentials. A Settings/Provider adapter
//! supplies an immutable model contract and an embedding port; requests carry the parent
//! Deadline and shared monotonic clock so providers cannot extend Chat's latency budget.

use kira_core::kernel::{Deadline, MonotonicClock};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmbeddingPurpose {
    Query,
    Index,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemoryEmbeddingContract {
    pub model_tag: String,
    pub index_version: u32,
    pub batch_size: usize,
    pub flat_index_cap: usize,
}

impl MemoryEmbeddingContract {
    pub fn new(
        model_tag: impl Into<String>,
        index_version: u32,
        batch_size: usize,
        flat_index_cap: usize,
    ) -> Result<Self, &'static str> {
        let model_tag = model_tag.into();
        if model_tag.trim().is_empty()
            || model_tag.len() > 128
            || index_version == 0
            || !(1..=64).contains(&batch_size)
            || !(1..=1_000_000).contains(&flat_index_cap)
        {
            return Err("invalid Memory embedding contract");
        }
        Ok(Self {
            model_tag,
            index_version,
            batch_size,
            flat_index_cap,
        })
    }
}

/// External embedding implementation. It must return one finite, non-empty vector per input
/// string, keep one dimensionality within a batch, and stop work when the supplied deadline expires.
/// Network calls, provider authentication, quotas and settings remain outside Memory.
pub trait MemoryEmbeddingPort: Send + Sync {
    fn embed(
        &self,
        texts: &[String],
        purpose: EmbeddingPurpose,
        deadline: &Deadline,
        clock: &dyn MonotonicClock,
    ) -> Result<Option<Vec<Vec<f32>>>, String>;
}

#[derive(Clone)]
pub struct MemoryEmbeddingBinding {
    pub contract: MemoryEmbeddingContract,
    pub provider: Arc<dyn MemoryEmbeddingPort>,
    pub monotonic_clock: Arc<dyn MonotonicClock>,
}

impl MemoryEmbeddingBinding {
    pub fn new(
        contract: MemoryEmbeddingContract,
        provider: Arc<dyn MemoryEmbeddingPort>,
        monotonic_clock: Arc<dyn MonotonicClock>,
    ) -> Self {
        Self {
            contract,
            provider,
            monotonic_clock,
        }
    }

    pub fn validate_vectors(&self, vectors: &[Vec<f32>], expected_count: usize) -> bool {
        if vectors.len() != expected_count || vectors.is_empty() {
            return false;
        }
        let dimensions = vectors[0].len();
        dimensions > 0
            && vectors.iter().all(|vector| {
                vector.len() == dimensions
                    && vector.iter().all(|value| value.is_finite())
                    && vector.iter().any(|value| value.abs() > f32::EPSILON)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira_core::kernel::ManualClock;

    struct FixedEmbedder;

    impl MemoryEmbeddingPort for FixedEmbedder {
        fn embed(
            &self,
            texts: &[String],
            _purpose: EmbeddingPurpose,
            deadline: &Deadline,
            clock: &dyn MonotonicClock,
        ) -> Result<Option<Vec<Vec<f32>>>, String> {
            if deadline.expired(clock) {
                return Ok(None);
            }
            Ok(Some(
                texts
                    .iter()
                    .map(|_| vec![0.25, 0.5, 0.75])
                    .collect(),
            ))
        }
    }

    #[test]
    fn contract_rejects_unbounded_or_empty_configuration() {
        assert!(MemoryEmbeddingContract::new("", 1, 16, 10_000).is_err());
        assert!(MemoryEmbeddingContract::new("provider/model", 0, 16, 10_000).is_err());
        assert!(MemoryEmbeddingContract::new("provider/model", 1, 0, 10_000).is_err());
        assert!(MemoryEmbeddingContract::new("provider/model", 1, 16, 0).is_err());
    }

    #[test]
    fn provider_port_is_deadline_aware_and_validates_batch_shape() {
        let clock = Arc::new(ManualClock::new(100));
        let binding = MemoryEmbeddingBinding::new(
            MemoryEmbeddingContract::new("provider/model", 1, 16, 10_000).unwrap(),
            Arc::new(FixedEmbedder),
            clock.clone(),
        );
        let deadline = Deadline::after(clock.as_ref(), std::time::Duration::from_secs(1));
        let vectors = binding
            .provider
            .embed(
                &["a".to_owned(), "b".to_owned()],
                EmbeddingPurpose::Index,
                &deadline,
                clock.as_ref(),
            )
            .unwrap()
            .unwrap();
        assert!(binding.validate_vectors(&vectors, 2));
        assert!(!binding.validate_vectors(&vectors, 1));
        assert!(!binding.validate_vectors(&[vec![1.0], vec![1.0, 2.0]], 2));
        assert!(!binding.validate_vectors(&[vec![f32::NAN]], 1));

        clock.advance(std::time::Duration::from_secs(1));
        assert!(deadline.expired(clock.as_ref()));
    }
}
