"""Correlated, secret-redacted audit and resumable KSE workflow lifecycle.

This module records metadata and hashes only; tool arguments and outputs are never
persisted. It never applies a patch, activates an installation, or creates commits.
"""
from __future__ import annotations

import hashlib
import hmac
import json
import os
import re
import stat
import threading
import uuid
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Mapping, Sequence

from .redaction import redact_sensitive_text
from .staged_patch import StagedPatchArtifact, StagedPatchError, StagedPatchService

_MAX_EVENT_BYTES = 64 * 1024
_MAX_JOURNAL_BYTES = 64 * 1024 * 1024
_MAX_EVENTS = 100_000
_MAX_PATCHES = 64
_MAX_TOOL_CALLS = 256
_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
_REVISION_RE = re.compile(r"^[0-9a-fA-F]{7,64}$")
_SECRET_KEY_RE = re.compile(
    r"(?i)(?:authorization|password|passwd|secret|token|jwt|api[\s_-]?key|"
    r"access[\s_-]?key|private[\s_-]?key|signing[\s_-]?key|ssh[\s_-]?key|"
    r"encryption[\s_-]?key|client[\s_-]?secret|refresh[\s_-]?token|"
    r"credential|cookie|session[\s_-]?id)"
)
_LIFECYCLE_STATES = frozenset({
    "CREATED", "RUNNING", "PAUSED", "CANCEL_REQUESTED",
    "CANCELLED", "COMPLETED", "FAILED",
})
_TRANSITIONS = {
    "CREATED": frozenset({"RUNNING", "CANCEL_REQUESTED", "FAILED"}),
    "RUNNING": frozenset({"PAUSED", "CANCEL_REQUESTED", "COMPLETED", "FAILED"}),
    "PAUSED": frozenset({"RUNNING", "CANCEL_REQUESTED", "FAILED"}),
    "CANCEL_REQUESTED": frozenset({"CANCELLED"}),
    "CANCELLED": frozenset(),
    "COMPLETED": frozenset(),
    "FAILED": frozenset(),
}


class WorkflowLifecycleError(RuntimeError):
    """A rejected or failed KSE workflow lifecycle operation."""


@dataclass(frozen=True)
class ToolCallAudit:
    tool_id: str
    status: str
    arguments_sha256: str
    result_sha256: str | None = None
    started_at: str | None = None
    completed_at: str | None = None

    def to_dict(self) -> dict[str, str]:
        result = {
            "tool_id": self.tool_id,
            "status": self.status,
            "arguments_sha256": self.arguments_sha256,
        }
        if self.result_sha256 is not None:
            result["result_sha256"] = self.result_sha256
        if self.started_at is not None:
            result["started_at"] = self.started_at
        if self.completed_at is not None:
            result["completed_at"] = self.completed_at
        return result


@dataclass(frozen=True)
class AuditEvent:
    schema_version: str
    event_id: str
    workflow_id: str
    sequence: int
    event_type: str
    occurred_at: str
    correlation_id: str
    source_revision: str
    provider: str | None
    model: str | None
    prompt_version: str | None
    template_version: str | None
    tool_calls: tuple[ToolCallAudit, ...]
    patch_sha256s: tuple[str, ...]
    details: Mapping[str, Any]
    previous_hash: str
    event_hash: str

    def to_dict(self) -> dict[str, Any]:
        return {
            "schema_version": self.schema_version,
            "event_id": self.event_id,
            "workflow_id": self.workflow_id,
            "sequence": self.sequence,
            "event_type": self.event_type,
            "occurred_at": self.occurred_at,
            "correlation_id": self.correlation_id,
            "source_revision": self.source_revision,
            "provider": self.provider,
            "model": self.model,
            "prompt_version": self.prompt_version,
            "template_version": self.template_version,
            "tool_calls": [item.to_dict() for item in self.tool_calls],
            "patch_sha256s": list(self.patch_sha256s),
            "details": dict(self.details),
            "previous_hash": self.previous_hash,
            "event_hash": self.event_hash,
        }


