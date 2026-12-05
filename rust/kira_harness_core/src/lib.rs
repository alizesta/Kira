//! The only Harness Run transition authority (HNS-025/026).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Created, Admitted, ContextReady, ModelTurn, ActionPending, PolicyCheck, ApprovalRequired, Paused,
    ActionRunning, ActionResult, Finalizing, Completed, Failed, Cancelled, Expired, SafeStop, RecoveryRequired,
}

use Status::*;

const NAMES: [(Status, &str); 17] = [
    (Created, "created"), (Admitted, "admitted"), (ContextReady, "context_ready"), (ModelTurn, "model_turn"),
    (ActionPending, "action_pending"), (PolicyCheck, "policy_check"), (ApprovalRequired, "approval_required"),
    (Paused, "paused"), (ActionRunning, "action_running"), (ActionResult, "action_result"),
    (Finalizing, "finalizing"), (Completed, "completed"), (Failed, "failed"), (Cancelled, "cancelled"),
    (Expired, "expired"), (SafeStop, "safe_stop"), (RecoveryRequired, "recovery_required"),
];

impl Status {
    pub fn parse(name: &str) -> Option<Self> {
        NAMES.iter().find(|(_, n)| *n == name).map(|(s, _)| *s)
    }
    pub fn is_terminal(self) -> bool {
        matches!(self, Completed | Failed | Cancelled | Expired | SafeStop | RecoveryRequired)
    }
    fn allows(self, to: Status) -> bool {
        if self.is_terminal() {
            return false;
        }
        // Any live run may end abnormally; completion only follows finalizing.
        if to.is_terminal() && to != Completed {
            return true;
        }
        matches!(
            (self, to),
            (Created, Admitted) | (Admitted, ContextReady) | (ContextReady, ModelTurn)
                | (ModelTurn, ActionPending | Finalizing) | (ActionPending, PolicyCheck)
                | (PolicyCheck, ActionRunning | ApprovalRequired | ActionResult)
                | (ApprovalRequired, Paused) | (Paused, PolicyCheck | ActionResult)
                | (ActionRunning, ActionResult) | (ActionResult, ModelTurn | Finalizing)
                | (Finalizing, Completed)
        )
    }
}

/// Returns the next sequence number, or why the transition is illegal.
pub fn transition(from: &str, to: &str, sequence: u64, expected: u64) -> Result<u64, String> {
    if sequence != expected {
        return Err(format!("stale sequence {expected}, current {sequence}"));
    }
    match (Status::parse(from), Status::parse(to)) {
        (Some(a), Some(b)) if a.allows(b) => Ok(sequence + 1),
        _ => Err(format!("{from} -> {to}")),
    }
}

pub const MAX_SAME_FAILURE: u32 = 2;

/// Per-run policy rule: an action that keeps failing is not retried blindly (HNS-175).
#[derive(Default)]
pub struct RepeatGuard(std::collections::HashMap<String, u32>);

impl RepeatGuard {
    pub fn allows(&self, key: &str) -> bool {
        self.0.get(key).copied().unwrap_or(0) < MAX_SAME_FAILURE
    }
    pub fn record_failure(&mut self, key: &str) {
        *self.0.entry(key.to_owned()).or_insert(0) += 1;
    }
}

#[cfg(feature = "python-extension")]
mod python {
    use pyo3::exceptions::PyValueError;
    use pyo3::prelude::*;

    #[pyfunction]
    fn transition(from: &str, to: &str, sequence: u64, expected: u64) -> PyResult<u64> {
        super::transition(from, to, sequence, expected).map_err(PyValueError::new_err)
    }

    #[pyclass(name = "RepeatGuard")]
    #[derive(Default)]
    struct PyRepeatGuard(super::RepeatGuard);

    #[pymethods]
    impl PyRepeatGuard {
        #[new]
        fn new() -> Self {
            Self::default()
        }
        fn allows(&self, key: &str) -> bool {
            self.0.allows(key)
        }
        fn record_failure(&mut self, key: &str) {
            self.0.record_failure(key)
        }
    }

    #[pymodule]
    fn kira_harness_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_class::<PyRepeatGuard>()?;
        m.add_function(wrap_pyfunction!(transition, m)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_are_blocked() {
        let mut g = RepeatGuard::default();
        g.record_failure("a");
        assert!(g.allows("a"));
        g.record_failure("a");
        assert!(!g.allows("a") && g.allows("b"));
    }

    #[test]
    fn guards() {
        assert_eq!(transition("created", "admitted", 0, 0), Ok(1));
        assert!(transition("created", "completed", 0, 0).is_err());
        assert!(transition("completed", "failed", 3, 3).is_err());
        assert!(transition("paused", "cancelled", 3, 2).is_err());
        assert_eq!(transition("paused", "cancelled", 3, 3), Ok(4));
    }
}
