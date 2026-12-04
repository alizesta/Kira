"""KSE-07.1 repair fault taxonomy and evidence thresholds.

Pure policy: classifies a diagnosed fault and never executes a repair. Anything
unknown, ambiguous or under-evidenced stays report-only.
"""
from __future__ import annotations

import math
import re
from dataclasses import dataclass
from types import MappingProxyType
from typing import Literal, Mapping, Sequence

FaultClass = Literal[
    "GENERATED_CACHE_CORRUPT",
    "DERIVED_INDEX_STALE",
    "CACHE_METADATA_INVALID",
    "WORKER_CRASH_RECOVERABLE",
    "CONFIG_SCHEMA_MISMATCH",
]
RepairDecision = Literal["REPORT_ONLY", "REPAIR_ELIGIBLE"]

_SHA_RE = re.compile(r"^[a-fA-F0-9]{64}$")


@dataclass(frozen=True)
class RepairClassPolicy:
    fault_class: FaultClass
    detector: str
    reason_codes: frozenset[str]
    required_evidence: frozenset[str]
    min_confidence: float
    min_occurrences: int
    preconditions: frozenset[str]
    escalation: str


def _policy(fault_class, detector, reasons, evidence, confidence, occurrences, preconditions, escalation):
    return RepairClassPolicy(
        fault_class, detector, frozenset(reasons), frozenset(evidence),
        confidence, occurrences, frozenset(preconditions), escalation,
    )


REPAIR_POLICIES: Mapping[str, RepairClassPolicy] = MappingProxyType({
    item.fault_class: item for item in (
        _policy("GENERATED_CACHE_CORRUPT", "cache_integrity",
                {"CACHE_MISSING", "CACHE_CORRUPT"}, {"integrity_check", "source_available"},
                0.95, 2, {"path_is_generated_cache", "no_user_data", "regenerable"},
                "Report the cache path class and failed integrity check."),
        _policy("DERIVED_INDEX_STALE", "index_freshness",
                {"INDEX_STALE"}, {"revision_mismatch", "source_available"},
                0.95, 1, {"index_is_derived", "clean_source_revision", "regenerable"},
                "Report indexed and current revisions."),
        _policy("CACHE_METADATA_INVALID", "cache_metadata_schema",
                {"CACHE_METADATA_INVALID"}, {"schema_validation", "source_available"},
                0.95, 2, {"metadata_is_non_secret", "no_user_data", "regenerable"},
                "Report schema violations without metadata values."),
        _policy("WORKER_CRASH_RECOVERABLE", "worker_liveness",
                {"PROBE_WORKER_EXITED", "WORKER_CRASHED"}, {"exit_record", "restart_history"},
                0.90, 1, {"worker_is_stateless", "restart_budget_available", "no_unknown_outcome"},
                "Report exit evidence and restart count."),
        _policy("CONFIG_SCHEMA_MISMATCH", "config_schema_version",
                {"CONFIG_SCHEMA_MISMATCH"}, {"schema_validation", "migration_registered"},
                1.0, 1, {"migration_reversible", "backup_verified", "owner_approved"},
                "Request owner review with source and target schema versions."),
    )
})


@dataclass(frozen=True)
class FaultSignature:
    fault_id: str
    component_id: str
    reason_code: str
    confidence: float
    occurrence_count: int
    active: bool


@dataclass(frozen=True)
class RepairEvidence:
    fault_id: str
    evidence_type: str
    sha256: str
    reproducible: bool


@dataclass(frozen=True)
class RepairAssessment:
    fault_id: str
    decision: RepairDecision
    fault_class: FaultClass | None
    reasons: tuple[str, ...]
    escalation: str


def assess_fault(
    fault: FaultSignature,
    evidence: Sequence[RepairEvidence] = (),
    satisfied_preconditions: Sequence[str] = (),
) -> RepairAssessment:
    """Eligibility only; it grants no capability and performs no write."""
    matches = [p for p in REPAIR_POLICIES.values() if fault.reason_code in p.reason_codes]
    if len(matches) != 1:
        reason = "AMBIGUOUS_FAULT" if matches else "UNKNOWN_FAULT"
        return RepairAssessment(fault.fault_id, "REPORT_ONLY", None, (reason,), "Report to owner.")
    policy = matches[0]
    reasons: list[str] = []
    if not fault.active:
        reasons.append("FAULT_NOT_ACTIVE")
    if not math.isfinite(fault.confidence) or not policy.min_confidence <= fault.confidence <= 1.0:
        reasons.append("CONFIDENCE_BELOW_THRESHOLD")
    if fault.occurrence_count < policy.min_occurrences:
        reasons.append("INSUFFICIENT_OCCURRENCES")
    proven = {
        item.evidence_type for item in evidence
        if item.fault_id == fault.fault_id and item.reproducible is True
        and _SHA_RE.fullmatch(item.sha256)
    }
    reasons.extend(f"MISSING_EVIDENCE:{name}" for name in sorted(policy.required_evidence - proven))
    missing = policy.preconditions - set(satisfied_preconditions)
    reasons.extend(f"UNMET_PRECONDITION:{name}" for name in sorted(missing))
    if reasons:
        return RepairAssessment(fault.fault_id, "REPORT_ONLY", policy.fault_class, tuple(reasons), policy.escalation)
    return RepairAssessment(
        fault.fault_id, "REPAIR_ELIGIBLE", policy.fault_class, ("THRESHOLDS_MET",), policy.escalation,
    )


__all__ = [
    "FaultClass", "FaultSignature", "REPAIR_POLICIES", "RepairAssessment",
    "RepairClassPolicy", "RepairDecision", "RepairEvidence", "assess_fault",
]
