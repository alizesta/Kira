//! The one composition root. Services are registered once with explicit dependencies, validated
//! (no duplicates, no missing or cyclic dependencies), recovered, started in dependency order and
//! stopped in reverse order. Nothing here is global; the UI/Tauri host only holds a `Runtime`.

pub mod brain;
pub mod brain_state;
pub mod brain_state_store;
pub mod brain_runtime;
pub mod cancel;
pub mod crash_evidence;
pub mod diagnostics;
pub mod device_inventory;
pub mod character_profiles;
pub mod character_profile_bootstrap;
pub mod events;
pub mod mcp_client;
pub mod mcp_config;
pub mod memory_embedding;
pub mod memory_emotion;
pub mod netguard;
pub mod research;
pub mod session;
pub mod settings;
pub mod telemetry_runtime;
pub mod credentials;
pub mod secret_backup;
pub mod secret_migration;
pub mod skills;
pub mod skills_service;
pub mod voice;

use kira_core::boundary::IntoEnvelope;
use std::collections::{HashMap, HashSet};
use std::fmt;

#[derive(Debug, Eq, PartialEq)]
pub enum AppError {
    Duplicate(String),
    MissingDependency { service: String, dependency: String },
    Cycle(String),
    Recovery { service: &'static str, reason: String },
    Start { service: String, reason: String },
    NotReady,
    AlreadyStarted,
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(s) => write!(f, "service '{s}' registered twice"),
            Self::MissingDependency {
                service,
                dependency,
            } => write!(f, "service '{service}' needs unregistered '{dependency}'"),
            Self::Cycle(s) => write!(f, "dependency cycle through '{s}'"),
            Self::Recovery { service, reason } => {
                write!(f, "recovery of '{service}' failed: {reason}")
            }
            Self::Start { service, reason } => write!(f, "start of '{service}' failed: {reason}"),
            Self::NotReady => f.write_str("runtime is not ready"),
            Self::AlreadyStarted => f.write_str("runtime already started"),
        }
    }
}

impl std::error::Error for AppError {}

impl IntoEnvelope for AppError {
    fn code(&self) -> &'static str {
        match self {
            Self::Duplicate(_) | Self::MissingDependency { .. } | Self::Cycle(_) => {
                "app.composition"
            }
            Self::Recovery { .. } => "app.recovery",
            Self::Start { .. } => "app.start",
            Self::NotReady => "app.not_ready",
            Self::AlreadyStarted => "app.already_started",
        }
    }
    fn safe_message(&self) -> &'static str {
        match self {
            Self::Duplicate(_) | Self::MissingDependency { .. } | Self::Cycle(_) => {
                "The application is misconfigured."
            }
            Self::Recovery { .. } => "Saved state could not be recovered.",
            Self::Start { .. } => "A required service failed to start.",
            Self::NotReady => "The application is still starting.",
            Self::AlreadyStarted => "The application is already running.",
        }
    }
}

/// A lifecycle participant. `recover` runs for every service before any `start`, so durable state
/// is consistent before the runtime reports ready.
pub trait Service {
    fn name(&self) -> &'static str;
    fn depends_on(&self) -> &'static [&'static str] {
        &[]
    }
    fn recover(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn start(&mut self) -> Result<(), String>;
    fn stop(&mut self);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Built,
    Ready,
    Stopped,
}

pub struct Runtime {
    services: Vec<Box<dyn Service>>,
    order: Vec<usize>,
    started: usize,
    phase: Phase,
}

pub struct RuntimeBuilder {
    services: Vec<Box<dyn Service>>,
}

impl RuntimeBuilder {
    pub fn new() -> Self {
        Self {
            services: Vec::new(),
        }
    }

    pub fn register(mut self, service: impl Service + 'static) -> Self {
        self.services.push(Box::new(service));
        self
    }

