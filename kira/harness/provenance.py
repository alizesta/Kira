"""Source provenance for research/evidence bound to Run + invocation (HNS-130)."""
from __future__ import annotations

import time
from dataclasses import dataclass
from urllib.parse import urlparse

MAX_SOURCES = 50


@dataclass(frozen=True)
class Source:
    run_id: str
    invocation: int
    url: str
    character_id: str
    fetched_at: float

    def age(self, now: float | None = None) -> float:
        return (now if now is not None else time.time()) - self.fetched_at


class SourceLog:
    def __init__(self, run_id: str, character_id: str):
        self.run_id, self.character_id, self._items = run_id, character_id, []

    def add(self, invocation: int, url: str, now: float | None = None) -> Source | None:
        if urlparse(url).scheme not in ("http", "https") or len(self._items) >= MAX_SOURCES:
            return None
        s = Source(self.run_id, invocation, url, self.character_id, now if now is not None else time.time())
        self._items.append(s)
        return s

    def visible_to(self, character_id: str) -> list[Source]:
        return list(self._items) if character_id == self.character_id else []   # no cross-character leakage

    def drop_cancelled(self, invocation: int) -> int:
        n = len(self._items)
        self._items = [s for s in self._items if s.invocation != invocation]
        return n - len(self._items)
