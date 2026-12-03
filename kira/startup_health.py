"""Minimal launcher health acknowledgement for the Windows startup guard.

The launcher supplies a one-use nonce and expected source revision. This module
writes only a bounded status record under the owner's Kira data directory.
"""
from __future__ import annotations

import json
import os
import re
from datetime import datetime, timezone
from pathlib import Path


_REVISION_RE = re.compile(r"^[0-9a-f]{40}$", re.I)
_NONCE_RE = re.compile(r"^[0-9a-f]{32}$", re.I)


def signal_startup_healthy() -> bool:
    target_value = os.environ.get("KIRA_STARTUP_HEALTH_FILE", "").strip()
    guard_value = os.environ.get("KIRA_STARTUP_GUARD_DIR", "").strip()
    nonce = os.environ.get("KIRA_STARTUP_NONCE", "").strip()
    revision = os.environ.get("KIRA_STARTUP_REVISION", "").strip().lower()
    if not target_value or not guard_value:
        return False
    if not _NONCE_RE.fullmatch(nonce) or not _REVISION_RE.fullmatch(revision):
        return False

    try:
        guard_dir = Path(guard_value).expanduser().resolve(strict=True)
        target = Path(target_value).expanduser()
        if target.name != "HEALTHY.json" or target.parent.resolve(strict=True) != guard_dir:
            return False
        if guard_dir.is_symlink() or target.is_symlink():
            return False
        guard_dir.mkdir(parents=True, exist_ok=True)
        payload = {
            "status": "healthy",
            "nonce": nonce,
            "revision": revision,
            "pid": os.getpid(),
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
        return False


__all__ = ["signal_startup_healthy"]
