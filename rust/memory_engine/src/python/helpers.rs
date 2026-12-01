use super::*;

    if matches!(
        &error,
        MemoryError::InvalidCharacterId(_) | MemoryError::InvalidFactId | MemoryError::InvalidInput(_)
    ) {
        PyValueError::new_err(error.to_string())
    } else {
        MemoryEngineError::new_err(error.to_string())
    }
}

fn parse_json(value: &str, label: &str) -> PyResult<Value> {
    serde_json::from_str(value).map_err(|error| PyValueError::new_err(format!("{label}: {error}")))
}

/// Reads use a bounded, process-wide worker pool so native SQLite work never holds
/// the GIL and a Python call does not create a fresh operating-system thread.
const MAX_PENDING_MEMORY_READS: usize = 8;
const MEMORY_READ_WORKERS: usize = 4;
static ACTIVE_MEMORY_READS: AtomicUsize = AtomicUsize::new(0);
type ReadJob = Box<dyn FnOnce() + Send + 'static>;

struct ReadPool {
    sender: mpsc::SyncSender<ReadJob>,
}
