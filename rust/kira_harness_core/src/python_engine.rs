//! PyO3 boundary for the single Rust Harness Engine.
//!
//! Python supplies provider and capability adapters; lifecycle, budgets, approval validation,
//! transitions, checkpoints and persistence remain in the Rust engine.
use crate::python::PyRunStore;
use crate::engine::{
    ActionOutcome, ActionPort, Call, Engine, Limits, Message, ModelPort, ModelReply, Pending, Ports,
    RunRequest, RunState,
};
use crate::store::RunStore;
use crate::{Status, NAMES};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct EngineInner {
    store: Arc<RunStore>,
    policy_version: String,
    state: Option<RunState>,
    subscribers: Vec<Py<PyAny>>,
}

#[pyclass(name = "HarnessEngine")]
pub(crate) struct PyHarnessEngine {
    inner: Arc<Mutex<EngineInner>>,
    cancel: Arc<AtomicBool>,
}

impl PyHarnessEngine {
    /// Never block while holding the GIL: an active Run may need to reacquire it for a provider/tool callback.
    fn lock_inner(&self) -> PyResult<std::sync::MutexGuard<'_, EngineInner>> {
        match self.inner.try_lock() {
            Ok(inner) => Ok(inner),
            Err(std::sync::TryLockError::WouldBlock) => {
                Err(PyRuntimeError::new_err("Harness Engine is busy; retry after the active operation"))
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                Err(PyRuntimeError::new_err("Harness Engine lock is poisoned"))
            }
        }
    }

    fn snapshot(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        let inner = self.lock_inner()?;
        let state = inner
            .state
            .as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("Harness Engine has no active Run"))?;
        snapshot_dict(py, state)
    }
}

#[pymethods]
impl PyHarnessEngine {
    #[new]
    fn new(store: PyRef<'_, PyRunStore>, policy_version: String) -> Self {
        Self {
            inner: Arc::new(Mutex::new(EngineInner {
                store: Arc::clone(&store.0),
                policy_version,
                state: None,
                subscribers: Vec::new(),
            })),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Submit one Run. model.turn(messages) and the Action adapter methods are Python ports;
    /// the Rust state machine owns every transition and persists through the shared RunStore.
    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (
        model, actions, run_id, character, text, session, conversation, profile,
        allowed=None, triage=false, escalate_on=None, max_turns=6, max_active_seconds=600
    ))]
    fn submit(
        &self,
        py: Python<'_>,
        model: Py<PyAny>,
        actions: Py<PyAny>,
        run_id: String,
        character: String,
        text: String,
        session: String,
        conversation: String,
        profile: String,
        allowed: Option<Vec<String>>,
        triage: bool,
        escalate_on: Option<Vec<String>>,
        max_turns: u32,
        max_active_seconds: u64,
    ) -> PyResult<Py<PyDict>> {
        let subscribers = {
            let inner = self.lock_inner()?;
            inner.subscribers.iter().map(|callback| callback.clone_ref(py)).collect::<Vec<_>>()
        };
        let inner = Arc::clone(&self.inner);
        let cancel = Arc::clone(&self.cancel);
        py.detach(move || -> Result<(), String> {
            let mut inner = inner
                .lock()
                .map_err(|_| "Harness Engine lock is poisoned".to_owned())?;
            if inner.state.is_some() {
                return Err("Harness Engine already owns a Run".to_owned());
            }
            let store = Arc::clone(&inner.store);
            let policy_version = inner.policy_version.clone();
            let req = RunRequest {
                run_id,
                character,
                text,
                policy_version: policy_version.clone(),
                session,
                conversation,
                profile,
                allowed,
                triage,
                escalate_on: escalate_on.unwrap_or_default(),
            };
            let limits = Limits {
                max_turns,
                max_active: Duration::from_secs(max_active_seconds),
            };
            let mut engine = make_engine(&store, policy_version);
            let mut model_port = PythonModelPort { adapter: model };
            let mut action_port = PythonActionPort { adapter: actions };
            let mut ports = Ports {
                model: &mut model_port,
                actions: &mut action_port,
                cancel: &cancel,
            };
            let state = if subscribers.is_empty() {
                engine.submit(&req, limits, &mut ports)
            } else {
                engine.submit_with_subscriber(&req, limits, &mut ports, move |id, sequence, status| {
                    notify_all(&subscribers, id, sequence, status);
                })
            }
            .map_err(|error| error.to_string())?;
            inner.state = Some(state);
            Ok(())
        })
        .map_err(PyRuntimeError::new_err)?;
        self.snapshot(py)
    }

