"""Idempotency ledger, single-writer lease and artifact refs (HNS-099); run metrics (HNS-160)."""
from __future__ import annotations

import hashlib
import json
import threading
import time


class IdempotencyLedger:
    def __init__(self):
        self._done: dict[str, str] = {}
        self._lock = threading.Lock()

    @staticmethod
    def key(run_id: str, action: str, args: dict) -> str:
        return hashlib.sha256(json.dumps([run_id, action, args], sort_keys=True, default=str).encode()).hexdigest()

    def run_once(self, key: str, fn):
        """Performs fn at most once per key; a repeat returns the recorded result without side effects."""
        with self._lock:
            if key in self._done:
                return self._done[key], True
        value = fn()
        with self._lock:
            self._done.setdefault(key, value)
            return self._done[key], False


class WriterLease:
    def __init__(self, ttl: float = 60.0, clock=time.monotonic):
        self.ttl, self._clock, self._owner, self._until = ttl, clock, None, 0.0

    def acquire(self, owner: str) -> bool:
        if self._owner not in (None, owner) and self._clock() < self._until:
            return False
        self._owner, self._until = owner, self._clock() + self.ttl
        return True

    def release(self, owner: str):
        if self._owner == owner:
            self._owner = None


def artifact_ref(data: bytes) -> str:
    """Large outputs are referenced by hash, not copied into state."""
    return "sha256:" + hashlib.sha256(data).hexdigest()


class RunMetrics:
    def __init__(self):
        self.counts: dict[str, int] = {}

    def record(self, status: str):
        self.counts[status] = self.counts.get(status, 0) + 1

    def failure_rate(self) -> float:
        total = sum(self.counts.values())
        bad = sum(v for k, v in self.counts.items() if k in ("FAILED", "SAFE_STOP"))
        return bad / total if total else 0.0
