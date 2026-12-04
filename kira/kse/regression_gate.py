"""KSE-09.3 same-environment before/after evaluation and regression gate."""
from __future__ import annotations
import hashlib, json, math, re
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any, Mapping, Sequence

_REQUIRED = ("correctness", "reliability", "accessibility", "character_isolation")
_REVISION = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")

@dataclass(frozen=True)
class MetricDelta:
    metric_id: str
    temperature: str
    unit: str
    p50_before: float
    p50_after: float
    p50_change_percent: float
    p95_before: float
    p95_after: float
    p95_change_percent: float
    p99_before: float
    p99_after: float
    p99_change_percent: float
    sample_count_before: int
    sample_count_after: int
    regressed: bool

@dataclass(frozen=True)
class RegressionEvaluation:
    evaluation_id: str
    baseline_revision: str
    candidate_revision: str
    environment: Mapping[str, Any]
    status: str
    reason_codes: tuple[str, ...]
    regression_tolerance_percent: float
    metrics: tuple[MetricDelta, ...]
    guardrails: Mapping[str, str]
    validation_status: str
    evaluation_sha256: str
    def to_dict(self) -> dict[str, Any]:
        return asdict(self)

def _number(value: Any, label: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{label} must be numeric.")
    result = float(value)
    if not math.isfinite(result) or result < 0:
        raise ValueError(f"{label} must be finite and non-negative.")
    return result

def _index(report: Mapping[str, Any], label: str) -> dict[tuple[str, str], Mapping[str, Any]]:
    if report.get("schema_version") != "1.0":
        raise ValueError(f"{label} report schema is unsupported.")
    results = report.get("results")
    if not isinstance(results, Sequence) or isinstance(results, (str, bytes)) or len(results) > 64:
        raise ValueError(f"{label} metric results are invalid.")
    indexed = {}
    for item in results:
        if not isinstance(item, Mapping):
            raise ValueError(f"{label} metric result must be an object.")
        metric, temp = item.get("metric_id"), item.get("temperature")
        if not isinstance(metric, str) or not metric or temp not in {"COLD", "WARM"}:
            raise ValueError(f"{label} metric identity is invalid.")
        key = (metric, temp)
        if key in indexed:
            raise ValueError(f"{label} contains duplicate metric results.")
        indexed[key] = item
    return indexed

def _change(before: float, after: float) -> float:
    if before == 0:
        return 0.0 if after == 0 else 100.0
    return (after - before) / before * 100.0

def evaluate_before_after(
    baseline: Mapping[str, Any], candidate: Mapping[str, Any], *,
    validation_report: Mapping[str, Any] | None,
    guardrails: Mapping[str, Mapping[str, Any] | None],
    regression_tolerance_percent: float = 5.0,
) -> RegressionEvaluation:
    """Only complete, same-environment evidence can pass; no measurements are run here."""
    tolerance = _number(regression_tolerance_percent, "regression tolerance")
    if tolerance > 100:
        raise ValueError("Regression tolerance exceeds 100 percent.")
    before_rev, after_rev = baseline.get("revision"), candidate.get("revision")
    if not isinstance(before_rev, str) or not _REVISION.fullmatch(before_rev):
        raise ValueError("Baseline revision is invalid.")
    if not isinstance(after_rev, str) or not _REVISION.fullmatch(after_rev):
        raise ValueError("Candidate revision is invalid.")
    if before_rev == after_rev:
        raise ValueError("Baseline and candidate revisions must differ.")
    before_env, after_env = baseline.get("environment"), candidate.get("environment")
    if not isinstance(before_env, Mapping) or not isinstance(after_env, Mapping) or dict(before_env) != dict(after_env):
        raise ValueError("Before/after reports must use the exact same environment and origin.")
    before, after = _index(baseline, "Baseline"), _index(candidate, "Candidate")
    if set(before) != set(after):
        raise ValueError("Before/after metric and temperature sets must match.")
    deltas, reasons = [], []
    for metric, temp in sorted(before):
        left, right = before[(metric, temp)], after[(metric, temp)]
        ls, rs = left.get("status"), right.get("status")
        if ls != "MEASURED" or rs != "MEASURED":
            if ls == rs == "UNAVAILABLE":
                reasons.append(f"METRIC_UNAVAILABLE:{metric}:{temp}")
                continue
            raise ValueError(f"Metric availability differs: {metric}/{temp}.")
        if left.get("unit") != right.get("unit"):
            raise ValueError(f"Metric units differ: {metric}/{temp}.")
        counts = (left.get("sample_count"), right.get("sample_count"))
        if any(isinstance(n, bool) or not isinstance(n, int) or n < 2 for n in counts):
            raise ValueError(f"Invalid sample count: {metric}/{temp}.")
        a = {k: _number(left.get(field), f"baseline {field}") for k, field in (("p50","median"),("p95","p95"),("p99","p99"))}
        b = {k: _number(right.get(field), f"candidate {field}") for k, field in (("p50","median"),("p95","p95"),("p99","p99"))}
        changes = {k: _change(a[k], b[k]) for k in a}
        regressed = any(v > tolerance for v in changes.values())
        if regressed:
            reasons.append(f"PERFORMANCE_REGRESSION:{metric}:{temp}")
        deltas.append(MetricDelta(
            metric, temp, str(left["unit"]), a["p50"], b["p50"], changes["p50"],
            a["p95"], b["p95"], changes["p95"], a["p99"], b["p99"], changes["p99"],
            counts[0], counts[1], regressed,
        ))
    if not deltas:
        reasons.append("NO_COMPARABLE_MEASUREMENTS")
    guard_status = {}
    for name in _REQUIRED:
        evidence = guardrails.get(name)
        status = evidence.get("status") if isinstance(evidence, Mapping) else None
        refs = evidence.get("evidence_refs") if isinstance(evidence, Mapping) else None
        valid_refs = (
            isinstance(refs, Sequence) and not isinstance(refs, (str, bytes))
            and len(refs) > 0
            and all(
                isinstance(ref, Mapping)
                and isinstance(ref.get("ref_id"), str) and bool(ref.get("ref_id"))
                and isinstance(ref.get("kind"), str) and bool(ref.get("kind"))
                and isinstance(ref.get("sha256"), str)
                and re.fullmatch(r"[a-fA-F0-9]{64}", ref["sha256"]) is not None
                for ref in refs
            )
        )
        if status == "PASS" and valid_refs:
            guard_status[name] = "PASS"
        elif status == "FAIL":
            guard_status[name] = "FAIL"
            reasons.append(f"GUARDRAIL_FAILED:{name}")
        else:
            guard_status[name] = "BLOCKED"
            reasons.append(f"GUARDRAIL_EVIDENCE_MISSING:{name}")
    validation_status = "MISSING"
    if isinstance(validation_report, Mapping):
        validation_status = str(validation_report.get("status"))
        checks = validation_report.get("checks")
        valid_checks = (
            isinstance(checks, Sequence) and not isinstance(checks, (str, bytes))
            and len(checks) > 0
            and all(
                isinstance(check, Mapping)
                and check.get("status") == "PASS"
                and isinstance(check.get("evidence_refs"), Sequence)
                and not isinstance(check.get("evidence_refs"), (str, bytes))
                and len(check["evidence_refs"]) > 0
                for check in checks
            )
        )
        if validation_status == "PASS" and not valid_checks:
            validation_status = "INVALID_EVIDENCE"
    if validation_status != "PASS":
        reasons.append("VALIDATION_NOT_PASS")
    failed = any(x.startswith(("PERFORMANCE_REGRESSION:", "GUARDRAIL_FAILED:")) for x in reasons)
    blocked = any(x.startswith(("METRIC_UNAVAILABLE:", "GUARDRAIL_EVIDENCE_MISSING:")) for x in reasons) or validation_status != "PASS" or "NO_COMPARABLE_MEASUREMENTS" in reasons
    status = "FAIL" if failed else ("BLOCKED" if blocked else "PASS")
    payload = {
        "schema_version":"1.0", "evaluation_id":"regression-"+hashlib.sha256((before_rev+after_rev).encode()).hexdigest()[:24],
        "baseline_revision":before_rev, "candidate_revision":after_rev, "environment":dict(before_env),
        "status":status, "reason_codes":reasons, "regression_tolerance_percent":tolerance,
        "metrics":[asdict(x) for x in deltas], "guardrails":guard_status, "validation_status":validation_status,
    }
    digest = hashlib.sha256(json.dumps(payload, sort_keys=True, separators=(",",":"), allow_nan=False).encode()).hexdigest()
    return RegressionEvaluation(payload["evaluation_id"], before_rev, after_rev, dict(before_env), status,
        tuple(reasons), tolerance, tuple(deltas), guard_status, validation_status, digest)

def store_evaluation(evaluation: RegressionEvaluation, directory: Path) -> Path:
    data = json.dumps(evaluation.to_dict(), sort_keys=True, indent=2, allow_nan=False).encode()
    directory.mkdir(parents=True, exist_ok=True)
    target = directory / f"regression-{evaluation.evaluation_sha256}.json"
    try:
        with target.open("xb") as handle:
            handle.write(data)
    except FileExistsError:
        if target.read_bytes() != data:
            raise ValueError("Existing evaluation evidence does not match its digest.") from None
    return target

__all__ = ["MetricDelta", "RegressionEvaluation", "evaluate_before_after", "store_evaluation"]