    /// Resume the exact paused approval. Rust consumes the durable ticket before execution.
    fn resume(
        &self,
        py: Python<'_>,
        model: Py<PyAny>,
        actions: Py<PyAny>,
        approved: bool,
        finish: bool,
    ) -> PyResult<Py<PyDict>> {
        let inner = Arc::clone(&self.inner);
        let cancel = Arc::clone(&self.cancel);
        py.detach(move || -> Result<(), String> {
            let mut inner = inner
                .lock()
                .map_err(|_| "Harness Engine lock is poisoned".to_owned())?;
            let mut state = inner
                .state
                .take()
                .ok_or_else(|| "Harness Engine has no active Run".to_owned())?;
            let store = Arc::clone(&inner.store);
            let policy_version = inner.policy_version.clone();
            let mut engine = make_engine(&store, policy_version);
            let mut model_port = PythonModelPort { adapter: model };
            let mut action_port = PythonActionPort { adapter: actions };
            let mut ports = Ports {
                model: &mut model_port,
                actions: &mut action_port,
                cancel: &cancel,
            };
            match engine.resume(&mut state, approved, finish, &mut ports) {
                Ok(()) => {
                    inner.state = Some(state);
                    Ok(())
                }
                Err(error) => {
                    inner.state = Some(state);
                    Err(error.to_string())
                }
            }
        })
        .map_err(PyValueError::new_err)?;
        self.snapshot(py)
    }

    /// Restore a paused Run from its bounded, redacted durable checkpoint. It never executes on load.
    fn restore(
        &self,
        py: Python<'_>,
        run_id: String,
        max_turns: u32,
        max_active_seconds: u64,
    ) -> PyResult<Option<Py<PyDict>>> {
        let subscribers = {
            let inner = self.lock_inner()?;
            inner.subscribers.iter().map(|callback| callback.clone_ref(py)).collect::<Vec<_>>()
        };
        let inner = Arc::clone(&self.inner);
        let restored = py
            .detach(move || -> Result<bool, String> {
                let mut inner = inner
                    .lock()
                    .map_err(|_| "Harness Engine lock is poisoned".to_owned())?;
                if inner.state.is_some() {
                    return Err("Harness Engine already owns a Run".to_owned());
                }
                let store = Arc::clone(&inner.store);
                let policy_version = inner.policy_version.clone();
                let mut engine = make_engine(&store, policy_version);
                let mut state = engine
                    .restore(
                        &run_id,
                        Limits {
                            max_turns,
                            max_active: Duration::from_secs(max_active_seconds),
                        },
                    )
                    .map_err(|error| error.to_string())?;
                if !subscribers.is_empty() {
                    if let Some(restored) = state.as_mut() {
                        restored.subscribe(move |id, sequence, status| {
                            notify_all(&subscribers, id, sequence, status);
                        });
                    }
                }
                inner.state = state;
                Ok(inner.state.is_some())
            })
            .map_err(PyRuntimeError::new_err)?;
        if restored {
            self.snapshot(py).map(Some)
        } else {
            Ok(None)
        }
    }

    /// Change the profile and optional budget without changing Run identity or policy scope.
    #[pyo3(signature = (profile, max_turns=None, max_active_seconds=None))]
    fn handoff(
        &self,
        py: Python<'_>,
        profile: String,
        max_turns: Option<u32>,
        max_active_seconds: Option<u64>,
    ) -> PyResult<Py<PyDict>> {
        let limits = match (max_turns, max_active_seconds) {
            (None, None) => None,
            (Some(turns), Some(seconds)) => Some(Limits {
                max_turns: turns,
                max_active: Duration::from_secs(seconds),
            }),
            _ => {
                return Err(PyValueError::new_err(
                    "max_turns and max_active_seconds must be supplied together",
                ))
            }
        };
        let inner = Arc::clone(&self.inner);
        py.detach(move || -> Result<(), String> {
            let mut inner = inner
                .lock()
                .map_err(|_| "Harness Engine lock is poisoned".to_owned())?;
            let mut state = inner
                .state
                .take()
                .ok_or_else(|| "Harness Engine has no active Run".to_owned())?;
            let store = Arc::clone(&inner.store);
            let policy_version = inner.policy_version.clone();
            let mut engine = make_engine(&store, policy_version);
            match engine.handoff(&mut state, &profile, limits) {
                Ok(()) => {
                    inner.state = Some(state);
                    Ok(())
                }
                Err(error) => {
                    inner.state = Some(state);
                    Err(error.to_string())
                }
            }
        })
        .map_err(PyValueError::new_err)?;
        self.snapshot(py)
    }

