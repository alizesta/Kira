"""Crash/restart recovery for an interrupted per-character Rust authority session."""
from __future__ import annotations

import json
import threading
from pathlib import Path

import pytest

from kira.emotion import rust_runtime_integration as integration_module
from kira.emotion.rust_authority import RustAuthorityError


class _Runtime:
    def __init__(self, path: Path) -> None:
        self.path = path
        self._lock = threading.RLock()
        self.base_traits = {"warmth": 0.2}
        self._state = {"updated": 1.0, "value": "live"}

    @staticmethod
    def _normalise_traits(value):
        return dict(value)

    def _advance(self, now: float) -> None:
        self._state["updated"] = now

    def _save(self) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self.path.write_text(json.dumps(self._state), encoding="utf-8")


def _manager(tmp_path: Path, monkeypatch):
    monkeypatch.setattr(integration_module, "DATA_DIR", tmp_path)
    return integration_module.RustMoodShadowIntegration(
        settings_path=tmp_path / "rollout.json",
    )


def _journal(character_id: str, captured_at: float) -> dict:
    return {
        "schema_version": 1,
        "character_id": character_id,
        "captured_at": captured_at,
        "aggregate": {
            "schema_version": 4,
            "character_id": character_id,
            "captured_at": captured_at,
        },
        "python_state": {"updated": captured_at, "value": "pre-cutover"},
        "base_traits": {"warmth": 0.8},
    }


def test_interrupted_authority_restores_python_checkpoint_before_runtime_use(tmp_path, monkeypatch):
    manager = _manager(tmp_path, monkeypatch)
    runtime = _Runtime(tmp_path / "characters" / "kira.json")
    journal = _journal("kira", 10.0)
    journal_path = tmp_path / "rust_feedback_shadow" / "kira.authority.rollback.json"
    journal_path.parent.mkdir(parents=True, exist_ok=True)
    journal_path.write_text(json.dumps(journal), encoding="utf-8")
    manager._mark_authority_active("kira", 10.0)
    manager._rollout.set_enabled("kira", True)

    assert manager.recover_interrupted_authority("kira", runtime) is True
    assert runtime._state["value"] == "pre-cutover"
    assert runtime.base_traits == {"warmth": 0.8}
    assert json.loads(runtime.path.read_text(encoding="utf-8")) == runtime._state
    assert not manager._authority_marker_path("kira").exists()
    assert manager.is_authoritative("kira") is False
    assert manager._rollout.is_enabled("kira") is False
    assert manager._rollout.is_configured("kira") is False


def test_interrupted_authority_fails_closed_when_rollback_journal_is_missing(tmp_path, monkeypatch):
    manager = _manager(tmp_path, monkeypatch)
    runtime = _Runtime(tmp_path / "characters" / "ren.json")
    manager._mark_authority_active("ren", 10.0)

    with pytest.raises(RustAuthorityError, match="rollback journal is unavailable"):
        manager.recover_interrupted_authority("ren", runtime)

    assert manager._authority_marker_path("ren").exists()
    assert runtime._state == {"updated": 1.0, "value": "live"}


def test_interrupted_authority_marker_cannot_restore_another_character(tmp_path, monkeypatch):
    manager = _manager(tmp_path, monkeypatch)
    runtime = _Runtime(tmp_path / "characters" / "mika.json")
    manager._mark_authority_active("mika", 10.0)
    marker_path = manager._authority_marker_path("mika")
    marker = json.loads(marker_path.read_text(encoding="utf-8"))
    marker["character_id"] = "kira"
    marker_path.write_text(json.dumps(marker), encoding="utf-8")

    with pytest.raises(RustAuthorityError, match="scope/schema validation"):
        manager.recover_interrupted_authority("mika", runtime)

    assert runtime._state == {"updated": 1.0, "value": "live"}
    assert marker_path.exists()


def test_runtime_factory_recovers_before_returning_character_runtime(monkeypatch):
    from kira import mood

    calls = []

    class _RecoveryManager:
        def recover_interrupted_authority(self, character_id, runtime):
            calls.append((character_id, runtime))

    monkeypatch.setattr(integration_module, "integration", lambda: _RecoveryManager())
    monkeypatch.setattr(mood, "_RUNTIME_CACHE", {})
    monkeypatch.setattr(mood, "_RUNTIME_RECOVERY_CHECKED", set())
    monkeypatch.setattr(mood, "EmotionalRuntime", lambda path: object())

    runtime = mood._runtime_for("ren")

    assert calls == [("ren", runtime)]
    assert mood._RUNTIME_CACHE["ren"] is runtime


def test_interrupted_authority_keeps_marker_when_python_projection_cannot_be_saved(tmp_path, monkeypatch):
    manager = _manager(tmp_path, monkeypatch)
    runtime = _Runtime(tmp_path / "characters" / "kira.json")
    runtime._save = lambda: None
    journal = _journal("kira", 10.0)
    journal_path = tmp_path / "rust_feedback_shadow" / "kira.authority.rollback.json"
    journal_path.parent.mkdir(parents=True, exist_ok=True)
    journal_path.write_text(json.dumps(journal), encoding="utf-8")
    manager._mark_authority_active("kira", 10.0)

    with pytest.raises(RustAuthorityError, match="Python recovery projection read-back failed"):
        manager.recover_interrupted_authority("kira", runtime)

    assert manager._authority_marker_path("kira").exists()
    assert manager.is_authoritative("kira") is False
