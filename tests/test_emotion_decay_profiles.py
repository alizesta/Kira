"""Character-scoped emotional decay policy projection tests."""
import json
from types import SimpleNamespace

import pytest

from kira.emotion.rust_policy import build_runtime_kwargs


def _library(profiles):
    return SimpleNamespace(rules={"emotional_runtime": {
        "emotion_half_life_s": 1320,
        "behavior_half_life_s": 3300,
        "character_decay_profiles": profiles,
    }})


def test_character_decay_profiles_produce_distinct_half_lives():
    library = _library({
        "kira": {"decay_rate": 0.8},
        "ren": {"decay_rate": 1.0},
        "mika": {"decay_rate": 1.4},
    })
    kira = build_runtime_kwargs(library, 100.0, "kira")
    ren = build_runtime_kwargs(library, 100.0, "ren")
    mika = build_runtime_kwargs(library, 100.0, "mika")

    assert kira["emotion_half_life_s"] > ren["emotion_half_life_s"] > mika["emotion_half_life_s"]
    assert kira["behavior_half_life_s"] > ren["behavior_half_life_s"] > mika["behavior_half_life_s"]
    assert ren["emotion_half_life_s"] == 1320.0
    assert ren["behavior_half_life_s"] == 3300.0


def test_unknown_character_uses_shared_default_decay_policy():
    library = _library({"mika": {"decay_rate": 1.4}})
    kwargs = build_runtime_kwargs(library, 100.0, "unknown")
    assert kwargs["emotion_half_life_s"] == 1320.0
    assert kwargs["behavior_half_life_s"] == 3300.0


@pytest.mark.parametrize("rate", [True, 0, -1, 4.1, float("inf"), "fast"])
def test_invalid_character_decay_rate_is_rejected(rate):
    library = _library({"mika": {"decay_rate": rate}})
    with pytest.raises(ValueError):
        build_runtime_kwargs(library, 100.0, "mika")


def test_profile_without_decay_rate_uses_neutral_weight():
    library = _library({"mika": {}})
    kwargs = build_runtime_kwargs(library, 100.0, "mika")
    assert kwargs["emotion_half_life_s"] == 1320.0
    assert kwargs["behavior_half_life_s"] == 3300.0
