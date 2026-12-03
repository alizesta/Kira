"""Capture Python streams, logging and Qt diagnostics in Kira's live log page."""
from __future__ import annotations

import hashlib
import json
import logging
import re
import sys
import threading
from collections import deque
from datetime import datetime
from pathlib import Path

from PySide6.QtCore import QObject, Signal, Qt, QtMsgType, qInstallMessageHandler
from PySide6.QtGui import QColor, QFont, QSyntaxHighlighter, QTextCharFormat
from PySide6.QtWidgets import (
    QFrame, QHBoxLayout, QLabel, QListWidget, QListWidgetItem,
    QPlainTextEdit, QPushButton, QSplitter, QVBoxLayout, QWidget,
)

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
        r"\b(?:ERROR|CRITICAL|FATAL|EXCEPTION|TRACEBACK|PANIC(?:KED)?|FAILED|BUG)\b"
        r"|\b[A-Za-z_]\w*(?:Error|Exception)\b"
        r'|"(?:status|level|severity)"\s*:\s*"(?:error|critical|fatal|bug|failed)"',
        re.IGNORECASE,
    )
    _WARNING_RE = re.compile(
        r"\bWARN(?:ING)?\b"
        r'|"(?:status|level|severity)"\s*:\s*"warning"',
        re.IGNORECASE,
    )
    _TRACEBACK_START_RE = re.compile(r"\bTraceback \(most recent call last\):", re.IGNORECASE)
    _EXCEPTION_END_RE = re.compile(r"\b[A-Za-z_]\w*(?:Error|Exception)\b")
    _NEW_LEVEL_RE = re.compile(r"\b(?:DEBUG|INFO|WARNING|WARN|ERROR|CRITICAL|FATAL)\b", re.IGNORECASE)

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


class _PersistentIssueRegistry:
    """Persist distinct error/warning signatures across application launches."""

    _ERROR_RE = re.compile(
        r"\b(?:ERROR|CRITICAL|FATAL|PANIC(?:KED)?|FAILED|BUG)\b"
        r"|\b[A-Za-z_]\w*(?:Error|Exception)\b"
        r'|"(?:status|level|severity)"\s*:\s*"(?:error|critical|fatal|bug|failed)"',
        re.IGNORECASE,
    )
    _WARNING_RE = re.compile(
        r"\bWARN(?:ING)?\b"
        r'|"(?:status|level|severity)"\s*:\s*"warning"',
        re.IGNORECASE,
    )
    _PREFIX_RE = re.compile(r"^\d{4}-\d{2}-\d{2}T[^ ]+ \[[^]]+\] \[thread=\d+\]\s*")
    _ANSI_RE = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
    _UUID_RE = re.compile(
        r"\b[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\b",
        re.IGNORECASE,
    )

    def __init__(self, path: Path):
        self._path = Path(path)
        self._lock = threading.RLock()
        self._issues = self._load()

    def set_path(self, path: Path) -> None:
        with self._lock:
            target = Path(path)
            if target == self._path:
                return
            self._path = target
            self._issues = self._load()

    def _load(self) -> dict:
        try:
            payload = json.loads(self._path.read_text(encoding="utf-8"))
            rows = payload.get("issues", []) if isinstance(payload, dict) else []
            return {
                str(row["fingerprint"]): row
                for row in rows
                if isinstance(row, dict)
                and row.get("fingerprint")
                and row.get("severity") in ("error", "warning")
                and isinstance(row.get("message"), str)
            }
        except (OSError, ValueError, TypeError, KeyError):
            return {}

    @classmethod
    def _classify(cls, rendered: str):
        message = cls._PREFIX_RE.sub("", str(rendered)).strip()
        message = cls._ANSI_RE.sub("", message)
        if not message:
            return None, ""
        if cls._ERROR_RE.search(message):
            return "error", message
        if cls._WARNING_RE.search(message):
            return "warning", message
        return None, message

    @classmethod
    def _fingerprint(cls, severity: str, message: str) -> str:
        normalized = cls._UUID_RE.sub("<UUID>", message)
        normalized = re.sub(r"0x[0-9a-fA-F]+", "0x<ADDR>", normalized)
        normalized = re.sub(r"(?i)(line\s+)\d+", r"\1<LINE>", normalized)
        normalized = re.sub(r"\s+", " ", normalized).strip().casefold()
        return hashlib.sha256(f"{severity}\0{normalized}".encode("utf-8")).hexdigest()

    def record(self, rendered: str):
        severity, message = self._classify(rendered)
        if severity is None:
            return None
        fingerprint = self._fingerprint(severity, message)
        now = datetime.now().astimezone().isoformat(timespec="seconds")
        with self._lock:
            entry = self._issues.get(fingerprint)
            if entry is None:
                entry = {
                    "fingerprint": fingerprint,
                    "severity": severity,
                    "message": message,
                    "first_seen": now,
                    "last_seen": now,
                    "count": 0,
                }
                self._issues[fingerprint] = entry
            entry["count"] = int(entry.get("count", 0)) + 1
            entry["last_seen"] = now
            try:
                self._path.parent.mkdir(parents=True, exist_ok=True)
                temporary = self._path.with_name(self._path.name + ".tmp")
                temporary.write_text(
                    json.dumps(
                        {"version": 1, "issues": list(self._issues.values())},
                        ensure_ascii=False,
                        indent=2,
                    ),
                    encoding="utf-8",
                )
                temporary.replace(self._path)
            except OSError:
                # Issue tracking must never interrupt normal logging.
                pass
            return dict(entry)

    def snapshot(self):
        with self._lock:
            return sorted(
                (dict(item) for item in self._issues.values()),
                key=lambda item: item.get("last_seen", ""),
                reverse=True,
            )


