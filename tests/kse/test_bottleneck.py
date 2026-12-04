from kira.kse.benchmark import build_report, summarize
from kira.kse.bottleneck import diagnose


def test_only_measured_over_budget_metrics_are_reported():
    report = build_report("abc", "AGENT_CONTAINER", [summarize("startup_time", "COLD", [10] * 5)])
    budgets = {("startup_time", "COLD"): 5.0, ("idle_ram", "WARM"): 1.0}
    found = diagnose(report, budgets)
    assert [(b.metric_id, b.ratio) for b in found] == [("startup_time", 2.0)]
    assert diagnose(report, {}) == ()
