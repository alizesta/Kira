from kira.voice_performance import measure, record, reset, snapshot


def test_measure_records_bounded_percentile_metrics():
    reset()

    with measure("test_stage"):
        sum(range(20))

    metrics = snapshot()["test_stage"]
    assert metrics["samples"] == 1
    assert 0 <= metrics["p50_ns"] <= metrics["max_ns"]
    assert metrics["p95_ns"] == metrics["max_ns"]
    assert metrics["p99_ns"] == metrics["max_ns"]


def test_record_rejects_negative_durations_and_keeps_only_recent_samples():
    reset()
    record("bounded_stage", -1)
    for value in range(600):
        record("bounded_stage", value)

    metrics = snapshot()["bounded_stage"]
    assert metrics["samples"] == 512
    assert metrics["samples_ns"][0] == 88
    assert metrics["samples_ns"][-1] == 599


def test_snapshot_is_json_serializable():
    import json

    reset()
    record("json_stage", 123)
    json.dumps(snapshot())
    reset()
