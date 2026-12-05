import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import trace_latency as tl  # noqa: E402


def _log(tmp_path, records, torn=False):
    path = tmp_path / "request_trace.jsonl"
    lines = [json.dumps(r) for r in records] + (['{"phase": "request_st'] if torn else [])
    path.write_text("\n".join(lines), encoding="utf-8")
    return path


def test_report_groups_by_model_and_counts_failures(tmp_path):
    rows = [
        {"request_id": "a", "phase": "request_start", "ts": "2026-12-05T10:00:00"},
        {"request_id": "a", "phase": "route_failed", "ts": "2026-12-05T10:00:01"},
        {"request_id": "a", "phase": "retry_decision", "ts": "2026-12-05T10:00:01"},
        {"request_id": "a", "phase": "request_completed", "provider": "g", "model": "m1", "total_ms": 2000, "first_token_ms": 500, "ts": "2026-12-05T10:00:03"},
        {"request_id": "b", "phase": "request_start", "ts": "2026-12-05T10:01:00"},
        {"request_id": "b", "phase": "request_completed", "provider": "g", "model": "m1", "total_ms": 1000, "first_token_ms": None, "ts": "2026-12-05T10:01:02"},
        {"request_id": "r1", "phase": "model_turn", "ms": 800, "ts": "2026-12-05T10:02:00"},
        {"request_id": "r1", "phase": "tool_result", "tool": "open_app", "ms": 120, "ts": "2026-12-05T10:02:01"},
        {"request_id": "r1", "phase": "run_state", "status": "model_turn", "sequence": 3, "ts": "2026-12-05T10:02:00"},
        {"request_id": "r1", "phase": "run_state", "status": "completed", "sequence": 9, "ts": "2026-12-05T10:02:02"},
    ]
    report = tl.analyse(tl.load(_log(tmp_path, rows, torn=True)))
    assert report["requests"] == 2 and report["failed_routes"] == 1 and report["retry_decisions"] == 1
    total = report["models"]["g/m1"]["total_ms"]
    assert total["n"] == 2 and total["median"] == 1500
    assert report["models"]["g/m1"]["first_token_ms"]["n"] == 1          # missing values are not counted as zero
    assert report["harness_model_turn_ms"]["median"] == 800
    assert report["tools_ms"]["open_app"]["median"] == 120
    assert report["harness_run_final_status"] == {"completed": 1}
    assert "g/m1" in tl.render(report)


def test_since_filters_old_records_and_empty_log_is_fine(tmp_path):
    rows = [{"request_id": "a", "phase": "request_start", "ts": "2026-12-01T00:00:00"}]
    assert tl.analyse(tl.load(_log(tmp_path, rows), since="2026-12-05"))["requests"] == 0
    assert tl.main([str(tmp_path / "missing.jsonl")]) == 1
