"""Bounded, failure-isolated health monitoring for Kira's runtime.

Probes are read-only callbacks. Each component receives at most one daemon
worker and one queued request, so a stuck probe cannot block the caller or
create an unbounded thread/queue backlog. Diagnostics reuse RuntimeLogWriter.
"""
from __future__ import annotations

import hashlib
import importlib.util
import math
import multiprocessing
import os
import queue
import re
import sys
import threading
import time
import uuid
from collections import OrderedDict, deque
from dataclasses import dataclass, replace
from datetime import datetime, timezone
from typing import Callable, Literal, Mapping

from .models import HealthSnapshot

HealthStatus = Literal["HEALTHY", "DEGRADED", "UNHEALTHY", "UNKNOWN"]
Severity = Literal["CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO"]
MetricStatus = Literal["AVAILABLE", "UNAVAILABLE"]
_EVENT_TYPES = frozenset({"FAULT_DETECTED", "FAULT_REPEATED", "FAULT_REOPENED", "FAULT_RECOVERED"})
_COMPONENT_ID_RX = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_REASON_RX = re.compile(r"^[A-Z][A-Z0-9_]{0,63}$")
_MAX_PROBES = 64
_MAX_METRICS = 64
_MAX_METRIC_COMPONENTS = 24
_MAX_OPERATIONS_PER_COMPONENT = 256
_MAX_RESTARTS_PER_COMPONENT = 128

STANDARD_PROBE_COMPONENTS: tuple[tuple[str, bool], ...] = (
    ("startup", True),
    ("core_services", True),
    ("python_runtime", True),
    ("python_extensions", True),
    ("rust_extensions", False),
    ("model_providers", False),
    ("storage", True),
    ("voice_bridge", False),
    ("ui_bridge", False),
    ("background_workers", False),
)


def _utc_now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds")


def _safe_id(value: str, *, label: str) -> str:
    candidate = str(value or "").strip()
    if not _COMPONENT_ID_RX.fullmatch(candidate):
        raise ValueError(f"{label} must be a bounded identifier.")
    return candidate


def _safe_reason(value: str) -> str:
    candidate = str(value or "").strip().upper()
    if not _REASON_RX.fullmatch(candidate):
        raise ValueError("reason_code must be an uppercase stable code.")
    return candidate


@dataclass(frozen=True)
class ProbeResult:
    """A probe's explicit result; absence of evidence must never imply HEALTHY."""

    status: HealthStatus
    reason_code: str = "UNSPECIFIED"
    confidence: float = 1.0
    severity: Severity | None = None

    def __post_init__(self) -> None:
        if self.status not in {"HEALTHY", "DEGRADED", "UNHEALTHY", "UNKNOWN"}:
            raise ValueError("Unsupported health status.")
        object.__setattr__(self, "reason_code", _safe_reason(
            "OK" if self.status == "HEALTHY" and self.reason_code == "UNSPECIFIED"
            else self.reason_code
        ))
        if isinstance(self.confidence, bool) or not isinstance(self.confidence, (int, float)):
            raise ValueError("confidence must be numeric.")
        if not math.isfinite(float(self.confidence)) or not 0.0 <= float(self.confidence) <= 1.0:
            raise ValueError("confidence must be finite and between 0 and 1.")
        if self.severity is not None and self.severity not in {
            "CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO"
        }:
            raise ValueError("Unsupported diagnostic severity.")


@dataclass(frozen=True)
class HealthProbe:
    component_id: str
    callback: Callable[[], ProbeResult]
    timeout_seconds: float = 1.0
    critical: bool = False

    def __post_init__(self) -> None:
        object.__setattr__(self, "component_id", _safe_id(self.component_id, label="component_id"))
        if not callable(self.callback):
            raise TypeError("probe callback must be callable.")
        if isinstance(self.timeout_seconds, bool) or not isinstance(self.timeout_seconds, (int, float)):
            raise ValueError("timeout_seconds must be numeric.")
        if not math.isfinite(float(self.timeout_seconds)) or not 0.05 <= float(self.timeout_seconds) <= 60.0:
            raise ValueError("timeout_seconds must be between 0.05 and 60 seconds.")


@dataclass(frozen=True)
class ProbeObservation:
    component_id: str
    status: HealthStatus
    reason_code: str
    critical: bool
    confidence: float
    severity: Severity
    duration_ms: float


@dataclass(frozen=True)
class MetricSample:
    name: str
    status: MetricStatus
    value: float | int | None
    unit: str
    reason_code: str | None = None


@dataclass(frozen=True)
class HealthEvent:
    event_id: str
    event_type: Literal["FAULT_DETECTED", "FAULT_REPEATED", "FAULT_REOPENED", "FAULT_RECOVERED"]
    fault_id: str
    component_id: str
    reason_code: str
    severity: Severity
    confidence: float
    occurred_at: str
    first_seen: str
    last_seen: str
    occurrence_count: int
    suppressed_count: int
    correlation_id: str


@dataclass(frozen=True)
class DiagnosticRecord:
    """Deduplicated fault evidence; contains stable codes, never probe payloads."""

    fault_id: str
    component_id: str
    reason_code: str
    status: HealthStatus
    severity: Severity
    confidence: float
    first_seen: str
    last_seen: str
    occurrence_count: int
    suppressed_count: int
    active: bool
    recovered_at: str | None
    last_emitted_monotonic: float


@dataclass(frozen=True)
class HealthRun:
    snapshot: HealthSnapshot
    observations: tuple[ProbeObservation, ...]
    metrics: tuple[MetricSample, ...]
    events: tuple[HealthEvent, ...]
    complete: bool
    stale: bool = False


@dataclass
class _ProbeCall:
    queued_at: float
    deadline: float
    done: threading.Event
    result: ProbeResult | None = None
    error_code: str | None = None
    duration_ms: float = 0.0
    finished_at: float | None = None


