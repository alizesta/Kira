//! `DiagnosticsHandle` operations: probe registry, run, snapshot, events and history.

#[allow(unused_imports)]
use super::*;

impl DiagnosticsHandle {
    pub(super) fn lock_state(&self) -> Result<std::sync::MutexGuard<'_, DiagnosticsState>, DiagnosticsError> {
        self.shared.state.lock().map_err(|_| DiagnosticsError::LockPoisoned)
    }

    pub fn status(&self) -> Result<DiagnosticsStatus, DiagnosticsError> {
        let state = self.lock_state()?;
        let probes = self.shared.probes.lock().map_err(|_| DiagnosticsError::LockPoisoned)?;
        let running = probes.values().filter(|probe| probe.is_busy()).count();
        Ok(DiagnosticsStatus {
            phase: state.phase,
            registered_probes: probes.len(),
            running_probes: running,
            last_snapshot_id: state.last_run.as_ref().map(|run| run.snapshot.snapshot_id.to_string()),
        })
    }

    /// Register a read-only probe. Registration never executes user code.
    pub fn register_probe<F>(
        &self,
        component_id: impl Into<String>,
        timeout: Duration,
        critical: bool,
        callback: F,
    ) -> Result<(), DiagnosticsError>
    where
        F: Fn() -> ProbeResult + Send + Sync + 'static,
    {
        let state = self.lock_state()?;
        if !matches!(state.phase, DiagnosticsPhase::Built | DiagnosticsPhase::Ready) {
            return Err(DiagnosticsError::Closed);
        }
        let probe = HealthProbe::new(component_id, timeout, critical, callback)?;
        let mut probes = self.shared.probes.lock().map_err(|_| DiagnosticsError::LockPoisoned)?;
        if probes.contains_key(&probe.component_id) {
            return Err(DiagnosticsError::DuplicateProbe);
        }
        if probes.len() >= MAX_PROBES {
            return Err(DiagnosticsError::ProbeLimitReached);
        }
        let worker = Arc::new(ProbeWorker::new(
            probe.clone(),
            self.shared.crash_evidence.clone(),
        )?);
        probes.insert(probe.component_id, worker);
        // Keep the lock order stable: service state before probe map.
        drop(probes);
        Ok(())
    }

    /// A stuck probe cannot be replaced by another worker; this prevents thread leaks.
    pub fn unregister_probe(&self, component_id: &str) -> Result<bool, DiagnosticsError> {
        if !valid_identifier(component_id) {
            return Err(DiagnosticsError::InvalidIdentifier);
        }
        let _check = match self.shared.check_gate.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => return Err(DiagnosticsError::ProbeStillRunning),
            Err(TryLockError::Poisoned(_)) => return Err(DiagnosticsError::LockPoisoned),
        };
        let state = self.lock_state()?;
        if !matches!(state.phase, DiagnosticsPhase::Built | DiagnosticsPhase::Ready) {
            return Err(DiagnosticsError::Closed);
        }
        let mut probes = self.shared.probes.lock().map_err(|_| DiagnosticsError::LockPoisoned)?;
        let Some(probe) = probes.get(component_id) else {
            return Ok(false);
        };
        if probe.is_busy() {
            return Err(DiagnosticsError::ProbeStillRunning);
        }
        probes.remove(component_id);
        drop(probes);
        drop(state);
        Ok(true)
    }

    pub fn check_health(&self, correlation: Option<&str>) -> Result<HealthRun, DiagnosticsError> {
        self.check_health_with_cancel(correlation, None)
    }

    /// Run health probes while respecting cancellation between and during individual probes.
    /// A cancelled run returns the evidence already collected and marks remaining components
    /// UNKNOWN/CANCELLED; it never dispatches another probe after cancellation.
    pub fn check_health_cancellable(
        &self,
        correlation: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<HealthRun, DiagnosticsError> {
        self.check_health_with_cancel(correlation, Some(cancel))
    }

    pub(super) fn check_health_with_cancel(
        &self,
        correlation: Option<&str>,
        cancel: Option<&AtomicBool>,
    ) -> Result<HealthRun, DiagnosticsError> {
        let correlation_id = match correlation {
            Some(value) if !contains_secret_canary_marker(value) => {
                CorrelationId::new(value.to_owned()).map_err(|_| DiagnosticsError::InvalidCorrelation)?
            }
            Some(_) => return Err(DiagnosticsError::InvalidCorrelation),
            None => CorrelationId::new(next_id("health")).map_err(|_| DiagnosticsError::InvalidCorrelation)?,
        };

        let _check = match self.shared.check_gate.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => {
                let state = self.lock_state()?;
                if state.phase != DiagnosticsPhase::Ready {
                    return Err(DiagnosticsError::NotReady);
                }
                if let Some(previous) = &state.last_run {
                    let mut stale = previous.clone();
                    stale.snapshot.stale = true;
                    return Ok(stale);
                }
                return Ok(unknown_run(correlation_id, "CHECK_ALREADY_RUNNING"));
            }
            Err(TryLockError::Poisoned(_)) => return Err(DiagnosticsError::LockPoisoned),
        };

        {
            let state = self.lock_state()?;
            if state.phase != DiagnosticsPhase::Ready {
                return Err(DiagnosticsError::NotReady);
            }
        }

        let probes = {
            let probes = self.shared.probes.lock().map_err(|_| DiagnosticsError::LockPoisoned)?;
            probes.iter().map(|(id, probe)| (id.clone(), Arc::clone(probe))).collect::<Vec<_>>()
        };

        let mut observations = Vec::with_capacity(probes.len().max(1));
        for (component_id, worker) in probes {
            // Runtime shutdown may begin while an earlier probe is still running.
            // Do not dispatch additional callbacks from the captured snapshot once stopping.
            {
                let state = self.lock_state()?;
                if state.phase != DiagnosticsPhase::Ready {
                    return Err(DiagnosticsError::NotReady);
                }
            }
            let observation = match worker.run_with_cancel(cancel) {
                Ok(completion) => match completion.result {
                    Some(result) => ProbeObservation {
                        component_id: component_id.clone(),
                        status: result.status,
                        reason_code: result.reason_code,
                        critical: worker.probe.critical,
                        confidence_milli: result.confidence_milli,
                        severity: match result.severity {
                            Some(severity) => severity,
                            None => default_severity(result.status, worker.probe.critical),
                        },
                        duration_ms: completion.duration_ms,
                    },
                    None => {
                        let reason = match completion.error_code {
                            Some(code) => code,
                            None => "PROBE_NO_RESULT",
                        };
                        let mut observation = unknown_observation(&worker.probe, reason);
                        observation.duration_ms = completion.duration_ms;
                        observation
                    },
                },
                Err(reason) => {
                    let mut observation = unknown_observation(&worker.probe, reason);
                    if reason == "PROBE_TIMEOUT" {
                        observation.duration_ms = worker.probe.timeout.as_millis()
                            .min(u128::from(u64::MAX)) as u64;
                    }
                    observation
                },
            };
            observations.push(observation);
        }

        observations.sort_by(|left, right| left.component_id.cmp(&right.component_id));
        if observations.is_empty() {
            observations.push(ProbeObservation {
                component_id: "self_health".to_owned(),
                status: HealthStatus::Unknown,
                reason_code: "NO_PROBES_REGISTERED".to_owned(),
                critical: false,
                confidence_milli: 0,
                severity: Severity::Medium,
                duration_ms: 0,
            });
        }

        let overall = overall_status(&observations);
        let captured_at = unix_millis();
        let snapshot_id = next_id("health");
        let components_complete = observations.iter().all(|item| item.status != HealthStatus::Unknown);
        let metrics = self.collect_metrics();
        let events = {
            let mut state = self.lock_state()?;
            if state.phase != DiagnosticsPhase::Ready {
                return Err(DiagnosticsError::NotReady);
            }
            let mut emitted = Vec::new();
            for observation in &observations {
                if observation.reason_code == "PROBE_CANCELLED" {
                    continue;
                }
                emitted.extend(update_faults(&mut state, observation, &correlation_id, captured_at));
            }
            let run = HealthRun {
                snapshot: HealthSnapshot {
                    schema_version: 1,
                    snapshot_id,
                    captured_at_unix_ms: captured_at,
                    overall,
                    correlation_id: correlation_id.clone(),
                    components: observations.clone(),
                    complete: components_complete,
                    stale: false,
                },
                observations: observations.clone(),
                metrics: metrics.clone(),
                events: emitted.clone(),
            };
            state.last_run = Some(run);
            emitted
        };

        for event in &events {
            crate::telemetry_runtime::record(RuntimeEvent {
                component: "health".to_owned(),
                operation: format!("{:?}", event.event_type).to_ascii_lowercase(),
                status: format!("{:?}", event.severity).to_ascii_lowercase(),
                duration_ms: None,
                trace_id: Some(event.correlation_id.to_string()),
                details: vec![
                    ("component_id".to_owned(), event.component_id.clone()),
                    ("reason_code".to_owned(), event.reason_code.clone()),
                    ("fault_id".to_owned(), event.fault_id.clone()),
                    ("occurrence_count".to_owned(), event.occurrence_count.to_string()),
                    ("suppressed_count".to_owned(), event.suppressed_count.to_string()),
                ],
            });
        }

        let state = self.lock_state()?;
        state.last_run.clone().ok_or(DiagnosticsError::LockPoisoned)
    }

    pub fn diagnostic_history(&self) -> Result<Vec<DiagnosticRecord>, DiagnosticsError> {
        Ok(self.lock_state()?.records.iter().cloned().collect())
    }

    pub fn event_history(&self) -> Result<Vec<HealthEvent>, DiagnosticsError> {
        Ok(self.lock_state()?.events.iter().cloned().collect())
    }

    pub fn set_queue_depth(&self, queue_name: &str, depth: u64) -> Result<(), DiagnosticsError> {
        if !valid_identifier(queue_name) || depth > 1_000_000 {
            return Err(DiagnosticsError::InvalidIdentifier);
        }
        self.set_metric(HealthMetric {
            name: format!("queue_depth.{queue_name}"),
            value: Some(depth as i64),
            unit: "items".to_owned(),
            reason_code: None,
        })
    }

    pub fn set_external_metric(
        &self,
        name: &str,
        value: i64,
        unit: &str,
    ) -> Result<(), DiagnosticsError> {
        if !valid_identifier(name)
            || unit.is_empty()
            || contains_secret_canary_marker(unit)
            || unit.len() > 32
            || !unit.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"%/_-".contains(&byte))
        {
            return Err(DiagnosticsError::InvalidIdentifier);
        }
        self.set_metric(HealthMetric {
            name: name.to_owned(),
            value: Some(value),
            unit: unit.to_owned(),
            reason_code: None,
        })
    }

    pub(super) fn set_metric(&self, metric: HealthMetric) -> Result<(), DiagnosticsError> {
        let mut state = self.lock_state()?;
        if !matches!(state.phase, DiagnosticsPhase::Built | DiagnosticsPhase::Ready) {
            return Err(DiagnosticsError::Closed);
        }
        if !state.metrics.contains_key(&metric.name) && state.metrics.len() >= MAX_METRICS {
            return Err(DiagnosticsError::ProbeLimitReached);
        }
        state.metrics.insert(metric.name.clone(), metric);
        Ok(())
    }

    pub(super) fn collect_metrics(&self) -> Vec<HealthMetric> {
        let state = match self.shared.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        let probes = match self.shared.probes.lock() {
            Ok(probes) => probes,
            Err(poisoned) => poisoned.into_inner(),
        };
        let busy = probes.values().filter(|probe| probe.is_busy()).count() as i64;
        let mut metrics = state.metrics.values().cloned().collect::<Vec<_>>();
        metrics.push(HealthMetric {
            name: "health_probe_count".to_owned(),
            value: Some(probes.len() as i64),
            unit: "probes".to_owned(),
            reason_code: None,
        });
        metrics.push(HealthMetric {
            name: "health_probe_running".to_owned(),
            value: Some(busy),
            unit: "probes".to_owned(),
            reason_code: None,
        });
        metrics
    }
}
