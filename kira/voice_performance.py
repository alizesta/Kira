"""Bounded performance diagnostics for the legacy Python voice pipeline.

Samples are in nanoseconds and are retained in a fixed-size rolling window.
This module is observational only: failures in metrics collection must never
change speech output or block the audio callback.
"""
from __future__ import annotations

from collections import defaultdict, deque
from contextlib import contextmanager
from threading import RLock
from time import perf_counter_ns
from typing import Iterator

_CAPACITY = 512
_LOCK = RLock()
_SAMPLES: dict[str, deque[int]] = defaultdict(lambda: deque(maxlen=_CAPACITY))


def record(stage: str, duration_ns: int) -> None:
    name = str(stage or "").strip()
    if not name:
        return
    try:
        value = int(duration_ns)
    except (TypeError, ValueError, OverflowError):
        return
    if value < 0:
        return
    with _LOCK:
        _SAMPLES[name].append(value)


@contextmanager
def measure(stage: str) -> Iterator[None]:
    started = perf_counter_ns()
    try:
        yield
    finally:
        record(stage, perf_counter_ns() - started)


def snapshot() -> dict[str, dict[str, int | list[int]]]:
    with _LOCK:
        copied = {name: list(samples) for name, samples in _SAMPLES.items()}
    result: dict[str, dict[str, int | list[int]]] = {}
    for name, values in copied.items():
        ordered = sorted(values)
        if not ordered:
            continue

        def percentile(numerator: int) -> int:
            rank = (len(ordered) * numerator + 99) // 100
            return ordered[max(0, min(len(ordered) - 1, rank - 1))]

        result[name] = {
            "samples": len(ordered),
            "p50_ns": percentile(50),
            "p95_ns": percentile(95),
            "p99_ns": percentile(99),
            "max_ns": ordered[-1],
            "samples_ns": values,
        }
    return result


def reset() -> None:
    with _LOCK:
        _SAMPLES.clear()
