"""Fail-closed validation tiers and machine-readable KSE reports.

This module describes checks and records evidence; it never executes commands.
Execution remains an explicit, separately authorized operation.
"""
from __future__ import annotations

import re
import uuid
from dataclasses import dataclass
from datetime import datetime, timezone
from enum import Enum
from typing import Any, Mapping, Sequence


class ValidationTier(str, Enum):
    STATIC = "STATIC"
    IMPORT_SYNTAX = "IMPORT_SYNTAX"
    FOCUSED_TESTS = "FOCUSED_TESTS"
    REGRESSION_TESTS = "REGRESSION_TESTS"
    PACKAGE_BUILD = "PACKAGE_BUILD"
    OWNER_HARDWARE = "OWNER_HARDWARE"


class CheckStatus(str, Enum):
    PASS = "PASS"
    FAIL = "FAIL"
    BLOCKED = "BLOCKED"
    NOT_RUN = "NOT_RUN"
    INCONCLUSIVE = "INCONCLUSIVE"
    WAIVED = "WAIVED"


class ReportStatus(str, Enum):
    PASS = "PASS"
    FAIL = "FAIL"
    BLOCKED = "BLOCKED"
    NOT_RUN = "NOT_RUN"
    INCONCLUSIVE = "INCONCLUSIVE"


class ValidationMode(str, Enum):
    STATIC = "STATIC"
    ISOLATED = "ISOLATED"
    OWNER_LOCAL = "OWNER_LOCAL"
    SHADOW_REPLAY = "SHADOW_REPLAY"


_IDENTIFIER_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA256_RE = re.compile(r"^[a-fA-F0-9]{64}$")
_MAX_CHECKS = 512
_MAX_EVIDENCE_REFS = 32
_MAX_COMMAND_CHARS = 2048
_MAX_DETAIL_CHARS = 2048
_SECRET_PATTERNS = (
    (re.compile(r"(?i)\b(Bearer)\s+[A-Za-z0-9._~+/-]+=*"), r"\1 [REDACTED]"),
    (re.compile(r"(?i)\bgh[pousr]_[A-Za-z0-9]{20,}\b"), "[REDACTED]"),
    (re.compile(r"(?i)\bsk-[A-Za-z0-9_-]{20,}\b"), "[REDACTED]"),
    (re.compile(r"(?i)\b(api[_-]?key|token|password|secret|authorization)\s*[:=]\s*([^\s,;]+)"), r"\1=[REDACTED]"),
)


def _utc_now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _identifier(value: str, *, label: str) -> str:
    candidate = str(value or "").strip()
    if not _IDENTIFIER_RE.fullmatch(candidate):
        raise ValueError(f"{label} must be a bounded KSE identifier.")
    return candidate


def _safe_text(value: str | None, *, label: str, limit: int) -> str | None:
    if value is None:
        return None
    candidate = str(value)
    for pattern, replacement in _SECRET_PATTERNS:
        candidate = pattern.sub(replacement, candidate)
    if len(candidate) > limit or any(ord(char) < 32 and char not in "\t\n\r" for char in candidate):
        raise ValueError(f"{label} exceeds its safe text bounds.")
    return candidate


@dataclass(frozen=True)
class ValidationCheckDefinition:
    check_id: str
    tier: ValidationTier
    title: str
    command: str | None
    mandatory: bool = True
    owner_only: bool = False
    description: str = ""

    def __post_init__(self) -> None:
        object.__setattr__(self, "check_id", _identifier(self.check_id, label="check_id"))
        if not isinstance(self.tier, ValidationTier):
            raise TypeError("tier must be a ValidationTier.")
        if not self.title or len(self.title) > 160:
            raise ValueError("title must be between 1 and 160 characters.")
        if not isinstance(self.mandatory, bool) or not isinstance(self.owner_only, bool):
            raise TypeError("mandatory and owner_only must be booleans.")
        object.__setattr__(self, "command", _safe_text(self.command, label="command", limit=_MAX_COMMAND_CHARS))
        object.__setattr__(self, "description", _safe_text(
            self.description, label="description", limit=_MAX_DETAIL_CHARS
        ) or "")
        if self.owner_only and self.command:
            raise ValueError("owner-only checks must not advertise an executable command.")
        if self.tier is ValidationTier.OWNER_HARDWARE and not self.owner_only:
            raise ValueError("hardware checks must be owner-only.")


