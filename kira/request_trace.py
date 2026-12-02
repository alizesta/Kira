"""Secret-safe request lifecycle tracing through the shared asynchronous log writer."""
from __future__ import annotations

import contextvars
import json
import logging
import time
from datetime import datetime, timezone
from pathlib import Path

from .runtime_logging import get_runtime_log_writer

_request_id = contextvars.ContextVar("kira_request_trace_id", default="")
_logger = logging.getLogger("kira.request_trace")
_SENSITIVE_FIELDS = frozenset({
    "key", "api_key", "secret", "token", "authorization", "headers",
    "prompt", "messages", "message", "content", "completion", "response",
    "response_body", "body", "payload", "input", "output", "tool_calls",
    "tool_arguments", "arguments", "credential", "credentials",
})


def current_request_id() -> str:
    return _request_id.get()


def set_request_id(value: str):
    return _request_id.set(str(value or ""))


def reset_request_id(token):
    _request_id.reset(token)


def _log_path(filename: str = "request_trace.jsonl") -> Path:
    """Return a compatibility sidecar path without touching the filesystem."""
    from . import config
    return Path(config.DATA_DIR) / "logs" / Path(filename).name


def trace(phase: str, **fields):
    _write(phase, fields, "request_trace.jsonl")


def gemini_trace(phase: str, **fields):
    _write(phase, fields, "gemini_trace.jsonl")


def vision_trace(phase: str, **fields):
    _write(phase, fields, "vision_trace.jsonl")


def _write(phase: str, fields: dict, filename: str):
    record = {
        "ts": datetime.now(timezone.utc).isoformat(timespec="milliseconds"),
        "mono": round(time.monotonic(), 6),
        "request_id": current_request_id() or None,
        "phase": str(phase)[:64],
    }
    # Explicitly accept only scalar diagnostic fields; callers must never pass payloads.
    for key, value in fields.items():
        field_name = str(key)[:48]
        normalized_key = field_name.strip().casefold().replace("-", "_")
        if normalized_key in _SENSITIVE_FIELDS:
            continue
        if any(normalized_key.endswith(suffix) for suffix in (
            "_api_key", "_key", "_secret", "_token", "_password", "_cookie",
            "_credential", "_credentials", "_authorization", "_prompt", "_messages",
            "_message", "_content", "_completion", "_response_body",
            "_body", "_payload", "_tool_calls", "_tool_arguments",
        )):
            continue
        if value is None or isinstance(value, (str, int, float, bool)):
            # Gemini HTTP errors need enough room to preserve Google's full structured detail.
            limit = 4096 if filename == "gemini_trace.jsonl" and normalized_key in {
                "error", "error_detail", "error_message"
            } else 240
            record[field_name] = value[:limit] if isinstance(value, str) else value
    try:
        from . import config
        directory = Path(config.DATA_DIR) / "logs"
        line = json.dumps(record, ensure_ascii=False, separators=(",", ":"))
        writer = get_runtime_log_writer(directory)
        writer.write_line(line, source=Path(filename).stem, sidecar=filename)
        prefix = "[gemini] " if filename.startswith("gemini") else "[vision] " if filename.startswith("vision") else ""
        # ConsoleLogCapture displays this record but skips its second file write.
        _logger.info("%s%s", prefix, line)
    except Exception:
        # Diagnostic failures must never interrupt provider traffic.
        pass
