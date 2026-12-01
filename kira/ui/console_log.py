"""Capture Python streams, logging and Qt diagnostics in Kira's live log page."""
from __future__ import annotations

import logging
import re
import sys
import threading
from collections import deque
from datetime import datetime
from pathlib import Path

from PySide6.QtCore import QObject, Signal, QtMsgType, qInstallMessageHandler
from PySide6.QtGui import QColor, QFont, QSyntaxHighlighter, QTextCharFormat
from PySide6.QtWidgets import QHBoxLayout, QLabel, QPlainTextEdit, QPushButton, QVBoxLayout, QWidget

from ..runtime_logging import get_runtime_log_writer


class _LineStream:
    """Tee writes to the original stream and the UI capture."""

    def __init__(self, original, capture, source: str):
        self._original, self._capture, self._source = original, capture, source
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
            message = self.format(record)
            request_trace_record = (
                record.name == "kira.request_trace"
                and (record.getMessage().startswith("{")
                     or record.getMessage().startswith("[gemini] {")
                     or record.getMessage().startswith("[vision] {"))
            )
            self._capture.write_line(
                message,
                source="python-logging",
                recorded_at=datetime.fromtimestamp(record.created).astimezone(),
                persist=not request_trace_record,
            )
        except Exception:
            self.handleError(record)



class _RuntimeLogHighlighter(QSyntaxHighlighter):
    """Apply severity colors to the viewer without changing archived log text."""

    _TRACEBACK_STATE = 1
    _ERROR_RE = re.compile(
        r"\\b(?:ERROR|CRITICAL|FATAL|EXCEPTION|TRACEBACK|PANIC(?:KED)?|FAILED|BUG)\\b"
        r"|\\b[A-Za-z_]\\w*(?:Error|Exception)\\b"
        r'|"(?:status|level|severity)"\\s*:\\s*"(?:error|critical|fatal|bug|failed)"',
        re.IGNORECASE,
    )
    _WARNING_RE = re.compile(
        r"\\bWARN(?:ING)?\\b"
        r'|"(?:status|level|severity)"\\s*:\\s*"warning"',
        re.IGNORECASE,
    )
    _TRACEBACK_START_RE = re.compile(r"\\bTraceback \\(most recent call last\\):", re.IGNORECASE)
    _EXCEPTION_END_RE = re.compile(r"\\b[A-Za-z_]\\w*(?:Error|Exception)\\b")
    _NEW_LEVEL_RE = re.compile(r"\\b(?:DEBUG|INFO|WARNING|WARN|ERROR|CRITICAL|FATAL)\\b", re.IGNORECASE)

    def __init__(self, document):
        super().__init__(document)
        self._error_format = QTextCharFormat()
        self._error_format.setForeground(QColor("#FF5B6E"))
        self._error_format.setFontWeight(QFont.Weight.Bold)
        self._warning_format = QTextCharFormat()
        self._warning_format.setForeground(QColor("#FFD166"))
        self._warning_format.setFontWeight(QFont.Weight.Bold)

    def highlightBlock(self, text: str) -> None:
        previous_traceback = self.previousBlockState() == self._TRACEBACK_STATE
        traceback_start = bool(self._TRACEBACK_START_RE.search(text))
        exception_end = bool(self._EXCEPTION_END_RE.search(text))

        if self._ERROR_RE.search(text):
            self.setFormat(0, len(text), self._error_format)
            if traceback_start:
                self.setCurrentBlockState(self._TRACEBACK_STATE)
            elif previous_traceback and not exception_end and not self._NEW_LEVEL_RE.search(text):
                self.setCurrentBlockState(self._TRACEBACK_STATE)
            else:
                self.setCurrentBlockState(0)
            return

        if previous_traceback and text.strip() and not self._NEW_LEVEL_RE.search(text):
            self.setFormat(0, len(text), self._error_format)
            self.setCurrentBlockState(self._TRACEBACK_STATE)
            return

        self.setCurrentBlockState(0)
        if self._WARNING_RE.search(text):
            self.setFormat(0, len(text), self._warning_format)


class ConsoleLogCapture(QObject):
    """Qt viewer adapter over the UI-independent process-wide log writer."""

    line_ready = Signal(str)

    def __init__(self, *, log_directory: Path | None = None):
        super().__init__()
        self._widget = None
        self._highlighter = None
        self._backlog = deque(maxlen=1500)
        self._original_stdout, self._original_stderr = sys.stdout, sys.stderr
        self._stdout = _LineStream(self._original_stdout, self, "stdout")
        self._stderr = _LineStream(self._original_stderr, self, "stderr")
        self._handler = _QtLogHandler(self)
        self._previous_qt_handler = None
        self._previous_request_trace_level: int | None = None
        self._installed = False
        self._writer = get_runtime_log_writer(log_directory)
        self.line_ready.connect(self._append_line)
        self._live_listener = self.line_ready.emit
        self._writer.add_listener(self._live_listener)

    def set_log_directory(self, directory: Path) -> bool:
        try:
            self._writer.set_log_directory(Path(directory))
            return True
        except (OSError, TypeError, ValueError):
            return False

    def install(self):
        if self._installed:
            return
        if self._writer.log_directory is None:
            try:
                from ..config import DATA_DIR
                self.set_log_directory(Path(DATA_DIR) / "logs")
            except Exception:
                pass
        sys.stdout, sys.stderr = self._stdout, self._stderr
        logging.getLogger().addHandler(self._handler)
        trace_logger = logging.getLogger("kira.request_trace")
        self._previous_request_trace_level = trace_logger.level
        trace_logger.setLevel(logging.INFO)
        self._previous_qt_handler = qInstallMessageHandler(self._handle_qt_message)
        self._installed = True

    def attach(self, widget: QPlainTextEdit):
        self._widget = widget
        self._highlighter = _RuntimeLogHighlighter(widget.document())
        for line in self._backlog:
            widget.appendPlainText(line)
        self._backlog.clear()

    def write_line(self, line: str, *, source: str = "runtime",
                   recorded_at: datetime | None = None, persist: bool = True):
        rendered = self._writer.write_line(
            line, source=source, recorded_at=recorded_at, persist=persist
        )
        return rendered

    def record_event(self, component: str, operation: str, *, status: str = "info",
                     duration_ms: float | None = None, trace_id: str | None = None,
                     details: dict | None = None):
        rendered = self._writer.record_event(
            component, operation, status=status, duration_ms=duration_ms,
            trace_id=trace_id, details=details
        )
        return rendered

    def flush_file(self, timeout: float = 2.0) -> bool:
        return self._writer.flush(timeout)

    def _append_line(self, line: str):
        if self._widget is None:
            self._backlog.append(line)
        else:
            self._widget.appendPlainText(line)

    def _handle_qt_message(self, message_type, context, message):
        labels = {
            QtMsgType.QtDebugMsg: "DEBUG", QtMsgType.QtInfoMsg: "INFO",
            QtMsgType.QtWarningMsg: "WARNING", QtMsgType.QtCriticalMsg: "CRITICAL",
            QtMsgType.QtFatalMsg: "FATAL",
        }
        label = labels.get(message_type, "QT")
        category = getattr(context, "category", "") or "qt"
        self.write_line(f"{label} {category}: {message}", source="qt")
        if self._previous_qt_handler is not None:
            self._previous_qt_handler(message_type, context, message)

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
        self._writer.remove_listener(self._live_listener)
        self._writer.flush(1.5)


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
