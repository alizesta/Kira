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

    def _save_durable(self) -> None:
        self._save()


class _RecoveryShadow:
    def register(self, *args, **kwargs):
        return None

    def restore_snapshot_json(self, character_id, payload, now):
        self.character_id = character_id
        self.aggregate = json.loads(payload)

    def snapshot_json(self, character_id, now):
        assert character_id == self.character_id
        return json.dumps(self.aggregate)


def _manager(tmp_path: Path, monkeypatch):
    monkeypatch.setattr(integration_module, "DATA_DIR", tmp_path)
    monkeypatch.setattr(
        integration_module.RustSelfAwarenessShadow,
        "create",
        lambda directory: _RecoveryShadow(),
    )
    monkeypatch.setattr(integration_module.time, "time", lambda: 11.0)
    return integration_module.RustMoodShadowIntegration(
        settings_path=tmp_path / "rollout.json",
    )


def _aggregate(character_id: str, captured_at: float) -> dict:
    from kira.character.traits import BASE_TRAITS

    emotional_state = {
        "schema": 1,
        "updated_at": captured_at,
        "emotions": {"happy": 42.0},
        "behaviors": {"playful": 20.0},
        "energy": 70.0,
        "relationship": {
            "trust": 61.0, "closeness": 35.0, "familiarity": 20.0,
            "comfort": 54.0, "tension": 3.0,
        },
        "last_signal": "",
        "last_interaction": captured_at - 2.0,
        "last_user_signals": ["praise"],
        "recent_events": [
            {"name": "initiative", "at": captured_at - 1.0, "detail": "check-in"},
        ],
        "processed_event_ids": ["event-1"],
        "emotion_momentum": {"happy": 8.0},
        "active_emotion": "happy",
    }
    learning = {
        "schema_version": 1,
        "character_id": character_id,
        "revision": {
            "version": 0, "created_at": 0.0, "cause": {"kind": "baseline"},
        },
        "profile": {
            "traits": dict(BASE_TRAITS),
            "evidence": {
                "liked_support": {"count": 2, "applied": 0, "last_at": captured_at - 1.0},
            },
        },
        "history": [],
    }
    snapshot = {
        "schema_version": 3,
        "character_id": character_id,
        "profile": {
            "id": character_id,
            "display_name": character_id.title(),
            "identity_version": 1,
            "baseline_traits": dict(BASE_TRAITS),
        },
        "captured_at": captured_at,
        "emotional_engine_json": json.dumps(emotional_state),
        "runtime_config_json": "{}",
        "self_model": {},
        "emotional_memories": [
            {
                "character_id": character_id,
                "id": f"{character_id}-memory-1",
                "kind": "interaction",
                "provenance": {"user_interaction": {"signal": "praise"}},
                "text": "A meaningful conversation",
                "created_at": int(captured_at - 4),
                "reinforced_at": int(captured_at - 1),
                "last_recalled_at": int(captured_at - 0.5),
                "recall_count": 2,
                "reinforcements": 1,
                "speaker": "user",
                "impact": 24.0,
            },
        ],
    }
    return {
        "schema_version": 4,
        "character_id": character_id,
        "captured_at": captured_at,
        "snapshot": snapshot,
        "learning_json": json.dumps(learning),
    }


def _journal(character_id: str, captured_at: float) -> dict:
    from kira.character.traits import BASE_TRAITS

    return {
        "schema_version": 1,
        "character_id": character_id,
        "captured_at": captured_at,
        "aggregate": _aggregate(character_id, captured_at),
        "python_state": {"updated": captured_at, "value": "pre-cutover"},
        "base_traits": dict(BASE_TRAITS),
    }


