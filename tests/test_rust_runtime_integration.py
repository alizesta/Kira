import gc
import json
import weakref
from contextlib import contextmanager
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import patch

from kira import mood as mood_module
from kira.emotion.rust_runtime_integration import RustMoodShadowIntegration
from kira.emotion.rust_authority import RustAuthorityError
from kira.emotion.rust_shadow import RustEmotionShadow
from kira.emotion.runtime import EmotionalRuntime


class _Runtime:
    library = None
    _state = {"updated": 100.0, "emotions": {}, "behaviors": {}, "energy": 75.0}
    _lock = threading.RLock()

    def snapshot(self, now):
        return {
            "emotions": {},
            "behavior_scores": {},
            "energy": 75,
            "relationship": {},
            "age": 0.0,
            "user_states": [],
            "recent_events": [],
        }


class _Shadow:
    def __init__(self):
        self.operations = []

    def snapshot(self, now):
        return {
            "emotions": {},
            "behaviors": {},
            "energy": 75,
            "relationship": {},
            "last_interaction": now,
            "user_states": [],
            "recent_events": [],
        }

    def export_state(self):
        return {"emotional_state_json": json.dumps({
            "emotions": {}, "behaviors": {}, "energy": 75.0,
            "relationship": {}, "last_interaction": 0.0,
            "user_states": [], "recent_events": [],
        })}


class _MemoryFacade:
    def __init__(self, order=None):
        self.order = order if order is not None else []
        self.records = []

    def register(self, character_id, display_name, baseline_traits, now, library, **kwargs):
        self.order.append(("memory-register", character_id))

    def apply_event(self, event):
        self.order.append(("aggregate-rust", event["event_id"]))
        return True

    def view(self, character_id, now):
        return {"emotional_state_json": json.dumps({
            "emotions": {}, "behaviors": {}, "energy": 75.0,
            "relationship": {}, "last_interaction": 0.0,
            "user_states": [], "recent_events": [],
        })}

    def restore_memories(self, character_id, memories, now):
        self.records = list(memories)
        self.order.append(("memory-restore", character_id))
        return type("Report", (), {"dropped": [], "adjusted": []})()

    def sync_memories(self, character_id, memories, now):
        self.records = list(memories)
        self.order.append(("memory-sync", character_id))
        return type("Report", (), {"dropped": [], "adjusted": [], "__dict__": {}})()

    def compare_memories(self, character_id, memories, now):
        return {"equal": self.records == list(memories), "differences": []}

    def recall_memories(self, character_id, query, now, limit=4):
        return []

    def save(self, character_id, now):
        self.order.append(("save", character_id))

