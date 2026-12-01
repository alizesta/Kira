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
