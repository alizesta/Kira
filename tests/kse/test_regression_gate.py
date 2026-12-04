from __future__ import annotations

import copy
import json

import pytest

from kira.kse.benchmark import build_report, summarize
from kira.kse.regression_gate import evaluate_before_after, store_evaluation


ENVIRONMENT = {
    "origin": "AGENT_CONTAINER",
    "os": "Linux",
    "os_release": "test",
    "machine": "x86_64",
    "python": "3.13.0",
    "logical_cpus": 8,
}
_EVIDENCE = [{
    "ref_id": "evidence:regression-test",
    "kind": "validation",
    "sha256": "a" * 64,
}]
GUARDRAILS = {
    name: {"status": "PASS", "evidence_refs": _EVIDENCE}
    for name in ("correctness", "reliability", "accessibility", "character_isolation")
}
VALIDATION = {
    "status": "PASS",
    "checks": [{"status": "PASS", "evidence_refs": _EVIDENCE}],
}


def _report(revision: str, *, multiplier: float = 1.0) -> dict:
    samples = [float(value) * multiplier for value in range(1, 101)]
    metrics = [
        summarize("task_latency", "WARM", samples),
        summarize("idle_ram", "WARM", [float(value) * multiplier for value in range(100, 130)]),
    ]
    report = build_report(revision, "AGENT_CONTAINER", metrics)
    report["environment"] = dict(ENVIRONMENT)
    # The gate blocks on any unmeasured metric; compare only the measured ones.
    report["results"] = [r for r in report["results"] if r["status"] == "MEASURED"]
    return report


def _evaluate(before=None, after=None, *, guardrails=None, validation=None, tolerance=5.0):
    return evaluate_before_after(
        before or _report("baseline"),
        after or _report("candidate", multiplier=0.98),
        validation_report=VALIDATION if validation is None else validation,
        guardrails=GUARDRAILS if guardrails is None else guardrails,
        regression_tolerance_percent=tolerance,
    )


def test_p99_is_recorded_by_baseline_summary():
    result = summarize("startup_time", "COLD", [1, 2, 3, 4, 5])
    assert result.p99 == 5.0


def test_same_environment_complete_evidence_passes_and_reports_percentiles():
    result = _evaluate()
    assert result.status == "PASS"
    assert len(result.metrics) == 2
    assert all(item.p50_change_percent < 0 for item in result.metrics)
    assert all(item.p95_change_percent < 0 for item in result.metrics)
    assert all(item.p99_change_percent < 0 for item in result.metrics)
    assert len(result.evaluation_sha256) == 64


def test_performance_regression_fails_gate_even_when_other_checks_pass():
    result = _evaluate(after=_report("candidate", multiplier=1.20))
    assert result.status == "FAIL"
    assert any(code.startswith("PERFORMANCE_REGRESSION:") for code in result.reason_codes)


def test_environment_or_origin_mismatch_is_rejected():
    after = _report("candidate", multiplier=0.98)
    after["environment"]["origin"] = "OWNER_HARDWARE"
    with pytest.raises(ValueError, match="same environment"):
        _evaluate(after=after)


def test_missing_character_isolation_evidence_blocks_gate():
    guardrails = dict(GUARDRAILS)
    guardrails["character_isolation"] = None
    result = _evaluate(guardrails=guardrails)
    assert result.status == "BLOCKED"
    assert "GUARDRAIL_EVIDENCE_MISSING:character_isolation" in result.reason_codes


def test_failed_accessibility_guardrail_fails_gate():
    guardrails = dict(GUARDRAILS)
    guardrails["accessibility"] = {"status": "FAIL", "evidence_refs": _EVIDENCE}
    result = _evaluate(guardrails=guardrails)
    assert result.status == "FAIL"
    assert "GUARDRAIL_FAILED:accessibility" in result.reason_codes


def test_validation_must_pass():
    result = _evaluate(validation={"status": "INCONCLUSIVE"})
    assert result.status == "BLOCKED"
    assert "VALIDATION_NOT_PASS" in result.reason_codes


def test_missing_p99_cannot_be_used_for_performance_claim():
    before = _report("baseline")
    after = _report("candidate", multiplier=0.98)
    del after["results"][0]["p99"]
    with pytest.raises(ValueError, match="p99"):
        _evaluate(before=before, after=after)


def test_same_revision_is_not_a_before_after_comparison():
    with pytest.raises(ValueError, match="must differ"):
        _evaluate(before=_report("same"), after=_report("same", multiplier=0.98))


def test_evaluation_evidence_is_content_addressed_and_write_once(tmp_path):
    result = _evaluate()
    first = store_evaluation(result, tmp_path)
    second = store_evaluation(result, tmp_path)
    assert first == second
    stored = json.loads(first.read_text(encoding="utf-8"))
    assert stored["evaluation_sha256"] == result.evaluation_sha256
