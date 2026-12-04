"""KSE-09.2 bottleneck diagnosis and optimization proposals.

Proposals come only from measured results that exceed an owner-supplied budget.
Nothing is applied here.
"""
from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Any, Mapping, Sequence


@dataclass(frozen=True)
class Bottleneck:
    metric_id: str
    temperature: str
    unit: str
    observed_p95: float
    budget: float
    ratio: float
    sample_count: int
    revision: str
    origin: str


@dataclass(frozen=True)
class OptimizationProposal:
    """One bounded change; every field is mandatory."""

    bottleneck: Bottleneck
    change_scope: str
    profile_evidence_sha256: str
    expected_p95: float
    regression_risk: str
    measurement_method: str
    rollback: str

    def __post_init__(self) -> None:
        for name in ("change_scope", "regression_risk", "measurement_method", "rollback"):
            value = getattr(self, name)
            if not isinstance(value, str) or not value.strip() or len(value) > 2048:
                raise ValueError(f"{name} must be non-empty bounded text.")
        digest = self.profile_evidence_sha256
        if len(digest) != 64 or any(c not in "0123456789abcdefABCDEF" for c in digest):
            raise ValueError("A profile evidence SHA-256 is required.")
        if not math.isfinite(self.expected_p95) or not 0 <= self.expected_p95 < self.bottleneck.observed_p95:
            raise ValueError("expected_p95 must improve on the observed value.")


def diagnose(report: Mapping[str, Any], budgets: Mapping[tuple[str, str], float]) -> tuple[Bottleneck, ...]:
    """Return over-budget measured metrics, worst first. Unmeasured is never a finding.

    budgets maps (metric_id, temperature) to a p95 limit.
    """
    if report.get("schema_version") != "1.0":
        raise ValueError("Unsupported baseline report.")
    revision = str(report["revision"])
    origin = str(report["environment"]["origin"])
    found = []
    for item in report["results"]:
        budget = budgets.get((item["metric_id"], item["temperature"]))
        observed = item.get("p95")
        if item.get("status") != "MEASURED" or budget is None or observed is None:
            continue
        if not math.isfinite(budget) or budget <= 0:
            raise ValueError("Budgets must be positive finite numbers.")
        if math.isfinite(observed) and observed > budget:
            found.append(Bottleneck(
                item["metric_id"], item["temperature"], item["unit"], observed, budget,
                observed / budget, item["sample_count"], revision, origin,
            ))
    return tuple(sorted(found, key=lambda b: (-b.ratio, b.metric_id, b.temperature)))


def select_proposal(proposals: Sequence[OptimizationProposal]) -> OptimizationProposal | None:
    """One optimization at a time: the one addressing the worst bottleneck."""
    return max(proposals, key=lambda p: p.bottleneck.ratio, default=None)


__all__ = ["Bottleneck", "OptimizationProposal", "diagnose", "select_proposal"]
