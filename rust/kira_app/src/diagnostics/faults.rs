//! Pure fault/health derivation helpers and repeat-event policy.

#[allow(unused_imports)]
use super::*;

pub(super) fn default_severity(status: HealthStatus, critical: bool) -> Severity {
    match status {
        HealthStatus::Healthy => Severity::Info,
        HealthStatus::Unhealthy if critical => Severity::Critical,
        HealthStatus::Unhealthy => Severity::High,
        HealthStatus::Degraded | HealthStatus::Unknown if critical => Severity::High,
        HealthStatus::Degraded | HealthStatus::Unknown => Severity::Medium,
    }
}

pub(super) fn overall_status(observations: &[ProbeObservation]) -> HealthStatus {
    if observations.is_empty() {
        return HealthStatus::Unknown;
    }
    if observations.iter().any(|item| item.critical && item.status == HealthStatus::Unhealthy) {
        return HealthStatus::Unhealthy;
    }
    if observations.iter().any(|item| matches!(item.status, HealthStatus::Unhealthy | HealthStatus::Degraded)) {
        return HealthStatus::Degraded;
    }
    if observations.iter().any(|item| item.status == HealthStatus::Unknown) {
        return HealthStatus::Unknown;
    }
    HealthStatus::Healthy
}

pub(super) fn unknown_observation(probe: &HealthProbe, reason: &str) -> ProbeObservation {
    ProbeObservation {
        component_id: probe.component_id.clone(),
        status: HealthStatus::Unknown,
        reason_code: match valid_reason(reason) {
            true => reason.to_owned(),
            false => "PROBE_UNAVAILABLE".to_owned(),
        },
        critical: probe.critical,
        confidence_milli: 0,
        severity: if probe.critical { Severity::High } else { Severity::Medium },
        duration_ms: 0,
    }
}

pub(super) fn unknown_run(correlation_id: CorrelationId, reason: &str) -> HealthRun {
    let observation = ProbeObservation {
        component_id: "self_health".to_owned(),
        status: HealthStatus::Unknown,
        reason_code: reason.to_owned(),
        critical: false,
        confidence_milli: 0,
        severity: Severity::Medium,
        duration_ms: 0,
    };
    HealthRun {
        snapshot: HealthSnapshot {
            schema_version: 1,
            snapshot_id: next_id("health"),
            captured_at_unix_ms: unix_millis(),
            overall: HealthStatus::Unknown,
            correlation_id,
            components: vec![observation.clone()],
            complete: false,
            stale: false,
        },
        observations: vec![observation],
        metrics: Vec::new(),
        events: Vec::new(),
    }
}

pub(super) fn update_faults(
    state: &mut DiagnosticsState,
    observation: &ProbeObservation,
    correlation: &CorrelationId,
    now: u64,
) -> Vec<HealthEvent> {
    let mut emitted = Vec::new();
    if observation.status == HealthStatus::Healthy {
        for record in state.records.iter_mut().filter(|record| record.component_id == observation.component_id && record.active) {
            record.active = false;
            record.last_seen_unix_ms = now;
            emitted.push(HealthEvent {
                event_id: next_id("fault"),
                event_type: FaultEventType::FaultRecovered,
                fault_id: record.fault_id.clone(),
                component_id: record.component_id.clone(),
                reason_code: record.reason_code.clone(),
                severity: Severity::Info,
                confidence_milli: observation.confidence_milli,
                occurred_at_unix_ms: now,
                occurrence_count: record.occurrence_count,
                suppressed_count: record.suppressed_count,
                correlation_id: correlation.clone(),
            });
        }
        for event in &emitted {
            state.events.push_back(event.clone());
            while state.events.len() > MAX_HISTORY { state.events.pop_front(); }
        }
        return emitted;
    }

    let fault_id = format!("{}:{}", observation.component_id, observation.reason_code);
    let position = state.records.iter().position(|record| record.fault_id == fault_id);
    let event_type = match position {
        None => FaultEventType::FaultDetected,
        Some(index) if !state.records[index].active => FaultEventType::FaultReopened,
        Some(_) => FaultEventType::FaultRepeated,
    };

    let should_emit = match position {
        None => true,
        Some(index) if !state.records[index].active => true,
        Some(index) => state.records[index].last_emitted.elapsed() >= REPEAT_EVENT_INTERVAL,
    };

    let record = if let Some(index) = position {
        let record = &mut state.records[index];
        record.status = observation.status;
        record.severity = observation.severity;
        record.confidence_milli = observation.confidence_milli;
        record.last_seen_unix_ms = now;
        record.occurrence_count = record.occurrence_count.saturating_add(1);
        if !should_emit { record.suppressed_count = record.suppressed_count.saturating_add(1); }
        record.active = true;
        if should_emit { record.last_emitted = Instant::now(); }
        record.clone()
    } else {
        let record = DiagnosticRecord {
            fault_id: fault_id.clone(),
            component_id: observation.component_id.clone(),
            reason_code: observation.reason_code.clone(),
            status: observation.status,
            severity: observation.severity,
            confidence_milli: observation.confidence_milli,
            first_seen_unix_ms: now,
            last_seen_unix_ms: now,
            occurrence_count: 1,
            suppressed_count: 0,
            active: true,
            last_emitted: Instant::now(),
        };
        state.records.push_back(record.clone());
        while state.records.len() > MAX_HISTORY { state.records.pop_front(); }
        record
    };

    if should_emit {
        let event = HealthEvent {
            event_id: next_id("fault"),
            event_type,
            fault_id: record.fault_id.clone(),
            component_id: record.component_id.clone(),
            reason_code: record.reason_code.clone(),
            severity: record.severity,
            confidence_milli: record.confidence_milli,
            occurred_at_unix_ms: now,
            occurrence_count: record.occurrence_count,
            suppressed_count: record.suppressed_count,
            correlation_id: correlation.clone(),
        };
        state.events.push_back(event.clone());
        while state.events.len() > MAX_HISTORY { state.events.pop_front(); }
        emitted.push(event);
    }
    emitted
}
