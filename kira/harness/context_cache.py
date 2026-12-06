"""Context cache scoped by character/session/run with TTL and size (HNS-051)."""
from __future__ import annotations

import time
from collections import OrderedDict


class ScopedCache:
    def __init__(self, ttl: float = 300.0, max_items: int = 64, clock=time.monotonic):
        self.ttl, self.max_items, self._clock = ttl, max_items, clock
        self._d: OrderedDict = OrderedDict()

    @staticmethod
    def _key(character, session, run, name):
        if not character or not name:
            raise ValueError("character و name لازم است.")
        return (character, session or "", run or "", name)

    def put(self, character, session, run, name, value):
        self._d[self._key(character, session, run, name)] = (self._clock() + self.ttl, value)
        self._d.move_to_end(self._key(character, session, run, name))
        while len(self._d) > self.max_items:
            self._d.popitem(last=False)

    def get(self, character, session, run, name, default=None):
        k = self._key(character, session, run, name)
        item = self._d.get(k)
        if item is None or item[0] < self._clock():
            self._d.pop(k, None)
            return default
        return item[1]

    def clear_run(self, run) -> int:
        keys = [k for k in self._d if k[2] == run]
        for k in keys:
            del self._d[k]
        return len(keys)

    def clear_session(self, character, session) -> int:
        keys = [k for k in self._d if k[0] == character and k[1] == session]
        for k in keys:
            del self._d[k]
        return len(keys)
