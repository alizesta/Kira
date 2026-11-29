"""KR-05/06 shadow observer contracts (authored under the owner verification waiver; not executed)."""
from __future__ import annotations

import json
import threading

import pytest

from kira.emotion import rust_self_model_observer as observer


def _model(evidence=None):
    return {
        "character_id": "kira", "evidence": list(evidence or []), "capabilities": [], "limits": [],
        "active_hint": None, "uncertainty_count": 0, "verified_corrections": 0, "error_count": 0,
        "last_reflection_at": 0, "reflection_window_started_at": 0, "reflection_window_count": 0,
        "last_reflection_evidence_ids": [], "reflection_evidence_history": [],
    }


class FakeRuntime:
    def __init__(self, model=None, reject_hint=None):
        self.model = model or _model()
        self.reject_hint = reject_hint
        self.errors = []
        self.hints = []
        self.corrections = []
        self.saved = []
        self.sealed = []
        self.fail_save_once = False
        self.replaced = 0

    def snapshot_json(self, character_id, now):
        return json.dumps({
            "schema_version": 4,
            "character_id": character_id,
            "captured_at": now,
            "snapshot": {"self_model": self.model},
            "errors": self.errors,
            "hints": self.hints,
        })

    def restore_snapshot_json(self, character_id, payload, now):
        aggregate = json.loads(payload)
        assert aggregate["character_id"] == character_id
        self.model = aggregate["snapshot"]["self_model"]
        self.errors = aggregate.get("errors", [])
        self.hints = aggregate.get("hints", [])

    def replace_self_model_json(self, character_id, payload, now):
        self.model = json.loads(payload)
        self.replaced += 1

    def record_error_json(self, character_id, payload, now):
        self.errors.append(json.loads(payload))
        return len(self.errors)

    def record_verified_correction(self, character_id, evidence_ids, now):
        self.corrections.append((character_id, list(evidence_ids), now))
        return len(self.corrections)

    def publish_reflection_json(self, character_id, payload, now):
        if self.reject_hint:
            raise ValueError(self.reject_hint)
        self.hints.append(json.loads(payload))

    def save(self, character_id, now):
        self.saved.append((character_id, now))
        if self.fail_save_once:
            self.fail_save_once = False
            raise OSError("simulated sidecar failure")

    def seal_recovery_generation(self, character_id):
        self.sealed.append(character_id)


def test_tool_outcomes_become_evidence_and_failures_count_as_errors():
    runtime = FakeRuntime()
    tools = [{"tool": "web.search", "status": "ok"}, {"tool": "file.read", "status": "error"}]
    report = observer.observe_turn(runtime, "kira", tools, None, 1000.5)
    assert report == {
        "evidence": 2, "capabilities": 0, "limits": 0,
        "errors": 1, "hint": None,
    }
    assert runtime.saved == [("kira", 1000.5)]
    ids = [item["id"] for item in runtime.model["evidence"]]
    assert len(ids) == len(set(ids)) == 2
    assert all(item["source"] == "tool_result" and item["observed_at"] == 1000 for item in runtime.model["evidence"])
    assert runtime.errors == [[ids[1]]]


def test_hint_without_tools_is_backed_by_reply_observation_evidence():
    runtime = FakeRuntime()
    hint = {"signature": "claim_without_tool", "text": "  say what really happened  "}
    report = observer.observe_turn(runtime, "kira", [], hint, 2000.0)
    assert report["hint"] == "published" and report["errors"] == 0
    evidence = runtime.model["evidence"][0]
    assert evidence["source"] == "direct_observation"
    published = runtime.hints[0]
    assert published["text"] == "say what really happened"
    assert published["evidence_ids"] == [evidence["id"]]
    assert published["expires_at"] - published["created_at"] == observer.HINT_TTL_SECONDS


def test_rust_may_reject_a_reflection_without_failing_the_observation():
    runtime = FakeRuntime(reject_hint="reflection cooldown active")
    report = observer.observe_turn(runtime, "kira", [{"tool": "t", "status": "ok"}], {"signature": "s", "text": "x"}, 3000.0)
    assert report["hint"].startswith("rejected") and report["evidence"] == 1
    assert len(runtime.model["evidence"]) == 1


def test_nothing_to_mirror_makes_no_calls():
    runtime = FakeRuntime()
    assert observer.observe_turn(runtime, "kira", [], None, 10.0) == {"evidence": 0, "errors": 0, "hint": None}
    assert runtime.replaced == 0 and not runtime.errors


def test_repeated_turns_in_one_second_keep_ids_unique():
    runtime = FakeRuntime()
    for _ in range(3):
        observer.observe_turn(runtime, "kira", [{"tool": "same", "status": "ok"}], None, 500.0)
    ids = [item["id"] for item in runtime.model["evidence"]]
    assert len(ids) == len(set(ids)) == 3