class AuditJournal:
    """Append-only JSONL journal with a per-workflow SHA-256 hash chain."""

    def __init__(self, path: str | Path, *, workflow_id: str) -> None:
        if not _ID_RE.fullmatch(workflow_id or ""):
            raise WorkflowLifecycleError("Workflow identifier is invalid.")
        self.workflow_id = workflow_id
        self.path = Path(path).expanduser()
        self._lock = threading.RLock()
        self._ensure_safe_parent()
        if self._is_link(self.path):
            raise WorkflowLifecycleError("Audit journal must not be a symbolic link or hard link.")
        if not self.path.exists():
            flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL
            flags |= getattr(os, "O_BINARY", 0)
            flags |= getattr(os, "O_NOFOLLOW", 0)
            try:
                descriptor = os.open(self.path, flags, 0o600)
                os.close(descriptor)
            except FileExistsError:
                if self._is_link(self.path):
                    raise WorkflowLifecycleError("Audit journal must not be a symbolic link.")
            except OSError as exc:
                raise WorkflowLifecycleError("Unable to create the audit journal safely.") from exc
        if not self.path.is_file():
            raise WorkflowLifecycleError("Audit journal path is not a regular file.")
        self.verify()

    def append(
        self,
        *,
        event_type: str,
        correlation_id: str,
        source_revision: str,
        provider: str | None = None,
        model: str | None = None,
        prompt_version: str | None = None,
        template_version: str | None = None,
        tool_calls: Sequence[ToolCallAudit] = (),
        patch_sha256s: Sequence[str] = (),
        details: Mapping[str, Any] | None = None,
    ) -> AuditEvent:
        if not _ID_RE.fullmatch(event_type or ""):
            raise WorkflowLifecycleError("Audit event type is invalid.")
        if not _ID_RE.fullmatch(correlation_id or ""):
            raise WorkflowLifecycleError("Audit correlation identifier is invalid.")
        if not _REVISION_RE.fullmatch(source_revision or ""):
            raise WorkflowLifecycleError("Audit source revision is invalid.")
        safe_tools = tuple(tool_calls)
        if len(safe_tools) > _MAX_TOOL_CALLS:
            raise WorkflowLifecycleError("Audit tool-call list exceeds its bound.")
        for item in safe_tools:
            if (
                not isinstance(item, ToolCallAudit)
                or not _ID_RE.fullmatch(item.tool_id or "")
                or not _ID_RE.fullmatch(item.status or "")
                or not _SHA256_RE.fullmatch(item.arguments_sha256 or "")
                or (item.result_sha256 is not None and not _SHA256_RE.fullmatch(item.result_sha256))
                or (item.started_at is not None and _safe_timestamp(item.started_at) is None)
                or (item.completed_at is not None and _safe_timestamp(item.completed_at) is None)
            ):
                raise WorkflowLifecycleError("Tool-call audit metadata is invalid.")
        hashes = tuple(patch_sha256s)
        if len(hashes) > _MAX_PATCHES or any(not _SHA256_RE.fullmatch(value or "") for value in hashes):
            raise WorkflowLifecycleError("Patch digest list is invalid.")
        if details is not None and not isinstance(details, Mapping):
            raise WorkflowLifecycleError("Audit event details must be a mapping.")
        safe_details = _redact(details or {})
        with self._lock:
            events = self._read_verified()
            if len(events) >= _MAX_EVENTS:
                raise WorkflowLifecycleError("Audit journal reached its event limit.")
            if events and (
                events[-1]["correlation_id"] != correlation_id
                or events[-1]["source_revision"] != source_revision
            ):
                raise WorkflowLifecycleError("Audit workflow correlation and source revision are immutable.")
            previous = events[-1]["event_hash"] if events else "0" * 64
            payload = {
                "schema_version": "1.0",
                "event_id": uuid.uuid4().hex,
                "workflow_id": self.workflow_id,
                "sequence": len(events) + 1,
                "event_type": event_type,
                "occurred_at": _utc_now(),
                "correlation_id": correlation_id,
                "source_revision": source_revision,
                "provider": _safe_label(provider),
                "model": _safe_label(model),
                "prompt_version": _safe_label(prompt_version),
                "template_version": _safe_label(template_version),
                "tool_calls": [item.to_dict() for item in safe_tools],
                "patch_sha256s": list(hashes),
                "details": safe_details,
                "previous_hash": previous,
            }
            encoded_payload = _canonical_json(payload)
            event_hash = hashlib.sha256(encoded_payload).hexdigest()
            record = dict(payload)
            record["event_hash"] = event_hash
            line = _canonical_json(record) + b"\n"
            if len(line) > _MAX_EVENT_BYTES:
                raise WorkflowLifecycleError("Audit event exceeds the size limit.")
            flags = os.O_WRONLY | os.O_APPEND
            flags |= getattr(os, "O_BINARY", 0)
            flags |= getattr(os, "O_NOFOLLOW", 0)
            try:
                descriptor = os.open(self.path, flags)
                try:
                    metadata = os.fstat(descriptor)
                    if not stat.S_ISREG(metadata.st_mode) or metadata.st_nlink > 1:
                        raise OSError("Audit journal handle became linked or non-regular before append.")
                    written = 0
                    while written < len(line):
                        count = os.write(descriptor, line[written:])
                        if count <= 0:
                            raise OSError("Short write while appending audit record.")
                        written += count
                    os.fsync(descriptor)
                finally:
                    os.close(descriptor)
            except OSError as exc:
                raise WorkflowLifecycleError("Audit append failed; lifecycle transition was not committed.") from exc
            return _event_from_dict(record)

    def events(self) -> tuple[AuditEvent, ...]:
        with self._lock:
            return tuple(_event_from_dict(item) for item in self._read_verified())

    def verify(self) -> bool:
        with self._lock:
            self._read_verified()
        return True

    def _read_verified(self) -> list[dict[str, Any]]:
        if self._is_link(self.path):
            raise WorkflowLifecycleError("Audit journal must not be a symbolic link or hard link.")
        flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0)
        try:
            with os.fdopen(os.open(self.path, flags), "rb") as stream:
                metadata = os.fstat(stream.fileno())
                if not stat.S_ISREG(metadata.st_mode) or metadata.st_nlink > 1:
                    raise WorkflowLifecycleError("Audit journal handle is not an unaliased regular file.")
                if metadata.st_size > _MAX_JOURNAL_BYTES:
                    raise WorkflowLifecycleError("Audit journal exceeds the maximum supported size.")
                raw = stream.read(_MAX_JOURNAL_BYTES + 1)
                if len(raw) > _MAX_JOURNAL_BYTES:
                    raise WorkflowLifecycleError("Audit journal exceeds the maximum supported size.")
        except WorkflowLifecycleError:
            raise
        except OSError as exc:
            raise WorkflowLifecycleError("Unable to read audit journal safely.") from exc
        if len(raw) > _MAX_EVENT_BYTES * _MAX_EVENTS:
            raise WorkflowLifecycleError("Audit journal exceeds the maximum supported size.")
        if raw and not raw.endswith(b"\n"):
            raise WorkflowLifecycleError("Audit journal has an incomplete trailing record.")
        records: list[dict[str, Any]] = []
        previous = "0" * 64
        for line_number, line in enumerate(raw.splitlines(), start=1):
            if not line or len(line) > _MAX_EVENT_BYTES or len(records) >= _MAX_EVENTS:
                raise WorkflowLifecycleError("Audit journal contains an invalid or oversized record.")
            try:
                item = json.loads(line.decode("utf-8", errors="strict"))
            except (UnicodeError, json.JSONDecodeError) as exc:
                raise WorkflowLifecycleError(f"Audit record {line_number} is invalid JSON.") from exc
            if (
                not isinstance(item, dict)
                or item.get("workflow_id") != self.workflow_id
                or item.get("sequence") != line_number
                or item.get("previous_hash") != previous
                or not isinstance(item.get("event_hash"), str)
            ):
                raise WorkflowLifecycleError(f"Audit record {line_number} failed chain metadata checks.")
            claimed = item.pop("event_hash")
            actual = hashlib.sha256(_canonical_json(item)).hexdigest()
            item["event_hash"] = claimed
            if _canonical_json(item) != line:
                raise WorkflowLifecycleError(f"Audit record {line_number} is not canonical JSON.")
            if not _SHA256_RE.fullmatch(claimed) or not hmac.compare_digest(claimed, actual):
                raise WorkflowLifecycleError(f"Audit record {line_number} failed hash verification.")
            previous = claimed
            records.append(item)
        return records

    def _ensure_safe_parent(self) -> None:
        absolute = self.path.absolute()
        current = Path(absolute.anchor)
        for part in absolute.parts[1:-1]:
            current = current / part
            if self._is_link(current):
                raise WorkflowLifecycleError("Audit directory must not contain symbolic links.")
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
        except OSError as exc:
            raise WorkflowLifecycleError("Unable to create audit directory.") from exc
        if self._is_link(self.path.parent):
            raise WorkflowLifecycleError("Audit directory must not be a symbolic link.")

    @staticmethod
    def _is_link(path: Path) -> bool:
        try:
            if path.is_symlink():
                return True
            is_junction = getattr(path, "is_junction", None)
            if callable(is_junction) and is_junction():
                return True
            metadata = path.lstat()
            # A hard-linked JSONL file can make audit appends modify a second,
            # out-of-policy path. Directory link counts are intentionally ignored.
            return stat.S_ISREG(metadata.st_mode) and metadata.st_nlink > 1
        except FileNotFoundError:
            return False
        except OSError as exc:
            raise WorkflowLifecycleError("Unable to inspect audit path safely.") from exc


