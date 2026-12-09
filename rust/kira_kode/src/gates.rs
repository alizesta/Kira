//! Evidence and finish gates. Tool success is not task success: a dirty workspace may finish
//! only with an accepted plan, passing checks and a review of the *current* fingerprint.
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepStatus {
    Pending,
    Done,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub id: String,
    pub deps: Vec<String>,
    /// Evidence quote that must appear in real tool output.
    pub evidence: String,
}

#[derive(Debug, Eq, PartialEq)]
pub enum GateError {
    EmptyPlan,
    DuplicateStep(String),
    UnknownDependency(String),
    Cycle,
    NoPlan,
    UnknownStep,
    DependencyNotDone(String),
    EvidenceMissing,
    NotRead(String),
    WorkspaceDirty(&'static str),
}

#[derive(Default)]
pub struct Mission {
    steps: Vec<Step>,
    status: HashMap<String, StepStatus>,
    plan_ok: bool,
    checks_ok: bool,
    reviewed: Option<String>,
    read: BTreeSet<String>,
    baseline: String,
}

impl Mission {
    pub fn new(baseline_fingerprint: &str) -> Self {
        Self {
            baseline: baseline_fingerprint.into(),
            ..Self::default()
        }
    }

    pub fn accept_plan(&mut self, steps: Vec<Step>) -> Result<(), GateError> {
        if steps.is_empty() {
            return Err(GateError::EmptyPlan);
        }
        let mut ids = BTreeSet::new();
        for s in &steps {
            if !ids.insert(s.id.clone()) {
                return Err(GateError::DuplicateStep(s.id.clone()));
            }
        }
        for s in &steps {
            if let Some(d) = s.deps.iter().find(|d| !ids.contains(*d)) {
                return Err(GateError::UnknownDependency(d.clone()));
            }
        }
        // Kahn: any leftover node means a cycle.
        let mut done: BTreeSet<&str> = BTreeSet::new();
        loop {
            let next: Vec<&Step> = steps
                .iter()
                .filter(|s| {
                    !done.contains(s.id.as_str())
                        && s.deps.iter().all(|d| done.contains(d.as_str()))
                })
                .collect();
            if next.is_empty() {
                break;
            }
            done.extend(next.iter().map(|s| s.id.as_str()));
        }
        if done.len() != steps.len() {
            return Err(GateError::Cycle);
        }
        self.status = steps
            .iter()
            .map(|s| (s.id.clone(), StepStatus::Pending))
            .collect();
        self.steps = steps;
        self.plan_ok = true;
        Ok(())
    }

    pub fn plan_accepted(&self) -> bool {
        self.plan_ok
    }

    pub fn note_read(&mut self, rel: &str) {
        self.read.insert(rel.into());
    }

    /// Writes need a plan, and an existing file must have been read first.
    pub fn may_write(&self, rel: &str, exists: bool) -> Result<(), GateError> {
        if !self.plan_ok {
            return Err(GateError::NoPlan);
        }
        if exists && !self.read.contains(rel) {
            return Err(GateError::NotRead(rel.into()));
        }
        Ok(())
    }

    /// A step is satisfied only when its dependencies are done and its evidence quote is in the
    /// real tool output.
    pub fn complete_step(&mut self, id: &str, tool_output: &str) -> Result<(), GateError> {
        if !self.plan_ok {
            return Err(GateError::NoPlan);
        }
        let step = self
            .steps
            .iter()
            .find(|s| s.id == id)
            .ok_or(GateError::UnknownStep)?;
        if let Some(d) = step
            .deps
            .iter()
            .find(|d| self.status.get(*d) != Some(&StepStatus::Done))
        {
            return Err(GateError::DependencyNotDone(d.clone()));
        }
        if step.evidence.trim().is_empty() || !tool_output.contains(step.evidence.trim()) {
            return Err(GateError::EvidenceMissing);
        }
        self.status.insert(id.into(), StepStatus::Done);
        Ok(())
    }

    pub fn record_checks(&mut self, passed: bool) {
        self.checks_ok = passed;
    }

    pub fn record_review(&mut self, current_fingerprint: &str) {
        self.reviewed = Some(current_fingerprint.into());
    }

    /// An outside change (shell, a check that wrote files) voids plan, checks and review.
    pub fn invalidate_after_external_mutation(&mut self) {
        self.plan_ok = false;
        self.checks_ok = false;
        self.reviewed = None;
        self.read.clear();
        for v in self.status.values_mut() {
            *v = StepStatus::Pending;
        }
    }

    /// After resume: checks and review must always rerun; a drifted workspace voids the plan.
    pub fn resume(&mut self, current_fingerprint: &str) {
        self.checks_ok = false;
        self.reviewed = None;
        if current_fingerprint != self.baseline {
            self.invalidate_after_external_mutation();
        }
    }

    pub fn can_finish(&self, current_fingerprint: &str) -> Result<(), GateError> {
        if current_fingerprint == self.baseline {
            return Ok(());
        }
        if !self.plan_ok {
            return Err(GateError::WorkspaceDirty("plan"));
        }
        if self.status.values().any(|s| *s != StepStatus::Done) {
            return Err(GateError::WorkspaceDirty("steps"));
        }
        if !self.checks_ok {
            return Err(GateError::WorkspaceDirty("checks"));
        }
        if self.reviewed.as_deref() != Some(current_fingerprint) {
            return Err(GateError::WorkspaceDirty("review"));
        }
        Ok(())
    }
}
