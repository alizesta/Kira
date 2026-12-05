"""Best-effort process crash diagnostics for Python, threads and native Rust/PyO3."""

from __future__ import annotations

import faulthandler
import sys
import threading
import traceback
from pathlib import Path
from typing import TextIO


_LOCK = threading.RLock()
_HANDLE: TextIO | None = None
_INSTALLED = False


def _write_exception(
    handle: TextIO,
    source: str,
    exc_type,
    exc_value,
    exc_traceback,
    *,
    thread_name: str = "",
) -> None:
    """Append a Python exception without allowing diagnostics to mask the original failure."""
    try:
        rendered = "".join(traceback.format_exception(exc_type, exc_value, exc_traceback))
        with _LOCK:
            handle.write(f"\n--- {source} ---\n")
            if thread_name:
                handle.write(f"thread: {thread_name}\n")
            handle.write(rendered)
            if not rendered.endswith("\n"):
                handle.write("\n")
            handle.flush()
    except Exception:
        return


def install_crash_diagnostics(data_dir: str | Path) -> Path:
    """Install process-wide hooks and keep the faulthandler descriptor alive.

    Windows intentionally captures only the current thread in the native fault
    handler. Windows can deliver handled first-chance COM exceptions to that
    handler; enumerating every Python thread while native threads are starting
    or tearing down can make the diagnostic path itself unsafe. The explicit
    Python thread exception hook below continues to record uncaught worker
    exceptions independently.
    """
    global _HANDLE, _INSTALLED
    target = Path(data_dir) / "logs" / "crash_native.log"
    with _LOCK:
        if _INSTALLED and _HANDLE is not None:
            return target
        target.parent.mkdir(parents=True, exist_ok=True)
        handle = target.open("a", encoding="utf-8", buffering=1)
        try:
            faulthandler.enable(file=handle, all_threads=sys.platform != "win32")
        except Exception:
            handle.close()
            raise

        original_sys_hook = sys.excepthook
        original_thread_hook = threading.excepthook

        def system_hook(exc_type, exc_value, exc_traceback):
            _write_exception(handle, "sys.excepthook", exc_type, exc_value, exc_traceback)
            try:
                original_sys_hook(exc_type, exc_value, exc_traceback)
            except Exception:
                return

        def thread_hook(args):
            _write_exception(
                handle,
                "threading.excepthook",
                args.exc_type,
                args.exc_value,
                args.exc_traceback,
                thread_name=getattr(args.thread, "name", "") or "",
            )
            try:
                original_thread_hook(args)
            except Exception:
                return

        sys.excepthook = system_hook
        threading.excepthook = thread_hook
        _HANDLE = handle
        _INSTALLED = True
    return target
