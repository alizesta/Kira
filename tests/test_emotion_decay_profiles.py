"""Character-scoped decay profiles loaded from reactions.json and projected to Rust."""
from pathlib import Path
from types import SimpleNamespace

import pytest

from kira.emotion.library import Library
from kira.emotion.rust_policy import build_runtime_kwargs


ROOT = Path(__file__).resolve().parents[1]


def _loaded_library():
    return Library.load(ROOT / "emotion_library")


def test_reactions_json_profiles_produce_distinct_rust_half_lives():
    library = _loaded_library()
    kira = build_runtime_kwargs(library, 100.0, "kira")
    ren = build_runtime_kwargs(library, 100.0, "ren")
    mika = build_runtime_kwargs(library, 100.0, "mika")

    assert kira["emotion_half_life_s"] > ren["emotion_half_life_s"] > mika["emotion_half_life_s"]
    assert kira["behavior_half_life_s"] > ren["behavior_half_life_s"] > mika["behavior_half_life_s"]
    assert ren["emotion_half_life_s"] == 1320.0
    assert ren["behavior_half_life_s"] == 3300.0


def test_unknown_character_uses_shared_default_decay_policy():
    library = _loaded_library()
    kwargs = build_runtime_kwargs(library, 100.0, "unknown")
    assert kwargs["emotion_half_life_s"] == 1320.0
    assert kwargs["behavior_half_life_s"] == 3300.0


@pytest.mark.parametrize("rate", [True, 0, -1, 4.1, float("inf"), "fast"])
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
    assert kwargs["emotion_half_life_s"] == 1320.0
    assert kwargs["behavior_half_life_s"] == 3300.0


def test_library_exposes_character_profiles_loaded_from_reactions_json():
    library = _loaded_library()
    assert library.character_decay_profiles == {
        "kira": {"decay_rate": 0.8},
        "ren": {"decay_rate": 1.0},
        "mika": {"decay_rate": 1.4},
    }
