"""Read-only capability gap analysis against Kira's registered tools (KSE-14.1)."""
from __future__ import annotations

import re
import uuid
from dataclasses import dataclass
from datetime import datetime, timezone
from typing import Any, Literal, Sequence

CapabilityDecision = Literal["REUSE_CANDIDATE", "PARTIAL_REUSE", "POTENTIAL_GAP", "NEEDS_CLARIFICATION"]
AvailabilityStatus = Literal["NOT_IMPLEMENTED"]

_TOKEN_RE = re.compile(r"[\w]+", re.UNICODE)
_SECRET_PATTERNS = (
    (re.compile(r"(?i)\b(Bearer)\s+[A-Za-z0-9._~+/-]+=*"), r"\1 [REDACTED]"),
    (re.compile(r"(?i)\bgh[pousr]_[A-Za-z0-9]{20,}\b"), "[REDACTED]"),
    (re.compile(r"(?i)\bsk-[A-Za-z0-9_-]{20,}\b"), "[REDACTED]"),
    (re.compile(r"(?i)\b(api[_-]?key|token|password|secret|authorization)\s*[:=]\s*([^\s,;]+)"), r"\1=[REDACTED]"),
)
_MAX_TEXT = 2048
_MAX_ITEMS = 32
_MAX_TOOLS = 500
_MAX_MATCHES = 10
_STOP_WORDS = frozenset({
    "a", "an", "and", "as", "at", "be", "by", "for", "from", "in", "into",
    "is", "it", "of", "on", "or", "the", "to", "with", "and", "my", "our",
})


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _text(value: str, label: str, limit: int = _MAX_TEXT) -> str:
    candidate = str(value or "").strip()
    for pattern, replacement in _SECRET_PATTERNS:
        candidate = pattern.sub(replacement, candidate)
    if not candidate or len(candidate) > limit or any(ord(char) < 32 and char not in "\t\n\r" for char in candidate):
        raise ValueError(f"{label} must be non-empty and within its text bound.")
    return candidate


def _tokens(value: str) -> set[str]:
    return {
        token for token in _TOKEN_RE.findall(str(value or "").casefold().replace("_", " "))
        if len(token) > 1 and token not in _STOP_WORDS
    }


def _items(values: Sequence[str], label: str, *, required: bool = False) -> tuple[str, ...]:
    if not isinstance(values, (tuple, list)):
        raise TypeError(f"{label} must be a sequence of strings.")
    if len(values) > _MAX_ITEMS or (required and not values):
        raise ValueError(f"{label} must contain 1..{_MAX_ITEMS} entries." if required else f"{label} exceeds {_MAX_ITEMS} entries.")
    normalized = tuple(_text(value, label, 256) for value in values)
    if len(set(item.casefold() for item in normalized)) != len(normalized):
        raise ValueError(f"{label} must not contain duplicates.")
    return normalized


@dataclass(frozen=True)
class CapabilitySpec:
    request_id: str
    user_outcome: str
    trigger: str
    required_operations: tuple[str, ...]
    inputs: tuple[str, ...]
    outputs: tuple[str, ...]
    permission_requirements: tuple[str, ...]
    data_scope: tuple[str, ...]
    external_services: tuple[str, ...]
    dependencies: tuple[str, ...]
    threat_considerations: tuple[str, ...]
    acceptance_criteria: tuple[str, ...]

    def __post_init__(self) -> None:
        request_id = str(self.request_id or "").strip()
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}", request_id):
            raise ValueError("request_id must be a bounded identifier.")
        object.__setattr__(self, "user_outcome", _text(self.user_outcome, "user_outcome"))
        object.__setattr__(self, "trigger", _text(self.trigger, "trigger", 512))
        for field_name, required in (
            ("required_operations", False),
            ("inputs", False),
            ("outputs", False),
            ("permission_requirements", False),
            ("data_scope", False),
            ("external_services", False),
            ("dependencies", False),
            ("threat_considerations", False),
            ("acceptance_criteria", False),
        ):
            object.__setattr__(self, field_name, _items(getattr(self, field_name), field_name, required=required))


@dataclass(frozen=True)
class ExistingToolDescriptor:
    name: str
    description: str
    categories: tuple[str, ...]
    parameter_names: tuple[str, ...]
    access_level: int
    permission: int
    backend: str

    def __post_init__(self) -> None:
        object.__setattr__(self, "name", _text(self.name, "tool name", 128))
        object.__setattr__(self, "description", _text(self.description, "tool description"))
        object.__setattr__(self, "categories", _items(self.categories, "tool categories"))
        object.__setattr__(self, "parameter_names", _items(self.parameter_names, "tool parameter names"))
        if isinstance(self.access_level, bool) or not isinstance(self.access_level, int) or not 1 <= self.access_level <= 5:
            raise ValueError("tool access_level must be an integer from 1 to 5.")
        if isinstance(self.permission, bool) or not isinstance(self.permission, int) or not 0 <= self.permission <= 5:
            raise ValueError("tool permission must be an integer from 0 to 5.")
        object.__setattr__(self, "backend", _text(self.backend or "unspecified", "tool backend", 128))


