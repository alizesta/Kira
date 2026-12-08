//! PyO3 adapters for the pure-Rust per-character runtime and snapshot contracts.
//! PyO3 methods are split by responsibility; multiple method blocks preserve the single Python class surface.
use crate::behavior;
use crate::events::{EmotionEvent, FeedbackCategory};
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::{ReflectionHint, SelfModel};
use crate::self_awareness::{ReplyObservation, SelfAwarenessRuntime, UserTurn};
use crate::EmotionalEngine;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

mod character_state;
pub use character_state::PyCharacterState;

mod functions;
pub use functions::restore_stored_envelope;
pub use functions::{
    build_emotional_prompt_json, load_emotion_library_json, parse_reply_tags_json,
    resolve_emotion_name_json, resolve_emotion_reaction_json,
    validate_emotion_library_document_json,
};
use functions::{parse_signals_strict, parse_supported_model_signals};

#[pyclass(name = "SelfAwarenessRuntime")]
pub struct PySelfAwarenessRuntime {
    // Lock order: runtime_for briefly acquires the registry RwLock to clone/create an
    // Arc, releases it, and only then with_runtime acquires that character's Mutex.
    // Never acquire the registry lock while holding a character Mutex; native calls
    // never hold the registry lock. Each character has an independent runtime lock.
    runtimes: Arc<RwLock<HashMap<String, Arc<Mutex<SelfAwarenessRuntime>>>>>,
}

impl PySelfAwarenessRuntime {
    fn runtime_for(&self, character_id: &str) -> PyResult<Arc<Mutex<SelfAwarenessRuntime>>> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let key = id.as_str();
        if let Some(runtime) = self
            .runtimes
            .read()
            .map_err(|_| PyRuntimeError::new_err("Rust runtime registry lock is poisoned"))?
            .get(key)
            .cloned()
        {
            return Ok(runtime);
        }
        let mut registry = self
            .runtimes
            .write()
            .map_err(|_| PyRuntimeError::new_err("Rust runtime registry lock is poisoned"))?;
        Ok(registry
            .entry(key.to_owned())
            .or_insert_with(|| Arc::new(Mutex::new(SelfAwarenessRuntime::new())))
            .clone())
    }

    #[track_caller]
    fn with_runtime<T, F>(
        &self,
        operation_name: &'static str,
        py: Python<'_>,
        character_id: &str,
        operation: F,
    ) -> PyResult<T>
    where
        T: Send,
        F: FnOnce(&mut SelfAwarenessRuntime) -> PyResult<T> + Send,
    {
        let runtime = self.runtime_for(character_id)?;
        let caller = std::panic::Location::caller();
        kira_core::telemetry::measure_result(
            "emotion_engine",
            operation_name,
            None,
            vec![
                ("character_id".to_owned(), character_id.to_owned()),
                ("callsite_file".to_owned(), caller.file().to_owned()),
                ("callsite_line".to_owned(), caller.line().to_string()),
            ],
            || {
                py.detach(move || {
                    let mut guard = runtime.lock().map_err(|_| {
                        PyRuntimeError::new_err("Rust character runtime lock is poisoned")
                    })?;
                    operation(&mut guard)
                })
            },
        )
    }
}

mod runtime_methods {
    mod classification;
    mod events;
    mod persistence;
    mod projection;
}
#[cfg(test)]
mod concurrency_tests {
    use super::*;

    #[test]
    fn runtime_registry_uses_one_lock_per_character() {
        let adapter = PySelfAwarenessRuntime {
            runtimes: Arc::new(RwLock::new(HashMap::new())),
        };
        let kira = adapter.runtime_for("kira").expect("Kira runtime");
        let ren = adapter.runtime_for("ren").expect("Ren runtime");
        let kira_again = adapter.runtime_for("kira").expect("same Kira runtime");

        assert!(Arc::ptr_eq(&kira, &kira_again));
        assert!(!Arc::ptr_eq(&kira, &ren));

        let _kira_guard = kira.lock().expect("Kira lock");
        assert!(kira_again.try_lock().is_err());
        assert!(ren.try_lock().is_ok());
    }
}

#[pymethods]
impl PySelfAwarenessRuntime {
    /// Install a process-wide panic hook that appends native Rust/PyO3 panics to Kira's crash log.
    /// The hook is installed once and chains the previous Rust hook after writing its own record.
    #[staticmethod]
    pub fn install_native_panic_log(path: &str) -> bool {
        static INSTALLED: OnceLock<bool> = OnceLock::new();
        *INSTALLED.get_or_init(|| {
            let target = PathBuf::from(path);
            if let Some(parent) = target.parent() {
                if std::fs::create_dir_all(parent).is_err() {
                    return false;
                }
            }
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&target) {
                    let millis = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|duration| duration.as_millis())
                        .unwrap_or_default();
                    let _ = writeln!(file, "\n[{millis}] Rust/PyO3 panic: {info}");
                    let _ = writeln!(file, "{}", std::backtrace::Backtrace::force_capture());
                    let _ = file.flush();
                }
                previous(info);
            }));
            true
        })
    }

    /// Drain pending native diagnostics during graceful shutdown.
    #[pyo3(signature = (timeout_ms=1500))]
    pub fn flush_runtime_log_sink(&self, py: Python<'_>, timeout_ms: u64) -> bool {
        py.detach(move || {
            kira_core::telemetry::flush(std::time::Duration::from_millis(timeout_ms.min(10_000)))
        })
    }

    /// Install a best-effort asynchronous sink for native Rust runtime diagnostics.
    pub fn set_runtime_log_sink(&self, sink: Py<PyAny>) -> bool {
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
}
