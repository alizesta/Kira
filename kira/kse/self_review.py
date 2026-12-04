"""Read-only, bounded self-review evidence normalization for KSE-13.1.

This service validates reviewer-supplied candidates against a KSE-02 index
snapshot. It does not read or modify source files, execute code, or apply fixes.
"""
from __future__ import annotations

import math
import re
import uuid
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import PurePosixPath
from typing import Any, Literal, Sequence

from .introspection import IndexSnapshot

ReviewTrigger = Literal["ON_REQUEST", "PROACTIVE_IDLE"]
ReviewStatus = Literal["COMPLETE", "PARTIAL", "BLOCKED"]
FindingSeverity = Literal["CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO"]
FindingStatus = Literal["CONFIRMED", "LIKELY", "HYPOTHESIS", "REFUTED"]

_IDENTIFIER_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA256_RE = re.compile(r"^[a-fA-F0-9]{64}$")
_MAX_SCOPE_FILES = 100
_MAX_FINDINGS = 100
_MAX_PATH_CHARS = 1024
_MAX_SUMMARY_CHARS = 1024
_MAX_SCENARIO_CHARS = 4096
_MAX_COMPONENTS = 32
_MAX_SYMBOLS = 64
_SECRET_PATTERNS = (
    (re.compile(r"(?i)\b(Bearer)\s+[A-Za-z0-9._~+/-]+=*"), r"\1 [REDACTED]"),
    (re.compile(r"(?i)\bgh[pousr]_[A-Za-z0-9]{20,}\b"), "[REDACTED]"),
    (re.compile(r"(?i)\bsk-[A-Za-z0-9_-]{20,}\b"), "[REDACTED]"),
    (re.compile(r"(?i)\b(api[_-]?key|token|password|secret|authorization)\s*[:=]\s*([^\s,;]+)"), r"\1=[REDACTED]"),
)


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _safe_identifier(value: str, label: str) -> str:
    candidate = str(value or "").strip()
    if not _IDENTIFIER_RE.fullmatch(candidate):
        raise ValueError(f"{label} must be a bounded identifier.")
    return candidate


def _safe_path(value: str) -> str:
    candidate = str(value or "").replace("\\", "/").strip()
    if (
        not candidate
        or len(candidate) > _MAX_PATH_CHARS
        or candidate.startswith("/")
        or re.match(r"^[A-Za-z]:", candidate)
        or any(ord(char) < 32 for char in candidate)
    ):
        raise ValueError("Review path must be a bounded repository-relative path.")
    path = PurePosixPath(candidate)
    if any(part in {"", ".", ".."} for part in path.parts):
        raise ValueError("Review path contains an unsafe segment.")
    normalized = path.as_posix()
    if normalized != candidate:
        raise ValueError("Review path must already be normalized.")
    return normalized


def _bounded_text(value: str, label: str, limit: int) -> str:
    candidate = str(value or "").strip()
    for pattern, replacement in _SECRET_PATTERNS:
        candidate = pattern.sub(replacement, candidate)
    if not candidate or len(candidate) > limit or any(ord(char) < 32 and char not in "\t\n\r" for char in candidate):
        raise ValueError(f"{label} must be non-empty and within its text bound.")
    return candidate


@dataclass(frozen=True)
class ReviewScope:
    trigger: ReviewTrigger
    paths: tuple[str, ...] = ()
    max_files: int = 50
    max_findings: int = 50

    def __post_init__(self) -> None:
        if self.trigger not in {"ON_REQUEST", "PROACTIVE_IDLE"}:
            raise ValueError("Unsupported review trigger.")
        if isinstance(self.max_files, bool) or not isinstance(self.max_files, int) or not 1 <= self.max_files <= _MAX_SCOPE_FILES:
            raise ValueError(f"max_files must be an integer between 1 and {_MAX_SCOPE_FILES}.")
        if isinstance(self.max_findings, bool) or not isinstance(self.max_findings, int) or not 1 <= self.max_findings <= _MAX_FINDINGS:
            raise ValueError(f"max_findings must be an integer between 1 and {_MAX_FINDINGS}.")
        normalized = tuple(_safe_path(path) for path in self.paths)
        if len(normalized) > _MAX_SCOPE_FILES or len(set(normalized)) != len(normalized):
            raise ValueError("Review paths must be unique and within the scope bound.")
        object.__setattr__(self, "paths", normalized)