class RustMoodShadowIntegrationTests(unittest.TestCase):
    def test_default_off_never_constructs_extension(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            with patch.object(RustEmotionShadow, "create") as create:
                self.assertIsNone(integration.prepare("kira", _Runtime(), 100.0))
                create.assert_not_called()

    def test_explicit_enable_mirrors_and_validates_without_publishing_rust(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            runtime = _Runtime()
            shadow = _Shadow()
            integration.set_enabled("kira", True)
            with patch.object(RustEmotionShadow, "create", return_value=shadow), patch(
                "kira.emotion.rust_runtime_integration.RustSelfAwarenessShadow.create",
                return_value=_MemoryFacade(),
            ), patch.object(
                RustEmotionShadow,
                "compare_snapshots",
                return_value={"equal": True, "differences": {}},
            ):
                prepared = integration.prepare("kira", runtime, 100.0)
                self.assertIs(prepared, shadow)
                accepted = integration.verify(
                    "kira",
                    runtime.snapshot(100.0),
                    prepared,
                    100.0,
                    lambda mirror: mirror.operations.append("user-message"),
                )
            self.assertTrue(accepted)
            self.assertEqual(shadow.operations, ["user-message"])
            self.assertTrue(integration._rollout.is_enabled("kira"))

    def test_canonical_event_runs_in_rust_before_python_oracle_once(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            integration.set_enabled("kira", True)
            shadow = _Shadow()
            order = []

            memory_facade = _MemoryFacade()
            shadow.memory_facade = memory_facade
            shadow.memory_source = lambda: []
            integration._feedback_shadows["kira"] = memory_facade
            shadow.apply_event = lambda event: (order.append(("rust", event["event_id"])) or True)
            event = {
                "event_id": "evt-1", "character_id": "kira", "occurred_at": 100.0,
                "confidence": 1.0, "provenance": "classifier",
                "payload": {"kind": "user_message", "signals": ["praise"]},
            }
            python_snapshot = _Runtime().snapshot(100.0)
            with patch.object(
                RustEmotionShadow, "compare_snapshots",
                return_value={"equal": True, "differences": {}},
            ):
                result = integration.verify_event(
                    "kira", shadow, event, 100.0,
                    lambda: (order.append(("python", "once")) or python_snapshot),
                )
            self.assertEqual(result, python_snapshot)
            self.assertEqual(order, [("rust", "evt-1"), ("aggregate-rust", "evt-1"), ("python", "once"), ("save", "kira")])
            self.assertTrue(integration._rollout.is_enabled("kira"))

    def test_typed_feedback_runs_in_facade_before_python_oracle_once(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            integration.set_enabled("kira", True)
            order = []

            class Runtime(_Runtime):
                base_traits = {"warmth": 0.76}
                library = None

            class Facade(_MemoryFacade):
                def __init__(self):
                    super().__init__(order)

                def register(self, character_id, display_name, baseline_traits, now, library, **kwargs):
                    order.append(("register", character_id))

                def restore_memories(self, character_id, memories, now):
                    order.append(("restore-memories", character_id))
                    self.records = list(memories)
                    return type("Report", (), {"dropped": [], "adjusted": [], "__dict__": {}})()

                def apply_event(self, event):
                    order.append(("rust", event["payload"]["category"]))
                    return True

                def view(self, character_id, now):
                    return {
                        "learning": {"profile": {"traits": {"warmth": 0.76}}},
                        "emotional_state_json": (
                            '{"emotions":{},"behaviors":{},"energy":75.0,"relationship":{},'
                            '"last_interaction":0.0,"user_states":[],"recent_events":[]}'
                        ),
                    }

                def save(self, character_id, now):
                    order.append(("save", character_id))

                def compare_memories(self, character_id, memories, now):
                    return {"equal": True, "differences": []}

                def recall_memories(self, character_id, query, now, limit=4):
                    return []

            facade = Facade()
            event = {
                "event_id": "feedback-1", "character_id": "kira",
                "occurred_at": 100.0, "confidence": 1.0,
                "provenance": "classifier",
                "payload": {"kind": "feedback", "category": "liked_support", "evidence_confidence": 1.0},
            }
            python_snapshot = {
                "personality_traits": {"warmth": 0.76},
                "emotions": {}, "behavior_scores": {}, "energy": 75,
                "relationship": {}, "age": 0.0, "user_states": [], "recent_events": [],
            }
            with patch("kira.emotion.rust_runtime_integration.DATA_DIR", Path(directory)), patch(
                "kira.emotion.rust_runtime_integration.RustSelfAwarenessShadow.create",
                return_value=facade,
            ):
                emotion_shadow = _Shadow()
                emotion_shadow.apply_event = lambda event: True
                result = integration.verify_feedback_event(
                    "kira", Runtime(), emotion_shadow, event, 100.0,
                    lambda: (order.append(("python", "once")) or python_snapshot),
                )
            self.assertIs(result, python_snapshot)
            self.assertEqual(
                order,
                [("register", "kira"), ("restore-memories", "kira"),
                 ("save", "kira"), ("rust", "liked_support"),
                 ("python", "once"), ("save", "kira")],
            )
            self.assertTrue(integration._rollout.is_enabled("kira"))

    def test_duplicate_feedback_event_does_not_replay_python_oracle(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            integration.set_enabled("kira", True)
            calls = []

            class Runtime(_Runtime):
                base_traits = {"warmth": 0.76}
                library = None

            class Facade(_MemoryFacade):
                def __init__(self):
                    super().__init__(calls)

                def register(self, character_id, display_name, baseline_traits, now, library, **kwargs):
                    calls.append(("register", character_id))

                def restore_memories(self, character_id, memories, now):
                    calls.append(("restore-memories", character_id))
                    self.records = list(memories)
                    return type("Report", (), {"dropped": [], "adjusted": []})()

                def view(self, character_id, now):
                    return {"emotional_state_json": json.dumps({
                        "emotions": {}, "behaviors": {}, "energy": 75.0,
                        "relationship": {}, "last_interaction": 0.0,
                        "user_states": [], "recent_events": [],
                    })}

                def compare_memories(self, character_id, memories, now):
                    return {"equal": True, "differences": []}

                def recall_memories(self, character_id, query, now, limit=4):
                    return []

                def save(self, character_id, now):
                    calls.append(("save", character_id))

                def apply_event(self, event):
                    calls.append(("rust-duplicate", event["event_id"]))
                    return False

            event = {
                "event_id": "feedback-retry", "character_id": "kira",
                "occurred_at": 100.0, "confidence": 1.0,
                "provenance": "classifier",
                "payload": {"kind": "feedback", "category": "liked_support", "evidence_confidence": 1.0},
            }
            with patch("kira.emotion.rust_runtime_integration.DATA_DIR", Path(directory)), patch(
                "kira.emotion.rust_runtime_integration.RustSelfAwarenessShadow.create",
                return_value=Facade(),
            ):
                emotion_shadow = _Shadow()
                emotion_shadow.apply_event = lambda event: False
                result = integration.verify_feedback_event(
                    "kira", Runtime(), emotion_shadow, event, 100.0,
                    lambda: calls.append(("python", "must-not-run")),
                )
            self.assertIsNone(result)
            self.assertEqual(calls, [("register", "kira"), ("restore-memories", "kira"),
                                    ("save", "kira"), ("rust-duplicate", "feedback-retry")])
            self.assertTrue(integration._rollout.is_enabled("kira"))

    def test_live_memory_observer_dispatches_typed_event_to_aggregate(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            integration.set_enabled("kira", True)
            order = []

            class Runtime:
                _lock = threading.RLock()
                _state = {"memories": [{
                    "kind": "interaction", "signal": "stressed",
                    "text": "The user was stressed before an exam",
                    "impact": 16.0, "created": 100.0, "reinforced_at": 100.0,
                    "last_recalled": 0.0, "recall_count": 0, "reinforcements": 0,
                }]}

            class EmotionShadow:
                def apply_event(self, event):
                    order.append(("emotion-event", event["event_id"]))
                    return True

                def export_state(self):
                    return {"emotional_state_json": json.dumps({
                        "emotions": {}, "behaviors": {}, "energy": 75.0,
                        "relationship": {}, "last_interaction": 0.0,
                        "user_states": [], "recent_events": [],
                    })}

            class Facade:
                def observe_memory(self, character_id, kind, text, impact, now, signal, mirror=None):
                    order.append((character_id, kind, text, impact, now, signal))
                    mirror({
                        "event_id": "memory-test-1", "character_id": character_id,
                        "occurred_at": now, "confidence": 1.0, "provenance": "system",
                        "payload": {"kind": "memory_created", "memory": {}},
                    })

                def view(self, character_id, now):
                    return {"emotional_state_json": json.dumps({
                        "emotions": {}, "behaviors": {}, "energy": 75.0,
                        "relationship": {}, "last_interaction": 0.0,
                        "user_states": [], "recent_events": [],
                    })}

                def compare_memories(self, character_id, memories, now):
                    return {"equal": True, "differences": []}

            runtime = Runtime()
            facade = Facade()
            integration._feedback_shadows["kira"] = facade
            integration._shadows["kira"] = EmotionShadow()
            integration._record_memory_event(
                "kira", runtime, "interaction", "The user was stressed before an exam",
                16.0, 100.0, "stressed",
            )
            self.assertEqual(order, [
                ("kira", "interaction", "The user was stressed before an exam", 16.0, 100.0, "stressed"),
                ("emotion-event", "memory-test-1"),
            ])
            self.assertTrue(integration._rollout.is_enabled("kira"))

    def test_authority_activation_fails_closed_until_restart_and_rollback_gates_exist(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            integration.set_enabled("kira", True)
            acceptance = {name: True for name in integration.authority_required_gates()}
            with self.assertRaises(RustAuthorityError):
                integration.set_authority_enabled("kira", True, acceptance)
            self.assertFalse(integration.is_authoritative("kira"))

    def test_live_memory_recall_is_compared_and_mismatch_disables_only_owner(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            integration.set_enabled("kira", True)
            integration.set_enabled("ren", True)
            facade = _MemoryFacade()
            integration._feedback_shadows["kira"] = facade
            integration._verify_memory_recall("kira", _Runtime(), "exam", 100.0, 4, [])
            self.assertTrue(integration._rollout.is_enabled("kira"))

            class DivergentFacade(_MemoryFacade):
                def recall_memories(self, character_id, query, now, limit=4):
                    return [{"text": "different"}]

            integration._feedback_shadows["kira"] = DivergentFacade()
            runtime = _Runtime()
            integration._verify_memory_recall("kira", runtime, "exam", 101.0, 4, [])
            self.assertFalse(integration._rollout.is_enabled("kira"))
            self.assertTrue(integration._rollout.is_enabled("ren"))
            self.assertIsNone(runtime.memory_observer if hasattr(runtime, "memory_observer") else None)

    def test_canonical_reset_reseeds_memory_after_python_reset(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            integration.set_enabled("kira", True)
            shadow = _Shadow()
            order = []

            memory_facade = _MemoryFacade(order)
            shadow.memory_facade = memory_facade
            shadow.memory_source = lambda: []
            integration._feedback_shadows["kira"] = memory_facade
            shadow.apply_event = lambda event: (order.append(("rust", event["payload"]["kind"])) or True)
            event = {
                "event_id": "reset-1", "character_id": "kira", "occurred_at": 100.0,
                "confidence": 1.0, "provenance": "system",
                "payload": {"kind": "reset"},
            }
            python_snapshot = _Runtime().snapshot(100.0)

            with patch.object(
                RustEmotionShadow, "compare_snapshots",
                return_value={"equal": True, "differences": {}},
            ):
                result = integration.verify_event(
                    "kira", shadow, event, 100.0,
                    lambda: (order.append(("python", "reset")) or python_snapshot),
                )

            self.assertEqual(result, python_snapshot)
            self.assertEqual(order, [("rust", "reset"), ("aggregate-rust", "reset-1"),
                                    ("python", "reset"), ("save", "kira")])

    def test_parity_mismatch_disables_only_the_affected_character(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            runtime = _Runtime()
            kira_shadow = _Shadow()
            ren_shadow = _Shadow()
            integration.set_enabled("kira", True)
            integration.set_enabled("ren", True)
            with patch.object(
                RustEmotionShadow, "create", side_effect=[kira_shadow, ren_shadow]
            ), patch.object(
                RustEmotionShadow,
                "compare_snapshots",
                return_value={"equal": False, "differences": {"energy": {"python": 75, "rust": 74}}},
            ):
                kira = integration.prepare("kira", runtime, 100.0)
                ren = integration.prepare("ren", runtime, 100.0)
                accepted = integration.verify(
                    "kira", runtime.snapshot(100.0), kira, 100.0, lambda mirror: None
                )
            self.assertFalse(accepted)
            self.assertFalse(integration._rollout.is_enabled("kira"))
            self.assertTrue(integration._rollout.is_enabled("ren"))

    def test_mood_transition_lock_pins_character_context(self):
        previous_owner = mood_module._ACTIVE_CHARACTER_ID
        token = mood_module._ACTIVE_CHARACTER_CONTEXT.set("kira")
        try:
            @mood_module._serialize_character_transition
            def read_owner():
                mood_module._ACTIVE_CHARACTER_ID = "ren"
                return mood_module._current_character_id()

            self.assertEqual(read_owner(), "kira")
        finally:
            mood_module._ACTIVE_CHARACTER_CONTEXT.reset(token)
            mood_module._ACTIVE_CHARACTER_ID = previous_owner

    def test_mood_transition_locks_allow_different_characters_in_parallel(self):
        rendezvous = threading.Barrier(2)
        errors = []

        @mood_module._serialize_character_transition
        def meet():
            rendezvous.wait(timeout=2.0)

        def worker(character_id):
            token = mood_module._ACTIVE_CHARACTER_CONTEXT.set(character_id)
            try:
                meet()
            except Exception as error:
                errors.append(error)
            finally:
                mood_module._ACTIVE_CHARACTER_CONTEXT.reset(token)

        threads = [
            threading.Thread(target=worker, args=("kira",)),
            threading.Thread(target=worker, args=("ren",)),
        ]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join(timeout=3.0)

        self.assertTrue(all(not thread.is_alive() for thread in threads))
        self.assertEqual(errors, [])

    def test_emotional_runtime_instances_have_independent_state_and_locks(self):
        with tempfile.TemporaryDirectory() as directory:
            kira = EmotionalRuntime(path=Path(directory) / "kira.json", clock=lambda: 99.0)
            ren = EmotionalRuntime(path=Path(directory) / "ren.json", clock=lambda: 99.0)
            mika = EmotionalRuntime(path=Path(directory) / "mika.json", clock=lambda: 99.0)
            duplicate_kira = EmotionalRuntime(path=Path(directory) / "kira.json", clock=lambda: 99.0)

            self.assertIs(kira._lock, duplicate_kira._lock)
            self.assertIsNot(kira._lock, ren._lock)
            self.assertIsNot(ren._lock, mika._lock)
            self.assertIsNot(kira._state, ren._state)
            self.assertIsNot(kira.relationship_engine, ren.relationship_engine)

            kira.on_user_message("Kira only", ["praise"], now=100.0)
            ren.on_user_message("Ren only", ["hostile"], now=100.0)
            mika.on_user_message("Mika only", ["apology"], now=100.0)

            self.assertEqual(kira._state["last_user_signals"], ["praise"])
            self.assertEqual(ren._state["last_user_signals"], ["hostile"])
            self.assertEqual(mika._state["last_user_signals"], ["apology"])
            self.assertNotEqual(kira._state["relationship"], ren._state["relationship"])

    def test_memory_observer_without_rollout_does_not_use_uninitialized_result(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            runtime = _Runtime()
            runtime.memory_observer = lambda *args: None
            runtime.memory_recall_observer = lambda *args: None

            integration._record_memory_event(
                "kira", runtime, "interaction", "memory text", 8.0, 100.0, "praise",
            )

            self.assertIsNone(runtime.memory_observer)

    def test_authoritative_self_model_mutations_are_counted_for_character_rollback(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            acceptance = {
                gate: True for gate in integration.authority_required_gates()
            }
            integration._authority.set_enabled("kira", True, acceptance)

            class Facade:
                def record_user_confirmed_capability(self, *args, **kwargs):
                    return {"verified": True}

                def production_snapshot(self, *args, **kwargs):
                    return {"character_id": "kira"}

            integration._feedback_shadows["kira"] = Facade()
            integration.record_user_confirmed_capability(
                "kira", "web research", "kira-confirmation", 100.0,
            )
            self.assertEqual(integration._authority_mutations["kira"], 1)

            with patch(
                "kira.emotion.rust_self_model_observer.observe_turn",
                return_value={"evidence": 2, "errors": 0, "hint": None},
            ):
                integration.observe_self_model_turn("kira", [], None, 101.0)
            self.assertEqual(integration._authority_mutations["kira"], 2)

            self.assertEqual(
                integration.authoritative_snapshot("kira", 102.0),
                {"character_id": "kira"},
            )
            self.assertEqual(integration._authority_mutations["kira"], 3)

    def test_classification_bootstraps_mood_scope_before_character_lock(self):
        with tempfile.TemporaryDirectory() as directory:
            manager = RustMoodShadowIntegration(Path(directory) / "flags.json")
            lock = manager._lock_for("kira")
            lock_owned_during_scope = []

            class Facade:
                def classify_user_message(self, text):
                    return [text]

                def classify_feedback(self, text):
                    return text

            @contextmanager
            def character_scope(character_id):
                lock_owned_during_scope.append(lock._is_owned())
                manager._feedback_shadows[character_id] = Facade()
                yield

            with patch(
                "kira.emotion.rust_runtime_integration.integration",
                return_value=manager,
            ), patch.object(mood_module, "character_scope", character_scope):
                self.assertEqual(manager.classify_user_message("kira", "praise"), ["praise"])
                manager._feedback_shadows.clear()
                self.assertEqual(manager.classify_feedback("kira", "liked_support"), "liked_support")

            self.assertEqual(lock_owned_during_scope, [False, False])

    def test_idle_character_locks_are_not_retained_forever(self):
        with tempfile.TemporaryDirectory() as directory:
            manager = RustMoodShadowIntegration(Path(directory) / "flags.json")
            lock = manager._lock_for("ephemeral-character")
            lock_reference = weakref.ref(lock)
            self.assertIs(manager._lock_for("ephemeral-character"), lock)

            del lock
            gc.collect()

            self.assertIsNone(lock_reference())
            self.assertNotIn("ephemeral-character", manager._character_locks)

    def test_character_shadow_locks_are_independent_and_stable(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            kira_lock = integration._lock_for("kira")
            ren_lock = integration._lock_for("ren")
            self.assertIs(kira_lock, integration._lock_for("kira"))
            self.assertIsNot(kira_lock, ren_lock)

    def test_extension_failure_and_recovery_are_character_local(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            integration.set_enabled("kira", True)
            integration.set_enabled("ren", True)
            ren_shadow = _Shadow()
            with patch.object(
                integration,
                "_create_shadow",
                side_effect=[ren_shadow, RuntimeError("Kira extension unavailable")],
            ):
                self.assertIs(integration.prepare("ren", _Runtime(), 100.0), ren_shadow)
                self.assertIsNone(integration.prepare("kira", _Runtime(), 100.0))

            self.assertFalse(integration._rollout.is_enabled("kira"))
            self.assertTrue(integration._rollout.is_enabled("ren"))
            self.assertIs(integration._shadows["ren"], ren_shadow)
            self.assertNotIn("kira", integration._shadows)

            integration.set_enabled("kira", True)
            kira_recovered = _Shadow()
            with patch.object(integration, "_create_shadow", return_value=kira_recovered):
                self.assertIs(integration.prepare("kira", _Runtime(), 101.0), kira_recovered)

            self.assertTrue(integration._rollout.is_enabled("kira"))
            self.assertTrue(integration._rollout.is_enabled("ren"))
            self.assertIs(integration._shadows["ren"], ren_shadow)
            self.assertIs(integration._shadows["kira"], kira_recovered)

    def test_failed_rollout_flag_write_discards_stale_shadow(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            integration.set_enabled("kira", True)
            old_shadow = _Shadow()
            with patch.object(RustEmotionShadow, "create", return_value=old_shadow):
                self.assertIs(integration.prepare("kira", _Runtime(), 100.0), old_shadow)

            with patch.object(
                integration._rollout,
                "_persist_flag",
                side_effect=RustRolloutSettingsError("disk unavailable"),
            ):
                with self.assertRaises(RustRolloutSettingsError):
                    integration.set_enabled("kira", False)

            self.assertFalse(integration._rollout.is_enabled("kira"))
            self.assertNotIn("kira", integration._shadows)

            integration.set_enabled("kira", True)
            new_shadow = _Shadow()
            with patch.object(RustEmotionShadow, "create", return_value=new_shadow):
                prepared = integration.prepare("kira", _Runtime(), 200.0)
            self.assertIs(prepared, new_shadow)
            self.assertIsNot(prepared, old_shadow)

    def test_seed_uses_an_isolated_atomic_copy_of_python_state(self):
        with tempfile.TemporaryDirectory() as directory:
            integration = RustMoodShadowIntegration(Path(directory) / "flags.json")
            runtime = _Runtime()
            runtime._state = {
                "updated": 100.0,
                "emotions": {"happy": 12.0},
                "behaviors": {},
                "energy": 75.0,
            }
            captured = {}

            def create(_library, _now, python_state=None, character_id=None, profile_traits=None):
                captured["state"] = python_state
                return _Shadow()

            with patch.object(RustEmotionShadow, "create", side_effect=create):
                integration._create_shadow(runtime, 100.0, "kira")

            runtime._state["emotions"]["happy"] = 99.0
            self.assertEqual(captured["state"]["emotions"]["happy"], 12.0)
            self.assertIsNot(captured["state"], runtime._state)
            self.assertIsNot(captured["state"]["emotions"], runtime._state["emotions"])

    def test_persisted_opt_in_is_preflighted_and_seeded_from_python_state(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "flags.json"
            first = RustMoodShadowIntegration(settings)
            first.set_enabled("mika", True)

            restarted = RustMoodShadowIntegration(settings)
            shadow = _Shadow()
            with patch.object(RustEmotionShadow, "create", return_value=shadow) as create:
                prepared = restarted.prepare("mika", _Runtime(), 123.0)
            self.assertIs(prepared, shadow)
            create.assert_called_once()
            self.assertTrue(restarted._rollout.is_enabled("mika"))


if __name__ == "__main__":
    unittest.main()