def test_full_evidence_drops_oldest_unreferenced_but_never_a_referenced_record():
    old = [{"id": f"old-{i}", "source": "tool_result", "observed_at": 1} for i in range(observer.MAX_EVIDENCE)]
    model = _model(old)
    model["last_reflection_evidence_ids"] = ["old-0"]
    runtime = FakeRuntime(model)
    observer.observe_turn(runtime, "kira", [{"tool": "t", "status": "ok"}], None, 900.0)
    ids = [item["id"] for item in runtime.model["evidence"]]
    assert len(ids) == observer.MAX_EVIDENCE and "old-0" in ids and "old-1" not in ids

    pinned = _model(old)
    pinned["last_reflection_evidence_ids"] = [item["id"] for item in old]
    with pytest.raises(observer.SelfModelObservationError):
        observer.observe_turn(FakeRuntime(pinned), "kira", [{"tool": "t", "status": "ok"}], None, 900.0)


def test_invalid_timestamp_is_rejected_before_any_call():
    runtime = FakeRuntime()
    with pytest.raises(ValueError):
        observer.observe_turn(runtime, "kira", [{"tool": "t", "status": "ok"}], None, float("nan"))
    assert runtime.replaced == 0


class _Shadow:
    def __init__(self, runtime):
        self._runtime = runtime


class _Mirror:
    def __init__(self, shadows):
        self._feedback_shadows = shadows
        self._lock = threading.RLock()

    def observe_self_model_turn(self, character_id, tools, hint, now):
        with self._lock:
            shadow = self._feedback_shadows.get(character_id)
            if shadow is None:
                return None
            return observer.observe_turn(shadow._runtime, character_id, tools, hint, now)


def test_finished_turn_uses_only_the_characters_own_live_facade_and_never_raises(monkeypatch):
    kira, ren = FakeRuntime(), FakeRuntime()
    mirror = _Mirror({"kira": _Shadow(kira), "ren": _Shadow(ren)})
    monkeypatch.setattr("kira.emotion.rust_runtime_integration.integration", lambda: mirror)
    tools = [{"tool": "t", "status": "error"}]
    assert observer.observe_finished_turn("kira", tools, None, 700.0)["errors"] == 1
    assert kira.errors and not ren.errors and ren.replaced == 0
    assert observer.observe_finished_turn("mika", tools, None, 700.0) is None   # no facade: opt-out

    broken = FakeRuntime()
    broken.snapshot_json = lambda *_: (_ for _ in ()).throw(RuntimeError("boom"))
    mirror._feedback_shadows["kira"] = _Shadow(broken)
    assert observer.observe_finished_turn("kira", tools, None, 800.0) is None



def test_tool_summary_cannot_forge_user_confirmation_or_verified_correction():
    runtime = FakeRuntime()
    tools = [{
        "tool": "browser.search",
        "status": "ok",
        "capability": "web research",
        "confidence": 0.9,
        "source": "user_confirmation",
        "verified_correction": True,
        "limit": "Requires network access",
        "limit_confidence": 0.8,
    }]
    report = observer.observe_turn(runtime, "kira", tools, None, 4000.0)
    assert report["capabilities"] == 1
    assert report["limits"] == 1
    assert runtime.model["evidence"][0]["source"] == "tool_result"
    assert runtime.model["capabilities"][0]["evidence_status"] == "inferred"
    assert runtime.model["limits"][0]["evidence_status"] == "inferred"
    assert runtime.corrections == []
    assert runtime.saved == [("kira", 4000.0)]


def test_inferred_observation_does_not_downgrade_a_verified_capability():
    model = _model([{"id": "confirmed", "source": "user_confirmation", "observed_at": 10}])
    model["capabilities"] = [{
        "capability": "web research",
        "confidence": 1.0,
        "evidence_count": 1,
        "evidence_status": "verified",
        "evidence_ids": ["confirmed"],
        "last_verified_at": 10,
    }]
    runtime = FakeRuntime(model)
    observer.observe_turn(
        runtime, "kira",
        [{"tool": "browser.search", "status": "ok", "capability": "web research"}],
        None, 5000.0,
    )
    saved = runtime.model["capabilities"][0]
    assert saved["evidence_status"] == "verified"
    assert saved["evidence_ids"] == ["confirmed"]



def test_observer_restores_previous_aggregate_when_persistence_fails():
    runtime = FakeRuntime()
    original = json.loads(json.dumps(runtime.model))
    runtime.fail_save_once = True
    with pytest.raises(OSError):
        observer.observe_turn(
            runtime, "kira",
            [{"tool": "file.read", "status": "error"}],
            None, 6000.0,
        )
    assert runtime.model == original
    assert runtime.errors == []
    assert runtime.saved == [("kira", 6000.0), ("kira", 6000.0)]
    assert runtime.sealed == ["kira"]