@dataclass(frozen=True)
class ValidationCheckResult:
    check_id: str
    status: CheckStatus
    detail: str = ""
    evidence_refs: tuple[dict[str, str], ...] = ()
    command: str | None = None
    exit_code: int | None = None
    duration_ms: int | None = None
    started_at: str | None = None
    completed_at: str | None = None
    waiver_reason: str | None = None

    def __post_init__(self) -> None:
        object.__setattr__(self, "check_id", _identifier(self.check_id, label="check_id"))
        if not isinstance(self.status, CheckStatus):
            raise TypeError("status must be a CheckStatus.")
        object.__setattr__(self, "detail", _safe_text(self.detail, label="detail", limit=_MAX_DETAIL_CHARS) or "")
        object.__setattr__(self, "command", _safe_text(self.command, label="command", limit=_MAX_COMMAND_CHARS))
        object.__setattr__(self, "waiver_reason", _safe_text(
            self.waiver_reason, label="waiver_reason", limit=_MAX_DETAIL_CHARS
        ))
        if len(self.evidence_refs) > _MAX_EVIDENCE_REFS:
            raise ValueError("Too many evidence references.")
        for ref in self.evidence_refs:
            if not isinstance(ref, Mapping):
                raise TypeError("Each evidence reference must be a mapping.")
            if set(ref) - {"ref_id", "kind", "revision", "sha256", "uri"}:
                raise ValueError("Evidence reference contains unsupported fields.")
            _identifier(str(ref.get("ref_id", "")), label="evidence ref_id")
            if ref.get("kind") not in {"log", "file", "commit", "tool_result", "validation", "event", "metric"}:
                raise ValueError("Evidence reference kind is unsupported.")
            digest = ref.get("sha256")
            if digest is not None and not _SHA256_RE.fullmatch(str(digest)):
                raise ValueError("Evidence reference SHA-256 is invalid.")
            if "revision" in ref and len(str(ref["revision"])) > 128:
                raise ValueError("Evidence reference revision is too long.")
            if "uri" in ref and len(str(ref["uri"])) > 2048:
                raise ValueError("Evidence reference URI is too long.")
        if self.exit_code is not None and (isinstance(self.exit_code, bool) or not isinstance(self.exit_code, int)):
            raise ValueError("exit_code must be an integer.")
        if self.duration_ms is not None and (
            isinstance(self.duration_ms, bool) or not isinstance(self.duration_ms, int) or self.duration_ms < 0
        ):
            raise ValueError("duration_ms must be a non-negative integer.")
        if self.status is CheckStatus.PASS and not self.evidence_refs:
            raise ValueError("A passing check requires at least one evidence reference.")
        if self.status is CheckStatus.WAIVED and not self.waiver_reason:
            raise ValueError("A waived check requires an explicit waiver reason.")
        if self.status is not CheckStatus.WAIVED and self.waiver_reason is not None:
            raise ValueError("waiver_reason is valid only for WAIVED checks.")