    /// Validates the dependency graph and fixes the start order.
    pub fn build(self) -> Result<Runtime, AppError> {
        let mut index: HashMap<&'static str, usize> = HashMap::new();
        for (i, s) in self.services.iter().enumerate() {
            if index.insert(s.name(), i).is_some() {
                return Err(AppError::Duplicate(s.name().to_owned()));
            }
        }
        for s in &self.services {
            for d in s.depends_on() {
                if !index.contains_key(d) {
                    return Err(AppError::MissingDependency {
                        service: s.name().into(),
                        dependency: (*d).into(),
                    });
                }
            }
        }
        let mut order = Vec::with_capacity(self.services.len());
        let mut done: HashSet<usize> = HashSet::new();
        let mut visiting: HashSet<usize> = HashSet::new();
        fn visit(
            i: usize,
            services: &[Box<dyn Service>],
            index: &HashMap<&'static str, usize>,
            done: &mut HashSet<usize>,
            visiting: &mut HashSet<usize>,
            order: &mut Vec<usize>,
        ) -> Result<(), AppError> {
            if done.contains(&i) {
                return Ok(());
            }
            if !visiting.insert(i) {
                return Err(AppError::Cycle(services[i].name().to_owned()));
            }
            for d in services[i].depends_on() {
                if let Some(&j) = index.get(d) {
                    visit(j, services, index, done, visiting, order)?;
                }
            }
            visiting.remove(&i);
            done.insert(i);
            order.push(i);
            Ok(())
        }
        for i in 0..self.services.len() {
            visit(
                i,
                &self.services,
                &index,
                &mut done,
                &mut visiting,
                &mut order,
            )?;
        }
        Ok(Runtime {
            services: self.services,
            order,
            started: 0,
            phase: Phase::Built,
        })
    }
}