class WorkflowLifecycle:
    """Pause/resume/cancel staged work; never activate or locally install patches."""

    def __init__(
        self,
        *,
        journal: AuditJournal,
        source_revision: str,
        correlation_id: str,
        staging_worktree: str | Path,
        provider: str | None = None,
        model: str | None = None,
        prompt_version: str | None = None,
        template_version: str | None = None,
        patch_service: StagedPatchService | None = None,
    ) -> None:
        if not _REVISION_RE.fullmatch(source_revision or "") or not _ID_RE.fullmatch(correlation_id or ""):
            raise WorkflowLifecycleError("Workflow revision or correlation identifier is invalid.")
        self.journal = journal
        self.source_revision = source_revision
        self.correlation_id = correlation_id
        self.staging_worktree = Path(staging_worktree).expanduser()
        self.provider = _safe_label(provider)
        self.model = _safe_label(model)
        self.prompt_version = _safe_label(prompt_version)
        self.template_version = _safe_label(template_version)
        self.patch_service = patch_service or StagedPatchService()
        self._lock = threading.RLock()
        self._patch_id: str | None = None
        self._patch_sha256: str | None = None
        self._owner_handoff = False
        events = journal.events()
        if events and any(
            event.source_revision != source_revision or event.correlation_id != correlation_id
            for event in events
        ):
            raise WorkflowLifecycleError("Existing audit history belongs to a different source revision or correlation.")
        self.state = "CREATED"
        if not events:
            self._record("WORKFLOW_CREATED", details={"state": self.state})
        else:
            for event in events:
                self._apply_replay(event)
            self._recover_interrupted()

    def start(self) -> str:
        return self._transition("RUNNING", "WORKFLOW_STARTED")

    def pause(self, reason: str = "owner_pause") -> str:
        return self._transition("PAUSED", "WORKFLOW_PAUSED", details={"reason": reason})

    def resume(self) -> str:
        return self._transition("RUNNING", "WORKFLOW_RESUMED")

    def record_tool_call(
        self,
        *,
        tool_id: str,
        status: str,
        arguments: Any,
        result: Any | None = None,
        started_at: str | None = None,
        completed_at: str | None = None,
    ) -> AuditEvent:
        with self._lock:
            self._require_state({"RUNNING"})
            call = ToolCallAudit(
                tool_id=tool_id,
                status=status,
                arguments_sha256=_digest_value(arguments),
                result_sha256=_digest_value(result) if result is not None else None,
                started_at=started_at,
                completed_at=completed_at,
            )
            return self._record("TOOL_CALL_RECORDED", tool_calls=(call,))

    def attach_patch(self, artifact: StagedPatchArtifact) -> AuditEvent:
        with self._lock:
            self._require_state({"RUNNING"})
            self.patch_service.verify_artifact(artifact)
            if artifact.manifest.base_revision != self.source_revision:
                raise WorkflowLifecycleError("Patch base revision differs from the workflow source revision.")
            if artifact.manifest.correlation_id != self.correlation_id:
                raise WorkflowLifecycleError("Patch correlation ID differs from the workflow.")
            event = self._record(
                "PATCH_STAGED",
                patch_sha256s=(artifact.patch_sha256,),
                details={"patch_id": artifact.manifest.patch_id, "file_count": len(artifact.manifest.files)},
            )
            self._patch_id = artifact.manifest.patch_id
            self._patch_sha256 = artifact.patch_sha256
            return event

    def owner_handoff_paths(self) -> dict[str, str]:
        """Resolve a previously recorded owner handoff after a process restart."""
        with self._lock:
            if not self._owner_handoff or self._patch_id is None or self._patch_sha256 is None:
                raise WorkflowLifecycleError("No owner diff handoff is recorded for this workflow.")
            if not re.fullmatch(r"patch-[0-9a-f]{32}", self._patch_id):
                raise WorkflowLifecycleError("Recorded owner handoff patch identifier is invalid.")
            try:
                stage_root = self.patch_service._trusted_directory(
                    self.staging_worktree, "staging worktree",
                )
                patch_root = stage_root / ".kse" / "staged-patches" / self._patch_id
                self.patch_service._assert_no_links(stage_root, patch_root)
            except StagedPatchError as exc:
                raise WorkflowLifecycleError("Owner handoff staging path is unsafe.") from exc
            patch_path = patch_root / "change.patch"
            manifest_path = patch_root / "manifest.json"
            if (
                StagedPatchService._is_link_or_junction(patch_path)
                or StagedPatchService._is_link_or_junction(manifest_path)
                or not patch_path.is_file()
                or not manifest_path.is_file()
            ):
                raise WorkflowLifecycleError("Owner handoff artifact is missing or unsafe.")
            try:
                if manifest_path.stat().st_size > 2 * 1024 * 1024:
                    raise WorkflowLifecycleError("Owner handoff manifest exceeds its size limit.")
                manifest_bytes = manifest_path.read_bytes()
                patch_bytes = patch_path.read_bytes()
                manifest = json.loads(manifest_bytes.decode("utf-8", errors="strict"))
            except (OSError, UnicodeError, json.JSONDecodeError) as exc:
                raise WorkflowLifecycleError("Owner handoff manifest or diff cannot be read.") from exc
            if (
                not isinstance(manifest, dict)
                or manifest.get("patch_id") != self._patch_id
                or manifest.get("patch_sha256") != self._patch_sha256
                or len(patch_bytes) > self.patch_service.max_patch_bytes
            ):
                raise WorkflowLifecycleError("Owner handoff manifest does not match the audit record.")
            payload = dict(manifest)
            claimed_digest = payload.pop("patch_sha256", None)
            try:
                canonical_manifest = json.dumps(
                    payload, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False,
                ).encode("utf-8", errors="strict")
                canonical_record = json.dumps(
                    manifest, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False,
                ).encode("utf-8", errors="strict") + b"\n"
            except (TypeError, ValueError, UnicodeEncodeError) as exc:
                raise WorkflowLifecycleError("Owner handoff manifest is not canonical JSON.") from exc
            actual_digest = hashlib.sha256(canonical_manifest + b"\0" + patch_bytes).hexdigest()
            if (
                manifest_bytes != canonical_record
                or not isinstance(claimed_digest, str)
                or not hmac.compare_digest(actual_digest, self._patch_sha256)
            ):
                raise WorkflowLifecycleError("Owner handoff patch content failed integrity verification.")
            return {
                "patch_id": self._patch_id,
                "patch_sha256": self._patch_sha256,
                "diff_path": str(patch_path),
                "manifest_path": str(manifest_path),
            }

    def owner_diff_handoff(self, artifact: StagedPatchArtifact) -> dict[str, str]:
        with self._lock:
            self._require_state({"RUNNING", "PAUSED"})
            self.patch_service.verify_artifact(artifact)
            if artifact.manifest.patch_id != self._patch_id or artifact.patch_sha256 != self._patch_sha256:
                raise WorkflowLifecycleError("Owner handoff must reference the audited staged patch.")
            self._record(
                "OWNER_DIFF_READY",
                patch_sha256s=(artifact.patch_sha256,),
                details={
                    "patch_id": artifact.manifest.patch_id,
                    "diff_path": str(Path(artifact.export_path).name),
                    "manifest_path": str(Path(artifact.manifest_path).name),
                    "file_count": len(artifact.manifest.files),
                    "requires_owner_approval": True,
                    "activation_performed": False,
                    "delivery_owner": "KSE-12",
                },
            )
            self._owner_handoff = True
            return {
                "patch_id": artifact.manifest.patch_id,
                "patch_sha256": artifact.patch_sha256,
                "diff_path": artifact.export_path,
                "manifest_path": artifact.manifest_path,
            }

    def cancel(self, reason: str = "owner_cancel") -> str:
        with self._lock:
            if self.state in {"CANCELLED", "COMPLETED", "FAILED"}:
                if self.state == "CANCELLED":
                    return self.state
                raise WorkflowLifecycleError(f"Cannot cancel a terminal workflow in state {self.state}.")
            if self.state != "CANCEL_REQUESTED":
                self._transition("CANCEL_REQUESTED", "CANCEL_REQUESTED", details={"reason": reason})
            if self._patch_id is not None and not self._owner_handoff:
                try:
                    self.patch_service.cleanup_patch(
                        self._patch_id,
                        staging_worktree=self.staging_worktree,
                        expected_patch_sha256=self._patch_sha256,
                    )
                except StagedPatchError as exc:
                    self._record("CLEANUP_BLOCKED", details={"reason": str(exc)[:240]})
                    raise WorkflowLifecycleError("Cancellation is pending; staged artifact cleanup was blocked.") from exc
                self._record("STAGED_ARTIFACT_CLEANED", details={"patch_id": self._patch_id})
                self._patch_id = None
                self._patch_sha256 = None
            self._transition("CANCELLED", "WORKFLOW_CANCELLED")
            return self.state

    def complete(self) -> str:
        with self._lock:
            if self._patch_id is not None and not self._owner_handoff:
                raise WorkflowLifecycleError("Owner diff handoff is required before completing a workflow with a staged patch.")
            return self._transition("COMPLETED", "WORKFLOW_COMPLETED")

    def fail(self, reason_code: str) -> str:
        if not _ID_RE.fullmatch(reason_code or ""):
            raise WorkflowLifecycleError("Failure reason code is invalid.")
        with self._lock:
            if self._patch_id is not None and not self._owner_handoff:
                try:
                    self.patch_service.cleanup_patch(
                        self._patch_id,
                        staging_worktree=self.staging_worktree,
                        expected_patch_sha256=self._patch_sha256,
                    )
                except StagedPatchError as exc:
                    self._record("FAILURE_CLEANUP_BLOCKED", details={"reason": str(exc)[:240]})
                    raise WorkflowLifecycleError("Failure transition is blocked until staged artifact cleanup succeeds.") from exc
                self._record("STAGED_ARTIFACT_CLEANED", details={"patch_id": self._patch_id, "reason": "workflow_failed"})
                self._patch_id = None
                self._patch_sha256 = None
            return self._transition("FAILED", "WORKFLOW_FAILED", details={"reason_code": reason_code})

    def _transition(self, target: str, event_type: str, *, details: Mapping[str, Any] | None = None) -> str:
        with self._lock:
            self._require_state(_TRANSITIONS)
            if target not in _TRANSITIONS[self.state]:
                raise WorkflowLifecycleError(f"Invalid lifecycle transition: {self.state} -> {target}.")
            self._record(event_type, details={"from": self.state, "to": target, **dict(details or {})})
            self.state = target
            return self.state

    def _record(
        self,
        event_type: str,
        *,
        tool_calls: Sequence[ToolCallAudit] = (),
        patch_sha256s: Sequence[str] = (),
        details: Mapping[str, Any] | None = None,
    ) -> AuditEvent:
        return self.journal.append(
            event_type=event_type,
            correlation_id=self.correlation_id,
            source_revision=self.source_revision,
            provider=self.provider,
            model=self.model,
            prompt_version=self.prompt_version,
            template_version=self.template_version,
            tool_calls=tool_calls,
            patch_sha256s=patch_sha256s,
            details=details,
        )

    def _require_state(self, allowed: set[str] | Mapping[str, Any]) -> None:
        if self.state not in allowed:
            raise WorkflowLifecycleError(f"Operation is not allowed in workflow state {self.state}.")

    def _apply_replay(self, event: AuditEvent) -> None:
        details = dict(event.details)
        if event.event_type in {"WORKFLOW_STARTED", "WORKFLOW_RESUMED"}:
            self.state = "RUNNING"
        elif event.event_type in {"WORKFLOW_PAUSED", "WORKFLOW_RECOVERED_PAUSED"}:
            self.state = "PAUSED"
        elif event.event_type == "CANCEL_REQUESTED":
            self.state = "CANCEL_REQUESTED"
        elif event.event_type == "WORKFLOW_CANCELLED":
            self.state = "CANCELLED"
        elif event.event_type == "WORKFLOW_COMPLETED":
            self.state = "COMPLETED"
        elif event.event_type == "WORKFLOW_FAILED":
            self.state = "FAILED"
        elif event.event_type == "PATCH_STAGED":
            self._patch_id = str(details.get("patch_id", ""))
            self._patch_sha256 = event.patch_sha256s[0] if event.patch_sha256s else None
        elif event.event_type == "OWNER_DIFF_READY":
            self._owner_handoff = True
        elif event.event_type == "STAGED_ARTIFACT_CLEANED":
            self._patch_id = None
            self._patch_sha256 = None

    def _recover_interrupted(self) -> None:
        if self.state == "RUNNING":
            if self._patch_id is not None and not self._owner_handoff:
                try:
                    self.patch_service.cleanup_patch(
                        self._patch_id,
                        staging_worktree=self.staging_worktree,
                        expected_patch_sha256=self._patch_sha256,
                    )
                except StagedPatchError as exc:
                    self._record("RECOVERY_CLEANUP_BLOCKED", details={"reason": str(exc)[:240]})
                    self.state = "PAUSED"
                    self._record("WORKFLOW_RECOVERED_PAUSED", details={"cleanup_blocked": True})
                    return
                self._record("STAGED_ARTIFACT_CLEANED", details={"patch_id": self._patch_id, "reason": "interrupted_work"})
                self._patch_id = None
                self._patch_sha256 = None
            self._record("WORKFLOW_RECOVERED_PAUSED", details={"owner_handoff": self._owner_handoff})
            self.state = "PAUSED"
        elif self.state == "CANCEL_REQUESTED":
            if self._patch_id is not None and not self._owner_handoff:
                try:
                    self.patch_service.cleanup_patch(
                        self._patch_id,
                        staging_worktree=self.staging_worktree,
                        expected_patch_sha256=self._patch_sha256,
                    )
                except StagedPatchError as exc:
                    self._record("RECOVERY_CLEANUP_BLOCKED", details={"reason": str(exc)[:240]})
                    return
                self._record("STAGED_ARTIFACT_CLEANED", details={"patch_id": self._patch_id, "reason": "cancel_recovery"})
                self._patch_id = None
                self._patch_sha256 = None
            self._record("WORKFLOW_CANCELLED", details={"recovered": True})
            self.state = "CANCELLED"