@dataclass(frozen=True)
class ValidationReport:
    report_id: str
    patch_sha256: str
    mode: ValidationMode
    status: ReportStatus
    checks: tuple[dict[str, Any], ...]
    started_at: str
    completed_at: str
    correlation_id: str
    source_revision: str | None = None

    def to_dict(self) -> dict[str, Any]:
        result: dict[str, Any] = {
            "schema_version": "1.0",
            "report_id": self.report_id,
            "patch_sha256": self.patch_sha256,
            "mode": self.mode.value,
            "status": self.status.value,
            "checks": [dict(item) for item in self.checks],
            "started_at": self.started_at,
            "completed_at": self.completed_at,
            "correlation_id": self.correlation_id,
        }
        if self.source_revision:
            result["source_revision"] = self.source_revision
        return result

    @property
    def promotable(self) -> bool:
        return self.status is ReportStatus.PASS


def default_validation_tiers() -> tuple[ValidationCheckDefinition, ...]:
    """Return the versioned baseline; commands are proposals, never auto-run."""
    return (
        ValidationCheckDefinition(
            "static.diff_check", ValidationTier.STATIC, "Whitespace and patch integrity",
            "git diff --check", description="Check whitespace errors in the candidate diff.",
        ),
        ValidationCheckDefinition(
            "python.compileall", ValidationTier.IMPORT_SYNTAX, "Python syntax compilation",
            "python -m compileall -q kira",
            description="Compile tracked Python package sources without importing optional providers.",
        ),
        ValidationCheckDefinition(
            "kse.focused_tests", ValidationTier.FOCUSED_TESTS, "Focused KSE regression tests",
            'python -m unittest discover -s tests/kse -p "test_*.py"',
            description="Owner-authorized focused tests for KSE contracts and services.",
        ),
        ValidationCheckDefinition(
            "python.full_tests", ValidationTier.REGRESSION_TESTS, "Full Python regression suite",
            'python -m unittest discover -s tests -p "test_*.py"',
            description="Owner-authorized full Python test discovery.",
        ),
        ValidationCheckDefinition(
            "python.dependency_consistency", ValidationTier.PACKAGE_BUILD, "Python dependency consistency",
            "python -m pip check",
            description="Check installed Python dependency metadata.",
        ),
        ValidationCheckDefinition(
            "rust.workspace_check", ValidationTier.PACKAGE_BUILD, "Rust workspace check",
            "cargo check --manifest-path rust/Cargo.toml",
            description="Compile all Rust workspace members without running tests.",
        ),
        ValidationCheckDefinition(
            "windows.owner_smoke", ValidationTier.OWNER_HARDWARE, "Owner Windows hardware smoke test",
            None, owner_only=True,
            description="Owner-run startup, microphone, GPU, TTS and data-preservation verification.",
        ),
    )


