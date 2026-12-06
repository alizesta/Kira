"""Harness runtime feature module (HNS-037)."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Any
import threading

from ..harness.contracts.identity import RunId
from ..harness.runtime import HarnessRuntime


@dataclass
class HarnessRuntimeModule:
    """Module that owns exactly one HarnessRuntime instance."""
    runtime: HarnessRuntime | None = None
    lock: threading.Lock = threading.Lock()

    def start(self) -> None:
        """Lifecycle hook: the runtime is created by attach() only when KIRA_HARNESS=1."""

    def attach(self, model_factory, registry, max_turns: int = 6, max_active_seconds: int = 600, store=None) -> None:
        """Create the single HarnessRuntime instance."""
        with self.lock:
            if self.runtime is not None:
                return
            # model_factory is a callable that creates the model
            model = model_factory()
            self.runtime = HarnessRuntime(
                model=model,
                registry=registry,
                max_turns=max_turns,
                max_active_seconds=max_active_seconds,
                store=store,
            )

    def get(self) -> HarnessRuntime | None:
        """Get the runtime instance."""
        with self.lock:
            return self.runtime

    def shutdown(self) -> None:
        """Drain runs before teardown (HNS-037)."""
        with self.lock:
            if self.runtime is None:
                return
            # The runtime itself doesn't have a global drain method,
            # but we can cancel any in-progress runs through the store
            if hasattr(self.runtime, 'store') and self.runtime.store is not None:
                import time
                self.runtime.store.stop_all(int(time.time()))
            self.runtime = None


# Global module instance
_harness_runtime_module: HarnessRuntimeModule | None = None


def create_harness_runtime_module() -> HarnessRuntimeModule:
    """Factory for the harness runtime module."""
    global _harness_runtime_module
    if _harness_runtime_module is None:
        _harness_runtime_module = HarnessRuntimeModule()
    return _harness_runtime_module


def get_harness_runtime_module() -> HarnessRuntimeModule | None:
    """Get the module instance if started."""
    return _harness_runtime_module