def _event_from_dict(item: Mapping[str, Any]) -> AuditEvent:
    calls = tuple(ToolCallAudit(
        tool_id=str(value["tool_id"]),
        status=str(value["status"]),
        arguments_sha256=str(value["arguments_sha256"]),
        result_sha256=value.get("result_sha256"),
        started_at=value.get("started_at"),
        completed_at=value.get("completed_at"),
    ) for value in item.get("tool_calls", []))
    return AuditEvent(
        schema_version=str(item["schema_version"]),
        event_id=str(item["event_id"]),
        workflow_id=str(item["workflow_id"]),
        sequence=int(item["sequence"]),
        event_type=str(item["event_type"]),
        occurred_at=str(item["occurred_at"]),
        correlation_id=str(item["correlation_id"]),
        source_revision=str(item["source_revision"]),
        provider=item.get("provider"),
        model=item.get("model"),
        prompt_version=item.get("prompt_version"),
        template_version=item.get("template_version"),
        tool_calls=calls,
        patch_sha256s=tuple(item.get("patch_sha256s", [])),
        details=item.get("details", {}),
        previous_hash=str(item["previous_hash"]),
        event_hash=str(item["event_hash"]),
    )


def _redact(value: Any, *, key: str = "", depth: int = 0) -> Any:
    budget = [0]

    def visit(item: Any, item_key: str, item_depth: int) -> Any:
        budget[0] += 1
        if budget[0] > 1024 or item_depth > 8:
            return "[TRUNCATED]"
        if _SECRET_KEY_RE.search(item_key):
            return "[REDACTED]"
        if isinstance(item, Mapping):
            result: dict[str, Any] = {}
            for name, child in list(item.items())[:64]:
                safe_key = str(name)[:128]
                result[safe_key] = visit(child, safe_key, item_depth + 1)
            return result
        if isinstance(item, (list, tuple)):
            return [visit(child, "", item_depth + 1) for child in list(item)[:64]]
        if isinstance(item, str):
            safe = item[:2048]
            return redact_sensitive_text(safe)
        if item is None or isinstance(item, (bool, int, float)):
            return item
        return "[UNSUPPORTED_VALUE]"

    return visit(value, key, depth)


def _safe_timestamp(value: str) -> str | None:
    if not isinstance(value, str) or len(value) > 64:
        return None
    try:
        datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        return None
    return value


def _safe_label(value: str | None) -> str | None:
    if value is None:
        return None
    if not isinstance(value, str):
        raise WorkflowLifecycleError("Audit metadata labels must be strings.")
    safe = redact_sensitive_text(value[:128])
    if not safe.strip():
        return None
    return safe


def _digest_value(value: Any) -> str:
    try:
        encoded = _canonical_json(_redact(value))
    except (TypeError, ValueError) as exc:
        raise WorkflowLifecycleError("Tool audit payload cannot be canonically encoded.") from exc
    return hashlib.sha256(encoded).hexdigest()


def _canonical_json(value: Any) -> bytes:
    try:
        return json.dumps(
            value, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False,
        ).encode("utf-8", errors="strict")
    except (TypeError, ValueError, UnicodeEncodeError) as exc:
        raise WorkflowLifecycleError("Audit data is not valid canonical JSON.") from exc


def _utc_now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")
