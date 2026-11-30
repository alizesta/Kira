"""Process-wide gate that lets a backup restore pause every persistence writer.

Qt-free and dependency-free so that any low-level store can import it without cycles.

Writers (persona memory, emotional state, Rust snapshot sidecars) wrap the part that touches the disk in
``with autosave_write():``. A restore takes the gate exclusively with ``autosave_gate().exclusive()``:

* new writers wait until the restore is finished (they never write while files are being replaced);
* the restore waits until writers that are already inside a write slot have finished;
* the thread that runs the restore may still write (its own reload/seed steps are not blocked);
* a writer that is already inside a slot may enter another one (no self-deadlock when saves nest).

The gate only orders disk writes. Read-modify-write cycles are protected by the stores' own locks, which
``kira.backup_manager`` acquires before it takes the gate (see its participants).
"""
from __future__ import annotations

import threading
import time
from contextlib import contextmanager


class RestoreBusyError(RuntimeError):
    """A restore could not start in time (writers or locks did not release) or another restore is running."""


class AutoSaveGate:
    def __init__(self) -> None:
        self._cond = threading.Condition()
        self._writers = 0
        self._restoring = False
        self._restoring_thread: int | None = None
        self._generation = 0
        self._local = threading.local()

    # ---- state ------------------------------------------------------------------------------------------
    @property
    def generation(self) -> int:
        """Counts finished restores; a value that changed means in-memory state may have been replaced."""
        with self._cond:
            return self._generation

    def is_paused(self) -> bool:
        with self._cond:
            return self._restoring

    # ---- writers ----------------------------------------------------------------------------------------
    @contextmanager
    def write(self):
        depth = getattr(self._local, "depth", 0)
        me = threading.get_ident()
        counted = False
        if depth == 0:
            with self._cond:
                if not (self._restoring and self._restoring_thread == me):
                    while self._restoring:
                        self._cond.wait()
                    self._writers += 1
                    counted = True
        self._local.depth = depth + 1
        try:
            yield
        finally:
            self._local.depth = depth
            if counted:
                with self._cond:
                    self._writers -= 1
                    self._cond.notify_all()

    # ---- restore ----------------------------------------------------------------------------------------
    @contextmanager
    def exclusive(self, timeout: float = 30.0):
        me = threading.get_ident()
        deadline = time.monotonic() + max(0.0, float(timeout))
        with self._cond:
            if self._restoring:
                raise RestoreBusyError("another restore is already running")
            self._restoring = True                       # from now on new writers wait
            self._restoring_thread = me
            while self._writers > 0:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not self._cond.wait(remaining):
                    if self._writers > 0:
                        self._restoring = False
                        self._restoring_thread = None
                        self._cond.notify_all()
                        raise RestoreBusyError("auto-save writers did not finish in time")
        try:
            yield
        finally:
            with self._cond:
                self._restoring = False
                self._restoring_thread = None
                self._generation += 1
                self._cond.notify_all()


_GATE = AutoSaveGate()


def autosave_gate() -> AutoSaveGate:
    return _GATE


def autosave_write():
    """Context manager used by every persistence writer around its disk write."""
    return _GATE.write()
