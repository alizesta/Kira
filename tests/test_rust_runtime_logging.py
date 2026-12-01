from __future__ import annotations

from kira import runtime_logging


def test_forward_rust_event_uses_the_shared_writer(monkeypatch):
    captured = {}

    class Writer:
        def record_event(self, component, operation, **kwargs):
            captured.update(component=component, operation=operation, **kwargs)

    writer = Writer()
    monkeypatch.setattr(runtime_logging, "get_runtime_log_writer", lambda: writer)

    runtime_logging.forward_rust_event(
        "memory_engine",
        "retrieve",
        "success",
        3.5,
        "mika",
        {"character_id": "mika"},
    )

    assert captured == {
        "component": "memory_engine",
        "operation": "retrieve",
        "status": "success",
        "duration_ms": 3.5,
        "trace_id": "mika",
        "details": {"character_id": "mika"},
    }


def test_forward_rust_event_never_propagates_logging_failures(monkeypatch):
    def fail():
        raise OSError("logger unavailable")

    monkeypatch.setattr(runtime_logging, "get_runtime_log_writer", fail)
    runtime_logging.forward_rust_event(
        "emotion_engine", "native_call", "error", 1.0, None, {}
    )



def test_runtime_writer_notifies_live_listeners_even_without_disk_persistence(tmp_path):
    writer = runtime_logging.RuntimeLogWriter()
    seen = []
    listener = seen.append
    writer.add_listener(listener)
    writer.set_log_directory(tmp_path)

    rendered = writer.write_line("diagnostic only", persist=False)

    assert writer.flush(1.0)
    assert seen == [rendered]
    writer.remove_listener(listener)



def test_forward_rust_event_is_written_to_the_shared_archive_without_secrets(
    tmp_path, monkeypatch
):
    import json

    writer = runtime_logging.RuntimeLogWriter()
    writer.set_log_directory(tmp_path)
    monkeypatch.setattr(runtime_logging, "get_runtime_log_writer", lambda: writer)

    runtime_logging.forward_rust_event(
        "emotion_engine",
        "observe_user_turn",
        "success",
        1.25,
        None,
        {
            "character_id": "mika",
            "api_key": "sk-abcdefghijklmnopqrstuvwxyz",
        },
    )

    assert writer.flush(1.0)
    archive = next(tmp_path.glob("runtime-*.log"))
    content = archive.read_text(encoding="utf-8")
    assert '"operation":"observe_user_turn"' in content
    assert '"character_id":"mika"' in content
    assert "[REDACTED]" in content
    assert "sk-abcdefghijklmnopqrstuvwxyz" not in content



def test_runtime_success_events_are_captured_for_30_seconds_every_five_minutes(
    tmp_path, monkeypatch
):
    clock = {"now": 1_000.0}
    monkeypatch.setattr(runtime_logging.time, "monotonic", lambda: clock["now"])

    writer = runtime_logging.RuntimeLogWriter()
    seen = []
    writer.add_listener(seen.append)
    writer.set_log_directory(tmp_path)

    writer.record_event("emotion_engine", "snapshot", status="success")
    clock["now"] = 1_031.0
    writer.record_event("emotion_engine", "snapshot", status="success")
    writer.record_event("emotion_engine", "snapshot", status="error")
    clock["now"] = 1_299.0
    writer.record_event("emotion_engine", "snapshot", status="success")
    clock["now"] = 1_300.0
    writer.record_event("emotion_engine", "snapshot", status="success")

    assert writer.flush(1.0)
    assert len(seen) == 3
    assert sum('"status":"success"' in line for line in seen) == 2
    assert sum('"status":"error"' in line for line in seen) == 1
    assert any('"suppressed_success_events_since_last_window":2' in line for line in seen)