impl Default for RuntimeBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn start_order(&self) -> Vec<&'static str> {
        self.order
            .iter()
            .map(|&i| self.services[i].name())
            .collect()
    }

    /// Recover every service, then start in dependency order. A failure stops what already started.
    pub fn start(&mut self) -> Result<(), AppError> {
        if self.phase != Phase::Built {
            return Err(AppError::AlreadyStarted);
        }
        for &i in &self.order {
            let s = &mut self.services[i];
            s.recover().map_err(|reason| AppError::Recovery {
                service: s.name(),
                reason,
            })?;
        }
        for pos in 0..self.order.len() {
            let i = self.order[pos];
            if let Err(reason) = self.services[i].start() {
                let service = self.services[i].name().to_owned();
                self.stop_started();
                self.phase = Phase::Stopped;
                return Err(AppError::Start { service, reason });
            }
            self.started = pos + 1;
        }
        self.phase = Phase::Ready;
        Ok(())
    }

    pub fn require_ready(&self) -> Result<(), AppError> {
        if self.phase == Phase::Ready {
            Ok(())
        } else {
            Err(AppError::NotReady)
        }
    }

    /// Reverse-order graceful shutdown; safe to call more than once.
    pub fn shutdown(&mut self) {
        self.stop_started();
        self.phase = Phase::Stopped;
    }

    fn stop_started(&mut self) {
        while self.started > 0 {
            self.started -= 1;
            let i = self.order[self.started];
            self.services[i].stop();
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    type Log = Rc<RefCell<Vec<String>>>;

    struct Svc {
        name: &'static str,
        deps: &'static [&'static str],
        log: Log,
        fail_start: bool,
        fail_recover: bool,
    }

    fn svc(name: &'static str, deps: &'static [&'static str], log: &Log) -> Svc {
        Svc {
            name,
            deps,
            log: log.clone(),
            fail_start: false,
            fail_recover: false,
        }
    }

    impl Service for Svc {
        fn name(&self) -> &'static str {
            self.name
        }
        fn depends_on(&self) -> &'static [&'static str] {
            self.deps
        }
        fn recover(&mut self) -> Result<(), String> {
            self.log.borrow_mut().push(format!("recover:{}", self.name));
            if self.fail_recover {
                Err("corrupt".into())
            } else {
                Ok(())
            }
        }
        fn start(&mut self) -> Result<(), String> {
            self.log.borrow_mut().push(format!("start:{}", self.name));
            if self.fail_start {
                Err("boom".into())
            } else {
                Ok(())
            }
        }
        fn stop(&mut self) {
            self.log.borrow_mut().push(format!("stop:{}", self.name));
        }
    }

    #[test]
    fn starts_in_dependency_order_and_stops_in_reverse() {
        let log: Log = Default::default();
        let mut rt = RuntimeBuilder::new()
            .register(svc("chat", &["memory", "settings"], &log))
            .register(svc("memory", &["settings"], &log))
            .register(svc("settings", &[], &log))
            .build()
            .unwrap();
        assert_eq!(rt.start_order(), ["settings", "memory", "chat"]);
        rt.start().unwrap();
        assert_eq!(rt.phase(), Phase::Ready);
        rt.shutdown();
        rt.shutdown();
        let l = log.borrow();
        let recovered_before_start = l.iter().position(|e| e == "start:settings").unwrap()
            > l.iter().rposition(|e| e.starts_with("recover:")).unwrap();
        assert!(recovered_before_start);
        let stops: Vec<_> = l
            .iter()
            .filter(|e| e.starts_with("stop:"))
            .cloned()
            .collect();
        assert_eq!(stops, ["stop:chat", "stop:memory", "stop:settings"]);
    }

    #[test]
    fn rejects_duplicates_missing_and_cycles() {
        let log: Log = Default::default();
        assert!(matches!(
            RuntimeBuilder::new()
                .register(svc("a", &[], &log))
                .register(svc("a", &[], &log))
                .build(),
            Err(AppError::Duplicate(_))
        ));
        assert!(matches!(
            RuntimeBuilder::new()
                .register(svc("a", &["x"], &log))
                .build(),
            Err(AppError::MissingDependency { .. })
        ));
        assert!(matches!(
            RuntimeBuilder::new()
                .register(svc("a", &["b"], &log))
                .register(svc("b", &["a"], &log))
                .build(),
            Err(AppError::Cycle(_))
        ));
    }

    #[test]
    fn failed_start_rolls_back_started_services_and_is_not_ready() {
        let log: Log = Default::default();
        let mut bad = svc("chat", &["memory"], &log);
        bad.fail_start = true;
        let mut rt = RuntimeBuilder::new()
            .register(svc("memory", &[], &log))
            .register(bad)
            .build()
            .unwrap();
        assert!(matches!(rt.start(), Err(AppError::Start { .. })));
        assert_eq!(rt.require_ready(), Err(AppError::NotReady));
        assert!(log.borrow().contains(&"stop:memory".to_string()));
        assert!(!log.borrow().contains(&"stop:chat".to_string()));
    }

    #[test]
    fn recovery_failure_prevents_any_start() {
        let log: Log = Default::default();
        let mut bad = svc("memory", &[], &log);
        bad.fail_recover = true;
        let mut rt = RuntimeBuilder::new()
            .register(bad)
            .register(svc("chat", &["memory"], &log))
            .build()
            .unwrap();
        assert!(matches!(rt.start(), Err(AppError::Recovery { .. })));
        assert!(!log.borrow().iter().any(|e| e.starts_with("start:")));
    }

    #[test]
    fn drop_runs_graceful_shutdown_and_start_is_once_only() {
        let log: Log = Default::default();
        {
            let mut rt = RuntimeBuilder::new()
                .register(svc("a", &[], &log))
                .build()
                .unwrap();
            rt.start().unwrap();
            assert_eq!(rt.start(), Err(AppError::AlreadyStarted));
        }
        assert!(log.borrow().contains(&"stop:a".to_string()));
    }
}
