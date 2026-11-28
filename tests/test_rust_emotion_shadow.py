import json
import unittest
from types import SimpleNamespace

from kira.emotion.rust_shadow import (
    RustEmotionShadow,
    build_runtime_kwargs,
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


if __name__ == "__main__":
    unittest.main()
