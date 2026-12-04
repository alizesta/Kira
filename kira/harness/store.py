"""Pending approvals survive a restart (HNS-026). Nothing is ever executed on load."""
from __future__ import annotations

import json
import os
import threading
from pathlib import Path

from ..tools.registry import redact_secrets


class PendingStore:
    def __init__(self, data_dir):
        self.path = Path(data_dir) / "kira_harness_pending.json" if data_dir is not None else None
        self.lock = threading.Lock()

    def load(self) -> dict:
        try:
            data = json.loads(self.path.read_text(encoding="utf-8"))
            return data if isinstance(data, dict) else {}
        except (OSError, ValueError, AttributeError):
            return {}

    def _write(self, data):
        if self.path is None:
            return
        try:
            tmp = self.path.with_suffix(".tmp")
            tmp.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
            os.replace(tmp, self.path)
        except OSError:
            pass                                               # persistence is best effort; the live run is unaffected

    def save(self, owner: str, record: dict):
        text = json.dumps(record, ensure_ascii=False, default=str)
        if redact_secrets(text) != text:                       # secrets are never written to disk
            return self.forget(owner)
        with self.lock:
            self._write({**self.load(), owner: json.loads(text)})

    def forget(self, owner: str):
        with self.lock:
            data = self.load()
            if data.pop(owner, None) is not None:
                self._write(data)
