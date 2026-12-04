"""Evidence-backed, read-only planning for bounded KSE self-changes.

Plans are proposals, not grants. This module never edits files, creates patches,
executes commands, or authorizes commits.
"""
from __future__ import annotations

import hashlib
import json
import re
import uuid
from dataclasses import dataclass
from datetime import datetime, timezone
from typing import Literal
from urllib.parse import quote

from .introspection import IndexSnapshot, IndexedFile

_RISK_LEVELS = frozenset({"LOW", "MEDIUM", "HIGH", "CRITICAL"})
_PATH_OPERATIONS = frozenset({"ADD", "MODIFY", "DELETE"})
_ALLOWED_CAPABILITIES = frozenset({"repository.read", "repository.stage_write"})
_IDENTIFIER_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_REVISION_RE = re.compile(r"^(?:[a-fA-F0-9]{7,64})$")
_SECRET_PATTERNS = (
    re.compile(r"(?i)\bBearer\s+[A-Za-z0-9._~+/-]+=*"),
    re.compile(r"(?i)\bgh[pousr]_[A-Za-z0-9]{20,}\b"),
    re.compile(r"(?i)\bsk-[A-Za-z0-9_-]{20,}\b"),
    re.compile(r"(?i)(?:api[_-]?key|token|password|secret|authorization)\s*[:=]\s*[^\s,;]+"),
)
_SENSITIVE_SEGMENT_RE = re.compile(
    r"(?i)(?:^\.env(?:\..*)?$|\.pem$|\.key$|\.pfx$|\.p12$|\.kdbx?$|"
    r"\.keystore$|\.jks$|\.gpg$|\.asc$|^id_(?:rsa|dsa|ecdsa|ed25519)$|"
    r"password|passwd|credential|secret|api[-_]?key|private[-_]?key|seed[-_]?phrase)"
)
_PRIVATE_SEGMENTS = frozenset({
    "data", "storage", "logs", "attachments", "backups", "backup_prev",
    "models", "downloads", "cache", "caches", "secrets", "credentials",
    "memory", "memories", "persona", "personas", "profile", "profiles",
    "session", "sessions", "conversation", "conversations", "user_data",
    "userdata", "user-data", "private", "snapshots", "exports",
    ".ssh", ".aws", ".azure", ".kube", ".docker", ".config",
})
_WINDOWS_RESERVED_RE = re.compile(r"(?i)^(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\..*)?$")
_PROTECTED_PREFIXES = (
    ".git",
    ".hg",
    ".svn",
    ".github",
    ".github/workflows",
    "rust/kse-supervisor",
    "kira/kse/schemas",
    "kira/kse/policy",
    "kira/kse/security",
)
_PROTECTED_FILES = frozenset({
    "kira/config.py",
    "kira/secret_store.py",
    "docs/KSE_THREAT_MODEL.md",
    "docs/KSE_RECOVERY_SECURITY.md",
    "update_kira.bat",
    "rollback.bat",
    "scripts/backup_update.ps1",
    "scripts/rollback_update.ps1",
})


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _bounded_text(value: str, label: str, limit: int) -> str:
    if not isinstance(value, str):
        raise TypeError(f"{label} must be text.")
    candidate = value.strip()
    if not candidate or len(candidate) > limit:
        raise ValueError(f"{label} must contain 1 to {limit} characters.")
    if any(ord(char) < 32 and char not in "\t\n\r" for char in candidate):
        raise ValueError(f"{label} contains control characters.")
    if any(pattern.search(candidate) for pattern in _SECRET_PATTERNS):
        raise ValueError(f"{label} appears to contain secret material.")
    return candidate


def _identifier(value: str, label: str) -> str:
    if not isinstance(value, str) or not _IDENTIFIER_RE.fullmatch(value):
        raise ValueError(f"{label} must be a bounded KSE identifier.")
    return value


