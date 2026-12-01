"""Capture Python, stream and Qt diagnostics in Kira's live log and weekly text archive.

The file sink is deliberately isolated behind a bounded, non-blocking queue. Logging
must never wait for disk I/O or participate in application decisions.
"""
from __future__ import annotations

import json
import logging
import queue
import re
import sys
import threading
import time
from collections import deque
from datetime import datetime
from pathlib import Path

from PySide6.QtCore import QObject, Signal, QtMsgType, qInstallMessageHandler
from PySide6.QtWidgets import QHBoxLayout, QLabel, QPlainTextEdit, QPushButton, QVBoxLayout, QWidget


_FILE_QUEUE_CAPACITY = 8192
_FILE_DRAIN_TIMEOUT_SECONDS = 0.75
_SECRET_PATTERNS = (
    re.compile(
        r'(?i)(api[_-]?key|access[_-]?token|refresh[_-]?token|client[_-]?secret|password|passwd|secret)'
        r'(\s*[=:]\s*|\s*:\s*["\'])([^\s,"\']+)'
    ),
    re.compile(r"(?i)(authorization\s*:\s*bearer\s+)[A-Za-z0-9._~+/-]+=*"),
    re.compile(r"\b(?:sk-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9_]{20,}|xox[baprs]-[A-Za-z0-9-]{10,})\b"),
)


def _redact(value: str) -> str:
    """Mask common credential formats before they reach the UI or disk."""
    result = str(value)
    for pattern in _SECRET_PATTERNS:
        if pattern.groups >= 3:
            result = pattern.sub(r"\1\2[REDACTED]", result)
        elif pattern.groups:
            result = pattern.sub(r"\1[REDACTED]", result)
        else:
            result = pattern.sub("[REDACTED]", result)
    return result


def weekly_log_path(log_directory: Path, recorded_at: datetime | None = None) -> Path:
    """Return the append-only file for the timestamp's ISO week."""
    moment = recorded_at or datetime.now().astimezone()
    iso_year, iso_week, _ = moment.isocalendar()
    return Path(log_directory) / f"runtime-{iso_year}-W{iso_week:02d}.log"


class _LineStream:
    """Tee text writes to the original console and the thread-safe Qt signal."""

    def __init__(self, original, capture, source: str):
        self._original = original
        self._capture = capture
        self._source = source
        self._pending = ""
        self._lock = threading.Lock()
        self.encoding = getattr(original, "encoding", "utf-8")
        self.errors = getattr(original, "errors", "replace")

    def write(self, value):
        if not isinstance(value, str):
            value = str(value)
        written = self._original.write(value) if self._original is not None else len(value)
        with self._lock:
            self._pending += value
            parts = self._pending.splitlines(keepends=True)
            self._pending = ""
            if parts and not parts[-1].endswith(("\n", "\r")):
                self._pending = parts.pop()
        for part in parts:
            line = part.rstrip("\r\n")
            if line:
                self._capture.write_line(line, source=self._source)
        return written if written is not None else len(value)

    def flush(self):
        if self._original is not None:
            self._original.flush()
        with self._lock:
            pending, self._pending = self._pending, ""
        if pending:
            self._capture.write_line(pending, source=self._source)

    def isatty(self):
        return bool(self._original and self._original.isatty())

    def fileno(self):
        if self._original is None:
            raise OSError("underlying stream is unavailable")
        return self._original.fileno()

    def writable(self):
        return True


class _QtLogHandler(logging.Handler):
    def __init__(self, capture):
        super().__init__()
        self._capture = capture
        self.setFormatter(logging.Formatter("%(levelname)s %(name)s: %(message)s"))

    def emit(self, record):
        try:
            recorded_at = datetime.fromtimestamp(record.created).astimezone()
            self._capture.write_line(
                self.format(record),
                source="python-logging",
                recorded_at=recorded_at,
            )
        except Exception:
            self.handleError(record)


