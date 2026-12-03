"""Regression tests for the in-app and weekly runtime log capture."""
from __future__ import annotations

import os
import sys
import tempfile
import unittest
from datetime import datetime
from pathlib import Path

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtWidgets import QApplication, QPlainTextEdit

from kira.ui.console_log import ConsoleLogCapture, weekly_log_path


class ConsoleLogCaptureTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QApplication.instance() or QApplication([])


    def test_viewer_colors_errors_red_warnings_yellow_and_tracebacks_red(self):
        with tempfile.TemporaryDirectory() as temporary:
            capture = ConsoleLogCapture(log_directory=Path(temporary))
            output = QPlainTextEdit()
            capture.attach(output)
            try:
                output.appendPlainText(
                    "2026-12-02T10:00:00 [stdout] [thread=1] Traceback (most recent call last):"
                )
                output.appendPlainText(
                    '2026-12-02T10:00:00 [stdout] [thread=1]   File "app.py", line 2'
                )
                output.appendPlainText(
                    "2026-12-02T10:00:00 [stdout] [thread=1] ValueError: invalid state"
                )
                output.appendPlainText(
                    "2026-12-02T10:00:00 [python-logging] [thread=1] WARNING runtime caution"
                )
                output.appendPlainText(
                    "2026-12-02T10:00:00 [python-logging] [thread=1] INFO normal message"
                )
                self.app.processEvents()

                def has_color(block_number, expected):
                    block = output.document().findBlockByNumber(block_number)
                    return any(
                        item.format.foreground().color().name().upper() == expected
                        for item in block.layout().formats()
                    )

                self.assertTrue(has_color(0, "#FF5B6E"))
                self.assertTrue(has_color(1, "#FF5B6E"))
                self.assertTrue(has_color(2, "#FF5B6E"))
                self.assertTrue(has_color(3, "#FFD166"))
                self.assertFalse(output.document().findBlockByNumber(4).layout().formats())
            finally:
                capture.restore()

    def test_issue_sidebar_deduplicates_and_persists_across_restarts(self):
        from PySide6.QtWidgets import QListWidget

        with tempfile.TemporaryDirectory() as temporary:
            log_dir = Path(temporary)
            first = ConsoleLogCapture(log_directory=log_dir)
            first_list = QListWidget()
            first_detail = QPlainTextEdit()
            first.attach_issues(first_list, first_detail)
            try:
                first.write_line("ERROR provider connection failed", source="test")
                first.write_line("ERROR provider connection failed", source="test")
                first.write_line("WARNING provider retry scheduled", source="test")
                self.assertTrue(first.flush_file())
                self.app.processEvents()
                self.assertEqual(first_list.count(), 2)
            finally:
                first.restore()

            second = ConsoleLogCapture(log_directory=log_dir)
            second_list = QListWidget()
            second.attach_issues(second_list, QPlainTextEdit())
            try:
                second.write_line("ERROR provider connection failed", source="test")
                self.assertTrue(second.flush_file())
                self.app.processEvents()
                self.assertEqual(second_list.count(), 2)
                error_item = next(
                    second_list.item(index)
                    for index in range(second_list.count())
                    if second_list.item(index).text().startswith("ERROR")
                )
                self.assertIn("(3)", error_item.text())
                self.assertIn("Occurrences: 3", error_item.toolTip())
                self.assertTrue((log_dir / "runtime_issues.json").is_file())
            finally:
                second.restore()

    def test_stdout_is_tee_captured_before_page_is_attached(self):
        capture = ConsoleLogCapture()
        original_stdout = sys.stdout
        try:
            capture.install()
            sys.stdout.write("startup console marker\n")
            self.assertTrue(capture.flush_file())
            self.app.processEvents()
            output = QPlainTextEdit()
            capture.attach(output)
            self.assertIn("startup console marker", output.toPlainText())
        finally:
            capture.restore()
        self.assertIs(sys.stdout, original_stdout)

    def test_logging_records_are_added_to_attached_page(self):
        import logging

        with tempfile.TemporaryDirectory() as temporary:
            capture = ConsoleLogCapture(log_directory=Path(temporary))
            output = QPlainTextEdit()
            capture.attach(output)
            try:
                capture.install()
                logging.getLogger("kira.test").warning("runtime log marker")
                self.assertTrue(capture.flush_file())
                self.app.processEvents()
                self.assertIn("runtime log marker", output.toPlainText())
            finally:
                capture.restore()

    def test_request_trace_info_records_are_merged(self):
        import logging

        with tempfile.TemporaryDirectory() as temporary:
            capture = ConsoleLogCapture(log_directory=Path(temporary))
            capture.set_log_directory(Path(temporary))
            try:
                capture.install()
                logging.getLogger("kira.request_trace").info("request trace marker")
                self.assertTrue(capture.flush_file())
                content = next(Path(temporary).glob("runtime-*.log")).read_text(encoding="utf-8")
                self.assertIn("request trace marker", content)
            finally:
                capture.restore()

    def test_file_sink_writes_non_blocking_weekly_text_log(self):
        with tempfile.TemporaryDirectory() as temporary:
            log_dir = Path(temporary) / "logs"
            capture = ConsoleLogCapture(log_directory=log_dir)
            self.assertTrue(capture.set_log_directory(log_dir))
            capture.write_line("weekly file marker", source="test")
            self.assertTrue(capture.flush_file())
            files = list(log_dir.glob("runtime-*.log"))
            self.assertEqual(len(files), 1)
            self.assertIn("weekly file marker", files[0].read_text(encoding="utf-8"))
            capture.restore()

    def test_weekly_files_follow_iso_week_boundaries(self):
        root = Path("logs")
        week_49 = weekly_log_path(root, datetime(2026, 12, 1))
        week_50 = weekly_log_path(root, datetime(2026, 12, 7))
        self.assertEqual(week_49.name, "runtime-2026-W49.log")
        self.assertEqual(week_50.name, "runtime-2026-W50.log")

    def test_structured_events_keep_trace_metadata_and_redact_credentials(self):
        with tempfile.TemporaryDirectory() as temporary:
            log_dir = Path(temporary)
            capture = ConsoleLogCapture(log_directory=log_dir)
            capture.set_log_directory(log_dir)
            capture.record_event(
                "provider",
                "request_started",
                trace_id="trace-123",
                details={"api_key": "sk-abcdefghijklmnopqrstuvwxyz"},
            )
            self.assertTrue(capture.flush_file())
            content = next(log_dir.glob("runtime-*.log")).read_text(encoding="utf-8")
            self.assertIn("trace-123", content)
            self.assertIn("[REDACTED]", content)
            self.assertNotIn("sk-abcdefghijklmnopqrstuvwxyz", content)
            capture.restore()


    def test_snapshot_bounds_persistent_issue_payload(self):
        with tempfile.TemporaryDirectory() as temporary:
            capture = ConsoleLogCapture(log_directory=Path(temporary))
            try:
                capture._issue_registry._issues = {
                    str(index): {
                        "fingerprint": str(index),
                        "severity": "error",
                        "message": f"Error {index}",
                        "first_seen": "2026-12-03T00:00:00+00:00",
                        "last_seen": "2026-12-03T00:00:00+00:00",
                        "count": 1,
                    }
                    for index in range(250)
                }

                snapshot = capture.snapshot(limit=500)
                self.assertEqual(len(snapshot["issues"]), 200)
                self.assertEqual(snapshot["issues_total"], 250)
                self.assertTrue(snapshot["issues_truncated"])

                smaller = capture.snapshot(limit=10)
                self.assertEqual(len(smaller["issues"]), 10)
                self.assertEqual(smaller["issues_total"], 250)
                self.assertTrue(smaller["issues_truncated"])
            finally:
                capture.restore()

    def test_clear_visible_keeps_persisted_log_file(self):
        with tempfile.TemporaryDirectory() as temporary:
            log_dir = Path(temporary)
            capture = ConsoleLogCapture(log_directory=log_dir)
            output = QPlainTextEdit()
            capture.attach(output)
            try:
                capture.write_line("visible clear marker", source="test")
                self.app.processEvents()
                self.assertTrue(capture.flush_file())
                persisted = list(log_dir.glob("runtime-*.log"))
                self.assertTrue(persisted)

                result = capture.clear_visible()

                self.assertTrue(result["cleared"])
                self.assertTrue(result["persistent_logs_preserved"])
                self.assertEqual(output.toPlainText(), "")
                self.assertEqual(capture.snapshot()["lines"], [])
                self.assertIn("visible clear marker", persisted[0].read_text(encoding="utf-8"))
            finally:
                capture.restore()


if __name__ == "__main__":
    unittest.main()
