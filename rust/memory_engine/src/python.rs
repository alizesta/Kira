//! Narrow PyO3 boundary for the Rust-owned long-term memory engine.
use crate::{
    ingest::{self, ModelSource, ObservationFlags},
    lifecycle::{self, HistoryMessage},
    prompt::{self, OlderMessage},
    store::MemoryStore,
    CharacterId, FactId, MemoryError,
};
use pyo3::{
    create_exception,
    exceptions::{PyException, PyValueError},
    prelude::*,
    types::PyDict,
};
use serde_json::{json, Value};
use std::{path::Path, sync::Arc};

create_exception!(kira_memory_engine, MemoryEngineError, PyException);

mod api;
mod helpers;
mod ingestion;
mod maintenance;
mod observation_worker;
mod read_pool;

use helpers::{map_error, normalize_text, parse_json, query_from_context};
use observation_worker::{
    backfill as enqueue_backfill, flush as flush_observations, ObservationJob, ObservationWorker,
};
use read_pool::bounded_read;

#[pyclass(name = "MemoryEngine")]
pub struct PyMemoryEngine {
    pub(super) store: Arc<MemoryStore>,
    pub(super) character_id: CharacterId,
    pub(super) timeout_ms: u64,
    pub(in crate::python) observation_worker: std::sync::Mutex<Option<ObservationWorker>>,
}

#[pyfunction]
#[pyo3(signature = (timeout_ms=1500))]
fn flush_runtime_log_sink(py: Python<'_>, timeout_ms: u64) -> bool {
    py.detach(move || {
        kira_core::telemetry::flush(std::time::Duration::from_millis(timeout_ms.min(10_000)))
    })
}

#[pyfunction]
fn set_runtime_log_sink(sink: Py<PyAny>) -> bool {
    kira_core::telemetry::install_sink(move |event| {
        Python::attach(|py| {
            let details = PyDict::new(py);
            for (key, value) in event.details {
                let _ = details.set_item(key, value);
            }
            let _ = sink.bind(py).call1((
                event.component,
                event.operation,
                event.status,
                event.duration_ms,
                event.trace_id,
                details,
            ));
        });
    })
}

#[pymodule]
fn kira_memory_engine(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyMemoryEngine>()?;
    module.add_function(wrap_pyfunction!(query_from_context, module)?)?;
    module.add_function(wrap_pyfunction!(normalize_text, module)?)?;
    module.add_function(wrap_pyfunction!(set_runtime_log_sink, module)?)?;
    module.add_function(wrap_pyfunction!(flush_runtime_log_sink, module)?)?;
    module.add(
        "MemoryEngineError",
        module.py().get_type::<MemoryEngineError>(),
    )?;
    Ok(())
}

impl PyMemoryEngine {
    pub(in crate::python) fn observation_sender(
        &self,
    ) -> PyResult<std::sync::mpsc::SyncSender<ObservationJob>> {
        let mut slot = self.observation_worker.lock().map_err(|_| {
            MemoryEngineError::new_err("native observation worker lock is poisoned")
        })?;
        if slot.is_none() {
            let worker =
                ObservationWorker::start(Arc::clone(&self.store), self.character_id.clone())
                    .map_err(MemoryEngineError::new_err)?;
            *slot = Some(worker);
        }
        slot.as_ref()
            .map(ObservationWorker::sender)
            .ok_or_else(|| MemoryEngineError::new_err("native observation worker is unavailable"))
    }
}

impl Drop for PyMemoryEngine {
    fn drop(&mut self) {
        if let Ok(slot) = self.observation_worker.get_mut() {
            if let Some(worker) = slot.take() {
                let _ = worker.shutdown();
            }
        }
    }
}
