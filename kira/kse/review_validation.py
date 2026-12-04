"""Evidence-based validation, deduplication and prioritization for KSE-13.2."""
from __future__ import annotations

import hashlib
import math
import re
import uuid
from dataclasses import dataclass
from datetime import datetime, timezone
from typing import Any, Literal, Mapping, Sequence

from .self_review import SelfReviewReport

EvidenceType = Literal["SOURCE", "INDEX_CONTEXT", "TEST_SOURCE", "TEST_RESULT", "CALL_SITE", "CONTRACT", "FAULT"]
EvidenceRelation = Literal["SUPPORTS", "CONTRADICTS", "NEUTRAL"]
AssessmentStatus = Literal["CONFIRMED", "LIKELY", "HYPOTHESIS", "REFUTED"]
Priority = Literal["P0", "P1", "P2", "P3"]

_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")
_SHA_RE = re.compile(r"^[a-fA-F0-9]{64}$")
_WORD_RE = re.compile(r"[\w]+", re.UNICODE)
_SEVERITY_WEIGHT = {"CRITICAL": 1.0, "HIGH": 0.8, "MEDIUM": 0.6, "LOW": 0.35, "INFO": 0.1}
_MAX_EVIDENCE_PER_FINDING = 128
_MAX_ASSESSMENTS = 100


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _identifier(value: str, label: str) -> str:
    candidate = str(value or "").strip()
    if not _ID_RE.fullmatch(candidate):
        raise ValueError(f"{label} must be a bounded identifier.")
    return candidate


@dataclass(frozen=True)
class ReviewEvidence:
    ref_id: str
    kind: str
    revision: str
    sha256: str
    uri: str
    evidence_type: EvidenceType
    relation: EvidenceRelation
    verified: bool = True

    def __post_init__(self) -> None:
        object.__setattr__(self, "ref_id", _identifier(self.ref_id, "evidence ref_id"))
        if self.kind not in {"log", "file", "commit", "tool_result", "validation", "event", "metric"}:
            raise ValueError("Unsupported evidence reference kind.")
        _identifier(self.revision, "evidence revision")
        if not _SHA_RE.fullmatch(self.sha256):
            raise ValueError("Evidence SHA-256 is invalid.")
        if not self.uri or len(self.uri) > 2048 or any(ord(char) < 32 for char in self.uri):
            raise ValueError("Evidence URI is invalid.")
        if self.evidence_type not in {"SOURCE", "INDEX_CONTEXT", "TEST_SOURCE", "TEST_RESULT", "CALL_SITE", "CONTRACT", "FAULT"}:
            raise ValueError("Unsupported evidence type.")
        if self.relation not in {"SUPPORTS", "CONTRADICTS", "NEUTRAL"}:
            raise ValueError("Unsupported evidence relation.")
        if not isinstance(self.verified, bool):
            raise TypeError("verified must be boolean.")
        allowed_kinds = {
            "SOURCE": {"file"},
            "INDEX_CONTEXT": {"event"},
            "TEST_SOURCE": {"file"},
            "CALL_SITE": {"file"},
            "CONTRACT": {"file"},
            "TEST_RESULT": {"validation", "tool_result"},
            "FAULT": {"log", "event", "metric"},
        }
        if self.kind not in allowed_kinds[self.evidence_type]:
            raise ValueError("Evidence type and reference kind do not match.")


@dataclass(frozen=True)
class RiskFactors:
    impact: float
    exploitability: float
    regression_risk: float

    def __post_init__(self) -> None:
        for name, value in (
            ("impact", self.impact),
            ("exploitability", self.exploitability),
            ("regression_risk", self.regression_risk),
        ):
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                raise ValueError(f"{name} must be numeric.")
            if not math.isfinite(float(value)) or not 0.0 <= float(value) <= 1.0:
                raise ValueError(f"{name} must be finite and between 0 and 1.")