class _ProbeSlot:
    """One bounded worker and one pending call per component."""

    def __init__(self, probe: HealthProbe) -> None:
        self.probe = probe
        self._requests: queue.Queue[_ProbeCall | None] = queue.Queue(maxsize=1)
        self._lock = threading.Lock()
        self._thread: threading.Thread | None = None
        self._current: _ProbeCall | None = None
        self._closed = False

    def submit(self, now: float) -> tuple[_ProbeCall | None, str | None]:
        with self._lock:
            if self._closed:
                return None, "PROBE_CLOSED"
            if self._current is not None and not self._current.done.is_set():
                if self._thread is None or not self._thread.is_alive():
                    self._current.error_code = "PROBE_WORKER_EXITED"
                    self._current.done.set()
                else:
                    return None, "PROBE_STILL_RUNNING"
            if self._thread is None or not self._thread.is_alive():
                self._thread = threading.Thread(
                    target=self._run,
                    name=f"KiraHealthProbe-{self.probe.component_id}",
                    daemon=True,
                )
                self._thread.start()
            call = _ProbeCall(
                queued_at=now,
                deadline=now + float(self.probe.timeout_seconds),
                done=threading.Event(),
            )
            try:
                self._requests.put_nowait(call)
            except queue.Full:
                return None, "PROBE_QUEUE_FULL"
            self._current = call
            return call, None

    def _run(self) -> None:
        while True:
            try:
                call = self._requests.get()
            except Exception:
                return
            if call is None:
                return
            started = time.monotonic()
            try:
                if self._closed:
                    call.error_code = "PROBE_CLOSED"
                else:
                    result = self.probe.callback()
                    if not isinstance(result, ProbeResult):
                        call.error_code = "INVALID_PROBE_RESULT"
                    else:
                        call.result = result
            except Exception as exc:  # probe failures are isolated from the caller
                error_name = re.sub(r"[^A-Za-z0-9]", "_", type(exc).__name__).upper()[:40]
                call.error_code = f"PROBE_EXCEPTION_{error_name or 'ERROR'}"
            finally:
                call.duration_ms = max(0.0, (time.monotonic() - started) * 1000.0)
                call.finished_at = time.monotonic()
                call.done.set()
            if self._closed:
                return

    def pending(self) -> bool:
        with self._lock:
            return self._current is not None and not self._current.done.is_set()

    def queue_depth(self) -> int:
        return self._requests.qsize()

    def close(self) -> None:
        with self._lock:
            self._closed = True
            try:
                self._requests.put_nowait(None)
            except queue.Full:
                # The worker exits after its current call; no join on a stuck probe.
                pass


class HealthProbeRegistry:
    """Thread-safe, bounded registry. Registration never executes a probe."""

    def __init__(self, max_probes: int = _MAX_PROBES) -> None:
        if isinstance(max_probes, bool) or not 1 <= int(max_probes) <= _MAX_PROBES:
            raise ValueError(f"max_probes must be between 1 and {_MAX_PROBES}.")
        self._max_probes = int(max_probes)
        self._probes: dict[str, HealthProbe] = {}
        self._lock = threading.RLock()

    def register(self, probe: HealthProbe) -> None:
        if not isinstance(probe, HealthProbe):
            raise TypeError("probe must be a HealthProbe.")
        with self._lock:
            if probe.component_id in self._probes:
                raise ValueError(f"Probe already registered: {probe.component_id}")
            if len(self._probes) >= self._max_probes:
                raise ValueError("Health probe registry is full.")
            self._probes[probe.component_id] = probe

    def unregister(self, component_id: str) -> bool:
        key = _safe_id(component_id, label="component_id")
        with self._lock:
            return self._probes.pop(key, None) is not None

    def snapshot(self) -> tuple[HealthProbe, ...]:
        with self._lock:
            return tuple(self._probes[key] for key in sorted(self._probes))