def _safe_repository_path(value: str) -> str:
    if not isinstance(value, str):
        raise TypeError("Repository paths must be text.")
    candidate = value.strip()
    if (
        not candidate
        or len(candidate) > 1024
        or candidate.startswith("/")
        or "\\" in candidate
        or ":" in candidate
        or any(ord(char) < 32 for char in candidate)
        or any(char in candidate for char in "*?[]")
    ):
        raise ValueError("Repository path is not a safe relative path.")
    parts = candidate.split("/")
    if any(part in {"", ".", ".."} for part in parts):
        raise ValueError("Repository path contains an empty or traversal segment.")
    normalized = "/".join(parts)
    folded = normalized.casefold()
    if folded in {item.casefold() for item in _PROTECTED_FILES}:
        raise ValueError("Repository path is protected from self-change planning.")
    if any(folded == prefix or folded.startswith(prefix + "/") for prefix in _PROTECTED_PREFIXES):
        raise ValueError("Repository path is inside a protected KSE boundary.")
    if any(
        _SENSITIVE_SEGMENT_RE.search(part)
        or part.casefold() in _PRIVATE_SEGMENTS
        or part.endswith((".", " "))
        or _WINDOWS_RESERVED_RE.fullmatch(part)
        for part in parts
    ):
        raise ValueError("Repository path appears to reference sensitive or reserved material.")
    return normalized


@dataclass(frozen=True)
class EvidenceTarget:
    """A requested source file and optional exact symbols to cite."""
    path: str
    symbols: tuple[str, ...] = ()


@dataclass(frozen=True)
class AuthorizedPath:
    """A proposed exact path operation; this is plan scope, not an access grant."""
    path: str
    operation: Literal["ADD", "MODIFY", "DELETE"]


@dataclass(frozen=True)
class PlanStepInput:
    description: str
    risk: Literal["LOW", "MEDIUM", "HIGH", "CRITICAL"]
    required_capabilities: tuple[str, ...] = ("repository.read", "repository.stage_write")


@dataclass(frozen=True)
class ChangeIntent:
    goal: str
    expected_behavior: str
    non_goals: tuple[str, ...]
    compatibility_risks: tuple[str, ...]
    acceptance_checks: tuple[str, ...]
    rollback_impact: str
    authorized_paths: tuple[AuthorizedPath, ...]
    dependencies: tuple[str, ...]
    evidence: tuple[EvidenceTarget, ...]
    steps: tuple[PlanStepInput, ...]


@dataclass(frozen=True)
class PlanEvidenceRef:
    ref_id: str
    kind: Literal["file"]
    revision: str
    sha256: str
    uri: str
    path: str
    line: int = 0
    symbol: str | None = None

    def to_dict(self) -> dict[str, object]:
        result: dict[str, object] = {
            "ref_id": self.ref_id, "kind": self.kind, "revision": self.revision,
            "sha256": self.sha256, "uri": self.uri, "path": self.path, "line": self.line,
        }
        if self.symbol is not None:
            result["symbol"] = self.symbol
        return result


@dataclass(frozen=True)
class PlanStep:
    step_id: str
    description: str
    risk: Literal["LOW", "MEDIUM", "HIGH", "CRITICAL"]
    required_capabilities: tuple[str, ...]

    def to_dict(self) -> dict[str, object]:
        return {
            "step_id": self.step_id, "description": self.description,
            "risk": self.risk, "required_capabilities": list(self.required_capabilities),
        }