@dataclass(frozen=True)
class FindingAssessment:
    fingerprint: str
    finding_ids: tuple[str, ...]
    status: AssessmentStatus
    severity: str
    confidence: float
    priority_score: float
    priority: Priority
    evidence_refs: tuple[dict[str, str], ...]
    evidence_types: tuple[str, ...]
    affected_paths: tuple[str, ...]
    affected_symbols: tuple[str, ...]
    conflicting_evidence: bool
    rationale: tuple[str, ...]

    def to_dict(self) -> dict[str, Any]:
        return {
            "fingerprint": self.fingerprint,
            "finding_ids": list(self.finding_ids),
            "status": self.status,
            "severity": self.severity,
            "confidence": round(self.confidence, 4),
            "priority_score": round(self.priority_score, 2),
            "priority": self.priority,
            "evidence_refs": [dict(item) for item in self.evidence_refs],
            "evidence_types": list(self.evidence_types),
            "affected_paths": list(self.affected_paths),
            "affected_symbols": list(self.affected_symbols),
            "conflicting_evidence": self.conflicting_evidence,
            "rationale": list(self.rationale),
        }


@dataclass(frozen=True)
class ReviewValidationReport:
    report_id: str
    source_revision: str
    source_review_id: str
    status: Literal["COMPLETE", "PARTIAL"]
    assessments: tuple[FindingAssessment, ...]
    input_finding_count: int
    deduplicated_finding_count: int
    correlation_id: str
    created_at: str
    ignored_evidence_count: int

    def to_dict(self) -> dict[str, Any]:
        return {
            "schema_version": "1.0",
            "report_id": self.report_id,
            "source_revision": self.source_revision,
            "source_review_id": self.source_review_id,
            "status": self.status,
            "assessments": [item.to_dict() for item in self.assessments],
            "input_finding_count": self.input_finding_count,
            "deduplicated_finding_count": self.deduplicated_finding_count,
            "correlation_id": self.correlation_id,
            "created_at": self.created_at,
            "ignored_evidence_count": self.ignored_evidence_count,
        }


@dataclass
class _FindingGroup:
    fingerprint: str
    findings: list[dict[str, Any]]
    evidence: dict[tuple[str, str, str], ReviewEvidence]
    source_present: bool = False


