import json
import tempfile
import threading
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import sys
import types

from kira.emotion.rust_shadow import RustEmotionShadow, RustEmotionUnavailable
from kira.emotion.rust_policy import (
    build_runtime_kwargs,
    build_rust_state_json,
    build_trigger_effects_json,
)
from kira.emotion.rust_persistence import (
    RustCharacterStatePersistence,
    RustSnapshotPersistenceError,
    build_runtime_config_json,
    create_rust_character_state,
)


def _snapshot_payload(character_id, now, *, engine_extra=None):
    """Build a structurally valid v3 bridge snapshot for persistence adapter unit tests."""
    engine_state = {
        "schema": 1, "updated_at": now, "emotions": {},
        "behaviors": {"playful": 15.0, "affectionate": 14.0, "teasing": 8.0, "sarcastic": 6.0},
        "energy": 76.0,
        "relationship": {"trust": 50.0, "closeness": 28.0, "familiarity": 12.0, "comfort": 45.0, "tension": 0.0},
        "last_signal": "", "last_interaction": 0.0, "last_user_signals": [], "recent_events": [],
    }
    engine_state.update(engine_extra or {})
    runtime_config = {
        "emotion_half_life_s": 1320.0, "behavior_half_life_s": 3300.0,
        "energy_recovery_per_second": 0.0032, "user_message_energy_cost": 0.7,
        "reply_energy_cost": 0.35, "relationship_tension_recovery_per_day": 2.0,
        "wait_after_s": 2700.0, "away_after_s": 21600.0, "very_long_away_s": 86400.0,
        "event_limit": 80,
        "relationship_deltas": {
            "thanks_closeness": 0.12, "thanks_comfort": 0.10,
            "apology_tension": -0.8, "apology_trust": 0.08,
            "hostile_tension": 0.5, "hostile_comfort": -0.12,
            "familiarity_per_message": 0.025, "reply_closeness": 0.025,
            "liked_feedback_comfort": 0.08, "liked_feedback_trust": 0.04,
            "disliked_teasing_comfort": 0.10, "disliked_teasing_trust": 0.06,
            "disliked_teasing_tension": -0.08, "accuracy_correction_trust": -0.12,
        },
    }
    return {
        "schema_version": 3, "character_id": character_id,
        "profile": {"id": character_id, "display_name": character_id, "identity_version": 1, "baseline_traits": {}},
        "captured_at": now,
        "emotional_engine_json": json.dumps(engine_state),
        "runtime_config_json": json.dumps(runtime_config),
        "self_model": {
            "character_id": character_id, "evidence": [], "capabilities": [], "limits": [],
            "active_hint": None, "uncertainty_count": 0, "verified_corrections": 0, "error_count": 0,
            "last_reflection_at": 0, "reflection_window_started_at": 0, "reflection_window_count": 0,
            "last_reflection_evidence_ids": [], "reflection_evidence_history": [],
        },
        "emotional_memories": [],
    }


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
        for invalid_rules in (
            {"event_limit": True},
            {"energy_recovery_per_second": True},
        ):
            with self.subTest(invalid_rules=invalid_rules), self.assertRaises(ValueError):
                build_runtime_kwargs(SimpleNamespace(rules={"emotional_runtime": invalid_rules}), 10.0)

    def test_relationship_delta_serializer_matches_python_numeric_coercion(self):
        library = SimpleNamespace(rules={"emotional_runtime": {
            "relationship_deltas": {
                "thanks_closeness": "0.5",
                "tension_recovery_per_day": "9.0",
                "unknown_python_key": "ignored",
            },
        }})
        kwargs = build_runtime_kwargs(library, 10.0)
        self.assertEqual(
            json.loads(kwargs["relationship_deltas_json"]),
            {"thanks_closeness": 0.5},
        )

        for invalid_deltas in (
            {"thanks_closeness": "not-a-number"},
            {"thanks_closeness": True},
        ):
            invalid = SimpleNamespace(rules={"emotional_runtime": {
                "relationship_deltas": invalid_deltas,
            }})
            with self.subTest(invalid_deltas=invalid_deltas), self.assertRaises(ValueError):
                build_runtime_kwargs(invalid, 10.0)

    def test_event_serializer_normalizes_numeric_values_and_ignores_non_string_keys(self):
        library = SimpleNamespace(events={"victory": {
            "runtime_emotions": {"excited": "22.5", 7: 100},
            "runtime_behaviors": {"cheerful": True},
        }})
        self.assertEqual(
            json.loads(build_trigger_effects_json(library, "victory")),
            {
                "runtime_emotions": {"excited": 22.5},
                "runtime_behaviors": {"cheerful": 1.0},
            },
        )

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
        ignored = SimpleNamespace(events={"unknown": {
            "runtime_emotions": {"not_an_emotion": 9, "excited": 4},
            "runtime_behaviors": {"not_a_behavior": 8},
        }})
        self.assertEqual(
            json.loads(build_trigger_effects_json(ignored, "unknown")),
            {"runtime_emotions": {"excited": 4.0}, "runtime_behaviors": {}},
        )
        bad = SimpleNamespace(events={"bad": {"runtime_emotions": {"happy": float("nan")}}})
        with self.assertRaises(ValueError):
            build_trigger_effects_json(bad, "bad")

    def test_canonical_event_dispatch_is_character_scoped_and_deduplicated(self):
        class Engine:
            def __init__(self):
                self.calls = []

            def apply_event_json(self, character_id, payload, profile_traits_json):
                self.calls.append((character_id, json.loads(payload), json.loads(profile_traits_json)))
                return len(self.calls) == 1

        engine = Engine()
        shadow = RustEmotionShadow(engine, character_id="kira", profile_traits={"warmth": 0.8})
        event = {
            "event_id": "event-1", "character_id": "kira", "occurred_at": 10.0,
            "confidence": 1.0, "provenance": "classifier",
            "payload": {"kind": "user_message", "signals": ["praise"]},
        }
        self.assertTrue(shadow.apply_event(event))
        self.assertFalse(shadow.apply_event(event))
        self.assertEqual(engine.calls[0][0], "kira")
        self.assertEqual(engine.calls[0][1], event)
        self.assertEqual(engine.calls[0][2], {"warmth": 0.8})
        with self.assertRaises(ValueError):
            shadow.apply_event({**event, "character_id": "ren"})
        self.assertEqual(len(engine.calls), 2)


    def test_legacy_shadow_operations_are_serialized_as_canonical_events(self):
        class Engine:
            def __init__(self):
                self.events = []

            def apply_event_json(self, character_id, payload, profile_traits_json="{}"):
                self.events.append((character_id, json.loads(payload), json.loads(profile_traits_json)))
                return True

        library = SimpleNamespace(events={"victory": {
            "runtime_emotions": {"excited": 20},
            "runtime_behaviors": {"cheerful": 10},
        }})
        engine = Engine()
        shadow = RustEmotionShadow(engine, library=library, character_id="kira")
        shadow.observe_user_message(["praise"], 10.0)
        shadow.on_model_signals(["thanks"], 11.0, 0.6)
        shadow.observe_reply(["happy"], 12.0, 55.0)
        shadow.trigger("victory", 13.0, "won match")
        shadow.observe_absence(60.0, 14.0)
        shadow.observe_return(15.0)
        shadow.observe_initiative("check_in", 35.0, 16.0)
        shadow.reset(17.0)

        self.assertEqual(len(engine.events), 8)
        self.assertEqual([item[1]["payload"]["kind"] for item in engine.events], [
            "user_message", "model_signals", "reply", "library_event",
            "absence", "return", "initiative", "reset",
        ])
        self.assertEqual(engine.events[0][1]["provenance"], "classifier")
        self.assertEqual(engine.events[1][1]["provenance"], "model_inference")
        self.assertEqual(engine.events[2][1]["payload"]["intensity"], 55.0)
        self.assertEqual(engine.events[3][1]["payload"]["effects"]["runtime_emotions"]["excited"], 20)
        self.assertEqual(engine.events[6][1]["payload"]["initiative_kind"], "check_in")
        self.assertEqual(len({item[1]["event_id"] for item in engine.events}), 8)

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
                {"name": " event ", "at": 1006.0, "detail": "kept verbatim"},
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
        self.assertEqual(payload["recent_events"][1]["name"], " event ")
        self.assertEqual(payload["recent_events"][1]["detail"], "kept verbatim")
        self.assertEqual(payload["recent_events"][2]["at"], 2000.0)
        self.assertEqual(len(payload["recent_events"][2]["name"]), 80)
        self.assertEqual(len(payload["recent_events"][2]["detail"]), 180)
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

            # A shadow seed must never silently turn corrupt authoritative values
            # into plausible defaults; fail closed before constructing Rust state.
            for invalid_state in (
                {"emotions": {"happy": float("nan")}},
                {"emotions": {"happy": None}},
                {"emotions": {"happy": True}},
                {"energy": float("inf")},
                {"energy": None},
                {"energy": True},
                {"updated": None},
                {"updated": True},
                {"last_interaction": None},
                {"last_interaction": False},
                {"relationship": {"trust": "not-a-number"}},
                {"relationship": {"trust": None}},
                {"relationship": {"trust": False}},
                {"recent_events": [{"name": "message", "at": float("-inf")}]},
                {"recent_events": [{"name": "message", "at": None}]},
                {"recent_events": [{"name": "message", "at": True}]},
                {"emotions": []},
                {"relationship": []},
                {"last_user_signals": "thanks"},
                {"recent_events": ["not-an-event"]},
            ):
                with self.subTest(invalid_state=invalid_state):
                    with self.assertRaises(ValueError):
                        build_rust_state_json(invalid_state, 10.0)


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



    def test_runtime_config_json_preserves_complete_policy_shape(self):
        library = SimpleNamespace(rules={"emotional_runtime": {
            "emotion_half_life_s": 900.0,
            "event_limit": 40,
            "relationship_deltas": {"thanks_closeness": 0.5},
        }})
        config = json.loads(build_runtime_config_json(library, 100.0))
        self.assertEqual(config["emotion_half_life_s"], 900.0)
        self.assertEqual(config["event_limit"], 40)
        self.assertEqual(config["relationship_deltas"], {"thanks_closeness": 0.5})
        self.assertNotIn("now", config)

    def test_character_snapshot_persistence_round_trips_each_character_separately(self):
        class FakeCharacterState:
            def __init__(self, character_id, value):
                self.character_id = character_id
                self.value = value

            def snapshot_json(self, now):
                return json.dumps(_snapshot_payload(self.character_id, now, engine_extra={"value": self.value}))

            def restore_snapshot_json(self, payload, now):
                snapshot = json.loads(payload)
                if snapshot["character_id"] != self.character_id:
                    raise ValueError("scope mismatch")
                if snapshot["captured_at"] > now:
                    raise ValueError("future snapshot")
                self.value = json.loads(snapshot["emotional_engine_json"])["value"]

        with tempfile.TemporaryDirectory() as directory:
            kira_store = RustCharacterStatePersistence(directory, "kira")
            ren_store = RustCharacterStatePersistence(directory, "ren")
            kira_store.save(FakeCharacterState("kira", {"uncertainty": 7}), 100)
            ren_store.save(FakeCharacterState("ren", {"uncertainty": 2}), 110)
            self.assertNotEqual(kira_store.path, ren_store.path)

            kira_restored = FakeCharacterState("kira", {})
            ren_restored = FakeCharacterState("ren", {})
            self.assertEqual(kira_store.restore(kira_restored, 200), 100)
            self.assertEqual(ren_store.restore(ren_restored, 200), 110)
            self.assertEqual(kira_restored.value, {"uncertainty": 7})
            self.assertEqual(ren_restored.value, {"uncertainty": 2})

    def test_character_snapshot_persistence_rejects_foreign_future_and_stale_state(self):
        class FakeCharacterState:
            character_id = "kira"
            snapshot_calls = 0
            def snapshot_json(self, now):
                self.snapshot_calls += 1
                return json.dumps(_snapshot_payload(self.character_id, now))
            def restore_snapshot_json(self, payload, now):
                raise AssertionError("invalid envelope must be rejected before Rust restore")

        with tempfile.TemporaryDirectory() as directory:
            store = RustCharacterStatePersistence(directory, "kira")
            state = FakeCharacterState()
            with self.assertRaises(ValueError):
                store.save(state, True)
            store.save(state, 100.25)
            self.assertEqual(state.snapshot_calls, 1)
            with self.assertRaises(RustSnapshotPersistenceError):
                store.save(state, 99.5)
            self.assertEqual(state.snapshot_calls, 1)

            envelope = json.loads(store.path.read_text(encoding="utf-8"))
            envelope["character_id"] = "ren"
            store.path.write_text(json.dumps(envelope), encoding="utf-8")
            with self.assertRaises(RustSnapshotPersistenceError):
                store.restore(state, 200)

            envelope["character_id"] = "kira"
            envelope["captured_at"] = 300
            envelope["snapshot"]["captured_at"] = 300
            store.path.write_text(json.dumps(envelope), encoding="utf-8")
            with self.assertRaises(RustSnapshotPersistenceError):
                store.restore(state, 200)

    def test_character_snapshot_atomic_write_failure_keeps_previous_file(self):
        class FakeCharacterState:
            character_id = "mika"
            value = 1
            def snapshot_json(self, now):
                return json.dumps(_snapshot_payload(self.character_id, now, engine_extra={"value": self.value}))

        with tempfile.TemporaryDirectory() as directory:
            store = RustCharacterStatePersistence(directory, "mika")
            state = FakeCharacterState()
            store.save(state, 100)
            original = store.path.read_text(encoding="utf-8")
            state.value = 2
            with patch("kira.emotion.rust_persistence.os.replace", side_effect=OSError("disk failure")):
                with self.assertRaises(RustSnapshotPersistenceError):
                    store.save(state, 200)
            self.assertEqual(store.path.read_text(encoding="utf-8"), original)
            self.assertEqual(list(Path(directory).glob(".*.tmp")), [])

    def test_character_snapshot_persistence_matches_python_profile_id_contract(self):
        for invalid in ("", "../kira", "bad/id", "a" * 81):
            with self.assertRaises(ValueError):
                RustCharacterStatePersistence("unused", invalid)

        for valid in ("kira", "Kira", "custom_character_01", "a" * 47, "a" * 80):
            with self.subTest(valid=valid):
                store = RustCharacterStatePersistence("unused", valid)
                self.assertEqual(store.character_id, valid)

    def test_create_rust_character_state_uses_snapshot_bridge_and_runtime_policy(self):
        calls = {}
        class FakeCharacterState:
            def __init__(self, *args):
                calls["args"] = args
        extension = types.ModuleType("kira_emotional_engine")
        extension.CharacterState = FakeCharacterState
        library = SimpleNamespace(rules={"emotional_runtime": {"emotion_half_life_s": 900.0}})
        with patch.dict(sys.modules, {"kira_emotional_engine": extension}):
            state = create_rust_character_state("kira", "Kira", library, 100.0)
        self.assertIsInstance(state, FakeCharacterState)
        self.assertEqual(calls["args"][0:3], ("kira", "Kira", 1))
        self.assertEqual(json.loads(calls["args"][4])["emotion_half_life_s"], 900.0)


    def test_character_snapshot_persistence_rejects_negative_or_out_of_range_existing_time(self):
        class FakeCharacterState:
            character_id = "kira"
            snapshot_calls = 0
            def snapshot_json(self, now):
                self.snapshot_calls += 1
                return json.dumps(_snapshot_payload(self.character_id, now))
            def restore_snapshot_json(self, payload, now):
                raise AssertionError("invalid envelope must be rejected before Rust restore")

        with tempfile.TemporaryDirectory() as directory:
            store = RustCharacterStatePersistence(directory, "kira")
            state = FakeCharacterState()
            store.save(state, 100)
            self.assertEqual(state.snapshot_calls, 1)
            for invalid_time in (-1, 2**63, True, float("nan"), float("inf")):
                with self.subTest(invalid_time=invalid_time):
                    envelope = json.loads(store.path.read_text(encoding="utf-8"))
                    envelope["captured_at"] = invalid_time
                    envelope["snapshot"]["captured_at"] = invalid_time
                    store.path.write_text(json.dumps(envelope), encoding="utf-8")
                    with self.assertRaises(RustSnapshotPersistenceError):
                        store.save(state, 200)
                    self.assertEqual(state.snapshot_calls, 1)
                    with self.assertRaises(RustSnapshotPersistenceError):
                        store.restore(state, 200)

    def test_character_snapshot_persistence_rejects_unknown_envelope_and_snapshot_fields(self):
        class FakeCharacterState:
            character_id = "mika"
            def snapshot_json(self, now):
                return json.dumps(_snapshot_payload(self.character_id, now))
            def restore_snapshot_json(self, payload, now):
                raise AssertionError("invalid envelope must be rejected before Rust restore")

        with tempfile.TemporaryDirectory() as directory:
            store = RustCharacterStatePersistence(directory, "mika")
            state = FakeCharacterState()
            store.save(state, 100)
            for target in ("envelope", "snapshot"):
                with self.subTest(target=target):
                    payload = json.loads(store.path.read_text(encoding="utf-8"))
                    payload.pop("unexpected", None)
                    payload["snapshot"].pop("unexpected", None)
                    (payload if target == "envelope" else payload["snapshot"])["unexpected"] = True
                    store.path.write_text(json.dumps(payload), encoding="utf-8")
                    with self.assertRaises(RustSnapshotPersistenceError):
                        store.restore(state, 200)
                    with self.assertRaises(RustSnapshotPersistenceError):
                        store.save(state, 200)



    def test_save_refuses_schema_shaped_snapshot_with_corrupt_nested_payloads(self):
        class FakeCharacterState:
            character_id = "kira"
            snapshot_calls = 0

            def snapshot_json(self, now):
                self.snapshot_calls += 1
                return json.dumps(_snapshot_payload(self.character_id, now))

        with tempfile.TemporaryDirectory() as directory:
            store = RustCharacterStatePersistence(directory, "kira")
            state = FakeCharacterState()
            store.save(state, 100)
            valid = json.loads(store.path.read_text(encoding="utf-8"))

            malformed = (
                ("emotional_engine_json", "{"),
                ("emotional_engine_json", "{}"),
                ("runtime_config_json", "not-json"),
                ("runtime_config_json", "{}"),
                ("profile", []),
                ("profile", {}),
                ("profile", {
                    "id": "ren",
                    "display_name": "Ren",
                    "identity_version": 1,
                    "baseline_traits": {},
                }),
                ("self_model", []),
                ("self_model", {}),
                ("self_model", {"character_id": "ren"}),
                ("emotional_memories", {}),
                ("emotional_memories", [[]]),
                ("emotional_memories", [{}]),
            )
            for field, value in malformed:
                with self.subTest(field=field, value=value):
                    envelope = json.loads(json.dumps(valid))
                    envelope["snapshot"][field] = value
                    store.path.write_text(
                        json.dumps(envelope),
                        encoding="utf-8",
                    )
                    original = store.path.read_bytes()

                    with self.assertRaises(RustSnapshotPersistenceError):
                        store.save(state, 200)

                    self.assertEqual(store.path.read_bytes(), original)
                    # Reject before snapshot_json advances the in-memory Rust clock.
                    self.assertEqual(state.snapshot_calls, 1)


    def test_character_snapshot_save_rejects_malformed_rust_payload_before_replacing_file(self):
        class FakeCharacterState:
            character_id = "ren"
            malformed = False
            fail = False
            def snapshot_json(self, now):
                if self.fail:
                    raise RuntimeError("native snapshot validation failed")
                snapshot = _snapshot_payload(self.character_id, now)
                if self.malformed:
                    snapshot["unexpected"] = True
                return json.dumps(snapshot)

        with tempfile.TemporaryDirectory() as directory:
            store = RustCharacterStatePersistence(directory, "ren")
            state = FakeCharacterState()
            store.save(state, 100)
            original = store.path.read_text(encoding="utf-8")
            state.malformed = True
            with self.assertRaises(RustSnapshotPersistenceError):
                store.save(state, 200)
            self.assertEqual(store.path.read_text(encoding="utf-8"), original)
            state.malformed = False
            state.fail = True
            with self.assertRaises(RustSnapshotPersistenceError):
                store.save(state, 200)
            self.assertEqual(store.path.read_text(encoding="utf-8"), original)
            self.assertEqual(list(Path(directory).glob(".*.tmp")), [])

    def test_character_snapshot_concurrent_saves_preserve_newest_timestamp(self):
        entered_old_snapshot = threading.Event()
        class FakeCharacterState:
            character_id = "kira"
            def snapshot_json(self, now):
                if now == 100:
                    entered_old_snapshot.set()
                    time.sleep(0.1)
                return json.dumps(_snapshot_payload(self.character_id, now))

        with tempfile.TemporaryDirectory() as directory:
            older_store = RustCharacterStatePersistence(directory, "kira")
            newer_store = RustCharacterStatePersistence(directory, "kira")
            state = FakeCharacterState()
            errors = []
            older = threading.Thread(
                target=lambda: self._capture_thread_error(errors, older_store.save, state, 100)
            )
            newer = threading.Thread(
                target=lambda: self._capture_thread_error(errors, newer_store.save, state, 200)
            )
            older.start()
            self.assertTrue(entered_old_snapshot.wait(timeout=2))
            newer.start()
            older.join(timeout=3)
            newer.join(timeout=3)
            self.assertFalse(older.is_alive())
            self.assertFalse(newer.is_alive())
            self.assertEqual(errors, [])
            envelope = json.loads(older_store.path.read_text(encoding="utf-8"))
            self.assertEqual(envelope["captured_at"], 200)

    def test_character_snapshot_restore_serializes_with_save_for_same_character(self):
        restore_entered = threading.Event()
        release_restore = threading.Event()
        save_snapshot_started = threading.Event()

        def snapshot(now):
            if now == 200:
                save_snapshot_started.set()
            return json.dumps(_snapshot_payload("kira", now))

        class InitialState:
            character_id = "kira"
            snapshot_json = staticmethod(snapshot)

        class BlockingRestoreState:
            character_id = "kira"

            def restore_snapshot_json(self, payload, now):
                restore_entered.set()
                if not release_restore.wait(timeout=3):
                    raise RuntimeError("test restore release timed out")

        class SaveState:
            character_id = "kira"
            snapshot_json = staticmethod(snapshot)

        with tempfile.TemporaryDirectory() as directory:
            store = RustCharacterStatePersistence(directory, "kira")
            store.save(InitialState(), 100)
            errors = []
            restoring = threading.Thread(
                target=lambda: self._capture_thread_error(
                    errors, store.restore, BlockingRestoreState(), 200
                )
            )
            saving = threading.Thread(
                target=lambda: self._capture_thread_error(
                    errors, store.save, SaveState(), 200
                )
            )
            restoring.start()
            self.assertTrue(restore_entered.wait(timeout=2))
            saving.start()
            try:
                # The writer must not even begin snapshot generation while restore owns the path lock.
                self.assertFalse(save_snapshot_started.wait(timeout=0.1))
            finally:
                release_restore.set()
            restoring.join(timeout=3)
            saving.join(timeout=3)

            self.assertFalse(restoring.is_alive())
            self.assertFalse(saving.is_alive())
            self.assertEqual(errors, [])
            self.assertTrue(save_snapshot_started.is_set())
            envelope = json.loads(store.path.read_text(encoding="utf-8"))
            self.assertEqual(envelope["captured_at"], 200)

    @staticmethod
    def _capture_thread_error(errors, callback, *args):
        try:
            callback(*args)
        except Exception as exc:
            errors.append(exc)



if __name__ == "__main__":
    unittest.main()
