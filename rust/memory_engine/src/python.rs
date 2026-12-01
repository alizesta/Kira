//! Narrow PyO3 boundary for the Rust-owned long-term memory engine.
use crate::{
    ingest::{self, ModelSource, ObservationFlags},
    lifecycle::{self, HistoryMessage},
    prompt::{self, OlderMessage},
    store::{FactDraft, HabitRecord, SummaryRecord, VoiceSampleRecord},
    CharacterId, FactId, MemoryError, MemoryStore,
};
use pyo3::{create_exception, exceptions::{PyException, PyValueError}, prelude::*};
use serde_json::{json, Value};
use std::{path::Path, sync::Arc};

create_exception!(kira_memory_engine, MemoryEngineError, PyException);

mod helpers;
mod read_pool;
mod api;
mod ingestion;
mod maintenance;

pub(super) use helpers::{map_error, normalize_text, parse_json, query_from_context};
pub(super) use read_pool::bounded_read;

#[pyclass(name = "MemoryEngine")]
pub struct PyMemoryEngine {
    pub(super) store: Arc<MemoryStore>,
    pub(super) character_id: CharacterId,
    pub(super) timeout_ms: u64,
}

#[pymodule]
fn kira_memory_engine(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyMemoryEngine>()?;
    module.add_function(wrap_pyfunction!(query_from_context, module)?)?;
    module.add_function(wrap_pyfunction!(normalize_text, module)?)?;
    module.add("MemoryEngineError", module.py().get_type::<MemoryEngineError>())?;
    Ok(())
}