class ValidationRegistry:
    """Immutable bounded registry and deterministic report aggregator."""

    def __init__(self, checks: Sequence[ValidationCheckDefinition] | None = None) -> None:
        definitions = tuple(checks if checks is not None else default_validation_tiers())
        if not definitions or len(definitions) > _MAX_CHECKS:
            raise ValueError(f"Validation registry must contain 1..{_MAX_CHECKS} checks.")
        by_id: dict[str, ValidationCheckDefinition] = {}
        for definition in definitions:
            if not isinstance(definition, ValidationCheckDefinition):
                raise TypeError("registry entries must be ValidationCheckDefinition instances.")
            if definition.check_id in by_id:
                raise ValueError(f"Duplicate validation check: {definition.check_id}")
            by_id[definition.check_id] = definition
        self._checks = by_id

    @property
    def checks(self) -> tuple[ValidationCheckDefinition, ...]:
        return tuple(self._checks.values())

    def build_report(
        self,
        *,
        patch_sha256: str,
        mode: ValidationMode = ValidationMode.OWNER_LOCAL,
        results: Mapping[str, ValidationCheckResult] | None = None,
        source_revision: str | None = None,
        correlation_id: str | None = None,
        started_at: str | None = None,
        completed_at: str | None = None,
    ) -> ValidationReport:
        digest = str(patch_sha256 or "").strip().lower()
        if not _SHA256_RE.fullmatch(digest):
            raise ValueError("patch_sha256 must be a 64-character SHA-256 digest.")
        if not isinstance(mode, ValidationMode):
            raise TypeError("mode must be a ValidationMode.")
        if source_revision is not None:
            source_revision = _safe_text(source_revision, label="source_revision", limit=128)
        result_map = dict(results or {})
        unknown = set(result_map) - set(self._checks)
        if unknown:
            raise ValueError(f"Results contain unknown check IDs: {', '.join(sorted(unknown))}")
        for key, result in result_map.items():
            if not isinstance(result, ValidationCheckResult) or result.check_id != key:
                raise ValueError("Result map keys must match typed result check IDs.")
        now = _utc_now()
        started = started_at or now
        completed = completed_at or now
        correlation = _identifier(correlation_id or f"validation:{uuid.uuid4().hex}", label="correlation_id")
        report_id = f"validation:{uuid.uuid4().hex}"
        rendered: list[dict[str, Any]] = []
        statuses: list[tuple[CheckStatus, bool]] = []
        for definition in self._checks.values():
            result = result_map.get(definition.check_id)
            if result is None:
                result = ValidationCheckResult(
                    check_id=definition.check_id,
                    status=CheckStatus.NOT_RUN,
                    detail="No execution result was supplied; this check is not considered passed.",
                )
            if result.status is CheckStatus.WAIVED and definition.mandatory:
                raise ValueError(f"Mandatory validation check cannot be waived: {definition.check_id}")
            if result.status is CheckStatus.WAIVED and definition.owner_only is False and not result.waiver_reason:
                raise ValueError(f"Optional waiver requires a reason: {definition.check_id}")
            if result.status is CheckStatus.PASS and definition.owner_only and not result.evidence_refs:
                raise ValueError(f"Owner-only check requires evidence: {definition.check_id}")
            item: dict[str, Any] = {
                "check_id": definition.check_id,
                "status": result.status.value,
                "tier": definition.tier.value,
                "mandatory": definition.mandatory,
                "owner_only": definition.owner_only,
                "detail": result.detail or definition.description,
                "evidence_refs": [dict(ref) for ref in result.evidence_refs],
            }
            command = result.command if result.command is not None else definition.command
            if command is not None:
                item["command"] = command
            if result.exit_code is not None:
                item["exit_code"] = result.exit_code
            if result.duration_ms is not None:
                item["duration_ms"] = result.duration_ms
            if result.started_at is not None:
                item["started_at"] = result.started_at
            if result.completed_at is not None:
                item["completed_at"] = result.completed_at
            if result.waiver_reason is not None:
                item["waiver_reason"] = result.waiver_reason
            rendered.append(item)
            statuses.append((result.status, definition.mandatory))

        status = self._aggregate(statuses)
        return ValidationReport(
            report_id=report_id,
            patch_sha256=digest,
            mode=mode,
            status=status,
            checks=tuple(rendered),
            started_at=started,
            completed_at=completed,
            correlation_id=correlation,
            source_revision=source_revision,
        )

    @staticmethod
    def _aggregate(statuses: Sequence[tuple[CheckStatus, bool]]) -> ReportStatus:
        if any(status is CheckStatus.FAIL for status, _ in statuses):
            return ReportStatus.FAIL
        if any(status is CheckStatus.BLOCKED and mandatory for status, mandatory in statuses):
            return ReportStatus.BLOCKED
        if any(status is CheckStatus.NOT_RUN and mandatory for status, mandatory in statuses):
            return ReportStatus.NOT_RUN
        if any(status is CheckStatus.INCONCLUSIVE and mandatory for status, mandatory in statuses):
            return ReportStatus.INCONCLUSIVE
        return ReportStatus.PASS


__all__ = [
    "CheckStatus",
    "ReportStatus",
    "ValidationCheckDefinition",
    "ValidationCheckResult",
    "ValidationMode",
    "ValidationRegistry",
    "ValidationReport",
    "ValidationTier",
    "default_validation_tiers",
]