class SelfHealthService:
    """Read-only probes, bounded diagnostics and privacy-safe resource metrics."""

    def __init__(
        self,
        *,
        source_revision: str | None = None,
        max_history: int = 256,
        max_events: int = 256,
        rate_limit_seconds: float = 60.0,
        operation_window_seconds: float = 300.0,
    ) -> None:
        for name, value, maximum in (
            ("max_history", max_history, 4096),
            ("max_events", max_events, 4096),
        ):
            if isinstance(value, bool) or not 1 <= int(value) <= maximum:
                raise ValueError(f"{name} must be between 1 and {maximum}.")
        if not math.isfinite(float(rate_limit_seconds)) or not 0.0 <= rate_limit_seconds <= 86400.0:
            raise ValueError("rate_limit_seconds is outside the supported bound.")
        if not math.isfinite(float(operation_window_seconds)) or not 1.0 <= operation_window_seconds <= 86400.0:
            raise ValueError("operation_window_seconds is outside the supported bound.")
        revision = str(source_revision or "").strip()
        if len(revision) > 128 or any(ord(char) < 32 for char in revision):
            raise ValueError("source_revision is invalid.")
        self.source_revision = revision or None
        self.registry = HealthProbeRegistry()
        self._slots: dict[str, _ProbeSlot] = {}
        self._lock = threading.RLock()
        self._check_lock = threading.Lock()
        self._closed = False
        self._max_history = int(max_history)
        self._max_events = int(max_events)
        self._rate_limit_seconds = float(rate_limit_seconds)
        self._operation_window_seconds = float(operation_window_seconds)
        self._diagnostics: OrderedDict[str, DiagnosticRecord] = OrderedDict()
        self._events: deque[HealthEvent] = deque(maxlen=self._max_events)
        self._queue_depths: dict[str, int] = {}
        self._external_metrics: dict[str, MetricSample] = {}
        self._operations: dict[str, deque[tuple[float, float, bool]]] = {}
        self._restarts: dict[str, deque[float]] = {}
        self._last_cpu_sample: tuple[float, float] | None = None
        self._last_run: HealthRun | None = None

    def register_probe(
        self,
        component_id: str,
        callback: Callable[[], ProbeResult],
        *,
        timeout_seconds: float = 1.0,
        critical: bool = False,
    ) -> None:
        probe = HealthProbe(component_id, callback, timeout_seconds, critical)
        with self._lock:
            if self._closed:
                raise RuntimeError("SelfHealthService is closed.")
            self.registry.register(probe)
            self._slots[probe.component_id] = _ProbeSlot(probe)

    def unregister_probe(self, component_id: str) -> bool:
        key = _safe_id(component_id, label="component_id")
        with self._lock:
            slot = self._slots.pop(key, None)
            removed = self.registry.unregister(key)
        if slot is not None:
            slot.close()
        return removed

    def check_health(self, *, correlation_id: str | None = None) -> HealthRun:
        """Run registered probes without allowing a slow probe to block this caller."""
        correlation = self._correlation_id(correlation_id)
        if not self._check_lock.acquire(blocking=False):
            with self._lock:
                if self._last_run is not None:
                    return replace(self._last_run, stale=True)
            return self._empty_run(correlation, "CHECK_ALREADY_RUNNING")

        try:
            if self._closed:
                return self._empty_run(correlation, "SERVICE_CLOSED")
            probes = self.registry.snapshot()
            if not probes:
                run = self._empty_run(correlation, "NO_PROBES_REGISTERED")
                with self._lock:
                    self._last_run = run
                return run

            pending: list[tuple[HealthProbe, _ProbeCall]] = []
            observations: list[ProbeObservation] = []
            for probe in probes:
                with self._lock:
                    slot = self._slots.get(probe.component_id)
                if slot is None:
                    observations.append(self._unknown_observation(probe, "PROBE_UNAVAILABLE"))
                    continue
                call, error = slot.submit(time.monotonic())
                if call is None:
                    observations.append(self._unknown_observation(probe, error or "PROBE_UNAVAILABLE"))
                else:
                    pending.append((probe, call))

            for probe, call in pending:
                remaining = max(0.0, call.deadline - time.monotonic())
                call.done.wait(remaining)
                if (
                    not call.done.is_set()
                    or (call.finished_at is not None and call.finished_at > call.deadline)
                ):
                    observation = self._unknown_observation(probe, "PROBE_TIMEOUT")
                    observation = replace(observation, duration_ms=max(
                        0.0, (time.monotonic() - call.queued_at) * 1000.0
                    ))
                elif call.error_code:
                    observation = self._unknown_observation(probe, call.error_code)
                    observation = replace(observation, duration_ms=call.duration_ms)
                elif call.result is None:
                    observation = self._unknown_observation(probe, "PROBE_NO_RESULT")
                    observation = replace(observation, duration_ms=call.duration_ms)
                else:
                    result = call.result
                    severity = result.severity or self._default_severity(result.status, probe.critical)
                    observation = ProbeObservation(
                        probe.component_id,
                        result.status,
                        result.reason_code,
                        probe.critical,
                        float(result.confidence),
                        severity,
                        call.duration_ms,
                    )
                observations.append(observation)

            observations.sort(key=lambda item: item.component_id)
            overall = self._overall_status(observations)
            captured_at = _utc_now()
            components = [
                {
                    "component_id": item.component_id,
                    "status": item.status,
                    "reason_code": item.reason_code,
                }
                for item in observations
            ]
            snapshot: HealthSnapshot = {
                "schema_version": "1.0",
                "snapshot_id": uuid.uuid4().hex,
                "captured_at": captured_at,
                "overall": overall,
                "components": components,
                "correlation_id": correlation,
            }
            if self.source_revision:
                snapshot["source_revision"] = self.source_revision

            events: list[HealthEvent] = []
            for observation in observations:
                events.extend(self._update_fault_state(observation, correlation))

            run = HealthRun(
                snapshot=snapshot,
                observations=tuple(observations),
                metrics=self.collect_metrics(),
                events=tuple(events),
                complete=all(item.status != "UNKNOWN" for item in observations),
            )
            with self._lock:
                self._last_run = run
            return run
        finally:
            self._check_lock.release()

    def check_probe(
        self,
        component_id: str,
        *,
        correlation_id: str | None = None,
    ) -> ProbeObservation:
        """Re-run exactly one registered probe through its existing bounded worker.

        This is intended for owner-controlled recovery checks. It does not
        replace the regular whole-system snapshot and never starts a second
        worker for a component that is already running.
        """
        component = _safe_id(component_id, label="component_id")
        correlation = self._correlation_id(correlation_id)
        with self._lock:
            if self._closed:
                raise RuntimeError("SelfHealthService is closed.")
            slot = self._slots.get(component)
        if slot is None:
            raise KeyError(f"Health probe is not registered: {component}")

        call, error = slot.submit(time.monotonic())
        if call is None:
            observation = self._unknown_observation(slot.probe, error or "PROBE_UNAVAILABLE")
        else:
            remaining = max(0.0, call.deadline - time.monotonic())
            call.done.wait(remaining)
            if (
                not call.done.is_set()
                or (call.finished_at is not None and call.finished_at > call.deadline)
            ):
                observation = self._unknown_observation(slot.probe, "PROBE_TIMEOUT")
                observation = replace(
                    observation,
                    duration_ms=max(0.0, (time.monotonic() - call.queued_at) * 1000.0),
                )
            elif call.error_code:
                observation = self._unknown_observation(slot.probe, call.error_code)
                observation = replace(observation, duration_ms=call.duration_ms)
            elif call.result is None:
                observation = self._unknown_observation(slot.probe, "PROBE_NO_RESULT")
                observation = replace(observation, duration_ms=call.duration_ms)
            else:
                result = call.result
                observation = ProbeObservation(
                    component,
                    result.status,
                    result.reason_code,
                    slot.probe.critical,
                    float(result.confidence),
                    result.severity or self._default_severity(result.status, slot.probe.critical),
                    call.duration_ms,
                )
        self._update_fault_state(observation, correlation)
        return observation

    def diagnostic_history(self) -> tuple[DiagnosticRecord, ...]:
        with self._lock:
            return tuple(self._diagnostics.values())

    def event_history(self) -> tuple[HealthEvent, ...]:
        with self._lock:
            return tuple(self._events)

    def export_diagnostics(self, *, limit: int = 256) -> dict:
        if isinstance(limit, bool) or not 1 <= int(limit) <= self._max_history:
            raise ValueError("limit is outside the configured diagnostic-history bound.")
        with self._lock:
            records = tuple(self._diagnostics.values())[-int(limit):]
        return {
            "schema_version": "1.0",
            "exported_at": _utc_now(),
            "source_revision": self.source_revision,
            "records": [
                {
                    "fault_id": item.fault_id,
                    "component_id": item.component_id,
                    "reason_code": item.reason_code,
                    "status": item.status,
                    "severity": item.severity,
                    "confidence": item.confidence,
                    "first_seen": item.first_seen,
                    "last_seen": item.last_seen,
                    "occurrence_count": item.occurrence_count,
                    "suppressed_count": item.suppressed_count,
                    "active": item.active,
                    "recovered_at": item.recovered_at,
                }
                for item in records
            ],
        }

    def set_queue_depth(self, queue_name: str, depth: int) -> None:
        key = _safe_id(queue_name, label="queue_name")
        if isinstance(depth, bool) or not isinstance(depth, int) or not 0 <= depth <= 1_000_000:
            raise ValueError("queue depth must be an integer between 0 and 1000000.")
        with self._lock:
            self._queue_depths[key] = depth
            while len(self._queue_depths) > 32:
                self._queue_depths.pop(next(iter(self._queue_depths)))

    def set_external_metric(
        self,
        name: str,
        value: float | int,
        *,
        unit: str,
    ) -> None:
        key = _safe_id(name, label="metric name")
        if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(float(value)):
            raise ValueError("metric value must be finite and numeric.")
        safe_unit = str(unit or "").strip()
        if not safe_unit or len(safe_unit) > 32 or not re.fullmatch(r"[A-Za-z0-9%/_-]+", safe_unit):
            raise ValueError("metric unit is invalid.")
        with self._lock:
            self._external_metrics[key] = MetricSample(key, "AVAILABLE", value, safe_unit)
            while len(self._external_metrics) > 16:
                self._external_metrics.pop(next(iter(self._external_metrics)))

    def clear_external_metric(self, name: str) -> bool:
        key = _safe_id(name, label="metric name")
        with self._lock:
            return self._external_metrics.pop(key, None) is not None

    def observe_operation(self, component_id: str, duration_ms: float, *, status: str) -> None:
        component = _safe_id(component_id, label="component_id")
        if isinstance(duration_ms, bool) or not isinstance(duration_ms, (int, float)):
            raise ValueError("duration_ms must be numeric.")
        if not math.isfinite(float(duration_ms)) or duration_ms < 0:
            raise ValueError("duration_ms must be finite and non-negative.")
        success = str(status or "").strip().casefold() in {"success", "succeeded", "ok", "healthy"}
        now = time.monotonic()
        with self._lock:
            if component not in self._operations and len(self._operations) >= _MAX_METRIC_COMPONENTS:
                self._operations.pop(next(iter(self._operations)))
            samples = self._operations.setdefault(component, deque(maxlen=_MAX_OPERATIONS_PER_COMPONENT))
            samples.append((now, float(duration_ms), not success))
            self._prune_operations(samples, now)

    def record_restart(self, component_id: str) -> None:
        component = _safe_id(component_id, label="component_id")
        now = time.monotonic()
        with self._lock:
            if component not in self._restarts and len(self._restarts) >= _MAX_METRIC_COMPONENTS:
                self._restarts.pop(next(iter(self._restarts)))
            samples = self._restarts.setdefault(component, deque(maxlen=_MAX_RESTARTS_PER_COMPONENT))
            samples.append(now)
            cutoff = now - self._operation_window_seconds
            while samples and samples[0] < cutoff:
                samples.popleft()

    def collect_metrics(self) -> tuple[MetricSample, ...]:
        now = time.monotonic()
        samples: list[MetricSample] = [
            self._available("process_uptime_seconds", now - _PROCESS_STARTED_AT, "seconds"),
        ]
        try:
            process_times = os.times()
            cpu_seconds = max(0.0, float(process_times.user + process_times.system))
            samples.append(self._available("process_cpu_seconds_total", cpu_seconds, "seconds"))
            with self._lock:
                previous = self._last_cpu_sample
                self._last_cpu_sample = (now, cpu_seconds)
            if previous is None or now <= previous[0]:
                samples.append(self._unavailable("process_cpu_percent", "%", "WARMING_UP"))
            else:
                cpu_count = max(1, os.cpu_count() or 1)
                percent = max(0.0, (cpu_seconds - previous[1]) / (now - previous[0]) / cpu_count * 100.0)
                samples.append(self._available("process_cpu_percent", min(100.0, percent), "%"))
        except (OSError, AttributeError, ValueError):
            samples.extend((
                self._unavailable("process_cpu_seconds_total", "seconds", "PLATFORM_UNAVAILABLE"),
                self._unavailable("process_cpu_percent", "%", "PLATFORM_UNAVAILABLE"),
            ))

        samples.extend(self._memory_metrics())
        try:
            load = os.getloadavg()
            samples.append(self._available("system_load_1m", float(load[0]), "load"))
        except (AttributeError, OSError):
            samples.append(self._unavailable("system_load_1m", "load", "PLATFORM_UNAVAILABLE"))

        try:
            samples.append(self._available("active_child_processes", len(multiprocessing.active_children()), "processes"))
        except (OSError, RuntimeError):
            samples.append(self._unavailable("active_child_processes", "processes", "PLATFORM_UNAVAILABLE"))
        samples.append(self._available("active_threads", threading.active_count(), "threads"))

        with self._lock:
            slot_count = len(self._slots)
            pending = sum(slot.queue_depth() for slot in self._slots.values())
            running = sum(1 for slot in self._slots.values() if slot.pending())
            queue_depths = dict(self._queue_depths)
            external = tuple(self._external_metrics.values())
            operations = {key: tuple(value) for key, value in self._operations.items()}
            restarts = {key: tuple(value) for key, value in self._restarts.items()}
        samples.extend((
            self._available("health_probe_count", slot_count, "probes"),
            self._available("health_probe_pending_depth", pending, "probes"),
            self._available("health_probe_running", running, "probes"),
        ))
        external_by_name = {item.name: item for item in external}
        gpu_names = {"gpu_utilization_percent", "gpu_memory_bytes"}
        samples.append(
            external_by_name.get(
                "gpu_utilization_percent",
                self._unavailable("gpu_utilization_percent", "%", "GPU_SOURCE_NOT_CONFIGURED"),
            )
        )
        samples.append(
            external_by_name.get(
                "gpu_memory_bytes",
                self._unavailable("gpu_memory_bytes", "bytes", "GPU_SOURCE_NOT_CONFIGURED"),
            )
        )
        if queue_depths:
            for name, depth in sorted(queue_depths.items()):
                samples.append(self._available(f"queue_depth.{name}", depth, "items"))
        else:
            samples.append(self._unavailable("queue_depth.application", "items", "NO_QUEUE_SAMPLES"))
        if operations:
            for component, entries in sorted(operations.items()):
                recent = [item for item in entries if now - item[0] <= self._operation_window_seconds]
                if not recent:
                    continue
                error_rate = sum(1 for item in recent if item[2]) / len(recent) * 100.0
                latencies = sorted(item[1] for item in recent)
                p95_index = min(len(latencies) - 1, max(0, math.ceil(len(latencies) * 0.95) - 1))
                samples.append(self._available(f"operation_error_rate_percent.{component}", error_rate, "%"))
                samples.append(self._available(f"operation_latency_p95_ms.{component}", latencies[p95_index], "ms"))
                samples.append(self._available(f"operation_count.{component}", len(recent), "operations"))
        if restarts:
            for component, entries in sorted(restarts.items()):
                count = sum(1 for instant in entries if now - instant <= self._operation_window_seconds)
                samples.append(self._available(f"restart_count.{component}", count, "restarts"))
        for metric in external:
            if metric.name not in gpu_names:
                samples.append(metric)

        return tuple(samples[:_MAX_METRICS])

    def close(self) -> None:
        with self._lock:
            if self._closed:
                return
            self._closed = True
            slots = tuple(self._slots.values())
        for slot in slots:
            slot.close()

    def _unknown_observation(self, probe: HealthProbe, reason: str) -> ProbeObservation:
        safe_reason = reason if _REASON_RX.fullmatch(reason) else "PROBE_UNAVAILABLE"
        severity: Severity = "HIGH" if probe.critical else "MEDIUM"
        return ProbeObservation(
            probe.component_id, "UNKNOWN", safe_reason, probe.critical, 0.0, severity, 0.0
        )

    @staticmethod
    def _default_severity(status: HealthStatus, critical: bool) -> Severity:
        if status == "HEALTHY":
            return "INFO"
        if status == "UNHEALTHY":
            return "CRITICAL" if critical else "HIGH"
        return "HIGH" if critical else "MEDIUM"

    @staticmethod
    def _overall_status(observations: list[ProbeObservation]) -> HealthStatus:
        if not observations:
            return "UNKNOWN"
        if any(item.critical and item.status == "UNHEALTHY" for item in observations):
            return "UNHEALTHY"
        if any(item.status in {"UNHEALTHY", "DEGRADED"} for item in observations):
            return "DEGRADED"
        if any(item.status == "UNKNOWN" for item in observations):
            return "UNKNOWN"
        return "HEALTHY"

    def _update_fault_state(
        self, observation: ProbeObservation, correlation_id: str
    ) -> tuple[HealthEvent, ...]:
        now_mono = time.monotonic()
        now_text = _utc_now()
        with self._lock:
            active_for_component = [
                record for record in self._diagnostics.values()
                if record.component_id == observation.component_id and record.active
            ]
            if observation.status == "HEALTHY":
                emitted: list[HealthEvent] = []
                for record in active_for_component:
                    updated = replace(record, active=False, recovered_at=now_text, last_seen=now_text)
                    self._diagnostics[record.fault_id] = updated
                    event = self._make_event(updated, "FAULT_RECOVERED", correlation_id, now_text, "INFO", 1.0)
                    self._events.append(event)
                    self._log_event(event)
                    emitted.append(event)
                return tuple(emitted)

            fault_id = hashlib.sha256(
                f"{observation.component_id}\0{observation.reason_code}".encode("utf-8")
            ).hexdigest()[:24]
            previous = self._diagnostics.get(fault_id)
            if previous is None:
                record = DiagnosticRecord(
                    fault_id=fault_id,
                    component_id=observation.component_id,
                    reason_code=observation.reason_code,
                    status=observation.status,
                    severity=observation.severity,
                    confidence=observation.confidence,
                    first_seen=now_text,
                    last_seen=now_text,
                    occurrence_count=1,
                    suppressed_count=0,
                    active=True,
                    recovered_at=None,
                    last_emitted_monotonic=now_mono,
                )
                event_type: Literal["FAULT_DETECTED", "FAULT_REPEATED", "FAULT_REOPENED"] = "FAULT_DETECTED"
                should_emit = True
            else:
                was_active = previous.active
                emit_again = now_mono - previous.last_emitted_monotonic >= self._rate_limit_seconds
                record = replace(
                    previous,
                    status=observation.status,
                    severity=observation.severity,
                    confidence=observation.confidence,
                    last_seen=now_text,
                    occurrence_count=previous.occurrence_count + 1,
                    suppressed_count=previous.suppressed_count + (0 if emit_again else 1),
                    active=True,
                    recovered_at=None,
                    last_emitted_monotonic=now_mono if emit_again else previous.last_emitted_monotonic,
                )
                event_type = "FAULT_REPEATED" if was_active else "FAULT_REOPENED"
                should_emit = emit_again or not was_active
            self._diagnostics[fault_id] = record
            self._diagnostics.move_to_end(fault_id)
            while len(self._diagnostics) > self._max_history:
                self._diagnostics.popitem(last=False)
            if not should_emit:
                return ()
            event = self._make_event(
                record, event_type, correlation_id, now_text,
                observation.severity, observation.confidence,
            )
            self._events.append(event)
            self._log_event(event)
            return (event,)

    @staticmethod
    def _make_event(
        record: DiagnosticRecord,
        event_type: Literal["FAULT_DETECTED", "FAULT_REPEATED", "FAULT_REOPENED", "FAULT_RECOVERED"],
        correlation_id: str,
        occurred_at: str,
        severity: Severity,
        confidence: float,
    ) -> HealthEvent:
        return HealthEvent(
            uuid.uuid4().hex, event_type, record.fault_id, record.component_id,
            record.reason_code, severity, confidence, occurred_at,
            record.first_seen, record.last_seen, record.occurrence_count,
            record.suppressed_count, correlation_id,
        )

    @staticmethod
    def _log_event(event: HealthEvent) -> None:
        try:
            from ..runtime_logging import peek_runtime_log_writer

            writer = peek_runtime_log_writer()
            if writer is not None:
                writer.record_event(
                    "kse_health",
                    event.event_type.casefold(),
                    status=event.severity.casefold(),
                    trace_id=event.correlation_id,
                    details={
                        "event_id": event.event_id,
                        "fault_id": event.fault_id,
                        "component_id": event.component_id,
                        "reason_code": event.reason_code,
                        "occurrence_count": event.occurrence_count,
                        "suppressed_count": event.suppressed_count,
                        "first_seen": event.first_seen,
                        "last_seen": event.last_seen,
                    },
                )
        except Exception:
            # Telemetry must not affect health collection or application work.
            pass

    def _empty_run(self, correlation_id: str, reason_code: str) -> HealthRun:
        snapshot: HealthSnapshot = {
            "schema_version": "1.0",
            "snapshot_id": uuid.uuid4().hex,
            "captured_at": _utc_now(),
            "overall": "UNKNOWN",
            "components": [{
                "component_id": "self_health",
                "status": "UNKNOWN",
                "reason_code": _safe_reason(reason_code),
            }],
            "correlation_id": correlation_id,
        }
        if self.source_revision:
            snapshot["source_revision"] = self.source_revision
        return HealthRun(
            snapshot, (), self.collect_metrics(), (), False, stale=False
        )

    @staticmethod
    def _correlation_id(value: str | None) -> str:
        candidate = str(value or "").strip()
        if candidate and _COMPONENT_ID_RX.fullmatch(candidate):
            return candidate
        return uuid.uuid4().hex

    @staticmethod
    def _available(name: str, value: float | int, unit: str) -> MetricSample:
        if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(float(value)):
            return MetricSample(name, "UNAVAILABLE", None, unit, "INVALID_METRIC_VALUE")
        return MetricSample(name, "AVAILABLE", round(value, 4) if isinstance(value, float) else value, unit)

    @staticmethod
    def _unavailable(name: str, unit: str, reason: str) -> MetricSample:
        return MetricSample(name, "UNAVAILABLE", None, unit, reason)

    def _memory_metrics(self) -> list[MetricSample]:
        if sys.platform == "win32":
            try:
                import ctypes
                from ctypes import wintypes

                class ProcessMemoryCountersEx(ctypes.Structure):
                    _fields_ = [
                        ("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD),
                        ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
                        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                        ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t),
                        ("PrivateUsage", ctypes.c_size_t),
                    ]

                kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
                psapi = ctypes.WinDLL("psapi", use_last_error=True)
                kernel32.GetCurrentProcess.restype = wintypes.HANDLE
                get_memory = psapi.GetProcessMemoryInfo
                get_memory.argtypes = (wintypes.HANDLE, ctypes.POINTER(ProcessMemoryCountersEx), wintypes.DWORD)
                get_memory.restype = wintypes.BOOL
                counters = ProcessMemoryCountersEx()
                counters.cb = ctypes.sizeof(counters)
                if get_memory(kernel32.GetCurrentProcess(), ctypes.byref(counters), counters.cb):
                    process = [
                        self._available("process_memory_bytes", int(counters.WorkingSetSize), "bytes"),
                        self._available("process_private_bytes", int(counters.PrivateUsage), "bytes"),
                    ]
                else:
                    process = [self._unavailable("process_memory_bytes", "bytes", "OS_QUERY_FAILED")]
            except Exception:
                process = [self._unavailable("process_memory_bytes", "bytes", "PLATFORM_UNAVAILABLE")]
            try:
                import ctypes
                from ctypes import wintypes

                class MemoryStatusEx(ctypes.Structure):
                    _fields_ = [
                        ("dwLength", wintypes.DWORD), ("dwMemoryLoad", wintypes.DWORD),
                        ("ullTotalPhys", ctypes.c_ulonglong), ("ullAvailPhys", ctypes.c_ulonglong),
                        ("ullTotalPageFile", ctypes.c_ulonglong), ("ullAvailPageFile", ctypes.c_ulonglong),
                        ("ullTotalVirtual", ctypes.c_ulonglong), ("ullAvailVirtual", ctypes.c_ulonglong),
                        ("ullAvailExtendedVirtual", ctypes.c_ulonglong),
                    ]

                status = MemoryStatusEx()
                status.dwLength = ctypes.sizeof(status)
                kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
                if kernel32.GlobalMemoryStatusEx(ctypes.byref(status)):
                    system = [
                        self._available("system_memory_total_bytes", int(status.ullTotalPhys), "bytes"),
                        self._available("system_memory_available_bytes", int(status.ullAvailPhys), "bytes"),
                    ]
                else:
                    system = [self._unavailable("system_memory_total_bytes", "bytes", "OS_QUERY_FAILED")]
            except Exception:
                system = [self._unavailable("system_memory_total_bytes", "bytes", "PLATFORM_UNAVAILABLE")]
            return process + system

        process: list[MetricSample]
        try:
            import resource

            peak_rss = float(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss)
            multiplier = 1 if sys.platform == "darwin" else 1024
            process = [self._available("process_peak_memory_bytes", int(peak_rss * multiplier), "bytes")]
        except (ImportError, OSError, ValueError, AttributeError):
            process = [self._unavailable("process_peak_memory_bytes", "bytes", "PLATFORM_UNAVAILABLE")]
        try:
            page_size = int(os.sysconf("SC_PAGE_SIZE"))
            total_pages = int(os.sysconf("SC_PHYS_PAGES"))
            available_pages = int(os.sysconf("SC_AVPHYS_PAGES"))
            if min(page_size, total_pages, available_pages) <= 0:
                raise ValueError("invalid system memory counters")
            system = [
                self._available("system_memory_total_bytes", page_size * total_pages, "bytes"),
                self._available("system_memory_available_bytes", page_size * available_pages, "bytes"),
            ]
        except (OSError, ValueError, AttributeError):
            system = [self._unavailable("system_memory_total_bytes", "bytes", "PLATFORM_UNAVAILABLE")]
        return process + system

    def _prune_operations(self, samples: deque, now: float) -> None:
        cutoff = now - self._operation_window_seconds
        while samples and samples[0][0] < cutoff:
            samples.popleft()


