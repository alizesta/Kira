"""Bounded silent retry helpers for transient inference and synthesis failures."""
from __future__ import annotations
import time
from typing import Callable, TypeVar
T = TypeVar("T")
MAX_RETRIES = 2
BASE_DELAY_SECONDS = 0.25

def is_transient(exc: BaseException) -> bool:
    status = getattr(exc, "status_code", None)
    retryable = getattr(exc, "retryable", None)
    if retryable is False: return False
    if status is not None: return status >= 500 or status in (408, 425, 429)
    kind = str(getattr(exc, "kind", "") or "").lower()
    if kind in {"auth", "model", "request", "missing"}: return False
    return isinstance(exc, (TimeoutError, ConnectionError)) or retryable is True or kind in {"timeout", "network", "server", "rate"}

def run_with_retry(operation: Callable[[], T], *, retries: int = MAX_RETRIES, cancel_event=None, sleep: Callable[[float], None] = time.sleep) -> T:
    """Retry at most twice, with short exponential delays; cancellation interrupts delay."""
    attempts = max(0, min(MAX_RETRIES, int(retries)))
    for attempt in range(attempts + 1):
        if cancel_event is not None and cancel_event.is_set(): raise RuntimeError("operation cancelled")
        try: return operation()
        except Exception as exc:
            if attempt >= attempts or not is_transient(exc): raise
            delay = BASE_DELAY_SECONDS * (2 ** attempt)
            if cancel_event is not None:
                deadline = time.monotonic() + delay
                while time.monotonic() < deadline:
                    if cancel_event.is_set(): raise RuntimeError("operation cancelled") from exc
                    sleep(min(0.05, deadline-time.monotonic()))
            else: sleep(delay)
    raise AssertionError("unreachable")
