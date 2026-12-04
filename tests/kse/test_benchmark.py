from kira.kse.benchmark import build_report, store_report, summarize


def test_insufficient_or_invalid_samples_are_unavailable():
    assert summarize("startup_time", "COLD", [1.0]).status == "UNAVAILABLE"
    assert summarize("startup_time", "COLD", [float("nan")] * 5).reason == "INVALID_SAMPLE"


def test_summary_and_store(tmp_path):
    result = summarize("startup_time", "COLD", [5, 1, 3, 2, 4])
    assert (result.median, result.p95) == (3.0, 5.0)
    report = build_report("abc123", "AGENT_CONTAINER", [result])
    assert len(report["results"]) == 7
    assert store_report(report, tmp_path) == store_report(report, tmp_path)
