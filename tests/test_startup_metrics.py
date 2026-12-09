"""Tests for privacy-safe local desktop startup diagnostics."""
from __future__ import annotations

import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

ROOT = Path(__file__).resolve().parents[1]

from kira.ui.bootstrap import _write_startup_metrics
from kira.runtime_logging import get_runtime_log_writer


class StartupMetricsTests(unittest.TestCase):
    def test_metrics_append_one_json_record_per_launch(self):
        phases = {
            "qt_ready_and_splash_visible": {
                "elapsed_ms": 120.0,
                "since_previous_ms": 120.0,
            },
            "window_shown": {
                "elapsed_ms": 980.0,
                "since_previous_ms": 860.0,
            },
        }
        memory_samples = {
            "window_shown": {
                "working_set_mb": 184.25,
                "peak_working_set_mb": 190.5,
                "private_bytes_mb": 151.0,
            }
        }
        with TemporaryDirectory() as temporary:
            _write_startup_metrics(Path(temporary), phases, memory_samples)
            _write_startup_metrics(Path(temporary), phases, memory_samples)
            # RuntimeLogWriter persists through its worker queue; drain it before
            # the temporary directory is removed or the sidecar is read.
            writer = get_runtime_log_writer(Path(temporary) / "logs")
            self.assertTrue(writer.flush(timeout=1.0))
            log_path = Path(temporary) / "logs" / "startup-performance.jsonl"
            lines = log_path.read_text(encoding="utf-8").splitlines()

        self.assertEqual(len(lines), 2)
        record = json.loads(lines[0])
        self.assertEqual(record["phases"], phases)
        self.assertEqual(record["total_ms"], 980.0)
        self.assertEqual(record["schema_version"], 2)
        self.assertEqual(record["memory_samples"], memory_samples)
        self.assertIn("recorded_at", record)

    def test_unwritable_diagnostics_do_not_escape(self):
        with TemporaryDirectory() as temporary:
            file_path = Path(temporary) / "not-a-directory"
            file_path.write_text("occupied", encoding="utf-8")
            _write_startup_metrics(file_path, {})



def test_first_startup_progress_is_written_before_qt_imports():
    bootstrap = (ROOT / "kira" / "ui" / "bootstrap.py").read_text(encoding="utf-8")
    run_start = bootstrap.index("def run_application(")
    early_phase = bootstrap.index('report_startup_phase("python_bootstrap_starting")', run_start)
    qt_import = bootstrap.index("from PySide6.QtCore import QTimer, Qt", run_start)
    assert early_phase > run_start
    assert qt_import > early_phase


if __name__ == "__main__":
    unittest.main()