_PROCESS_STARTED_AT = time.monotonic()


def python_runtime_probe() -> ProbeResult:
    """Check the minimum interpreter contract without importing application modules."""
    if sys.version_info >= (3, 11):
        return ProbeResult("HEALTHY", "PYTHON_RUNTIME_SUPPORTED")
    return ProbeResult("UNHEALTHY", "PYTHON_RUNTIME_TOO_OLD", severity="CRITICAL")


def module_manager_probe(module_manager, required_modules=()) -> ProbeResult:
    """Adapt ModuleManager's read-only lifecycle snapshot to a health probe."""
    try:
        states = module_manager.snapshot()
        required = tuple(str(item) for item in required_modules)
        missing = [item for item in required if item not in states]
        failed = [
            item for item in required
            if item in states and str(getattr(states[item], "value", states[item])).casefold() != "started"
        ]
        if missing:
            return ProbeResult("UNKNOWN", "REQUIRED_MODULE_STATE_MISSING", confidence=0.0)
        if failed:
            return ProbeResult("UNHEALTHY", "REQUIRED_MODULE_NOT_STARTED", severity="CRITICAL")
        return ProbeResult("HEALTHY", "REQUIRED_MODULES_STARTED")
    except Exception as exc:
        error_name = re.sub(r"[^A-Za-z0-9]", "_", type(exc).__name__).upper()[:40]
        return ProbeResult("UNKNOWN", f"MODULE_MANAGER_PROBE_{error_name or 'ERROR'}", confidence=0.0)


