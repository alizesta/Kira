//! Explicit provider boundary for Memory vector indexing and bounded semantic retrieval.
//!
//! The Memory domain never reads provider settings or credentials. A Settings/Provider adapter
//! supplies an immutable model contract and an embedding port; requests carry the parent
//! Deadline and shared monotonic clock so providers cannot extend Chat's latency budget.

use crate::crash_evidence::CrashEvidenceHandle;
use kira_core::kernel::{Deadline, MonotonicClock};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc,
    },
    panic::{catch_unwind, AssertUnwindSafe},
    thread,
    time::Duration,
};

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
    in_flight: Arc<AtomicUsize>,
    crash_evidence: Option<CrashEvidenceHandle>,
}

struct EmbeddingPermit {
    in_flight: Arc<AtomicUsize>,
}

impl Drop for EmbeddingPermit {
    fn drop(&mut self) {
        self.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

impl MemoryEmbeddingBinding {
    const MAX_IN_FLIGHT: usize = 2;

    pub fn new(
        contract: MemoryEmbeddingContract,
        provider: Arc<dyn MemoryEmbeddingPort>,
        monotonic_clock: Arc<dyn MonotonicClock>,
    ) -> Self {
        Self {
            contract,
            provider,
            monotonic_clock,
            in_flight: Arc::new(AtomicUsize::new(0)),
            crash_evidence: None,
        }
    }

    /// Attach the Runtime-owned evidence queue without changing the provider contract.
    pub fn with_crash_evidence(mut self, handle: CrashEvidenceHandle) -> Self {
        self.crash_evidence = Some(handle);
        self
    }

    /// Run a provider request away from the calling Chat/Memory thread, bounded by the
    /// parent's monotonic deadline. A provider that ignores its cooperative deadline cannot
    /// block the caller or create unbounded detached work: at most two requests per binding
    /// may be in flight, including timed-out calls that have not returned yet.
    pub fn embed_bounded(
        &self,
        texts: &[String],
        purpose: EmbeddingPurpose,
        deadline: &Deadline,
    ) -> Result<Option<Vec<Vec<f32>>>, String> {
        let timeout = deadline.remaining(self.monotonic_clock.as_ref());
        if timeout.is_zero() || texts.is_empty() || texts.len() > self.contract.batch_size {
            return Ok(None);
        }

        let reserved = self.in_flight.fetch_update(
            Ordering::AcqRel,
            Ordering::Acquire,
            |active| (active < Self::MAX_IN_FLIGHT).then_some(active + 1),
        );
        if reserved.is_err() {
            return Ok(None);
        }

        let permit = EmbeddingPermit {
            in_flight: Arc::clone(&self.in_flight),
        };
        let provider = Arc::clone(&self.provider);
        let clock = Arc::clone(&self.monotonic_clock);
        let request_deadline = *deadline;
        let payload = texts.to_vec();
        let crash_evidence = self.crash_evidence.clone();
        let (sender, receiver) = mpsc::sync_channel(1);

        let spawn = thread::Builder::new()
            .name("kira-memory-embedding".to_owned())
            .spawn(move || {
                let _permit = permit;
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    provider.embed(
                        &payload,
                        purpose,
                        &request_deadline,
                        clock.as_ref(),
                    )
                }));
                let result = match outcome {
                    Ok(result) => result,
                    Err(_) => {
                        if let Some(handle) = crash_evidence.as_ref() {
                            let _ = handle.try_record_worker_exit("memory_embedding", None);
                        }
                        Err("Memory embedding provider terminated unexpectedly".to_owned())
                    }
                };
                let _ = sender.send(result);
            });
        if let Err(error) = spawn {
            return Err(format!("could not start Memory embedding worker: {error}"));
        }

        match receiver.recv_timeout(timeout) {
            Ok(Ok(Some(vectors))) if !deadline.expired(self.monotonic_clock.as_ref()) => {
                if self.validate_vectors(&vectors, texts.len()) {
                    Ok(Some(vectors))
                } else {
                    Ok(None)
                }
            }
            Ok(Ok(_)) => Ok(None),
            Ok(Err(error)) => Err(error),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("Memory embedding worker terminated without a result".to_owned())
            }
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

