import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import trace_run as tr  # noqa: E402


def _write(path, records):
    path.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf-8")


def test_timeline_merges_both_logs_for_one_run(tmp_path):
    _write(tmp_path / "request_trace.jsonl", [
        {"ts": "2026-12-05T10:00:00.000+00:00", "request_id": "run-1", "phase": "run_state", "status": "admitted", "sequence": 1},
        {"ts": "2026-12-05T10:00:00.500+00:00", "request_id": "run-1", "phase": "request_start", "stream": True},
        {"ts": "2026-12-05T10:00:03.000+00:00", "request_id": "run-1", "phase": "tool_result", "tool": "open_path", "ms": 90, "gate": None},
        {"ts": "2026-12-05T10:00:01.000+00:00", "request_id": "other", "phase": "request_start"},
    ])
    _write(tmp_path / "gemini_trace.jsonl", [
        {"ts": "2026-12-05T10:00:01.250+00:00", "request_id": "run-1", "phase": "first_response_byte", "elapsed_ms": 750},
    ])
    rows = tr.merged(tmp_path)
    assert tr.last_run(rows) == "run-1"                         # only a run has run_state records
    events = tr.timeline(rows, "run-1")
    assert [e["phase"] for e in events] == ["run_state", "request_start", "first_response_byte", "tool_result"]
    assert [e["t_ms"] for e in events] == [0, 500, 1250, 3000]
    assert events[2]["log"] == "gemini" and "gate" not in events[3]["detail"]      # null fields are dropped
    assert "tool=open_path" in tr.render(events)
    assert tr.timeline(rows, "missing") == []


def test_cli_reports_missing_and_json(tmp_path, capsys):
    assert tr.main(["--dir", str(tmp_path)]) == 1
    _write(tmp_path / "request_trace.jsonl", [{"ts": "2026-12-05T10:00:00.000+00:00", "request_id": "a", "phase": "request_start"}])
    assert tr.main(["--dir", str(tmp_path), "--json"]) == 0
    assert json.loads(capsys.readouterr().out)["request_id"] == "a"
