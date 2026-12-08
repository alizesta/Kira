"""Harness lifecycle module (HNS-037): it owns shutdown draining only. Runtimes are built per turn by
`adapters_chat`; there is no second, global HarnessRuntime."""
from __future__ import annotations

import threading
import time


class HarnessRuntimeModule:
    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._agent = None

    def start(self) -> None:
        """Lifecycle hook; nothing to build up front."""

    def bind(self, agent) -> None:
        """Remember the tool agent whose RunStore must be drained at shutdown (never creates it)."""
        with self._lock:
            self._agent = agent

    def shutdown(self) -> None:
        """Stop active runs through the real store, only if the agent was ever created."""
        with self._lock:
            agent, self._agent = self._agent, None
        instance = getattr(agent, "_instance", agent)             # LazyToolAgent: do not force its creation at quit
        store = getattr(instance, "_harness_store", None)
        if store is not None:
            store.stop_all(int(time.time()))


_harness_runtime_module: HarnessRuntimeModule | None = None


def create_harness_runtime_module() -> HarnessRuntimeModule:
    global _harness_runtime_module
    if _harness_runtime_module is None:
        _harness_runtime_module = HarnessRuntimeModule()
    return _harness_runtime_module


def get_harness_runtime_module() -> HarnessRuntimeModule | None:
    return _harness_runtime_module