class ConsoleLogCapture(QObject):
    """Merge Python streams/logging and Qt diagnostics into a live, weekly log.

    The UI backlog and file queue are bounded. The file worker is best-effort:
    a full queue drops diagnostics rather than slowing down the application.
    """

    line_ready = Signal(str)

    def __init__(self, *, log_directory: Path | None = None):
        super().__init__()
        self._widget = None
        self._backlog = deque(maxlen=1500)
        self._original_stdout = sys.stdout
        self._original_stderr = sys.stderr
        self._stdout = _LineStream(self._original_stdout, self, "stdout")
        self._stderr = _LineStream(self._original_stderr, self, "stderr")
        self._handler = _QtLogHandler(self)
        self._previous_qt_handler = None
        self._previous_request_trace_level: int | None = None
        self._installed = False
        self._file_queue: queue.Queue = queue.Queue(maxsize=_FILE_QUEUE_CAPACITY)
        self._file_stop = threading.Event()
        self._file_thread: threading.Thread | None = None
        self._file_lock = threading.Lock()
        self._dropped_lines = 0
        self._log_directory = Path(log_directory) if log_directory is not None else None
        self.line_ready.connect(self._append_line)

    def set_log_directory(self, directory: Path) -> bool:
        """Enable the independent file sink; failure never affects Kira startup."""
        try:
            target = Path(directory)
            target.mkdir(parents=True, exist_ok=True)
        except (OSError, TypeError, ValueError):
            return False
        with self._file_lock:
            self._log_directory = target
            if self._file_thread is None or not self._file_thread.is_alive():
                self._file_stop.clear()
                self._file_thread = threading.Thread(
                    target=self._write_files,
                    name="KiraRuntimeLogWriter",
                    daemon=True,
                )
                self._file_thread.start()
        return True

    def install(self):
        if self._installed:
            return
        if self._log_directory is None:
            try:
                from ..config import DATA_DIR

                self.set_log_directory(Path(DATA_DIR) / "logs")
            except Exception:
                # The UI/console capture remains available if the data path is unavailable.
                pass
        elif self._file_thread is None:
            self.set_log_directory(self._log_directory)
        sys.stdout = self._stdout
        sys.stderr = self._stderr
        logging.getLogger().addHandler(self._handler)
        request_trace_logger = logging.getLogger("kira.request_trace")
        self._previous_request_trace_level = request_trace_logger.level
        request_trace_logger.setLevel(logging.INFO)
        self._previous_qt_handler = qInstallMessageHandler(self._handle_qt_message)
        self._installed = True

    def attach(self, widget: QPlainTextEdit):
        self._widget = widget
        for line in self._backlog:
            widget.appendPlainText(line)
        self._backlog.clear()

    def write_line(
        self,
        line: str,
        *,
        source: str = "runtime",
        recorded_at: datetime | None = None,
    ):
        """Publish one diagnostic without waiting for the file writer."""
        moment = recorded_at or datetime.now().astimezone()
        timestamp = moment.astimezone().isoformat(timespec="milliseconds")
        thread_id = threading.get_ident()
        safe_line = _redact(str(line).rstrip("\r\n"))
        rendered = f"{timestamp} [{source}] [thread={thread_id}] {safe_line}"

        with self._file_lock:
            dropped = self._dropped_lines
            self._dropped_lines = 0
            log_directory = self._log_directory
        if dropped:
            notice = (
                f"{timestamp} [logger] [thread={thread_id}] "
                f"Dropped {dropped} diagnostic lines because the file queue was full"
            )
            self._enqueue_file(log_directory, notice, count_drop=False, recorded_at=moment)
        self._enqueue_file(log_directory, rendered, recorded_at=moment)
        self.line_ready.emit(rendered)

    def record_event(
        self,
        component: str,
        operation: str,
        *,
        status: str = "info",
        duration_ms: float | None = None,
        trace_id: str | None = None,
        details: dict | None = None,
    ) -> None:
        """Publish an optional structured event; never pass prompts or message bodies."""
        event = {
            "event": "runtime_operation",
            "component": str(component),
            "operation": str(operation),
            "status": str(status),
            "duration_ms": duration_ms,
            "trace_id": trace_id,
            "details": details or {},
        }
        try:
            payload = json.dumps(event, ensure_ascii=False, separators=(",", ":"), default=str)
        except (TypeError, ValueError):
            payload = json.dumps(
                {"event": "runtime_operation", "component": str(component),
                 "operation": str(operation), "status": str(status)},
                ensure_ascii=False,
                separators=(",", ":"),
            )
        self.write_line(payload, source="event")

    def _enqueue_file(
        self,
        log_directory: Path | None,
        line: str,
        *,
        count_drop: bool = True,
        recorded_at: datetime | None = None,
    ):
        if log_directory is None or self._file_thread is None:
            return
        recorded_at = recorded_at or datetime.now().astimezone()
        try:
            path = weekly_log_path(log_directory, recorded_at)
            self._file_queue.put_nowait((path, line))
        except queue.Full:
            if count_drop:
                with self._file_lock:
                    self._dropped_lines += 1
        except (OSError, TypeError, ValueError):
            # Diagnostics are best-effort and must not escape into application code.
            return

    def _write_files(self):
        while not self._file_stop.is_set() or not self._file_queue.empty():
            try:
                path, line = self._file_queue.get(timeout=0.1)
            except queue.Empty:
                continue
            try:
                path.parent.mkdir(parents=True, exist_ok=True)
                with path.open("a", encoding="utf-8", newline="\n") as stream:
                    stream.write(line + "\n")
            except OSError:
                # Keep the application alive if the disk is unavailable or full.
                pass
            finally:
                self._file_queue.task_done()

    def flush_file(self, timeout: float = 2.0) -> bool:
        """Wait for queued records; intended for shutdown and deterministic tests."""
        deadline = time.monotonic() + max(0.0, float(timeout))
        while self._file_queue.unfinished_tasks:
            if time.monotonic() >= deadline:
                return False
            time.sleep(0.005)
        return True

    def _append_line(self, line: str):
        if self._widget is None:
            self._backlog.append(line)
            return
        self._widget.appendPlainText(line)

    def _handle_qt_message(self, message_type, context, message):
        labels = {
            QtMsgType.QtDebugMsg: "DEBUG",
            QtMsgType.QtInfoMsg: "INFO",
            QtMsgType.QtWarningMsg: "WARNING",
            QtMsgType.QtCriticalMsg: "CRITICAL",
            QtMsgType.QtFatalMsg: "FATAL",
        }
        label = labels.get(message_type, "QT")
        category = getattr(context, "category", "") or "qt"
        self.write_line(f"{label} {category}: {message}", source="qt")
        previous = self._previous_qt_handler
        if previous is not None:
            previous(message_type, context, message)

    def restore(self):
        if self._installed:
            self._stdout.flush()
            self._stderr.flush()
            if sys.stdout is self._stdout:
                sys.stdout = self._original_stdout
            if sys.stderr is self._stderr:
                sys.stderr = self._original_stderr
            logging.getLogger().removeHandler(self._handler)
            if self._previous_request_trace_level is not None:
                logging.getLogger("kira.request_trace").setLevel(self._previous_request_trace_level)
                self._previous_request_trace_level = None
            qInstallMessageHandler(self._previous_qt_handler)
            self._installed = False
        self._file_stop.set()
        thread = self._file_thread
        if thread is not None and thread.is_alive():
            thread.join(timeout=_FILE_DRAIN_TIMEOUT_SECONDS)


def build_console_log_page(capture: ConsoleLogCapture, parent=None, *, title_text="Runtime log", clear_text="Clear"):
    """Build the in-app console page and attach the capture stream."""
    page = QWidget(parent)
    layout = QVBoxLayout(page)
    toolbar = QHBoxLayout()
    title = QLabel(title_text, page)
    clear_button = QPushButton(clear_text, page)
    toolbar.addWidget(title)
    toolbar.addStretch(1)
    toolbar.addWidget(clear_button)
    output = QPlainTextEdit(page)
    output.setObjectName("runtimeLogOutput")
    output.setReadOnly(True)
    output.setMaximumBlockCount(5000)
    output.setLineWrapMode(QPlainTextEdit.LineWrapMode.NoWrap)
    clear_button.clicked.connect(output.clear)
    layout.addLayout(toolbar)
    layout.addWidget(output, 1)
    capture.attach(output)
    page.setObjectName("runtimeLogPage")
    return page
