"""Minimal launcher health acknowledgement for the Windows startup guard.

The launcher supplies a one-use nonce and expected source revision. This module
writes only a bounded status record under the owner's Kira data directory.
"""
from __future__ import annotations

import json
import os
import re
import stat
import uuid
from datetime import datetime, timezone
from pathlib import Path


_REVISION_RE = re.compile(r"^[0-9a-f]{40}$", re.I)
_NONCE_RE = re.compile(r"^[0-9a-f]{32}$", re.I)
_PHASE_RE = re.compile(r"^[a-z0-9][a-z0-9_.-]{0,63}$", re.I)


def _is_link_or_reparse(path: Path) -> bool:
    try:
        if path.is_symlink():
            return True
        is_junction = getattr(path, "is_junction", None)
        if callable(is_junction) and is_junction():
            return True
        attributes = getattr(path.lstat(), "st_file_attributes", 0)
        reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0)
        return bool(reparse_flag and attributes & reparse_flag)
    except FileNotFoundError:
        return False
    except OSError:
        return True


def signal_startup_healthy() -> bool:
    target_value = os.environ.get("KIRA_STARTUP_HEALTH_FILE", "").strip()
    guard_value = os.environ.get("KIRA_STARTUP_GUARD_DIR", "").strip()
    nonce = os.environ.get("KIRA_STARTUP_NONCE", "").strip()
    revision = os.environ.get("KIRA_STARTUP_REVISION", "").strip().lower()
    if not target_value or not guard_value:
        return False
    if not _NONCE_RE.fullmatch(nonce) or not _REVISION_RE.fullmatch(revision):
        return False

    temporary: Path | None = None
    try:
        guard_candidate = Path(guard_value).expanduser()
        if _is_link_or_reparse(guard_candidate):
            return False
        guard_dir = guard_candidate.resolve(strict=True)
        target = Path(target_value).expanduser()
        if target.name != "HEALTHY.json" or target.parent.resolve(strict=True) != guard_dir:
            return False
        if _is_link_or_reparse(target):
            return False
        guard_dir.mkdir(parents=True, exist_ok=True)
        payload = {
            "status": "healthy",
            "nonce": nonce,
            "revision": revision,
            "pid": os.getpid(),
            "parent_pid": os.getppid(),             # a venv pythonw.exe is a launcher: the app is its child
            "timestamp": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        }
        temporary = guard_dir / f".HEALTHY.{os.getpid()}.{nonce}.tmp"
        with temporary.open("x", encoding="utf-8", newline="\n") as stream:
            json.dump(payload, stream, ensure_ascii=False, separators=(",", ":"))
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, target)
        return True
    except (OSError, ValueError):
        if temporary is not None:
            try:
                temporary.unlink(missing_ok=True)
            except OSError:
                pass
        return False



def signal_startup_progress(phase: str, *, elapsed_ms: int | None = None) -> bool:
    """Atomically persist one bounded, nonce-bound startup phase for the external guard."""
    target_value = os.environ.get("KIRA_STARTUP_HEALTH_FILE", "").strip()
    guard_value = os.environ.get("KIRA_STARTUP_GUARD_DIR", "").strip()
    nonce = os.environ.get("KIRA_STARTUP_NONCE", "").strip()
    revision = os.environ.get("KIRA_STARTUP_REVISION", "").strip().lower()
    phase_value = str(phase or "").strip().lower()
    if (
        not target_value
        or not guard_value
        or not _NONCE_RE.fullmatch(nonce)
        or not _REVISION_RE.fullmatch(revision)
        or not _PHASE_RE.fullmatch(phase_value)
    ):
        return False
    if elapsed_ms is not None:
        if isinstance(elapsed_ms, bool) or not isinstance(elapsed_ms, int):
            return False
        if elapsed_ms < 0 or elapsed_ms > 24 * 60 * 60 * 1000:
            return False

    temporary: Path | None = None
    try:
        guard_candidate = Path(guard_value).expanduser()
        if _is_link_or_reparse(guard_candidate):
            return False
        guard_dir = guard_candidate.resolve(strict=True)
        health_target = Path(target_value).expanduser()
        if (
            health_target.name != "HEALTHY.json"
            or health_target.parent.resolve(strict=True) != guard_dir
            or _is_link_or_reparse(health_target)
        ):
            return False

        target = guard_dir / "PROGRESS.json"
        if _is_link_or_reparse(target):
            return False
        payload = {
            "status": "starting",
            "nonce": nonce,
            "revision": revision,
            "pid": os.getpid(),
            "parent_pid": os.getppid(),
            "phase": phase_value,
            "elapsed_ms": elapsed_ms,
            "timestamp": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        }
        temporary = guard_dir / f".PROGRESS.{os.getpid()}.{uuid.uuid4().hex}.tmp"
        with temporary.open("x", encoding="utf-8", newline="\\n") as stream:
            json.dump(payload, stream, ensure_ascii=False, separators=(",", ":"))
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, target)
        return True
    except (OSError, ValueError):
        if temporary is not None:
            try:
                temporary.unlink(missing_ok=True)
            except OSError:
                pass
        return False


def signal_clean_shutdown() -> bool:
    """Record that Qt's event loop ended normally, before native teardown."""
    guard_value = os.environ.get("KIRA_STARTUP_GUARD_DIR", "").strip()
    nonce = os.environ.get("KIRA_STARTUP_NONCE", "").strip()
    if not guard_value or not _NONCE_RE.fullmatch(nonce):
        return False
    try:
        guard_dir = Path(guard_value).expanduser()
        target = guard_dir / "CLOSED.txt"
        if _is_link_or_reparse(guard_dir) or _is_link_or_reparse(target):
            return False
        target.write_text(nonce, encoding="ascii")
        return True
    except OSError:
        return False


__all__ = ["signal_clean_shutdown", "signal_startup_healthy", "signal_startup_progress"]