class ConsoleLogCapture(QObject):
    """Qt viewer adapter over the UI-independent process-wide log writer."""

    line_ready = Signal(str)
    issue_ready = Signal(dict)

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
        issue_directory = self._writer.log_directory or Path.cwd()
        self._issue_registry = _PersistentIssueRegistry(issue_directory / "runtime_issues.json")
        self._issue_list = None
        self._issue_detail = None
        self._issue_items = {}
        self.line_ready.connect(self._append_line)
        self.issue_ready.connect(self._append_issue)
        self._live_listener = self._on_writer_line
        self._writer.add_listener(self._live_listener)

    def set_log_directory(self, directory: Path) -> bool:
        try:
            target = Path(directory)
            self._writer.set_log_directory(target)
            self._issue_registry.set_path(target / "runtime_issues.json")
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

    def _on_writer_line(self, line: str):
        issue = self._issue_registry.record(line)
        if issue is not None:
            self.issue_ready.emit(issue)
        self.line_ready.emit(line)

    def attach_issues(self, widget: QListWidget, detail: QPlainTextEdit | None = None):
        self._issue_list = widget
        self._issue_detail = detail
        self._issue_items.clear()
        widget.clear()
        for issue in self._issue_registry.snapshot():
            self._append_issue(issue)
        widget.currentItemChanged.connect(self._show_issue_detail)

    def _append_issue(self, issue: dict):
        if self._issue_list is None:
            return
        fingerprint = str(issue.get("fingerprint") or "")
        if not fingerprint:
            return
        item = self._issue_items.get(fingerprint)
        severity = str(issue.get("severity") or "error")
        message = str(issue.get("message") or "")
        count = int(issue.get("count") or 1)
        prefix = "ERROR" if severity == "error" else "WARNING"
        label = message.replace("\n", " ").strip()
        if len(label) > 88:
            label = label[:85] + "..."
        if item is None:
            item = QListWidgetItem()
            item.setData(Qt.ItemDataRole.UserRole, fingerprint)
            self._issue_list.insertItem(0, item)
            self._issue_items[fingerprint] = item
        item.setText(f"{prefix} · {label}  ({count})")
        item.setToolTip(
            f"{message}\n\nFirst seen: {issue.get('first_seen', '')}"
            f"\nLast seen: {issue.get('last_seen', '')}\nOccurrences: {count}"
        )
        item.setForeground(QColor("#FF5B6E" if severity == "error" else "#FFD166"))
        if self._issue_list.currentItem() is item:
            self._show_issue_detail(item, None)

    def _show_issue_detail(self, current, _previous=None):
        if self._issue_detail is None:
            return
        if current is None:
            self._issue_detail.clear()
            return
        fingerprint = str(current.data(Qt.ItemDataRole.UserRole) or "")
        issue = next(
            (entry for entry in self._issue_registry.snapshot()
             if entry.get("fingerprint") == fingerprint),
            None,
        )
        if issue is None:
            self._issue_detail.clear()
            return
        self._issue_detail.setPlainText(
            f"{issue['severity'].upper()}\n{issue['message']}\n\n"
            f"Occurrences: {issue['count']}\nFirst seen: {issue['first_seen']}"
            f"\nLast seen: {issue['last_seen']}"
        )

    def attach(self, widget: QPlainTextEdit):
        self._widget = widget
        self._highlighter = _RuntimeLogHighlighter(widget.document())
        for line in self._backlog:
            widget.appendPlainText(line)
        self._backlog.clear()

    def snapshot(self, *, limit: int = 500, query: str = "", level: str = "all") -> dict:
        """Return a bounded, already-redacted tail for the WebShell console viewer."""
        try:
            bounded_limit = max(1, min(int(limit), 1000))
        except (TypeError, ValueError):
            bounded_limit = 500
        widget = self._widget
        rendered = widget.toPlainText() if widget is not None else "\n".join(self._backlog)
        lines = rendered.splitlines()
        normalized_query = str(query or "").strip().casefold()[:256]
        normalized_level = str(level or "all").strip().casefold()
        if normalized_level not in {"all", "debug", "info", "warning", "error", "critical", "fatal"}:
            normalized_level = "all"
        filtered = []
        for line in lines:
            upper = line.upper()
            if normalized_query and normalized_query not in line.casefold():
                continue
            if normalized_level != "all":
                token = "WARN" if normalized_level == "warning" else normalized_level.upper()
                if token not in upper:
                    continue
            filtered.append(line)
        issues = self._issue_registry.snapshot()
        issue_limit = min(bounded_limit, 200)
        return {
            "lines": filtered[-bounded_limit:],
            "total": len(filtered),
            "available": len(lines),
            "limit": bounded_limit,
            "issues": issues[:issue_limit],
            "issues_total": len(issues),
            "issues_truncated": len(issues) > issue_limit,
        }

    def clear_visible(self) -> dict:
        """Clear only the in-app console view; persisted logs and issue history remain intact."""
        self._backlog.clear()
        if self._widget is not None:
            self._widget.clear()
        return {"cleared": True, "persistent_logs_preserved": True}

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
    splitter = QSplitter(Qt.Orientation.Horizontal, page)
    issues_panel = QFrame(splitter)
    issues_panel.setObjectName("runtimeIssueSidebar")
    issues_layout = QVBoxLayout(issues_panel)
    issues_layout.setContentsMargins(8, 8, 8, 8)
    issues_title = QLabel("Issues / Warnings", issues_panel)
    issues_title.setObjectName("runtimeIssueTitle")
    issue_list = QListWidget(issues_panel)
    issue_list.setObjectName("runtimeIssueList")
    issue_list.setMinimumWidth(210)
    issue_detail = QPlainTextEdit(issues_panel)
    issue_detail.setObjectName("runtimeIssueDetail")
    issue_detail.setReadOnly(True)
    issue_detail.setMaximumHeight(150)
    issues_layout.addWidget(issues_title)
    issues_layout.addWidget(issue_list, 1)
    issues_layout.addWidget(issue_detail)

    output = QPlainTextEdit(splitter)
    output.setObjectName("runtimeLogOutput")
    output.setReadOnly(True)
    output.setMaximumBlockCount(5000)
    output.setLineWrapMode(QPlainTextEdit.LineWrapMode.NoWrap)
    splitter.addWidget(issues_panel)
    splitter.addWidget(output)
    splitter.setStretchFactor(0, 0)
    splitter.setStretchFactor(1, 1)
    splitter.setSizes([270, 850])
    clear_button.clicked.connect(output.clear)
    layout.addLayout(toolbar)
    layout.addWidget(splitter, 1)
    capture.attach(output)
    capture.attach_issues(issue_list, issue_detail)
    page.setObjectName("runtimeLogPage")
    return page