@dataclass(frozen=True)
class SelfChangePlan:
    schema_version: Literal["1.0"]
    plan_id: str
    base_revision: str
    index_snapshot_id: str
    goal: str
    expected_behavior: str
    non_goals: tuple[str, ...]
    compatibility_risks: tuple[str, ...]
    acceptance_checks: tuple[str, ...]
    rollback_impact: str
    steps: tuple[PlanStep, ...]
    affected_paths: tuple[str, ...]
    path_operations: tuple[AuthorizedPath, ...]
    dependencies: tuple[str, ...]
    evidence_refs: tuple[PlanEvidenceRef, ...]
    required_approvals: tuple[str, ...]
    created_at: str
    correlation_id: str
    plan_sha256: str

    def _payload(self) -> dict[str, object]:
        return {
            "schema_version": self.schema_version,
            "plan_id": self.plan_id,
            "base_revision": self.base_revision,
            "index_snapshot_id": self.index_snapshot_id,
            "goal": self.goal,
            "expected_behavior": self.expected_behavior,
            "non_goals": list(self.non_goals),
            "compatibility_risks": list(self.compatibility_risks),
            "acceptance_checks": list(self.acceptance_checks),
            "rollback_impact": self.rollback_impact,
            "steps": [item.to_dict() for item in self.steps],
            "affected_paths": list(self.affected_paths),
            "path_operations": [{"path": item.path, "operation": item.operation} for item in self.path_operations],
            "dependencies": list(self.dependencies),
            "evidence_refs": [item.to_dict() for item in self.evidence_refs],
            "required_approvals": list(self.required_approvals),
            "created_at": self.created_at,
            "correlation_id": self.correlation_id,
        }

    def to_dict(self) -> dict[str, object]:
        result = self._payload()
        result["plan_sha256"] = self.plan_sha256
        return result


