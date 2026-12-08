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

    def save(self, owner: str, record: dict, run_id: str | None = None):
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

    def run_id_of(self, owner: str) -> str | None:
        return None                                            # the JSON fallback keeps no durable Run


class RunStorePending:
    """Owner-keyed approval tickets kept in the Rust RunStore (HNS-026C); same interface as PendingStore."""

    def __init__(self, data_dir):
        import kira_harness_core
        path = str(Path(data_dir) / "kira_harness_runs.db") if data_dir is not None else None
        if path and Path(path).is_file():                      # a verified snapshot before every start (HNS-102)
            try:
                from .backup import backup
                backup(path, Path(data_dir) / "harness_backups")
            except Exception:                                  # noqa: BLE001 - a failed backup never blocks startup
                pass
        self.runs = kira_harness_core.RunStore(path)
        self._ids: dict[str, str] = {}                         # owner -> run id of its waiting approval
        self.lock = threading.Lock()

    def load(self) -> dict:
        out = {}
        with self.lock:
            for run_id, payload in self.runs.pending_all():
                try:
                    record = json.loads(payload)
                    owner = str(record["owner"])
                    args = record.get("args")
                    if isinstance(args, str):
                        args = json.loads(args)
                    if not isinstance(args, dict):
                        self.runs.take_pending(run_id)
                        continue
                    record = {**record, "args": args}
                except (ValueError, KeyError, TypeError):
                    self.runs.take_pending(run_id)              # malformed tickets are not left orphaned in the durable store
                    continue
                self._ids[owner], out[owner] = run_id, record
        return out

    def save(self, owner: str, record: dict, run_id: str | None = None):
        if run_id is None:
            return self.forget(owner)
        with self.lock:
            existing = None
            for rid, payload in self.runs.pending_all():       # keep the Run's ticket and checkpoint the runtime wrote (HNS-036)
                if rid == run_id:
                    try:
                        existing = json.loads(payload)
                    except (TypeError, ValueError):
                        existing = None
                    break
            if not isinstance(existing, dict):
                self._ids.pop(owner, None)
                self.runs.take_pending(run_id)
                return
            if existing.get("checkpoint_unavailable") is True:
                # Keep the marker so an in-memory resume can consume the pending row; it contains
                # no ticket material and load() removes it after a process restart.
                self._ids[owner] = run_id
                return
            merged = {**existing, **record, "owner": owner}
            # Rust checkpoints bind the exact canonical JSON argument string into their approval ticket.
            # The UI supplies a decoded dict; verify it, but never replace the signed payload value.
            if isinstance(existing.get("args"), str):
                try:
                    bound_args = json.loads(existing["args"])
                    incoming_args = record.get("args")
                    if isinstance(incoming_args, str):
                        incoming_args = json.loads(incoming_args)
                except (TypeError, ValueError):
                    self._ids.pop(owner, None)
                    self.runs.take_pending(run_id)
                    return
                mismatched = (
                    not isinstance(bound_args, dict)
                    or not isinstance(incoming_args, dict)
                    or bound_args != incoming_args
                )
                # Every field involved in the human approval is immutable after Rust issues its ticket.
                for field in ("tool", "summary", "ticket", "nonce", "expires", "checkpoint"):
                    if field in existing and field in record and existing[field] != record[field]:
                        mismatched = True
                if "tool" in existing and "tool" in record and existing["tool"] != record["tool"]:
                    mismatched = True
                if mismatched:
                    self._ids.pop(owner, None)
                    self.runs.take_pending(run_id)
                    return
                # Preserve the exact signed payload; the UI may add only its non-authoritative metadata.
                for field in ("tool", "args", "summary", "ticket", "nonce", "expires", "checkpoint"):
                    if field in existing:
                        merged[field] = existing[field]
            text = json.dumps(merged, ensure_ascii=False, default=str)
            if redact_secrets(text) != text:                   # secrets are never written to disk
                self._ids.pop(owner, None)
                self.runs.take_pending(run_id)
                return
            self.runs.save_pending(run_id, text)
            self._ids[owner] = run_id

    def forget(self, owner: str):
        with self.lock:
            run_id = self._ids.pop(owner, None)
            if run_id is not None:
                self.runs.take_pending(run_id)

    def run_id_of(self, owner: str) -> str | None:
        with self.lock:
            return self._ids.get(owner)


def make_pending_store(data_dir):
    """The Rust-backed store when the native core provides it, else the JSON file."""
    try:
        import kira_harness_core
        if hasattr(kira_harness_core, "RunStore"):
            return RunStorePending(data_dir)
    except (ImportError, ValueError):
        pass
    return PendingStore(data_dir)