    /// Signal cancellation immediately. If no operation owns the lock, also drain a paused Run now.
    /// When a Run is active (including when this is called from its own Python callback), the atomic flag
    /// is enough: the active Engine observes it at the next model/action boundary.
    fn cancel(&self) -> PyResult<()> {
        self.cancel.store(true, Ordering::SeqCst);
        let mut inner = match self.inner.try_lock() {
            Ok(inner) => inner,
            Err(std::sync::TryLockError::WouldBlock) => return Ok(()),
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(PyRuntimeError::new_err("Harness Engine lock is poisoned"))
            }
        };
        if let Some(state) = inner.state.as_mut() {
            let store = Arc::clone(&inner.store);
            let policy_version = inner.policy_version.clone();
            let mut engine = make_engine(&store, policy_version);
            engine
                .cancel_state(state, &self.cancel)
                .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
        }
        Ok(())
    }

    /// Register a callback before submit or while a Run is paused. Callback failures are isolated.
    fn subscribe(&self, py: Python<'_>, callback: Py<PyAny>) -> PyResult<()> {
        let mut inner = self.lock_inner()?;
        let callback_for_state = callback.clone_ref(py);
        inner.subscribers.push(callback);
        if let Some(state) = inner.state.as_mut() {
            state.subscribe(move |run_id, sequence, status| {
                notify_one(&callback_for_state, run_id, sequence, status);
            });
        }
        Ok(())
    }

    fn snapshot_current(&self, py: Python<'_>) -> PyResult<Py<PyDict>> {
        self.snapshot(py)
    }
}

struct PythonModelPort {
    adapter: Py<PyAny>,
}

impl ModelPort for PythonModelPort {
    fn turn(&mut self, messages: &[Message]) -> Result<ModelReply, String> {
        Python::attach(|py| -> PyResult<ModelReply> {
            let payload = PyList::empty(py);
            for message in messages {
                let item = PyDict::new(py);
                item.set_item("role", &message.role)?;
                item.set_item("content", &message.content)?;
                payload.append(item)?;
            }
            let result = self.adapter.bind(py).call_method1("turn", (payload,))?;
            let text = result.get_item("text")?.extract::<String>()?;
            let native = result.get_item("native")?.extract::<bool>()?;
            let errors = result.get_item("errors")?.extract::<Vec<String>>()?;
            let mut calls = Vec::new();
            for item in result.get_item("calls")?.try_iter()? {
                let item = item?;
                calls.push(Call {
                    tool: item.get_item("tool")?.extract::<String>()?,
                    args: item.get_item("args_json")?.extract::<String>()?,
                });
            }
            Ok(ModelReply { text, calls, errors, native })
        })
        .map_err(|error| error.to_string())
    }
}

struct PythonActionPort {
    adapter: Py<PyAny>,
}

impl ActionPort for PythonActionPort {
    fn verify(&mut self, call: &Call, text: &str) -> Option<bool> {
        Python::attach(|py| -> Option<bool> {
            match self.adapter.bind(py).call_method1(
                "verify",
                (call.tool.as_str(), call.args.as_str(), text),
            ) {
                Ok(result) if result.is_none() => None,
                Ok(result) => Some(result.extract::<bool>().unwrap_or(false)),
                Err(error) if error.is_instance_of::<pyo3::exceptions::PyAttributeError>(py) => None,
                Err(_) => Some(false), // a declared verifier that crashes must never be treated as absent
            }
        })
    }

    fn execute(&mut self, call: &Call, confirmed: bool) -> ActionOutcome {
        let result = Python::attach(|py| -> PyResult<ActionOutcome> {
            let value = self.adapter.bind(py).call_method1(
                "execute",
                (call.tool.as_str(), call.args.as_str(), confirmed),
            )?;
            let status = value.get_item("status")?.extract::<String>()?;
            let text = value.get_item("text")?.extract::<String>()?;
            if status == "needs_confirmation" {
                let summary = value.get_item("summary")?.extract::<String>()?;
                return Ok(ActionOutcome::NeedsConfirm { summary });
            }
            if status == "uncertain" || status == "unknown_outcome" {
                return Ok(ActionOutcome::Unknown(text));
            }
            let ok = value.get_item("ok")?.extract::<bool>()?;
            Ok(ActionOutcome::Done { ok, status, text })
        });
        result.unwrap_or_else(|_| {
            ActionOutcome::Unknown("capability adapter failed; execution outcome is uncertain".to_owned())
        })
    }

    fn capability(&self, tool: &str) -> String {
        static FAILURE_SEQUENCE: AtomicU64 = AtomicU64::new(0);
        Python::attach(|py| {
            self.adapter
                .bind(py)
                .call_method1("capability", (tool,))?
                .extract::<String>()
        })
        .unwrap_or_else(|_| {
            // Different failure digests on approval and resume make the ticket unverifiable.
            format!(
                "capability-unavailable-{}",
                FAILURE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
            )
        })
    }

    fn verify(&mut self, call: &Call, text: &str) -> Option<bool> {
        match Python::attach(|py| -> PyResult<Option<bool>> {
            let result = self.adapter.bind(py).call_method1(
                "verify",
                (call.tool.as_str(), call.args.as_str(), text),
            )?;
            if result.is_none() {
                Ok(None)
            } else {
                result.extract::<bool>().map(Some)
            }
        }) {
            Ok(verdict) => verdict,
            Err(_) => Some(false), // verifier faults must never turn an action into a reported success
        }
    }

