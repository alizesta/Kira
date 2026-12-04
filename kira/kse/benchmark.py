"""KSE-09.1 baseline metrics: specification, report format and evidence store.

Never invents a number: a metric without enough valid samples is UNAVAILABLE.
Owner hardware and agent/container measurements are never mixed.
"""
from __future__ import annotations

import hashlib
import json
import math
import os
import platform
import re
import statistics
import time
from dataclasses import asdict, dataclass
from pathlib import Path
from types import MappingProxyType
from typing import Callable, Literal, Mapping, Sequence

Origin = Literal["OWNER_HARDWARE", "AGENT_CONTAINER"]
Temperature = Literal["COLD", "WARM"]

_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
_MAX_SAMPLES = 1000


@dataclass(frozen=True)
class MetricSpec:
    metric_id: str
    unit: str
    min_samples: int


METRICS: Mapping[str, MetricSpec] = MappingProxyType({
    spec.metric_id: spec for spec in (
        MetricSpec("startup_time", "ms", 5),
        MetricSpec("idle_cpu", "percent", 30),
        MetricSpec("idle_ram", "MiB", 30),
        MetricSpec("task_latency", "ms", 10),
        MetricSpec("retrieval_latency", "ms", 10),
        MetricSpec("model_routing_latency", "ms", 10),
        MetricSpec("ui_response_latency", "ms", 10),
    )
})


@dataclass(frozen=True)
class MetricResult:
    metric_id: str
    unit: str
    temperature: Temperature
    status: Literal["MEASURED", "UNAVAILABLE"]
    sample_count: int
    median: float | None = None
    p95: float | None = None
    minimum: float | None = None
    maximum: float | None = None
    reason: str | None = None
    p99: float | None = None


def environment(origin: Origin) -> dict[str, object]:
    """Non-identifying facts only: no host name, user name or paths."""
    if origin not in ("OWNER_HARDWARE", "AGENT_CONTAINER"):
        raise ValueError("Unsupported measurement origin.")
    return {
        "origin": origin,
        "os": platform.system(),
        "os_release": platform.release(),
        "machine": platform.machine(),
        "python": platform.python_version(),
        "logical_cpus": os.cpu_count(),
    }


def summarize(metric_id: str, temperature: Temperature, samples: Sequence[float]) -> MetricResult:
    spec = METRICS[metric_id]
    if temperature not in ("COLD", "WARM"):
        raise ValueError("Unsupported temperature.")
    if len(samples) > _MAX_SAMPLES:
        raise ValueError("Too many samples.")
    def unavailable(reason: str) -> MetricResult:
        return MetricResult(metric_id, spec.unit, temperature, "UNAVAILABLE", len(samples), reason=reason)
    if any(isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v) or v < 0 for v in samples):
        return unavailable("INVALID_SAMPLE")
    if len(samples) < spec.min_samples:
        return unavailable("INSUFFICIENT_SAMPLES")
    ordered = sorted(float(v) for v in samples)
    p95 = ordered[math.ceil(0.95 * len(ordered)) - 1]
    p99 = ordered[math.ceil(0.99 * len(ordered)) - 1]
    return MetricResult(
        metric_id, spec.unit, temperature, "MEASURED", len(ordered),
        statistics.median(ordered), p95, ordered[0], ordered[-1], p99=p99,
    )


def time_operation(operation: Callable[[], object], repeats: int) -> list[float]:
    """Time a caller-supplied warm operation; exceptions propagate."""
    if not 1 <= repeats <= _MAX_SAMPLES:
        raise ValueError("repeats is outside the supported bound.")
    samples = []
    for _ in range(repeats):
        started = time.perf_counter()
        operation()
        samples.append((time.perf_counter() - started) * 1000.0)
    return samples


def build_report(revision: str, origin: Origin, results: Sequence[MetricResult]) -> dict[str, object]:
    if not _ID_RE.fullmatch(revision):
        raise ValueError("revision must be a bounded identifier.")
    keys = [(r.metric_id, r.temperature) for r in results]
    if len(set(keys)) != len(keys):
        raise ValueError("Duplicate metric result.")
    seen = {r.metric_id for r in results}
    full = list(results) + [
        MetricResult(s.metric_id, s.unit, "WARM", "UNAVAILABLE", 0, reason="NOT_MEASURED")
        for s in METRICS.values() if s.metric_id not in seen
    ]
    return {
        "schema_version": "1.0",
        "revision": revision,
        "environment": environment(origin),
        "results": [asdict(r) for r in full],
    }


def store_report(report: Mapping[str, object], directory: Path) -> Path:
    """Content-addressed and write-once."""
    data = json.dumps(report, sort_keys=True, indent=2, allow_nan=False).encode("utf-8")
    directory.mkdir(parents=True, exist_ok=True)
    target = directory / f"baseline-{hashlib.sha256(data).hexdigest()}.json"
    try:
        with target.open("xb") as handle:
            handle.write(data)
    except FileExistsError:
        if target.read_bytes() != data:
            raise ValueError("Existing evidence file does not match its hash.") from None
    return target


__all__ = [
    "METRICS", "MetricResult", "MetricSpec", "build_report", "environment",
    "store_report", "summarize", "time_operation",
]
