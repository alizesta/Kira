"""Tests for crash logging and process-wide Python exception hooks."""

from __future__ import annotations

import sys
import tempfile
import threading
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from kira import crash_diagnostics


class CrashDiagnosticsTests(unittest.TestCase):
    def _captured_all_threads_option(self, platform: str) -> bool:
        original_sys_hook = sys.excepthook
        original_thread_hook = threading.excepthook
        original_handle = crash_diagnostics._HANDLE
        original_installed = crash_diagnostics._INSTALLED
        with tempfile.TemporaryDirectory() as directory:
            try:
                crash_diagnostics._HANDLE = None
                crash_diagnostics._INSTALLED = False
                with patch.object(crash_diagnostics.sys, "platform", platform):
                    with patch("kira.crash_diagnostics.faulthandler.enable") as enable:
                        crash_diagnostics.install_crash_diagnostics(directory)
                    enable.assert_called_once()
                    return bool(enable.call_args.kwargs["all_threads"])
            finally:
                sys.excepthook = original_sys_hook
                threading.excepthook = original_thread_hook
                handle = crash_diagnostics._HANDLE
                if handle is not None and handle is not original_handle:
                    handle.close()
                crash_diagnostics._HANDLE = original_handle
                crash_diagnostics._INSTALLED = original_installed

    def test_windows_faulthandler_only_walks_current_thread(self):
        self.assertFalse(self._captured_all_threads_option("win32"))

    def test_non_windows_faulthandler_keeps_all_thread_dumps(self):
        self.assertTrue(self._captured_all_threads_option("linux"))

    def test_sys_and_thread_exception_hooks_append_full_tracebacks(self):
        original_sys_hook = sys.excepthook
        original_thread_hook = threading.excepthook
        original_handle = crash_diagnostics._HANDLE
        original_installed = crash_diagnostics._INSTALLED
        with tempfile.TemporaryDirectory() as directory:
            try:
                crash_diagnostics._HANDLE = None
                crash_diagnostics._INSTALLED = False
                with patch("kira.crash_diagnostics.faulthandler.enable"):
                    path = crash_diagnostics.install_crash_diagnostics(directory)
                try:
                    try:
                        raise RuntimeError("main-thread failure")
                    except RuntimeError as exc:
                        sys.excepthook(type(exc), exc, exc.__traceback__)

                    try:
                        raise ValueError("worker-thread failure")
                    except ValueError as exc:
                        args = SimpleNamespace(
                            exc_type=type(exc),
                            exc_value=exc,
                            exc_traceback=exc.__traceback__,
                            thread=SimpleNamespace(name="test-worker"),
                        )
                        threading.excepthook(args)

                    log = path.read_text(encoding="utf-8")
                    self.assertIn("sys.excepthook", log)
                    self.assertIn("main-thread failure", log)
                    self.assertIn("threading.excepthook", log)
                    self.assertIn("worker-thread failure", log)
                    self.assertIn("test-worker", log)
                finally:
                    sys.excepthook = original_sys_hook
                    threading.excepthook = original_thread_hook
            finally:
                sys.excepthook = original_sys_hook
                threading.excepthook = original_thread_hook
                handle = crash_diagnostics._HANDLE
                if handle is not None and handle is not original_handle:
                    handle.close()
                crash_diagnostics._HANDLE = original_handle
                crash_diagnostics._INSTALLED = original_installed


if __name__ == "__main__":
    unittest.main()