    fn redact(&self, text: &str) -> String {
        Python::attach(|py| {
            self.adapter
                .bind(py)
                .call_method1("redact", (text,))?
                .extract::<String>()
        })
        .unwrap_or_else(|_| format!("[redaction-unavailable]{text}"))
    }

    fn direct_result_output(&self, call: &Call, status: &str, text: &str) -> Option<String> {
        Python::attach(|py| -> PyResult<Option<String>> {
            let result = self.adapter.bind(py).call_method1(
                "direct_result_output",
                (call.tool.as_str(), call.args.as_str(), status, text),
            )?;
            if result.is_none() {
                Ok(None)
            } else {
                result.extract::<String>().map(Some)
            }
        })
        .ok()
        .flatten()
    }

    fn final_result_output(&self, call: &Call, status: &str, text: &str) -> Option<String> {
        Python::attach(|py| -> PyResult<Option<String>> {
            let result = self.adapter.bind(py).call_method1(
                "final_result_output",
                (call.tool.as_str(), call.args.as_str(), status, text),
            )?;
            if result.is_none() {
                Ok(None)
            } else {
                result.extract::<String>().map(Some)
            }
        })
        .ok()
        .flatten()
    }
}

fn make_engine<'a>(store: &'a RunStore, policy_version: String) -> Engine<'a> {
    Engine {
        store,
        policy_version,
        now_unix: Box::new(now_unix),
        mono: Box::new(Instant::now),
        nonce: Box::new(secure_nonce),
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .min(i64::MAX as u64) as i64
}

fn secure_nonce() -> String {
    // Approval tickets must never fall back to predictable time/PID/counter material.
    let mut bytes = [0_u8; 32];
    if getrandom::fill(&mut bytes).is_err() {
        return String::new();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn notify_all(callbacks: &[Py<PyAny>], run_id: &str, sequence: u64, status: Status) {
    for callback in callbacks {
        notify_one(callback, run_id, sequence, status);
    }
}

fn notify_one(callback: &Py<PyAny>, run_id: &str, sequence: u64, status: Status) {
    let _ = Python::attach(|py| {
        callback
            .bind(py)
            .call1((run_id, sequence, status_name(status)))
    });
}

fn status_name(status: Status) -> &'static str {
    NAMES
        .iter()
        .find(|(candidate, _)| *candidate == status)
        .map(|(_, name)| *name)
        .unwrap_or("unknown")
}

fn snapshot_dict(py: Python<'_>, state: &RunState) -> PyResult<Py<PyDict>> {
    let result = PyDict::new(py);
    result.set_item("run_id", &state.run_id)?;
    result.set_item("status", status_name(state.status))?;
    result.set_item("sequence", state.sequence)?;
    result.set_item("output", &state.output)?;
    result.set_item("error", &state.error)?;
    result.set_item("escalate", state.escalate)?;
    result.set_item("restored", state.restored)?;
    result.set_item("character", &state.character)?;
    result.set_item("text", &state.text)?;
    result.set_item("session", &state.session)?;
    result.set_item("conversation", &state.conversation)?;
    result.set_item("profile", &state.profile)?;

    let messages = PyList::empty(py);
    for message in &state.messages {
        let item = PyDict::new(py);
        item.set_item("role", &message.role)?;
        item.set_item("content", &message.content)?;
        messages.append(item)?;
    }
    result.set_item("messages", messages)?;

    let events = PyList::empty(py);
    for (sequence, status) in &state.events {
        events.append((*sequence, status_name(*status)))?;
    }
    result.set_item("events", events)?;

    let metrics = PyDict::new(py);
    for name in ["completed", "failed", "cancelled", "expired", "safe_stop", "recovery_required"] {
        metrics.set_item(name, state.metrics.count(name))?;
    }
    metrics.set_item("failure_rate", state.metrics.failure_rate())?;
    result.set_item("metrics", metrics)?;

    if let Some(pending) = &state.pending {
        result.set_item("pending", pending_dict(py, pending)?)?;
    } else {
        result.set_item("pending", py.None())?;
    }
    Ok(result.unbind())
}

fn pending_dict(py: Python<'_>, pending: &Pending) -> PyResult<Py<PyDict>> {
    let result = PyDict::new(py);
    result.set_item("tool", &pending.call.tool)?;
    result.set_item("args_json", &pending.call.args)?;
    result.set_item("summary", &pending.summary)?;
    result.set_item("expires", pending.expires)?;
    result.set_item("nonce", &pending.nonce)?;
    result.set_item("ticket", &pending.ticket)?;
    Ok(result.unbind())
}
