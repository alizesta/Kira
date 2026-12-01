"""Process-wide non-blocking runtime log writer; deliberately independent of Qt/UI."""
from __future__ import annotations

import json
import queue
import re
import threading
import time
from datetime import datetime
from pathlib import Path

_CAPACITY = 8192
_SIDECAR_LIMIT = 5 * 1024 * 1024
_EVENT_LOG_PERIOD_SECONDS = 5 * 60
_EVENT_LOG_WINDOW_SECONDS = 30
_REDACTORS = (
    re.compile(r'(?i)(api[_-]?key|access[_-]?token|refresh[_-]?token|client[_-]?secret|password|passwd|secret)(\s*[=:]\s*|\s*:\s*["\'])([^\s,"\']+)'),
    re.compile(r"(?i)(authorization\s*:\s*bearer\s+)[A-Za-z0-9._~+/-]+=*"),
    re.compile(r"\b(?:sk-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9_]{20,}|xox[baprs]-[A-Za-z0-9-]{10,})\b"),
)


def redact_diagnostic(value: str) -> str:
    result = str(value)
    for pattern in _REDACTORS:
        result = pattern.sub(r"\1\2[REDACTED]" if pattern.groups >= 3 else r"\1[REDACTED]" if pattern.groups else "[REDACTED]", result)
    return result


def weekly_log_path(directory: Path, moment: datetime | None = None) -> Path:
    moment = moment or datetime.now().astimezone()
    year, week, _ = moment.isocalendar()
    return Path(directory) / f"runtime-{year}-W{week:02d}.log"