@dataclass(frozen=True)
class CapabilityMatch:
    tool_name: str
    score: float
    matched_operations: tuple[str, ...]
    unmatched_operations: tuple[str, ...]
    matched_inputs: tuple[str, ...]
    matched_outputs: tuple[str, ...]
    tool_categories: tuple[str, ...]
    parameter_names: tuple[str, ...]
    access_level: int
    permission: int
    backend: str

    def to_dict(self) -> dict[str, Any]:
        return {
            "tool_name": self.tool_name,
            "score": round(self.score, 4),
            "matched_operations": list(self.matched_operations),
            "unmatched_operations": list(self.unmatched_operations),
            "matched_inputs": list(self.matched_inputs),
            "matched_outputs": list(self.matched_outputs),
            "tool_categories": list(self.tool_categories),
            "parameter_names": list(self.parameter_names),
            "access_level": self.access_level,
            "permission": self.permission,
            "backend": self.backend,
        }


@dataclass(frozen=True)
class CapabilityGapReport:
    report_id: str
    request_id: str
    decision: CapabilityDecision
    availability_status: AvailabilityStatus
    inventory_scope: str
    inventory_count: int
    inventory_complete: bool
    matches: tuple[CapabilityMatch, ...]
    unmatched_operations: tuple[str, ...]
    approval_required: bool
    approval_items: tuple[str, ...]
    reasons: tuple[str, ...]
    created_at: str

    def to_dict(self) -> dict[str, Any]:
        return {
            "schema_version": "1.0",
            "report_id": self.report_id,
            "request_id": self.request_id,
            "decision": self.decision,
            "availability_status": self.availability_status,
            "inventory_scope": self.inventory_scope,
            "inventory_count": self.inventory_count,
            "inventory_complete": self.inventory_complete,
            "matches": [item.to_dict() for item in self.matches],
            "unmatched_operations": list(self.unmatched_operations),
            "approval_required": self.approval_required,
            "approval_items": list(self.approval_items),
            "reasons": list(self.reasons),
            "created_at": self.created_at,
        }