@dataclass(frozen=True)
class ReviewCandidate:
    summary: str
    severity: FindingSeverity
    confidence: float
    source_path: str | None = None
    line_start: int | None = None
    line_end: int | None = None
    file_sha256: str | None = None
    status: FindingStatus = "LIKELY"
    failure_scenario: str = ""
    affected_components: tuple[str, ...] = ()
    affected_symbols: tuple[str, ...] = ()

    def __post_init__(self) -> None:
        object.__setattr__(self, "summary", _bounded_text(self.summary, "summary", _MAX_SUMMARY_CHARS))
        if self.severity not in {"CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO"}:
            raise ValueError("Unsupported finding severity.")
        if self.status not in {"CONFIRMED", "LIKELY", "HYPOTHESIS", "REFUTED"}:
            raise ValueError("Unsupported finding status.")
        if isinstance(self.confidence, bool) or not isinstance(self.confidence, (int, float)):
            raise ValueError("confidence must be numeric.")
        if not math.isfinite(float(self.confidence)) or not 0.0 <= float(self.confidence) <= 1.0:
            raise ValueError("confidence must be between 0 and 1.")
        if self.source_path is not None:
            object.__setattr__(self, "source_path", _safe_path(self.source_path))
        if self.line_start is not None and (
            isinstance(self.line_start, bool) or not isinstance(self.line_start, int) or not 1 <= self.line_start <= 10_000_000
        ):
            raise ValueError("line_start must be a positive integer.")
        if self.line_end is not None and (
            isinstance(self.line_end, bool) or not isinstance(self.line_end, int) or not 1 <= self.line_end <= 10_000_000
        ):
            raise ValueError("line_end must be a positive integer.")
        if self.line_start is not None and self.line_end is not None:
            if self.line_end < self.line_start or self.line_end - self.line_start > 500:
                raise ValueError("Evidence line range is invalid or too wide.")
        if self.file_sha256 is not None and not _SHA256_RE.fullmatch(self.file_sha256):
            raise ValueError("file_sha256 must be a SHA-256 digest.")
        scenario = str(self.failure_scenario or "").strip()
        for pattern, replacement in _SECRET_PATTERNS:
            scenario = pattern.sub(replacement, scenario)
        if any(ord(char) < 32 and char not in "\t\n\r" for char in scenario):
            raise ValueError("failure_scenario contains unsupported control characters.")
        object.__setattr__(self, "failure_scenario", scenario[:_MAX_SCENARIO_CHARS])
        if len(self.affected_components) > _MAX_COMPONENTS or len(self.affected_symbols) > _MAX_SYMBOLS:
            raise ValueError("Finding component/symbol list exceeds its bound.")
        for item in self.affected_components:
            _safe_identifier(item, "affected component")
        for item in self.affected_symbols:
            _bounded_text(item, "affected symbol", 256)


@dataclass(frozen=True)
class SelfReviewReport:
    review_id: str
    source_revision: str
    index_snapshot_id: str
    trigger: ReviewTrigger
    status: ReviewStatus
    reviewed_paths: tuple[str, ...]
    findings: tuple[dict[str, Any], ...]
    coverage_complete: bool
    read_only: bool
    started_at: str
    completed_at: str
    correlation_id: str

    def to_dict(self) -> dict[str, Any]:
        return {
            "schema_version": "1.0",
            "review_id": self.review_id,
            "source_revision": self.source_revision,
            "index_snapshot_id": self.index_snapshot_id,
            "trigger": self.trigger,
            "status": self.status,
            "reviewed_paths": list(self.reviewed_paths),
            "findings": [dict(item) for item in self.findings],
            "coverage_complete": self.coverage_complete,
            "read_only": self.read_only,
            "started_at": self.started_at,
            "completed_at": self.completed_at,
            "correlation_id": self.correlation_id,
        }


