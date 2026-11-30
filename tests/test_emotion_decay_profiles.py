"""Character-scoped decay profiles loaded from reactions.json and projected to Rust."""
from pathlib import Path
from types import SimpleNamespace

import pytest

from kira.emotion.library import Library
from kira.emotion.rust_policy import build_runtime_kwargs


ROOT = Path(__file__).resolve().parents[1]


def _loaded_library():
    return Library.load(ROOT / "emotion_library")


def test_reactions_json_profiles_pass_distinct_rates_to_rust():
    library = _loaded_library()
    kira = build_runtime_kwargs(library, 100.0, "kira")
    ren = build_runtime_kwargs(library, 100.0, "ren")
    mika = build_runtime_kwargs(library, 100.0, "mika")

    assert kira["decay_rate"] == 0.8
    assert ren["decay_rate"] == 1.0
    assert mika["decay_rate"] == 1.4
    assert "emotion_half_life_s" not in kira
    assert "behavior_half_life_s" not in kira


def test_unknown_character_uses_shared_default_decay_policy():
    library = _loaded_library()
    kwargs = build_runtime_kwargs(library, 100.0, "unknown")
    assert "decay_rate" not in kwargs
    assert "emotion_half_life_s" not in kwargs
    assert "behavior_half_life_s" not in kwargs


@pytest.mark.parametrize("rate", [True, float("inf"), "fast"])
def test_invalid_character_decay_rate_is_rejected(rate):
    library = SimpleNamespace(
        rules={"emotional_runtime": {}}, character_decay_profiles={"mika": {"decay_rate": rate}},
    )
    with pytest.raises(ValueError):
        build_runtime_kwargs(library, 100.0, "mika")


def test_profile_without_decay_rate_uses_neutral_weight():
    library = SimpleNamespace(
        rules={"emotional_runtime": {}}, character_decay_profiles={"mika": {}},
    )
    kwargs = build_runtime_kwargs(library, 100.0, "mika")
    assert "decay_rate" not in kwargs


def test_finite_out_of_range_rate_is_left_for_native_validation():
    library = SimpleNamespace(
        rules={"emotional_runtime": {}}, character_decay_profiles={"mika": {"decay_rate": -1}},
    )
    assert build_runtime_kwargs(library, 100.0, "mika")["decay_rate"] == -1.0


def test_library_exposes_character_profiles_loaded_from_reactions_json():
    library = _loaded_library()
    assert library.character_decay_profiles == {
        "kira": {"decay_rate": 0.8},
        "ren": {"decay_rate": 1.0},
        "mika": {"decay_rate": 1.4},
    }


def test_registration_passes_character_specific_config_to_native_bridge(monkeypatch, tmp_path):
    import json
    import sys
    from types import SimpleNamespace

    from kira.emotion.rust_self_awareness_shadow import RustSelfAwarenessShadow

    captured = {}

    class FakeEngine:
        @classmethod
        def with_config(cls, **kwargs):
            captured[kwargs["now"]] = kwargs
            return cls(kwargs)

        def __init__(self, kwargs):
            self.kwargs = kwargs

        def runtime_config_json(self):
            return json.dumps(self.kwargs)

    class FakeRuntime:
        def register_json(self, profile_json, now, runtime_config_json, state_json):
            captured[f"registered-{json.loads(profile_json)['id']}"] = json.loads(runtime_config_json)

    monkeypatch.setitem(
        sys.modules,
        "kira_emotional_engine",
        SimpleNamespace(EmotionalEngine=FakeEngine),
    )
    library = _loaded_library()
    runtime = FakeRuntime()
    shadow = RustSelfAwarenessShadow(runtime, tmp_path)

    for character_id in ("kira", "mika"):
        shadow.register(character_id, character_id.title(), {}, 100.0, library)

    kira = captured["registered-kira"]
    mika = captured["registered-mika"]
    assert kira["decay_rate"] == 0.8
    assert mika["decay_rate"] == 1.4


def test_snapshot_restore_reapplies_current_character_decay_profile(monkeypatch):
    import json
    import sys
    from types import SimpleNamespace

    from kira.emotion.rust_self_awareness_shadow import RustSelfAwarenessShadow

    captured = {}

    class FakeEngine:
        @classmethod
        def with_config(cls, **kwargs):
            return cls(kwargs)

        def __init__(self, kwargs):
            self.kwargs = kwargs

        def runtime_config_json(self):
            return json.dumps(self.kwargs)

    class FakeRuntime:
        def restore_snapshot_json(self, character_id, payload, now):
            aggregate = json.loads(payload)
            captured[character_id] = aggregate["snapshot"]["runtime_config_json"]

    monkeypatch.setitem(
        sys.modules,
        "kira_emotional_engine",
        SimpleNamespace(EmotionalEngine=FakeEngine),
    )
    aggregate = {
        "schema_version": 4,
        "character_id": "mika",
        "captured_at": 90.0,
        "snapshot": {
            "schema_version": 3,
            "character_id": "mika",
            "runtime_config_json": '{"decay_rate":1.0}',
        },
        "learning_json": "{}",
    }
    shadow = RustSelfAwarenessShadow(FakeRuntime(), ".")
    shadow.restore_snapshot_json("mika", json.dumps(aggregate), 100.0, _loaded_library())

    restored_config = json.loads(captured["mika"])
    assert restored_config["decay_rate"] == 1.4


def test_durable_sidecar_restore_uses_current_reactions_profile(monkeypatch, tmp_path):
    import json
    import sys
    from types import SimpleNamespace

    from kira.emotion.rust_self_awareness_shadow import RustSelfAwarenessShadow

    captured = {}

    class FakeEngine:
        @classmethod
        def with_config(cls, **kwargs):
            return cls(kwargs)

        def __init__(self, kwargs):
            self.kwargs = kwargs

        def runtime_config_json(self):
            return json.dumps(self.kwargs)

    class FakeRuntime:
        def restore_snapshot_json(self, character_id, payload, now):
            captured[character_id] = json.loads(payload)["snapshot"]["runtime_config_json"]

    monkeypatch.setitem(
        sys.modules,
        "kira_emotional_engine",
        SimpleNamespace(EmotionalEngine=FakeEngine),
    )
    aggregate = {
        "schema_version": 4,
        "character_id": "kira",
        "captured_at": 90.0,
        "snapshot": {"schema_version": 3, "character_id": "kira", "runtime_config_json": '{"decay_rate":1.0}'},
        "learning_json": "{}",
    }
    envelope = {
        "schema_version": RustSelfAwarenessShadow.ENVELOPE_SCHEMA,
        "character_id": "kira",
        "captured_at": 90.0,
        "aggregate": aggregate,
    }
    (tmp_path / "kira.self_awareness.shadow.json").write_text(json.dumps(envelope), encoding="utf-8")

    shadow = RustSelfAwarenessShadow(FakeRuntime(), tmp_path)
    assert shadow.restore("kira", 100.0, _loaded_library()) == 90.0
    assert json.loads(captured["kira"])["decay_rate"] == 0.8