class FindingValidationService:
    """Validate evidence, collapse duplicates and calculate deterministic priorities."""

    def __init__(self, evidence_verifier=None) -> None:
        if evidence_verifier is not None and not callable(evidence_verifier):
            raise TypeError("evidence_verifier must be callable.")
        self._evidence_verifier = evidence_verifier

    def assess(
        self,
        report: SelfReviewReport,
        snapshot,
        *,
        evidence_by_finding: Mapping[str, Sequence[ReviewEvidence]] | None = None,
        risk_by_finding: Mapping[str, RiskFactors] | None = None,
        current_revision: str,
        correlation_id: str | None = None,
    ) -> ReviewValidationReport:
        if not isinstance(report, SelfReviewReport):
            raise TypeError("report must be a KSE SelfReviewReport.")
        from .introspection import IndexSnapshot

        if not isinstance(snapshot, IndexSnapshot):
            raise TypeError("snapshot must be a KSE-02 IndexSnapshot.")
        revision = _identifier(report.source_revision, "review source revision")
        source_review_id = _identifier(report.review_id, "source review ID")
        report_correlation = _identifier(report.correlation_id, "source review correlation ID")
        if len(report.reviewed_paths) > 100 or len(set(report.reviewed_paths)) != len(report.reviewed_paths):
            raise ValueError("Source review path scope is invalid.")
        if _identifier(current_revision, "current revision") != revision:
            raise ValueError("Finding validation requires the current source revision.")
        if (
            snapshot.source_revision != revision
            or snapshot.snapshot_id != report.index_snapshot_id
            or not _SHA_RE.fullmatch(snapshot.snapshot_id)
        ):
            raise ValueError("Review report and KSE-02 evidence snapshot do not match.")
        if len(report.findings) > _MAX_ASSESSMENTS:
            raise ValueError("Source review exceeds the finding validation limit.")

        findings = list(report.findings)
        for item in findings:
            self._validate_finding(item)
            if item.get("source_revision") != revision:
                raise ValueError("Finding source revision differs from its review report.")
            if _identifier(str(item.get("correlation_id", "")), "finding correlation ID") != report_correlation:
                raise ValueError("Finding correlation ID differs from its review report.")
        finding_ids = {
            _identifier(str(item.get("finding_id", "")), "finding_id")
            for item in findings
        }
        if len(finding_ids) != len(findings):
            raise ValueError("Source review contains duplicate finding IDs.")
        evidence_map = dict(evidence_by_finding or {})
        risk_map = dict(risk_by_finding or {})
        unknown_evidence = set(evidence_map) - finding_ids
        unknown_risk = set(risk_map) - finding_ids
        if unknown_evidence or unknown_risk:
            raise ValueError("Evidence or risk factors refer to unknown finding IDs.")

        for finding_id, risk in risk_map.items():
            if not isinstance(risk, RiskFactors):
                raise TypeError(f"Risk factors for {finding_id} must be RiskFactors.")
        groups: dict[str, _FindingGroup] = {}
        ignored_evidence_count = 0
        for finding in findings:
            finding_id = str(finding["finding_id"])
            source_refs = self._source_evidence(finding, snapshot, revision, report.reviewed_paths)
            supplied = list(evidence_map.get(finding_id, ()))
            if len(supplied) + len(source_refs) > _MAX_EVIDENCE_PER_FINDING:
                raise ValueError("Finding evidence count exceeds the supported bound.")
            valid_evidence = list(source_refs)
            for evidence in supplied:
                if not isinstance(evidence, ReviewEvidence):
                    raise TypeError("Evidence values must be ReviewEvidence objects.")
                accepted = False
                if evidence.evidence_type not in {"SOURCE", "INDEX_CONTEXT"} and evidence.verified and evidence.revision == revision and self._evidence_verifier is not None:
                    try:
                        accepted = bool(self._evidence_verifier(evidence, snapshot, finding))
                    except Exception:
                        accepted = False
                if accepted:
                    valid_evidence.append(evidence)
                else:
                    ignored_evidence_count += 1
            fingerprint = self._fingerprint(finding)
            group = groups.setdefault(
                fingerprint,
                _FindingGroup(fingerprint, [], {}),
            )
            group.findings.append(finding)
            for evidence in valid_evidence:
                key = (evidence.ref_id, evidence.sha256, evidence.uri)
                group.evidence[key] = evidence
                if evidence.evidence_type == "SOURCE":
                    group.source_present = True

        if len(groups) > _MAX_ASSESSMENTS:
            raise ValueError("Deduplicated assessment count exceeds the supported bound.")

        risk_fallback = RiskFactors(impact=0.5, exploitability=0.5, regression_risk=0.5)
        assessments: list[FindingAssessment] = []
        for group in groups.values():
            assessments.append(self._assess_group(group, risk_map, risk_fallback))
        assessments.sort(key=lambda item: (-item.priority_score, item.fingerprint))
        now = _now()
        correlation = _identifier(correlation_id or report_correlation, "correlation_id")
        return ReviewValidationReport(
            report_id=f"review-validation:{uuid.uuid4().hex}",
            source_revision=revision,
            source_review_id=source_review_id,
            status="COMPLETE" if report.coverage_complete else "PARTIAL",
            assessments=tuple(assessments),
            input_finding_count=len(findings),
            deduplicated_finding_count=len(findings) - len(assessments),
            correlation_id=correlation,
            created_at=now,
            ignored_evidence_count=ignored_evidence_count,
        )

    @staticmethod
    def _validate_finding(finding: Mapping[str, Any]) -> None:
        if not isinstance(finding, Mapping):
            raise TypeError("Each review finding must be a mapping.")
        _identifier(str(finding.get("finding_id", "")), "finding_id")
        _identifier(str(finding.get("correlation_id", "")), "finding correlation ID")
        if finding.get("severity") not in _SEVERITY_WEIGHT:
            raise ValueError("Finding severity is invalid.")
        if finding.get("status") not in {"CONFIRMED", "LIKELY", "HYPOTHESIS", "REFUTED"}:
            raise ValueError("Finding status is invalid.")
        confidence = finding.get("confidence")
        if isinstance(confidence, bool) or not isinstance(confidence, (int, float)):
            raise ValueError("Finding confidence must be numeric.")
        if not math.isfinite(float(confidence)) or not 0.0 <= float(confidence) <= 1.0:
            raise ValueError("Finding confidence must be finite and between 0 and 1.")
        if not str(finding.get("summary") or "").strip() or len(str(finding["summary"])) > 1024:
            raise ValueError("Finding summary is invalid.")
        refs = finding.get("evidence_refs", ())
        if not isinstance(refs, (list, tuple)) or len(refs) > _MAX_EVIDENCE_PER_FINDING:
            raise ValueError("Finding evidence references are invalid.")
        if any(not isinstance(ref, Mapping) for ref in refs):
            raise ValueError("Finding evidence reference contains an invalid entry.")
        for field_name, limit in (("affected_paths", 32), ("affected_symbols", 64)):
            values = finding.get(field_name, ())
            if not isinstance(values, (list, tuple)) or len(values) > limit:
                raise ValueError(f"Finding {field_name} is invalid.")
            if any(not isinstance(value, str) or not value.strip() for value in values):
                raise ValueError(f"Finding {field_name} contains an invalid entry.")

    @staticmethod
    def _source_evidence(finding: Mapping[str, Any], snapshot, revision: str, reviewed_paths: Sequence[str]) -> list[ReviewEvidence]:
        evidence: list[ReviewEvidence] = []
        indexed = {item.path: item for item in snapshot.files}
        if len(indexed) != len(snapshot.files):
            raise ValueError("KSE-02 snapshot contains duplicate source paths.")
        reviewed = set(reviewed_paths)
        for ref in finding.get("evidence_refs", ()):
            if not isinstance(ref, Mapping) or ref.get("revision") != revision:
                continue
            digest = str(ref.get("sha256") or "")
            uri = str(ref.get("uri") or "")
            if ref.get("kind") == "file":
                match = re.fullmatch(r"repo://(.+)#L([1-9][0-9]*)-L([1-9][0-9]*)", uri)
                if not match:
                    continue
                path, first, last = match.groups()
                file = indexed.get(path)
                if (
                    file is None
                    or path not in reviewed
                    or (finding.get("affected_paths") and path not in finding.get("affected_paths", ()))
                    or file.sha256.lower() != digest.lower()
                    or int(last) < int(first)
                    or int(last) - int(first) > 500
                ):
                    continue
                evidence.append(ReviewEvidence(
                    ref_id=str(ref.get("ref_id") or ""),
                    kind="file",
                    revision=revision,
                    sha256=digest,
                    uri=uri,
                    evidence_type="SOURCE",
                    relation="NEUTRAL",
                    verified=True,
                ))
            elif (
                ref.get("kind") == "event"
                and uri == f"kse-index://{snapshot.snapshot_id}"
                and digest == snapshot.snapshot_id
            ):
                evidence.append(ReviewEvidence(
                    ref_id=str(ref.get("ref_id") or ""),
                    kind="event",
                    revision=revision,
                    sha256=digest,
                    uri=uri,
                    evidence_type="INDEX_CONTEXT",
                    relation="NEUTRAL",
                    verified=True,
                ))
        return evidence

    @staticmethod
    def _fingerprint(finding: Mapping[str, Any]) -> str:
        paths = sorted(str(path).casefold() for path in finding.get("affected_paths", ()) if path)
        symbols = sorted(str(symbol).casefold() for symbol in finding.get("affected_symbols", ()) if symbol)
        summary = " ".join(_WORD_RE.findall(str(finding.get("summary") or "").casefold()))
        if not paths:
            paths = ["<unanchored>"]
        canonical = "\0".join(("|".join(paths), "|".join(symbols), summary))
        return hashlib.sha256(canonical.encode("utf-8")).hexdigest()

    @staticmethod
    def _assess_group(
        group: _FindingGroup,
        risk_map: Mapping[str, RiskFactors],
        fallback: RiskFactors,
    ) -> FindingAssessment:
        findings = group.findings
        evidence = tuple(group.evidence.values())
        supports = [item for item in evidence if item.relation == "SUPPORTS"]
        contradicts = [item for item in evidence if item.relation == "CONTRADICTS"]
        conflicts = bool(supports and contradicts)
        has_independent_support = any(
            item.evidence_type in {"TEST_RESULT", "FAULT"} for item in supports
        )
        original_statuses = {str(item.get("status", "HYPOTHESIS")) for item in findings}
        if not group.source_present:
            status: AssessmentStatus = "HYPOTHESIS"
        elif contradicts and not supports:
            status = "REFUTED"
        elif conflicts:
            status = "LIKELY"
        elif has_independent_support:
            status = "CONFIRMED"
        elif supports:
            status = "LIKELY"
        elif original_statuses == {"HYPOTHESIS"}:
            status = "HYPOTHESIS"
        elif original_statuses == {"REFUTED"}:
            status = "REFUTED"
        else:
            status = "LIKELY"

        severity = max(
            (str(item.get("severity", "INFO")) for item in findings),
            key=lambda value: _SEVERITY_WEIGHT.get(value, 0.0),
        )
        confidence_values = [
            float(item.get("confidence", 0.0))
            for item in findings
            if isinstance(item.get("confidence", 0.0), (int, float))
            and not isinstance(item.get("confidence", 0.0), bool)
            and math.isfinite(float(item.get("confidence", 0.0)))
        ]
        confidence = max(confidence_values, default=0.0)
        confidence = min(0.99, max(0.0, confidence + 0.04 * min(len(supports), 3) - 0.12 * min(len(contradicts), 2)))
        # Cap after the evidence bonus: without a source anchor it must not be exceeded.
        if not group.source_present:
            confidence = min(confidence, 0.35)

        ids = [str(item["finding_id"]) for item in findings]
        risks = [risk_map.get(finding_id, fallback) for finding_id in ids]
        impact = max(item.impact for item in risks)
        exploitability = max(item.exploitability for item in risks)
        regression_risk = max(item.regression_risk for item in risks)
        severity_score = _SEVERITY_WEIGHT.get(severity, 0.0)
        score = 100.0 * (
            0.25 * severity_score
            + 0.25 * impact
            + 0.20 * exploitability
            + 0.20 * confidence
            + 0.10 * regression_risk
        )
        priority: Priority = "P0" if score >= 85 else "P1" if score >= 70 else "P2" if score >= 45 else "P3"

        references: dict[tuple[str, str, str], dict[str, str]] = {}
        for item in evidence:
            references[(item.ref_id, item.sha256, item.uri)] = {
                "ref_id": item.ref_id,
                "kind": item.kind,
                "revision": item.revision,
                "sha256": item.sha256,
                "uri": item.uri,
            }
        if len(references) > _MAX_EVIDENCE_PER_FINDING:
            raise ValueError("Merged duplicate evidence exceeds the supported bound.")

        paths = sorted({
            str(path) for finding in findings for path in finding.get("affected_paths", ()) if path
        })
        symbols = sorted({
            str(symbol) for finding in findings for symbol in finding.get("affected_symbols", ()) if symbol
        })
        rationale = []
        if not group.source_present:
            rationale.append("SOURCE_EVIDENCE_MISSING")
        else:
            rationale.append("SOURCE_REVISION_MATCHED")
        if has_independent_support:
            rationale.append("INDEPENDENT_TEST_OR_FAULT_SUPPORT")
        if contradicts:
            rationale.append("CONTRADICTING_EVIDENCE_PRESENT")
        if len(findings) > 1:
            rationale.append("CORRELATED_DUPLICATES_MERGED")
        if status == "HYPOTHESIS":
            rationale.append("NOT_CONFIRMED")
        return FindingAssessment(
            fingerprint=group.fingerprint,
            finding_ids=tuple(sorted(ids)),
            status=status,
            severity=severity,
            confidence=confidence,
            priority_score=score,
            priority=priority,
            evidence_refs=tuple(references.values()),
            evidence_types=tuple(sorted({item.evidence_type for item in evidence})),
            affected_paths=tuple(paths),
            affected_symbols=tuple(symbols),
            conflicting_evidence=conflicts,
            rationale=tuple(rationale),
        )


__all__ = [
    "FindingAssessment",
    "FindingValidationService",
    "Priority",
    "ReviewEvidence",
    "ReviewValidationReport",
    "RiskFactors",
]