def _write_recovery_files(manager, tmp_path: Path, character_id: str, captured_at: float):
    journal = _journal(character_id, captured_at)
    journal_path = tmp_path / "rust_feedback_shadow" / f"{character_id}.authority.rollback.json"
    journal_path.parent.mkdir(parents=True, exist_ok=True)
    journal_path.write_text(json.dumps(journal), encoding="utf-8")
    aggregate = _aggregate(character_id, captured_at + 0.5)
    envelope = {
        "schema_version": 2,
        "character_id": character_id,
        "captured_at": captured_at + 0.5,
        "aggregate": aggregate,
    }
    sidecar = tmp_path / "rust_feedback_shadow" / f"{character_id}.self_awareness.shadow.json"
    sidecar.write_text(json.dumps(envelope), encoding="utf-8")
    manager._mark_authority_active(character_id, captured_at)
    return sidecar


def test_interrupted_authority_restores_latest_rust_aggregate_and_python_projection(tmp_path, monkeypatch):
    manager = _manager(tmp_path, monkeypatch)
    runtime = _Runtime(tmp_path / "characters" / "kira.json")
    sidecar = _write_recovery_files(manager, tmp_path, "kira", 10.0)
    manager._rollout.set_enabled("kira", True)

    assert manager.recover_interrupted_authority("kira", runtime) is True
    assert runtime._state["emotions"] == {"happy": 42.0}
    assert runtime._state["behaviors"] == {"playful": 20.0}
    assert runtime._state["relationship"]["trust"] == 61.0
    assert runtime._state["feedback_evidence"]["liked_support"]["count"] == 2
    assert runtime._state["memories"][0]["id"] == "kira-memory-1"
    assert runtime._state["memories"][0]["signal"] == "praise"
    assert runtime._state["memories"][0]["reinforcements"] == 1
    assert runtime._state["last_initiative"] == 9.5
    from kira.character.traits import BASE_TRAITS
    assert runtime.base_traits == BASE_TRAITS
    assert json.loads(runtime.path.read_text(encoding="utf-8")) == runtime._state
    assert json.loads(sidecar.read_text(encoding="utf-8"))["aggregate"]["character_id"] == "kira"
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


def test_interrupted_authority_fails_closed_when_latest_aggregate_is_missing(tmp_path, monkeypatch):
    manager = _manager(tmp_path, monkeypatch)
    runtime = _Runtime(tmp_path / "characters" / "ren.json")
    journal = _journal("ren", 10.0)
    journal_path = tmp_path / "rust_feedback_shadow" / "ren.authority.rollback.json"
    journal_path.parent.mkdir(parents=True, exist_ok=True)
    journal_path.write_text(json.dumps(journal), encoding="utf-8")
    manager._mark_authority_active("ren", 10.0)

    with pytest.raises(RustAuthorityError, match="latest durable Rust aggregate is missing"):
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
    runtime._save_durable = lambda: None
    _write_recovery_files(manager, tmp_path, "kira", 10.0)

    with pytest.raises(RustAuthorityError, match="Python recovery projection read-back failed"):
        manager.recover_interrupted_authority("kira", runtime)

    assert manager._authority_marker_path("kira").exists()
    assert manager.is_authoritative("kira") is False


def test_interrupted_authority_rejects_stale_sidecar_generation(tmp_path, monkeypatch):
    manager = _manager(tmp_path, monkeypatch)
    runtime = _Runtime(tmp_path / "characters" / "kira.json")
    _write_recovery_files(manager, tmp_path, "kira", 10.0)
    sidecar = tmp_path / "rust_feedback_shadow" / "kira.self_awareness.shadow.json"
    envelope = json.loads(sidecar.read_text(encoding="utf-8"))
    envelope["captured_at"] = 9.0
    envelope["aggregate"]["captured_at"] = 9.0
    envelope["aggregate"]["snapshot"]["captured_at"] = 9.0
    sidecar.write_text(json.dumps(envelope), encoding="utf-8")

    with pytest.raises(RustAuthorityError, match="latest durable Rust aggregate is missing"):
        manager.recover_interrupted_authority("kira", runtime)

    assert manager._authority_marker_path("kira").exists()