    struct PanicEmbedder;

    impl MemoryEmbeddingPort for PanicEmbedder {
        fn embed(
            &self,
            _texts: &[String],
            _purpose: EmbeddingPurpose,
            _deadline: &Deadline,
            _clock: &dyn MonotonicClock,
        ) -> Result<Option<Vec<Vec<f32>>>, String> {
            panic!("provider panic details must not be forwarded");
        }
    }

    struct EvidenceCollector {
        records: std::sync::Mutex<Vec<crate::crash_evidence::CrashEvidence>>,
    }

    impl crate::crash_evidence::CrashEvidenceSink for EvidenceCollector {
        fn record(&self, evidence: &crate::crash_evidence::CrashEvidence) -> Result<(), ()> {
            self.records.lock().map_err(|_| ())?.push(evidence.clone());
            Ok(())
        }
    }

    #[test]
    fn provider_panic_returns_safe_error_and_records_typed_worker_exit() {
        use crate::{
            crash_evidence::{
                CrashEvidenceKind, CrashEvidenceRuntimeService, PanicPayloadKind,
            },
            RuntimeBuilder,
        };

        let sink = Arc::new(EvidenceCollector { records: Mutex::new(Vec::new()) });
        let crash_service = CrashEvidenceRuntimeService::new_without_panic_hook(4, sink.clone());
        let crash_handle = crash_service.handle();
        let mut runtime = RuntimeBuilder::new()
            .register(crash_service)
            .build()
            .expect("Runtime");
        runtime.start().expect("Runtime start");

        let clock = Arc::new(ManualClock::new(100));
        let binding = MemoryEmbeddingBinding::new(
            MemoryEmbeddingContract::new("provider/panics", 1, 4, 64).unwrap(),
            Arc::new(PanicEmbedder),
            clock.clone(),
        )
        .with_crash_evidence(crash_handle);
        let deadline = Deadline::after(clock.as_ref(), Duration::from_secs(1));
        let input = vec!["query".to_owned()];

        let result = binding.embed_bounded(&input, EmbeddingPurpose::Query, &deadline);
        assert!(matches!(
            result,
            Err(message) if message == "Memory embedding provider terminated unexpectedly"
        ));

        runtime.shutdown();
        let records = sink.records.lock().expect("evidence records");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].kind, CrashEvidenceKind::NativeWorkerExit);
        assert_eq!(records[0].worker_name.as_deref(), Some("memory_embedding"));
        assert_eq!(records[0].payload_kind, PanicPayloadKind::None);
        assert_eq!(records[0].exit_code, None);
    }

    struct SlowEmbedder;

    impl MemoryEmbeddingPort for SlowEmbedder {
        fn embed(
            &self,
            texts: &[String],
            _purpose: EmbeddingPurpose,
            _deadline: &Deadline,
            _clock: &dyn MonotonicClock,
        ) -> Result<Option<Vec<Vec<f32>>>, String> {
            std::thread::sleep(Duration::from_millis(80));
            Ok(Some(texts.iter().map(|_| vec![0.5, 0.5]).collect()))
        }
    }

    #[test]
    fn provider_that_ignores_deadline_cannot_block_caller_or_spawn_unbounded_requests() {
        let clock = Arc::new(ManualClock::new(100));
        let binding = MemoryEmbeddingBinding::new(
            MemoryEmbeddingContract::new("provider/slow", 1, 16, 10_000).unwrap(),
            Arc::new(SlowEmbedder),
            clock.clone(),
        );
        let deadline = Deadline::after(clock.as_ref(), Duration::from_millis(2));
        let text = vec!["query".to_owned()];
        assert!(binding
            .embed_bounded(&text, EmbeddingPurpose::Query, &deadline)
            .unwrap()
            .is_none());

        // The slow worker retains its permit after the caller times out; a flood of follow-up
        // queries cannot create unlimited detached provider threads.
        let expired = Deadline::after(clock.as_ref(), Duration::ZERO);
        assert!(binding
            .embed_bounded(&text, EmbeddingPurpose::Query, &expired)
            .unwrap()
            .is_none());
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