def storage_directory_probe(storage_root) -> ProbeResult:
    """Read-only storage availability check; never writes a marker or opens private content."""
    try:
        from pathlib import Path

        root = Path(storage_root)
        if not root.is_dir():
            return ProbeResult("UNHEALTHY", "STORAGE_DIRECTORY_MISSING", severity="CRITICAL")
        if not os.access(root, os.R_OK | os.X_OK):
            return ProbeResult("DEGRADED", "STORAGE_DIRECTORY_NOT_READABLE")
        return ProbeResult("HEALTHY", "STORAGE_DIRECTORY_AVAILABLE")
    except Exception as exc:
        error_name = re.sub(r"[^A-Za-z0-9]", "_", type(exc).__name__).upper()[:40]
        return ProbeResult("UNKNOWN", f"STORAGE_PROBE_{error_name or 'ERROR'}", confidence=0.0)


def build_kira_health_probes(
    *,
    module_manager,
    data_directory,
    ui_bridge_runtime,
    voice_service,
    sessions_provider: Callable[[], object],
) -> dict[str, Callable[[], ProbeResult]]:
    """Build read-only probes from Kira's already-composed runtime owners.

    This function never resolves lazy services, starts workers, opens devices,
    imports a native extension, or sends a provider request. Unobserved provider
    health remains UNKNOWN until a real router request has supplied evidence.
    """
    if not callable(sessions_provider):
        raise TypeError("sessions_provider must be callable")

    core_modules = (
        "memory", "mood", "characters", "chat_history", "provider",
        "chat_application", "session_application", "initiative_application",
        "voice_application",
    )

    def startup_probe() -> ProbeResult:
        # The service is created only after the UI and bridge composition passed.
        return ProbeResult("HEALTHY", "BOOTSTRAP_COMPOSITION_COMPLETE")

    def python_extensions_probe() -> ProbeResult:
        missing = []
        for module_name in ("PySide6", "numpy"):
            try:
                loaded = module_name in sys.modules and sys.modules[module_name] is not None
                if not loaded and importlib.util.find_spec(module_name) is None:
                    missing.append(module_name)
            except (ImportError, ModuleNotFoundError, ValueError, OSError):
                missing.append(module_name)
        if missing:
            return ProbeResult("UNHEALTHY", "PYTHON_CORE_EXTENSION_MISSING", severity="CRITICAL")
        return ProbeResult("HEALTHY", "PYTHON_CORE_EXTENSIONS_AVAILABLE")

    def rust_extensions_probe() -> ProbeResult:
        missing = []
        for module_name in ("kira_emotional_engine", "kira_memory_engine"):
            try:
                loaded = module_name in sys.modules and sys.modules[module_name] is not None
                if not loaded and importlib.util.find_spec(module_name) is None:
                    missing.append(module_name)
            except (ImportError, ModuleNotFoundError, ValueError, OSError):
                missing.append(module_name)
        if not missing:
            return ProbeResult("HEALTHY", "RUST_EXTENSIONS_AVAILABLE")
        if len(missing) == 2:
            return ProbeResult("UNHEALTHY", "RUST_EXTENSIONS_MISSING", severity="HIGH")
        return ProbeResult("DEGRADED", "RUST_EXTENSION_PARTIALLY_AVAILABLE", severity="MEDIUM")

    def provider_probe() -> ProbeResult:
        try:
            sessions = sessions_provider()
            if isinstance(sessions, Mapping):
                sessions = tuple(sessions.values())
            else:
                sessions = tuple(sessions or ())
            seen_runtime_states: set[int] = set()
            observed: list[str] = []
            for session in sessions:
                router = getattr(session, "client", None)
                runtime_state = getattr(router, "runtime_state", None)
                snapshot = getattr(runtime_state, "health_snapshot", None)
                if not callable(snapshot) or id(runtime_state) in seen_runtime_states:
                    continue
                seen_runtime_states.add(id(runtime_state))
                for item in snapshot():
                    if not isinstance(item, Mapping):
                        continue
                    status = str(item.get("health") or "unknown").strip().casefold()
                    if status in {"healthy", "degraded", "down", "unknown"}:
                        observed.append(status)
            if not observed or all(item == "unknown" for item in observed):
                return ProbeResult("UNKNOWN", "PROVIDER_RUNTIME_NOT_OBSERVED", confidence=0.0)
            if all(item == "healthy" for item in observed):
                return ProbeResult("HEALTHY", "OBSERVED_PROVIDER_ROUTES_HEALTHY")
            if all(item == "down" for item in observed):
                return ProbeResult("UNHEALTHY", "OBSERVED_PROVIDER_ROUTES_DOWN", severity="HIGH")
            if any(item in {"down", "degraded"} for item in observed) or "unknown" in observed:
                return ProbeResult("DEGRADED", "OBSERVED_PROVIDER_ROUTES_PARTIALLY_AVAILABLE")
            return ProbeResult("UNKNOWN", "PROVIDER_RUNTIME_NOT_OBSERVED", confidence=0.0)
        except Exception as exc:
            error_name = re.sub(r"[^A-Za-z0-9]", "_", type(exc).__name__).upper()[:40]
            return ProbeResult("UNKNOWN", f"PROVIDER_PROBE_{error_name or 'ERROR'}", confidence=0.0)

    def voice_probe() -> ProbeResult:
        if voice_service is None:
            return ProbeResult("UNKNOWN", "VOICE_SERVICE_NOT_COMPOSED", confidence=0.0)
        if bool(getattr(voice_service, "_disposed", False)):
            return ProbeResult("UNHEALTHY", "VOICE_SERVICE_DISPOSED", severity="HIGH")
        if getattr(voice_service, "speaker", None) is None or not callable(
            getattr(voice_service, "listener_factory", None)
        ):
            return ProbeResult("DEGRADED", "VOICE_SERVICE_PORTS_INCOMPLETE")
        return ProbeResult("HEALTHY", "VOICE_SERVICE_COMPOSED")

    def ui_bridge_probe() -> ProbeResult:
        if ui_bridge_runtime is None:
            return ProbeResult("UNKNOWN", "UI_BRIDGE_NOT_COMPOSED", confidence=0.0)
        if bool(getattr(ui_bridge_runtime, "_closed", True)):
            return ProbeResult("UNHEALTHY", "UI_BRIDGE_CLOSED", severity="HIGH")
        if getattr(ui_bridge_runtime, "dispatcher", None) is None or getattr(
            ui_bridge_runtime, "events", None
        ) is None:
            return ProbeResult("DEGRADED", "UI_BRIDGE_CORE_UNAVAILABLE")
        return ProbeResult("HEALTHY", "UI_BRIDGE_COMPOSED")

    def background_workers_probe() -> ProbeResult:
        alive = any(
            thread.name == "KiraRuntimeLogWriter" and thread.is_alive()
            for thread in threading.enumerate()
        )
        if alive:
            return ProbeResult("HEALTHY", "RUNTIME_LOG_WORKER_ALIVE")
        return ProbeResult("UNKNOWN", "BACKGROUND_WORKER_NOT_OBSERVED", confidence=0.0)

    return {
        "startup": startup_probe,
        "core_services": lambda: module_manager_probe(module_manager, core_modules),
        "python_runtime": python_runtime_probe,
        "python_extensions": python_extensions_probe,
        "rust_extensions": rust_extensions_probe,
        "model_providers": provider_probe,
        "storage": lambda: storage_directory_probe(data_directory),
        "voice_bridge": voice_probe,
        "ui_bridge": ui_bridge_probe,
        "background_workers": background_workers_probe,
    }


def register_standard_probe_suite(
    service: SelfHealthService,
    probes: Mapping[str, Callable[[], ProbeResult]],
    *,
    timeout_seconds: float = 1.0,
) -> None:
    """Register every required Kira health domain; missing adapters remain UNKNOWN."""
    known = {component for component, _critical in STANDARD_PROBE_COMPONENTS}
    unknown = set(probes) - known
    if unknown:
        raise ValueError("Unknown standard health probe(s): " + ", ".join(sorted(unknown)))
    for component, critical in STANDARD_PROBE_COMPONENTS:
        callback = probes.get(component)
        if callback is None:
            callback = lambda: ProbeResult("UNKNOWN", "PROBE_NOT_CONFIGURED", confidence=0.0)
        service.register_probe(
            component,
            callback,
            timeout_seconds=timeout_seconds,
            critical=critical,
        )


__all__ = [
    "DiagnosticRecord",
    "HealthEvent",
    "HealthProbe",
    "HealthProbeRegistry",
    "HealthRun",
    "MetricSample",
    "ProbeObservation",
    "ProbeResult",
    "SelfHealthService",
    "build_kira_health_probes",
    "module_manager_probe",
    "python_runtime_probe",
    "register_standard_probe_suite",
    "storage_directory_probe",
]