class CapabilityGapAnalyzer:
    """Compare a structured request with the current tool registry; never writes or grants access."""

    def analyze(self, spec: CapabilitySpec, tool_registry) -> CapabilityGapReport:
        if not isinstance(spec, CapabilitySpec):
            raise TypeError("spec must be a CapabilitySpec.")
        list_tools = getattr(tool_registry, "all", None)
        if not callable(list_tools):
            raise TypeError("tool_registry must expose a read-only all() inventory.")
        raw_tools = list(list_tools())
        if len(raw_tools) > _MAX_TOOLS:
            raise ValueError(f"Tool inventory exceeds the {_MAX_TOOLS}-tool limit.")
        descriptors = tuple(self._describe_tool(tool) for tool in raw_tools)
        names = [item.name.casefold() for item in descriptors]
        if len(set(names)) != len(names):
            raise ValueError("Tool inventory contains duplicate names.")

        matches: list[CapabilityMatch] = []
        for tool in descriptors:
            corpus = " ".join((tool.name, tool.description, *tool.categories, *tool.parameter_names))
            tool_tokens = _tokens(corpus)
            name_tokens = _tokens(tool.name)
            matched_operations = tuple(
                operation for operation in spec.required_operations
                if self._operation_match(operation, name_tokens, tool_tokens)
            )
            unmatched_operations = tuple(
                operation for operation in spec.required_operations if operation not in matched_operations
            )
            matched_inputs = tuple(
                field for field in spec.inputs if self._field_match(field, tool.parameter_names, tool_tokens)
            )
            matched_outputs = tuple(
                field for field in spec.outputs if self._field_match(field, tool.parameter_names, tool_tokens)
            )
            operation_coverage = len(matched_operations) / max(1, len(spec.required_operations))
            input_coverage = len(matched_inputs) / max(1, len(spec.inputs)) if spec.inputs else 0.0
            output_coverage = len(matched_outputs) / max(1, len(spec.outputs)) if spec.outputs else 0.0
            request_tokens = _tokens(" ".join((spec.user_outcome, spec.trigger, *spec.required_operations, *spec.outputs)))
            text_overlap = len(request_tokens & tool_tokens) / max(1, len(request_tokens))
            score = (
                0.60 * operation_coverage
                + 0.15 * input_coverage
                + 0.15 * output_coverage
                + 0.10 * min(1.0, text_overlap * 2.0)
            )
            if score >= 0.10:
                matches.append(CapabilityMatch(
                    tool_name=tool.name,
                    score=min(1.0, score),
                    matched_operations=matched_operations,
                    unmatched_operations=unmatched_operations,
                    matched_inputs=matched_inputs,
                    matched_outputs=matched_outputs,
                    tool_categories=tool.categories,
                    parameter_names=tool.parameter_names,
                    access_level=tool.access_level,
                    permission=tool.permission,
                    backend=tool.backend,
                ))
        matches.sort(key=lambda item: (-item.score, item.tool_name.casefold()))
        matched = {
            operation for item in matches for operation in item.matched_operations
        }
        unmatched = tuple(operation for operation in spec.required_operations if operation not in matched)
        best_score = matches[0].score if matches else 0.0
        matches = matches[:_MAX_MATCHES]
        if not spec.acceptance_criteria or not spec.required_operations:
            decision: CapabilityDecision = "NEEDS_CLARIFICATION"
            reasons = ("CAPABILITY_SPEC_INCOMPLETE",)
        elif not matches:
            decision = "POTENTIAL_GAP"
            reasons = ("NO_LEXICAL_TOOL_MATCH_FOUND", "ABSENCE_NOT_PROVEN")
        elif not unmatched and best_score >= 0.65:
            decision = "REUSE_CANDIDATE"
            reasons = ("ALL_REQUIRED_OPERATIONS_HAVE_TOOL_MATCHES", "OWNER_REVIEW_REQUIRED")
        elif matched:
            decision = "PARTIAL_REUSE"
            reasons = ("SOME_OPERATIONS_HAVE_TOOL_MATCHES", "UNMATCHED_OPERATIONS_REMAIN")
        else:
            decision = "POTENTIAL_GAP"
            reasons = ("LOW_CONFIDENCE_TOOL_MATCHES", "ABSENCE_NOT_PROVEN")

        approval_items = tuple(
            [f"permission:{item}" for item in spec.permission_requirements]
            + [f"external_service:{item}" for item in spec.external_services]
            + [f"dependency:{item}" for item in spec.dependencies]
            + [f"data_scope:{item}" for item in spec.data_scope]
        )
        approval_required = bool(approval_items)
        return CapabilityGapReport(
            report_id=f"capability-gap:{uuid.uuid4().hex}",
            request_id=spec.request_id,
            decision=decision,
            availability_status="NOT_IMPLEMENTED",
            inventory_scope="CURRENT_TOOL_REGISTRY",
            inventory_count=len(descriptors),
            inventory_complete=True,
            matches=tuple(matches),
            unmatched_operations=unmatched,
            approval_required=approval_required,
            approval_items=approval_items,
            reasons=reasons,
            created_at=_now(),
        )

    @staticmethod
    def _operation_match(operation: str, name_tokens: set[str], tool_tokens: set[str]) -> bool:
        tokens = _tokens(operation)
        if not tokens:
            return False
        overlap = tokens & tool_tokens
        if len(tokens) == 1:
            return bool(tokens & name_tokens)
        return len(overlap) / len(tokens) >= 0.75

    @staticmethod
    def _field_match(field: str, parameter_names: Sequence[str], tool_tokens: set[str]) -> bool:
        field_tokens = _tokens(field)
        parameter_tokens = set().union(*(_tokens(name) for name in parameter_names)) if parameter_names else set()
        return bool(field_tokens & (parameter_tokens | tool_tokens))

    @staticmethod
    def _describe_tool(tool: Any) -> ExistingToolDescriptor:
        params = getattr(tool, "params", ())
        parameter_names = tuple(str(getattr(param, "name", "")) for param in params if getattr(param, "name", None))
        return ExistingToolDescriptor(
            name=str(getattr(tool, "name", "")),
            description=str(getattr(tool, "description", "")),
            categories=tuple(str(item) for item in getattr(tool, "categories", ())),
            parameter_names=parameter_names,
            access_level=int(getattr(tool, "level", 1)),
            permission=int(getattr(tool, "permission", 0)),
            backend=str(getattr(tool, "backend", "") or "unspecified"),
        )


__all__ = [
    "CapabilityDecision",
    "CapabilityGapAnalyzer",
    "CapabilityGapReport",
    "CapabilityMatch",
    "CapabilitySpec",
    "ExistingToolDescriptor",
]