class RuntimeLogWriter:
    """Bounded queue + one daemon writer. Producers never wait for disk I/O."""

    def __init__(self):
        self._queue: queue.Queue = queue.Queue(maxsize=_CAPACITY)
        self._lock = threading.Lock()
        self._directory: Path | None = None
        self._thread: threading.Thread | None = None
        self._stop = threading.Event()
        self._dropped = 0
        self._listeners: set = set()
        # Capture high-volume successful native telemetry for 30 seconds in
        # each five-minute monotonic cycle. Errors remain continuously visible.
        self._event_capture_epoch = time.monotonic()
        self._suppressed_success_events = 0

    def add_listener(self, listener) -> None:
        """Register a non-blocking live-view listener for every rendered record."""
        with self._lock:
            self._listeners.add(listener)

    def remove_listener(self, listener) -> None:
        with self._lock:
            self._listeners.discard(listener)

    def _notify_listeners(self, rendered: str) -> None:
        with self._lock:
            listeners = tuple(self._listeners)
        for listener in listeners:
            try:
                listener(rendered)
            except Exception:
                # UI listeners are observational and must never affect producers.
                continue

    @property
    def log_directory(self) -> Path | None:
        with self._lock:
            return self._directory

    def set_log_directory(self, directory: Path) -> None:
        with self._lock:
            self._directory = Path(directory)
            if self._thread is None or not self._thread.is_alive():
                self._stop.clear()
                self._thread = threading.Thread(target=self._run, name="KiraRuntimeLogWriter", daemon=True)
                self._thread.start()

    def write_line(self, line: str, *, source: str = "runtime",
                   recorded_at: datetime | None = None, sidecar: str | None = None,
                   persist: bool = True) -> str:
        moment = recorded_at or datetime.now().astimezone()
        stamp = moment.astimezone().isoformat(timespec="milliseconds")
        thread_id = threading.get_ident()
        safe = redact_diagnostic(str(line).rstrip("\r\n"))
        rendered = f"{stamp} [{source}] [thread={thread_id}] {safe}"
        with self._lock:
            directory, thread = self._directory, self._thread
            dropped = self._dropped if persist else 0
            if persist:
                self._dropped = 0
        if thread is None:
            return rendered
        entries = []
        if persist and directory is not None:
            entries.append((weekly_log_path(directory, moment), rendered, None))
            if sidecar:
                name = Path(sidecar).name
                if name:
                    entries.append((directory / name, safe, _SIDECAR_LIMIT))
            if dropped:
                entries.insert(0, (weekly_log_path(directory, moment),
                    f"{stamp} [logger] [thread={thread_id}] Dropped {dropped} diagnostic records (queue full)", None))
        try:
            self._queue.put_nowait((entries, rendered))
        except queue.Full:
            with self._lock:
                self._dropped += dropped + 1
        return rendered

    def record_event(self, component: str, operation: str, *, status: str = "info",
                     duration_ms: float | None = None, trace_id: str | None = None,
                     details: dict | None = None) -> str:
        status_value = str(status)
        event_details = dict(details) if isinstance(details, dict) else {}
        if status_value.lower() == "success":
            elapsed = max(0.0, time.monotonic() - self._event_capture_epoch)
            in_capture_window = (
                elapsed % _EVENT_LOG_PERIOD_SECONDS
            ) < _EVENT_LOG_WINDOW_SECONDS
            with self._lock:
                if not in_capture_window:
                    self._suppressed_success_events += 1
                    return ""
                suppressed = self._suppressed_success_events
                self._suppressed_success_events = 0
            if suppressed:
                event_details["suppressed_success_events_since_last_window"] = suppressed

        event = {"event": "runtime_operation", "component": str(component),
                 "operation": str(operation), "status": status_value,
                 "duration_ms": duration_ms, "trace_id": trace_id, "details": event_details}
        try:
            payload = json.dumps(event, ensure_ascii=False, separators=(",", ":"), default=str)
        except (TypeError, ValueError):
            payload = json.dumps({"event": "runtime_operation", "component": str(component),
                                  "operation": str(operation), "status": status_value})
        return self.write_line(payload, source="event")

    def _run(self):
        while not self._stop.is_set() or not self._queue.empty():
            try:
                entries, rendered = self._queue.get(timeout=0.1)
            except queue.Empty:
                continue
            try:
                for path, line, limit in entries:
                    try:
                        path.parent.mkdir(parents=True, exist_ok=True)
                        if limit and path.exists() and path.stat().st_size + len((line + "\n").encode("utf-8")) > limit:
                            backup = path.with_suffix(path.suffix + ".1")
                            try:
                                backup.unlink(missing_ok=True)
                            except OSError:
                                pass
                            try:
                                path.replace(backup)
                            except OSError:
                                pass
                        with path.open("a", encoding="utf-8", newline="\n") as stream:
                            stream.write(line + "\n")
                    except OSError:
                        continue
                self._notify_listeners(rendered)
            finally:
                self._queue.task_done()

    def flush(self, timeout: float = 2.0) -> bool:
        deadline = time.monotonic() + max(0.0, float(timeout))
        while self._queue.unfinished_tasks:
            if time.monotonic() >= deadline:
                return False
            time.sleep(0.005)
        return True


_WRITER: RuntimeLogWriter | None = None
_WRITER_LOCK = threading.Lock()


def peek_runtime_log_writer() -> RuntimeLogWriter | None:
    """Return the active writer without creating/configuring one (safe for optional hooks)."""
    with _WRITER_LOCK:
        return _WRITER


def get_runtime_log_writer(log_directory: Path | None = None) -> RuntimeLogWriter:
    global _WRITER
    with _WRITER_LOCK:
        if _WRITER is None:
            _WRITER = RuntimeLogWriter()
        writer = _WRITER
    target = Path(log_directory) if log_directory is not None else None
    if target is None:
        try:
            from .config import DATA_DIR
            target = Path(DATA_DIR) / "logs"
        except Exception:
            pass
    if target is not None and (writer.log_directory != target or writer._thread is None):
        writer.set_log_directory(target)
    return writer


def forward_rust_event(
    component: str,
    operation: str,
    status: str,
    duration_ms: float | None,
    trace_id: str | None,
    details: dict | None = None,
) -> None:
    """Receive native Rust telemetry on its dedicated worker and enqueue it centrally."""
    try:
        writer = get_runtime_log_writer()
        writer.record_event(
            component,
            operation,
            status=status,
            duration_ms=duration_ms,
            trace_id=trace_id,
            details=details if isinstance(details, dict) else {},
        )
    except Exception:
        # A diagnostic bridge must never affect native application operations.
        pass
