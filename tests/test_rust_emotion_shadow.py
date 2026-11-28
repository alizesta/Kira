import json
import unittest
from types import SimpleNamespace
from unittest.mock import patch
import sys
import types

from kira.emotion.rust_shadow import (
    RustEmotionShadow,
    RustEmotionUnavailable,
    build_runtime_kwargs,
    build_rust_state_json,
    build_trigger_effects_json,
)


class RustEmotionShadowTests(unittest.TestCase):
    def test_complete_runtime_policy_mapping(self):
        library = SimpleNamespace(rules={"emotional_runtime": {
            "emotion_half_life_s": 900, "behavior_half_life_s": 1800,
            "energy_recovery_per_second": 0.01, "user_message_energy_cost": 0.8,
            "reply_energy_cost": 0.4, "relationship_tension_recovery_per_day": 3.0,
            "wait_after_s": 60, "away_after_s": 120, "very_long_away_s": 240,
            "event_limit": 90, "relationship_deltas": {"thanks_closeness": 0.5},
        }})
        kwargs = build_runtime_kwargs(library, 1234.5)
        self.assertEqual(kwargs["now"], 1234.5)
        self.assertEqual(kwargs["emotion_half_life_s"], 900.0)
        self.assertEqual(kwargs["behavior_half_life_s"], 1800.0)
        self.assertEqual(kwargs["event_limit"], 80)
        self.assertEqual(json.loads(kwargs["relationship_deltas_json"]), {"thanks_closeness": 0.5})
        self.assertEqual(kwargs["relationship_tension_recovery_per_day"], 3.0)

    def test_default_policy_and_invalid_number_rejection(self):
        library = SimpleNamespace(rules={})
        kwargs = build_runtime_kwargs(library, 10.0)
        self.assertEqual(kwargs["emotion_half_life_s"], 1320.0)
        self.assertEqual(kwargs["behavior_half_life_s"], 3300.0)
        self.assertEqual(kwargs["event_limit"], 80)
        with self.assertRaises(ValueError):
            build_runtime_kwargs(library, float("nan"))
        invalid = SimpleNamespace(rules={"emotional_runtime": {"energy_recovery_per_second": float("inf")}})
        with self.assertRaises(ValueError):
            build_runtime_kwargs(invalid, 10.0)

    def test_event_serializer_passes_only_numeric_runtime_impulses(self):
        library = SimpleNamespace(events={"victory": {
            "emotion": "excited", "runtime_emotions": {"excited": 22},
            "runtime_behaviors": {"cheerful": 12}, "listening": False,
        }})
        self.assertEqual(
            json.loads(build_trigger_effects_json(library, "victory")),
            {"runtime_emotions": {"excited": 22}, "runtime_behaviors": {"cheerful": 12}},
        )
        self.assertEqual(
            json.loads(build_trigger_effects_json(library, "unknown")),
            {"runtime_emotions": {}, "runtime_behaviors": {}},
        )
        bad = SimpleNamespace(events={"bad": {"runtime_emotions": {"happy": float("nan")}}})
        with self.assertRaises(ValueError):
            build_trigger_effects_json(bad, "bad")

    def test_shadow_snapshot_projection_compares_python_rounding(self):
        python = {
            "emotions": {"happy": 15}, "behavior_scores": {"cheerful": 7},
            "energy": 75, "relationship": {"trust": 50.0}, "age": 20.0,
            "user_states": ["thanks"],
            "recent_events": [{"name": "user_message", "at": 80.0, "detail": "thanks"}],
        }
        rust = {
            "emotions": {"happy": 14.6}, "behaviors": {"cheerful": 7.4},
            "energy": 75.4, "relationship": {"trust": 50.0000001},
            "last_interaction": 80.0, "user_states": ["thanks"],
            "recent_events": [{"name": "user_message", "at": 80.0, "detail": "thanks"}],
        }
        result = RustEmotionShadow.compare_snapshots(python, rust, now=100.0)
        self.assertTrue(result["equal"])
        self.assertEqual(result["differences"], {})

    def test_shadow_comparison_can_exclude_python_owned_feedback_history(self):
        python = {
            "emotions": {}, "behavior_scores": {}, "energy": 76,
            "relationship": {}, "age": 0.0, "user_states": [],
            "recent_events": [{"name": "feedback_observed", "at": 10.0, "detail": "liked_support"}],
        }
        rust = {
            "emotions": {}, "behaviors": {}, "energy": 76.0,
            "relationship": {}, "last_interaction": 10.0, "user_states": [],
            "recent_events": [],
        }
        result = RustEmotionShadow.compare_snapshots(
            python, rust, now=10.0, compare_events=False
        )
        self.assertTrue(result["equal"])



    def test_shadow_comparison_treats_model_signal_state_as_unordered(self):
        python = {
            "emotions": {}, "behavior_scores": {}, "energy": 76,
            "relationship": {}, "age": 0.0, "user_states": ["thanks", "down", "gaming"],
            "recent_events": [],
        }
        rust = {
            "emotions": {}, "behaviors": {}, "energy": 76.0,
            "relationship": {}, "last_interaction": 10.0,
            "user_states": ["gaming", "thanks", "down"], "recent_events": [],
        }
        result = RustEmotionShadow.compare_snapshots(python, rust, now=10.0)
        self.assertTrue(result["equal"], result["differences"])

    def test_python_state_seed_projects_only_shared_rust_domain_fields(self):
        runtime_module = types.ModuleType("kira.emotion.runtime")
        runtime_module.EMOTIONS = {"happy", "sad"}
        runtime_module.BEHAVIORS = {"playful", "gentle"}
        runtime_module.USER_EFFECTS = {"thanks": object()}
        runtime_module.DEFAULTS = {
            "relationship": {
                "trust": 50.0, "closeness": 28.0, "familiarity": 12.0,
                "comfort": 45.0, "tension": 0.0,
            }
        }
        python_state = {
            "updated": 1010.0,
            "last_interaction": 1000.0,
            "emotions": {"happy": 25.5, "sad": 120.0, "unknown": 10.0},
            "behaviors": {"playful": 18.5, "unknown": 9.0},
            "energy": 88.0,
            "relationship": {"trust": 61.0, "tension": 4.0},
            "last_user_signals": ["thanks", "unsupported"],
            "recent_events": [
                {"name": "user_message", "at": 1005.0, "detail": "ok"},
                {"name": "x" * 100, "at": 9000.0, "detail": "y" * 300},
            ],
            "memories": [{"text": "Python-owned memory"}],
            "personality_traits": {"curiosity": 0.8},
            "feedback_evidence": {"liked_support": {"count": 2}},
        }
        with patch.dict(sys.modules, {"kira.emotion.runtime": runtime_module}):
            payload = json.loads(build_rust_state_json(python_state, 2000.0))

        self.assertEqual(payload["schema"], 1)
        self.assertEqual(payload["updated_at"], 1010.0)
        self.assertEqual(payload["last_interaction"], 1000.0)
        self.assertEqual(payload["emotions"], {"happy": 25.5, "sad": 100.0})
        self.assertEqual(payload["behaviors"], {"playful": 18.5})
        self.assertEqual(payload["energy"], 88.0)
        self.assertEqual(payload["relationship"], {
            "trust": 61.0, "closeness": 28.0, "familiarity": 12.0,
            "comfort": 45.0, "tension": 4.0,
        })
        self.assertEqual(payload["last_user_signals"], ["thanks"])
        self.assertEqual(payload["recent_events"][0]["name"], "user_message")
        self.assertEqual(payload["recent_events"][1]["at"], 2000.0)
        self.assertEqual(len(payload["recent_events"][1]["name"]), 80)
        self.assertEqual(len(payload["recent_events"][1]["detail"]), 180)
        self.assertNotIn("memories", payload)
        self.assertNotIn("personality_traits", payload)
        self.assertNotIn("feedback_evidence", payload)

    def test_python_state_seed_rejects_bad_time_and_non_mapping(self):
        runtime_module = types.ModuleType("kira.emotion.runtime")
        runtime_module.EMOTIONS = set()
        runtime_module.BEHAVIORS = set()
        runtime_module.USER_EFFECTS = {}
        runtime_module.DEFAULTS = {"relationship": {}}
        with patch.dict(sys.modules, {"kira.emotion.runtime": runtime_module}):
            with self.assertRaises(ValueError):
                build_rust_state_json({}, float("nan"))
            with self.assertRaises(ValueError):
                build_rust_state_json([], 10.0)


    def test_create_fails_explicitly_without_extension_and_never_falls_back(self):
        with patch(
            "kira.emotion.rust_shadow.importlib.import_module",
            side_effect=ImportError("extension missing"),
        ):
            with self.assertRaises(RustEmotionUnavailable):
                RustEmotionShadow.create(SimpleNamespace(rules={}, events={}), 10.0)

    def test_create_uses_policy_restore_when_python_state_is_supplied(self):
        calls = {}
        class FakeEngine:
            @classmethod
            def with_config(cls, **kwargs):
                calls["fresh"] = kwargs
                return cls()
            @classmethod
            def from_json_with_config(cls, payload, **kwargs):
                calls["restore"] = (json.loads(payload), kwargs)
                return cls()
        extension = types.ModuleType("kira_emotional_engine")
        extension.EmotionalEngine = FakeEngine
        runtime_module = types.ModuleType("kira.emotion.runtime")
        runtime_module.EMOTIONS = {"happy"}
        runtime_module.BEHAVIORS = {"playful"}
        runtime_module.USER_EFFECTS = {}
        runtime_module.DEFAULTS = {"relationship": {
            "trust": 50.0, "closeness": 28.0, "familiarity": 12.0,
            "comfort": 45.0, "tension": 0.0,
        }}
        with patch.dict(sys.modules, {
            "kira_emotional_engine": extension,
            "kira.emotion.runtime": runtime_module,
        }):
            shadow = RustEmotionShadow.create(
                SimpleNamespace(rules={}, events={}),
                1000.0,
                python_state={"updated": 900.0, "emotions": {"happy": 10.0}},
            )
        self.assertIsInstance(shadow, RustEmotionShadow)
        self.assertEqual(calls["restore"][0]["updated_at"], 900.0)
        self.assertEqual(calls["restore"][0]["emotions"], {"happy": 10.0})
        self.assertNotIn("now", calls["restore"][1])
        self.assertNotIn("fresh", calls)

if __name__ == "__main__":
    unittest.main()