class SelfChangePlanner:
    """Build and re-validate bounded plans against a complete KSE-02 snapshot."""

    def __init__(self, *, max_paths: int = 64, max_evidence_refs: int = 64, max_steps: int = 32) -> None:
        if not 1 <= max_paths <= 256:
            raise ValueError("max_paths must be between 1 and 256.")
        if not 1 <= max_evidence_refs <= 256:
            raise ValueError("max_evidence_refs must be between 1 and 256.")
        if not 1 <= max_steps <= 128:
            raise ValueError("max_steps must be between 1 and 128.")
        self.max_paths = max_paths
        self.max_evidence_refs = max_evidence_refs
        self.max_steps = max_steps

    def create_plan(
        self, intent: ChangeIntent, snapshot: IndexSnapshot, *,
        current_revision: str, correlation_id: str | None = None,
    ) -> SelfChangePlan:
        if not isinstance(intent, ChangeIntent):
            raise TypeError("intent must be a ChangeIntent.")
        self._require_snapshot(snapshot, current_revision)
        goal = _bounded_text(intent.goal, "goal", 2048)
        expected = _bounded_text(intent.expected_behavior, "expected_behavior", 2048)
        rollback = _bounded_text(intent.rollback_impact, "rollback_impact", 2048)
        non_goals = self._text_list(intent.non_goals, "non_goals", 32, 512)
        risks = self._text_list(intent.compatibility_risks, "compatibility_risks", 32, 512)
        checks = self._text_list(intent.acceptance_checks, "acceptance_checks", 32, 512)
        if not checks:
            raise ValueError("At least one acceptance check is required.")
        dependencies = self._text_list(intent.dependencies, "dependencies", 64, 256)
        if not isinstance(intent.authorized_paths, tuple) or not intent.authorized_paths or len(intent.authorized_paths) > self.max_paths:
            raise ValueError("A plan must contain a bounded, non-empty exact path allowlist.")
        if not isinstance(intent.evidence, tuple) or not intent.evidence or len(intent.evidence) > self.max_evidence_refs:
            raise ValueError("A plan requires bounded source evidence.")
        if not isinstance(intent.steps, tuple) or not intent.steps or len(intent.steps) > self.max_steps:
            raise ValueError("A plan requires bounded implementation steps.")

        indexed = {item.path: item for item in snapshot.files}
        evidence_refs = self._resolve_evidence(intent.evidence, indexed, snapshot.source_revision)
        evidence_paths = {item.path for item in evidence_refs}
        path_operations = self._validate_path_operations(intent.authorized_paths, indexed, evidence_paths)
        steps = self._build_steps(intent.steps)
        corr = _identifier(correlation_id or f"corr-{uuid.uuid4().hex}", "correlation_id")
        plan = SelfChangePlan(
            schema_version="1.0", plan_id=f"plan-{uuid.uuid4().hex}",
            base_revision=snapshot.source_revision, index_snapshot_id=snapshot.snapshot_id,
            goal=goal, expected_behavior=expected, non_goals=non_goals,
            compatibility_risks=risks, acceptance_checks=checks, rollback_impact=rollback,
            steps=steps, affected_paths=tuple(item.path for item in path_operations),
            path_operations=path_operations, dependencies=dependencies, evidence_refs=evidence_refs,
            required_approvals=("OWNER_REVIEW_DIFF", "OWNER_APPROVAL_TO_COMMIT"),
            created_at=_now(), correlation_id=corr, plan_sha256="",
        )
        result = SelfChangePlan(**{**plan.__dict__, "plan_sha256": self._digest(plan._payload())})
        self.validate_plan(result, snapshot, current_revision=current_revision)
        return result

    def validate_plan(self, plan: SelfChangePlan, snapshot: IndexSnapshot, *, current_revision: str) -> None:
        if not isinstance(plan, SelfChangePlan):
            raise TypeError("plan must be a SelfChangePlan.")
        self._require_snapshot(snapshot, current_revision)
        if plan.base_revision != snapshot.source_revision or plan.index_snapshot_id != snapshot.snapshot_id:
            raise ValueError("Plan evidence snapshot or base revision is stale.")
        if not _REVISION_RE.fullmatch(plan.base_revision) or not re.fullmatch(r"[a-fA-F0-9]{64}", plan.index_snapshot_id):
            raise ValueError("Plan revision or snapshot digest is invalid.")
        _bounded_text(plan.goal, "goal", 2048)
        _bounded_text(plan.expected_behavior, "expected_behavior", 2048)
        _bounded_text(plan.rollback_impact, "rollback_impact", 2048)
        self._text_list(plan.non_goals, "non_goals", 32, 512)
        self._text_list(plan.compatibility_risks, "compatibility_risks", 32, 512)
        if not self._text_list(plan.acceptance_checks, "acceptance_checks", 32, 512):
            raise ValueError("At least one acceptance check is required.")
        self._text_list(plan.dependencies, "dependencies", 64, 256)
        _bounded_text(plan.created_at, "created_at", 64)
        if plan.schema_version != "1.0":
            raise ValueError("Unsupported change-plan schema version.")
        _identifier(plan.plan_id, "plan_id")
        _identifier(plan.correlation_id, "correlation_id")
        if plan.required_approvals != ("OWNER_REVIEW_DIFF", "OWNER_APPROVAL_TO_COMMIT"):
            raise ValueError("Owner review and commit approval gates are mandatory.")
        if not isinstance(plan.path_operations, tuple) or not plan.path_operations:
            raise ValueError("Plan path operations are missing or malformed.")
        if not isinstance(plan.affected_paths, tuple) or tuple(item.path for item in plan.path_operations) != plan.affected_paths:
            raise ValueError("Affected paths do not match the authorized path operations.")
        if not isinstance(plan.evidence_refs, tuple) or not plan.evidence_refs or len(plan.evidence_refs) > self.max_evidence_refs:
            raise ValueError("Plan evidence references are missing or exceed the bound.")
        indexed = {item.path: item for item in snapshot.files}
        self._validate_path_operations(plan.path_operations, indexed, {item.path for item in plan.evidence_refs})
        for evidence in plan.evidence_refs:
            file = indexed.get(evidence.path)
            if file is None or evidence.kind != "file" or evidence.revision != snapshot.source_revision or evidence.sha256 != file.sha256:
                raise ValueError("Plan contains evidence not present in the pinned source snapshot.")
            if isinstance(evidence.line, bool) or not isinstance(evidence.line, int) or evidence.line < 0:
                raise ValueError("Plan evidence line is invalid.")
            if evidence.symbol is None and evidence.line != 0:
                raise ValueError("File-level evidence must not claim a symbol line.")
            if evidence.symbol is not None:
                _identifier(evidence.symbol, "evidence symbol")
                if not any(symbol.name == evidence.symbol and symbol.line == evidence.line for symbol in file.symbols):
                    raise ValueError("Plan symbol evidence no longer matches the source index.")
            expected_evidence = self._evidence_ref(evidence.path, file, snapshot.source_revision, evidence.line, evidence.symbol)
            if evidence != expected_evidence:
                raise ValueError("Plan evidence URI or reference identity is invalid.")
        if not isinstance(plan.steps, tuple) or not plan.steps or len(plan.steps) > self.max_steps:
            raise ValueError("Plan step count is invalid.")
        seen_steps: set[str] = set()
        for step in plan.steps:
            _identifier(step.step_id, "step_id")
            _bounded_text(step.description, "step description", 2048)
            if step.step_id in seen_steps:
                raise ValueError("Plan contains duplicate step identifiers.")
            seen_steps.add(step.step_id)
            if (
                step.risk not in _RISK_LEVELS
                or not isinstance(step.required_capabilities, tuple)
                or not step.required_capabilities
                or len(set(step.required_capabilities)) != len(step.required_capabilities)
            ):
                raise ValueError("Plan step risk or capability list is invalid.")
            if any(capability not in _ALLOWED_CAPABILITIES for capability in step.required_capabilities):
                raise ValueError("Plan step requests an unsupported capability.")
        if self._digest(plan._payload()) != plan.plan_sha256:
            raise ValueError("Plan digest verification failed.")

    def _require_snapshot(self, snapshot: IndexSnapshot, current_revision: str) -> None:
        if not isinstance(snapshot, IndexSnapshot):
            raise TypeError("snapshot must be a KSE-02 IndexSnapshot.")
        if not snapshot.complete:
            raise ValueError("Incomplete repository evidence blocks change planning.")
        if not isinstance(current_revision, str) or not _REVISION_RE.fullmatch(current_revision):
            raise ValueError("A full or abbreviated Git source revision is required.")
        if snapshot.source_revision != current_revision or not _REVISION_RE.fullmatch(snapshot.source_revision):
            raise ValueError("Repository index is stale or has an invalid source revision.")
        if not snapshot.snapshot_id or len(snapshot.snapshot_id) > 128:
            raise ValueError("Repository snapshot identifier is invalid.")

    @staticmethod
    def _text_list(values: tuple[str, ...], label: str, maximum: int, item_limit: int) -> tuple[str, ...]:
        if not isinstance(values, tuple) or len(values) > maximum:
            raise ValueError(f"{label} must be a bounded tuple.")
        normalized = tuple(_bounded_text(value, label, item_limit) for value in values)
        if len({item.casefold() for item in normalized}) != len(normalized):
            raise ValueError(f"{label} contains duplicate entries.")
        return normalized

    def _resolve_evidence(
        self, targets: tuple[EvidenceTarget, ...], indexed: dict[str, IndexedFile], revision: str,
    ) -> tuple[PlanEvidenceRef, ...]:
        result: list[PlanEvidenceRef] = []
        seen: set[tuple[str, str, int]] = set()
        for target in targets:
            if not isinstance(target, EvidenceTarget):
                raise TypeError("Evidence entries must be EvidenceTarget values.")
            path = _safe_repository_path(target.path)
            file = indexed.get(path)
            if file is None:
                raise ValueError(f"Evidence path is not present in the source index: {path}")
            if not re.fullmatch(r"[a-fA-F0-9]{64}", file.sha256):
                raise ValueError(f"Evidence file has no valid SHA-256: {path}")
            if not isinstance(target.symbols, tuple) or len(target.symbols) > 32:
                raise ValueError("Evidence symbols must be a bounded tuple.")
            if target.symbols:
                for name in target.symbols:
                    _identifier(name, "evidence symbol")
                    matches = [item for item in file.symbols if item.name == name]
                    if not matches:
                        raise ValueError(f"Requested symbol is absent from indexed evidence: {path}:{name}")
                    for symbol in matches:
                        key = (path, name, symbol.line)
                        if key not in seen:
                            seen.add(key)
                            result.append(self._evidence_ref(path, file, revision, symbol.line, name))
            else:
                key = (path, "", 0)
                if key not in seen:
                    seen.add(key)
                    result.append(self._evidence_ref(path, file, revision, 0, None))
            if len(result) > self.max_evidence_refs:
                raise ValueError("Resolved source evidence exceeds the configured bound.")
        if not result:
            raise ValueError("No verifiable source evidence was resolved.")
        return tuple(result)

    @staticmethod
    def _evidence_ref(path: str, file: IndexedFile, revision: str, line: int, symbol: str | None) -> PlanEvidenceRef:
        fingerprint = hashlib.sha256(f"{revision}\0{path}\0{file.sha256}\0{line}\0{symbol or ''}".encode()).hexdigest()
        uri = f"repo://{revision}/{quote(path, safe='/._-')}"
        if line:
            uri += f"#L{line}"
        return PlanEvidenceRef(
            ref_id=f"ev-{fingerprint[:24]}", kind="file", revision=revision,
            sha256=file.sha256, uri=uri, path=path, line=line, symbol=symbol,
        )

    def _validate_path_operations(
        self, operations: tuple[AuthorizedPath, ...], indexed: dict[str, IndexedFile], evidence_paths: set[str],
    ) -> tuple[AuthorizedPath, ...]:
        if not isinstance(operations, tuple) or not operations or len(operations) > self.max_paths:
            raise ValueError("Authorized path operations must be a bounded tuple.")
        result: list[AuthorizedPath] = []
        seen: set[str] = set()
        for item in operations:
            if (
                not isinstance(item, AuthorizedPath)
                or not isinstance(item.operation, str)
                or item.operation not in _PATH_OPERATIONS
            ):
                raise ValueError("Unsupported or malformed authorized path operation.")
            path = _safe_repository_path(item.path)
            folded = path.casefold()
            if folded in seen:
                raise ValueError("Authorized path list contains a duplicate path.")
            seen.add(folded)
            case_match = next((existing for existing in indexed if existing.casefold() == folded), None)
            exists = path in indexed
            if item.operation == "ADD":
                if case_match is not None:
                    raise ValueError(f"ADD target already exists or collides by case in the source snapshot: {case_match}")
                parent = path.rpartition("/")[0]
                if parent and not any(existing.casefold().startswith((parent + "/").casefold()) for existing in indexed):
                    raise ValueError(f"ADD parent directory has no tracked evidence: {parent}")
            else:
                if case_match is not None and not exists:
                    raise ValueError(f"{item.operation} target casing does not match the source snapshot: {path}")
                if not exists:
                    raise ValueError(f"{item.operation} target is not present in the source snapshot: {path}")
                if path not in evidence_paths:
                    raise ValueError(f"{item.operation} target requires direct source evidence: {path}")
            result.append(AuthorizedPath(path=path, operation=item.operation))
        return tuple(result)

    def _build_steps(self, steps: tuple[PlanStepInput, ...]) -> tuple[PlanStep, ...]:
        result: list[PlanStep] = []
        for index, step in enumerate(steps, start=1):
            if not isinstance(step, PlanStepInput):
                raise TypeError("Plan steps must be PlanStepInput values.")
            description = _bounded_text(step.description, "step description", 2048)
            if step.risk not in _RISK_LEVELS:
                raise ValueError("Plan step risk is invalid.")
            if (
                not isinstance(step.required_capabilities, tuple)
                or not step.required_capabilities
                or len(set(step.required_capabilities)) != len(step.required_capabilities)
                or any(item not in _ALLOWED_CAPABILITIES for item in step.required_capabilities)
            ):
                raise ValueError("Plan step requests an unsupported capability.")
            result.append(PlanStep(
                step_id=f"step-{index}", description=description, risk=step.risk,
                required_capabilities=step.required_capabilities,
            ))
        return tuple(result)

    @staticmethod
    def _digest(payload: dict[str, object]) -> str:
        encoded = json.dumps(payload, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")
        return hashlib.sha256(encoded).hexdigest()
