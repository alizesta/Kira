//! OPT-092: one deterministic key-first / project-aware failover plan for a single request.
//!
//! Order: for each model of the workload chain, try its eligible keys. A transient failure
//! (409/503) only retires that key for that model, so the next key of the SAME model goes next.
//! A 429 retires the whole project for that model (keys of one project share one quota pool), so
//! the same model is retried only with a key from a DIFFERENT project. When no key is left for the
//! model the plan advances to the next model. A fatal error stops the plan. The caller must stop
//! asking for attempts once any user-visible output or tool side effect exists.
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

/// `(model, project)`: may a key of this project run this model? Installed once by the Host.
pub type ModelGate = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;
static MODEL_GATE: OnceLock<ModelGate> = OnceLock::new();

pub fn set_model_gate(gate: ModelGate) {
    let _ = MODEL_GATE.set(gate);
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeySlot {
    /// 1-based key position (the index the Google key commands use).
    pub index: u32,
    /// Owner-assigned project label; keys with one label share one quota pool.
    pub project: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attempt {
    pub model: String,
    pub key: KeySlot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    /// 409 / 503: try the next key on the same model.
    Transient,
    /// 429: the key's whole project is exhausted for this model.
    Quota,
    /// Invalid key, bad request, safety refusal, cancellation: never retry.
    Fatal,
}

#[derive(Debug)]
pub struct FailoverPlan {
    chain: Vec<String>,
    keys: Vec<KeySlot>,
    model_pos: usize,
    dead_keys: BTreeSet<(usize, u32)>,
    dead_projects: BTreeSet<(usize, String)>,
    stopped: bool,
    notified: bool,
    attempts: usize,
}

impl FailoverPlan {
    /// `chain` is the already capability-filtered, owner-ordered model list for the workload;
    /// `keys` are the enabled keys in owner order.
    pub fn new(chain: Vec<String>, keys: Vec<KeySlot>) -> Self {
        let keys = match (MODEL_GATE.get(), chain.as_slice()) {
            (Some(gate), [model]) => permitted(keys, |project| gate(model, project)),
            _ => keys,
        };
        Self {
            chain,
            keys,
            model_pos: 0,
            dead_keys: BTreeSet::new(),
            dead_projects: BTreeSet::new(),
            stopped: false,
            notified: false,
            attempts: 0,
        }
    }

    /// The next candidate, or `None` when the plan is exhausted or stopped.
    pub fn next_attempt(&mut self) -> Option<Attempt> {
        if self.stopped {
            return None;
        }
        while self.model_pos < self.chain.len() {
            let pos = self.model_pos;
            let found = self.keys.iter().find(|key| {
                !self.dead_keys.contains(&(pos, key.index))
                    && !self.dead_projects.contains(&(pos, key.project.clone()))
            });
            if let Some(key) = found {
                self.attempts += 1;
                return Some(Attempt { model: self.chain[pos].clone(), key: key.clone() });
            }
            self.model_pos += 1;
        }
        None
    }

    /// Record how the last attempt ended. Returns `true` when the caller should ask for another
    /// attempt, `false` after a fatal failure.
    pub fn report(&mut self, attempt: &Attempt, failure: Failure) -> bool {
        let pos = self.chain.iter().position(|m| *m == attempt.model).unwrap_or(self.model_pos);
        match failure {
            Failure::Fatal => {
                self.stopped = true;
                return false;
            }
            Failure::Transient => {
                self.dead_keys.insert((pos, attempt.key.index));
            }
            Failure::Quota => {
                self.dead_projects.insert((pos, attempt.key.project.clone()));
            }
        }
        true
    }

    /// `true` exactly once, the first time a recovery is about to happen: the single brief notice
    /// shown for a whole failover sequence. Intermediate errors are never shown.
    pub fn take_recovery_notice(&mut self) -> bool {
        if self.attempts >= 1 && !self.notified {
            self.notified = true;
            return true;
        }
        false
    }

    pub fn attempts(&self) -> usize {
        self.attempts
    }
}

/// Keys whose project allows the model. When none does, all are kept: the gate narrows a choice,
/// it never leaves the configured model without a key.
fn permitted(keys: Vec<KeySlot>, allows: impl Fn(&str) -> bool) -> Vec<KeySlot> {
    let allowed: Vec<KeySlot> = keys.iter().filter(|key| allows(&key.project)).cloned().collect();
    if allowed.is_empty() {
        keys
    } else {
        allowed
    }
}

/// The one user-facing notice text for a failover sequence.
pub const RECOVERY_NOTICE: &str = "یه ثانیه، دارم مدل در دسترس رو پیدا می‌کنم...";
/// The one truthful failure shown when every candidate is exhausted.
pub const EXHAUSTED_MESSAGE: &str = "الان هیچ مدل در دسترسی پیدا نکردم؛ کمی بعد دوباره امتحان کن.";

#[cfg(test)]
mod tests {
    use super::*;

    fn key(index: u32, project: &str) -> KeySlot {
        KeySlot { index, project: project.to_owned() }
    }
    fn plan(chain: &[&str], keys: Vec<KeySlot>) -> FailoverPlan {
        FailoverPlan::new(chain.iter().map(|m| m.to_string()).collect(), keys)
    }
    /// Runs the plan with a scripted outcome per (model, key); `None` = success.
    fn run(plan: &mut FailoverPlan, outcome: impl Fn(&str, u32) -> Option<Failure>) -> (Vec<(String, u32)>, bool) {
        let mut seen = Vec::new();
        while let Some(attempt) = plan.next_attempt() {
            seen.push((attempt.model.clone(), attempt.key.index));
            match outcome(&attempt.model, attempt.key.index) {
                None => return (seen, true),
                Some(failure) => {
                    if !plan.report(&attempt, failure) {
                        break;
                    }
                }
            }
        }
        (seen, false)
    }
    fn pairs(v: &[(&str, u32)]) -> Vec<(String, u32)> {
        v.iter().map(|(m, k)| (m.to_string(), *k)).collect()
    }

    #[test]
    fn transient_errors_rotate_keys_on_the_same_model_first() {
        for status in [Failure::Transient] {
            let mut p = plan(&["a", "b"], vec![key(1, "p1"), key(2, "p1"), key(3, "p2")]);
            let (seen, ok) = run(&mut p, |m, k| if m == "a" && k < 3 { Some(status) } else { None });
            assert!(ok);
            assert_eq!(seen, pairs(&[("a", 1), ("a", 2), ("a", 3)]));
        }
    }

    #[test]
    fn all_keys_failing_a_model_advances_to_the_next_model() {
        let mut p = plan(&["a", "b"], vec![key(1, "p1"), key(2, "p1")]);
        let (seen, ok) = run(&mut p, |m, _| if m == "a" { Some(Failure::Transient) } else { None });
        assert!(ok);
        assert_eq!(seen, pairs(&[("a", 1), ("a", 2), ("b", 1)]));
    }

    #[test]
    fn only_permitted_projects_are_used_unless_none_is() {
        let keys = || vec![key(1, "p1"), key(2, "p2")];
        assert_eq!(permitted(keys(), |p| p == "p2"), vec![key(2, "p2")]);
        assert_eq!(permitted(keys(), |_| false), keys());
    }

    #[test]
    fn quota_blocks_the_whole_project_but_tries_another_project_on_the_same_model() {
        let mut p = plan(&["a", "b"], vec![key(1, "p1"), key(2, "p1"), key(3, "p2")]);
        let (seen, ok) = run(&mut p, |m, k| if m == "a" && k != 3 { Some(Failure::Quota) } else { None });
        assert!(ok);
        // Key 2 shares key 1's project, so it is skipped without a request.
        assert_eq!(seen, pairs(&[("a", 1), ("a", 3)]));
    }

    #[test]
    fn every_project_exhausted_advances_the_model_and_a_quota_hit_is_per_model() {
        let mut p = plan(&["a", "b"], vec![key(1, "p1"), key(2, "p2")]);
        let (seen, ok) = run(&mut p, |m, _| if m == "a" { Some(Failure::Quota) } else { None });
        assert!(ok);
        // Project p1 was exhausted for model a only; model b may still use key 1.
        assert_eq!(seen, pairs(&[("a", 1), ("a", 2), ("b", 1)]));
    }

    #[test]
    fn fatal_stops_everything_and_exhaustion_ends_the_plan() {
        let mut p = plan(&["a", "b"], vec![key(1, "p1"), key(2, "p2")]);
        let (seen, ok) = run(&mut p, |_, _| Some(Failure::Fatal));
        assert!(!ok);
        assert_eq!(seen.len(), 1);
        assert!(p.next_attempt().is_none());

        let mut p = plan(&["a", "b"], vec![key(1, "p1")]);
        let (seen, ok) = run(&mut p, |_, _| Some(Failure::Transient));
        assert!(!ok);
        assert_eq!(seen, pairs(&[("a", 1), ("b", 1)]));
        assert!(p.next_attempt().is_none(), "no endless loop once everything failed");
    }

    #[test]
    fn empty_chain_or_keys_has_nothing_to_try_and_the_notice_fires_once() {
        assert!(plan(&[], vec![key(1, "p")]).next_attempt().is_none());
        assert!(plan(&["a"], vec![]).next_attempt().is_none());
        let mut p = plan(&["a", "b"], vec![key(1, "p1"), key(2, "p2")]);
        assert!(!p.take_recovery_notice(), "no notice before any attempt");
        let first = p.next_attempt().unwrap();
        p.report(&first, Failure::Transient);
        let second = p.next_attempt().unwrap();
        p.report(&second, Failure::Transient);
        assert!(p.take_recovery_notice());
        assert!(!p.take_recovery_notice(), "only one notice for the whole sequence");
        assert_eq!(p.attempts(), 2);
    }
}
