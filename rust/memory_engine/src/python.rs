//! Narrow PyO3 boundary for the Rust-owned long-term memory engine.
use crate::{CharacterId, MemoryError, MemoryStore};
use pyo3::{create_exception, exceptions::{PyException, PyTimeoutError, PyValueError}, prelude::*};
use serde_json::{json, Value};
use std::{path::Path, sync::Arc};

mod helpers;
mod read_pool;
mod api;
mod ingestion;
mod maintenance;

pub(super) use helpers::{map_error, normalize_text, parse_json, query_from_context, MemoryEngineError};
pub(super) use read_pool::bounded_read;

create_exception!(kira_memory_engine, MemoryEngineError, PyException);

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