class SelfReviewService:
    """Bounded review report builder that only trusts revision-matched index evidence."""

    def build_report(
        self,
        snapshot: IndexSnapshot,
        candidates: Sequence[ReviewCandidate],
        scope: ReviewScope,
        *,
        current_revision: str,
        correlation_id: str | None = None,
    ) -> SelfReviewReport:
        if not isinstance(snapshot, IndexSnapshot):
            raise TypeError("snapshot must be a KSE-02 IndexSnapshot.")
        if not isinstance(scope, ReviewScope):
            raise TypeError("scope must be a ReviewScope.")
        revision = _safe_identifier(snapshot.source_revision, "snapshot source revision")
        current = _safe_identifier(current_revision, "current revision")
        if revision != current:
            raise ValueError("Self-review requires an index snapshot for the current source revision.")
        if len(candidates) > scope.max_findings:
            raise ValueError("Candidate count exceeds the review scope limit.")

        if not _SHA256_RE.fullmatch(snapshot.snapshot_id):
            raise ValueError("Index snapshot ID must be a SHA-256 digest.")
        indexed: dict[str, Any] = {}
        for item in snapshot.files:
            safe_path = _safe_path(item.path)
            if not _SHA256_RE.fullmatch(item.sha256):
                raise ValueError(f"Indexed file has an invalid SHA-256: {safe_path}")
            if safe_path in indexed:
                raise ValueError(f"Index snapshot contains a duplicate path: {safe_path}")
            indexed[safe_path] = item
        if scope.paths:
            missing_paths = set(scope.paths) - set(indexed)
            reviewed = tuple(path for path in scope.paths if path in indexed)[:scope.max_files]
            scope_complete = not missing_paths and len(scope.paths) <= scope.max_files
        else:
            reviewed = tuple(sorted(indexed)[:scope.max_files])
            scope_complete = len(indexed) <= scope.max_files
        reviewed_set = set(reviewed)
        started = _now()
        correlation = _safe_identifier(correlation_id or f"review:{uuid.uuid4().hex}", "correlation_id")
        findings: list[dict[str, Any]] = []

        for candidate in candidates:
            if not isinstance(candidate, ReviewCandidate):
                raise TypeError("candidates must contain ReviewCandidate objects.")
            source = indexed.get(candidate.source_path or "")
            evidence_valid = bool(
                source
                and candidate.source_path in reviewed_set
                and candidate.file_sha256
                and source.sha256.lower() == candidate.file_sha256.lower()
                and candidate.line_start is not None
                and candidate.line_end is not None
            )
            if evidence_valid:
                evidence_ref = {
                    "ref_id": f"file:{source.sha256[:24]}",
                    "kind": "file",
                    "revision": revision,
                    "sha256": source.sha256,
                    "uri": f"repo://{source.path}#L{candidate.line_start}-L{candidate.line_end}",
                }
                # KSE-13.2 must independently validate a defect before it can be CONFIRMED.
                finding_status = "LIKELY" if candidate.status == "CONFIRMED" else candidate.status
                failure_scenario = candidate.failure_scenario
            else:
                evidence_ref = {
                    "ref_id": f"index:{snapshot.snapshot_id[:24]}",
                    "kind": "event",
                    "revision": revision,
                    "sha256": snapshot.snapshot_id,
                    "uri": f"kse-index://{snapshot.snapshot_id}",
                }
                finding_status = "HYPOTHESIS"
                failure_scenario = (
                    (candidate.failure_scenario + " ") if candidate.failure_scenario else ""
                ) + "Source evidence is missing, outside the reviewed scope, or does not match the indexed file hash; this remains an unverified hypothesis."
                failure_scenario = failure_scenario[:_MAX_SCENARIO_CHARS]

            finding: dict[str, Any] = {
                "schema_version": "1.0",
                "finding_id": f"finding:{uuid.uuid4().hex}",
                "severity": candidate.severity,
                "confidence": float(candidate.confidence) if evidence_valid else min(float(candidate.confidence), 0.35),
                "status": finding_status,
                "summary": candidate.summary,
                "failure_scenario": failure_scenario,
                "source_revision": revision,
                "evidence_refs": [evidence_ref],
                "created_at": _now(),
                "correlation_id": correlation,
            }
            if candidate.affected_components:
                finding["affected_components"] = list(candidate.affected_components)
            if candidate.source_path:
                finding["affected_paths"] = [candidate.source_path]
            if candidate.affected_symbols:
                finding["affected_symbols"] = list(candidate.affected_symbols)
            findings.append(finding)

        coverage_complete = bool(snapshot.complete and scope_complete)
        status: ReviewStatus = "COMPLETE" if coverage_complete else ("PARTIAL" if reviewed else "BLOCKED")
        return SelfReviewReport(
            review_id=f"review:{uuid.uuid4().hex}",
            source_revision=revision,
            index_snapshot_id=snapshot.snapshot_id,
            trigger=scope.trigger,
            status=status,
            reviewed_paths=reviewed,
            findings=tuple(findings),
            coverage_complete=coverage_complete,
            read_only=True,
            started_at=started,
            completed_at=_now(),
            correlation_id=correlation,
        )


__all__ = [
    "ReviewCandidate",
    "ReviewScope",
    "SelfReviewReport",
    "SelfReviewService",
]
