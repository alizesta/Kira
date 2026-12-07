"""Bounded, redacted record of what Kira did, for the activity view (HNS-177)."""
from __future__ import annotations

import threading
import time
from collections import deque

LIMIT = 200


class ActivityLog:
    def __init__(self, limit: int = LIMIT):
        self._items: deque = deque(maxlen=limit)
        self._lock = threading.Lock()

    def record(self, kind: str, name: str, status: str, run_id: str = "") -> None:
        with self._lock:
            self._items.append({"t": time.time(), "kind": kind, "name": str(name)[:80], "status": str(status)[:40], "run_id": run_id})

    def recent(self, count: int = 50) -> list[dict]:
        with self._lock:
            return list(self._items)[-max(1, count):]
