"""Real Python/PyO3 shadow parity checks.

Run after building the extension locally:
    cd rust/emotional_engine
    maturin develop --features python-extension
    cd ../..
    python -m unittest discover -s tests -p "test_rust_emotion_shadow_integration.py"

These tests intentionally fail when the extension is missing; they are not silently
skipped and never wire Rust into the production runtime.
"""
from __future__ import annotations

import copy
import json
import tempfile
import threading
import unittest
from pathlib import Path
from types import SimpleNamespace
from typing import Any

from kira.emotion.runtime import (
    FEEDBACK_EMOTIONS,
    REPLY_BEHAVIORS,
    USER_EFFECTS,
    EmotionalRuntime,
)
from kira.emotion.rust_shadow import RustEmotionShadow
from kira.emotion.rust_self_awareness_shadow import RustSelfAwarenessShadow
from kira.emotion.rust_persistence import (
    RustCharacterStatePersistence,
    RustSnapshotPersistenceError,
    create_rust_character_state,
)


ROOT = Path(__file__).resolve().parents[1]
EVENTS_PATH = ROOT / "emotion_library" / "events.json"
NOW = 50_000.25


class FixtureEmotionLibrary:
    def __init__(self, *, rules: dict[str, Any] | None = None) -> None:
        self.rules = {"emotional_runtime": {}, **(rules or {})}
        payload = json.loads(EVENTS_PATH.read_text(encoding="utf-8"))
        self.events = payload["events"]

    @staticmethod
    def in_conflict(_left: str, _right: str) -> bool:
        return False

    @staticmethod
    def combination(_left: str, _right: str) -> None:
        return None


class RustEmotionShadowIntegrationTests(unittest.TestCase):
    def make_pair(
        self,
        now: float = NOW,
        library: FixtureEmotionLibrary | None = None,
    ) -> tuple[EmotionalRuntime, RustEmotionShadow]:
        selected_library = library or FixtureEmotionLibrary()
        temporary = tempfile.TemporaryDirectory(prefix="kira-rust-shadow-")
        self.addCleanup(temporary.cleanup)
        python = EmotionalRuntime(
            library=selected_library,
            path=Path(temporary.name) / "python-state.json",
            clock=lambda: now,
        )
        # Seed Rust from the exact in-memory state Python loaded. A fresh Python
        # runtime intentionally starts with updated=0; constructing Rust at the
        # current timestamp would skip Python's initial elapsed-time progression.
        rust = RustEmotionShadow.create(
            selected_library,
            now,
            python_state=python._state,
        )
        return python, rust

    def assert_parity(
        self,
        python: EmotionalRuntime,
        rust: RustEmotionShadow,
        now: float,
        *,
        compare_events: bool = True,
    ) -> None:
        expected = python.snapshot(now)
        actual = rust.snapshot(now)
        result = RustEmotionShadow.compare_snapshots(
            expected, actual, now=now, compare_events=compare_events
        )
        self.assertTrue(result["equal"], json.dumps(result["differences"], ensure_ascii=False, sort_keys=True))

    def test_all_sixteen_user_signals_match_real_runtimes(self) -> None:
        for signal in USER_EFFECTS:
            with self.subTest(signal=signal):
                python, rust = self.make_pair()
                python.on_user_message("parity fixture", [signal], now=NOW)
                rust.observe_user_message([signal], NOW)
                self.assert_parity(python, rust, NOW)

    def test_unknown_user_signals_are_ignored_like_python(self) -> None:
        python, rust = self.make_pair()
        signals = ["down", "not_a_real_signal", "down", "thanks"]
        python.on_user_message("mixed classifier output", signals, now=NOW)
        rust.observe_user_message(signals, NOW)
        self.assert_parity(python, rust, NOW)

    def test_batch_and_model_signal_paths_match_real_runtimes(self) -> None:
        python, rust = self.make_pair()
        python.on_user_message("batch fixture", ["thanks", "praise", "thanks"], now=NOW)
        rust.observe_user_message(["thanks", "praise", "thanks"], NOW)
        python.on_model_signals(["down", "thanks", "gaming", "down"], now=NOW + 1.0)
        rust.on_model_signals(["down", "thanks", "gaming", "down"], NOW + 1.0)
        self.assert_parity(python, rust, NOW + 1.0)

    def test_all_twenty_reply_emotions_match_real_runtimes(self) -> None:
        for emotion in REPLY_BEHAVIORS:
            with self.subTest(emotion=emotion):
                python, rust = self.make_pair()
                python.on_reply([emotion], intensity=57.5, now=NOW)
                rust.observe_reply([emotion], NOW, intensity=57.5)
                self.assert_parity(python, rust, NOW)

    def test_all_six_feedback_categories_match_shared_domain_projection(self) -> None:
        for category in FEEDBACK_EMOTIONS:
            with self.subTest(category=category):
                python, rust = self.make_pair()
                python.observe_feedback(category, now=NOW)
                rust.observe_feedback(category, NOW)
                self.assert_parity(python, rust, NOW, compare_events=False)

    def test_all_seventeen_configured_library_events_match_real_runtimes(self) -> None:
        library = FixtureEmotionLibrary()
        for event in library.events:
            with self.subTest(event=event):
                python, rust = self.make_pair(library=library)
                detail = f"parity detail: {event}"
                python.trigger(event, detail=detail, now=NOW)
                rust.trigger(event, NOW, detail=detail)
                self.assert_parity(python, rust, NOW)

    def test_decay_energy_and_absence_thresholds_match_real_runtimes(self) -> None:
        python, rust = self.make_pair()
        python.on_user_message("start", ["excited"], now=NOW)
        rust.observe_user_message(["excited"], NOW)
        self.assert_parity(python, rust, NOW)

        wait_at = NOW + 2_700.0
        self.assert_parity(python, rust, wait_at)
        python.on_user_message("wait boundary", [], now=wait_at)
        rust.observe_user_message([], wait_at)
        self.assert_parity(python, rust, wait_at)

        reunion_at = wait_at + 21_600.0
        python.on_user_message("reunion boundary", [], now=reunion_at)
        rust.observe_user_message([], reunion_at)
        self.assert_parity(python, rust, reunion_at)

        long_away_at = reunion_at + 86_400.0
        python.on_user_message("long absence boundary", [], now=long_away_at)
        rust.observe_user_message([], long_away_at)
        self.assert_parity(python, rust, long_away_at)

    def test_persisted_restart_and_followup_operations_stay_in_shadow(self) -> None:
        library = FixtureEmotionLibrary(rules={"emotional_runtime": {
            "emotion_half_life_s": 900.0,
            "behavior_half_life_s": 1_800.0,
            "energy_recovery_per_second": 0.01,
            "user_message_energy_cost": 0.8,
            "reply_energy_cost": 0.4,
            "relationship_tension_recovery_per_day": 3.0,
            "wait_after_s": 60.0,
            "away_after_s": 120.0,
            "very_long_away_s": 240.0,
            "event_limit": 40,
            "relationship_deltas": {"thanks_closeness": "0.5"},
        }})
        with tempfile.TemporaryDirectory(prefix="kira-rust-restart-") as directory:
            state_path = Path(directory) / "emotion-state.json"
            original = EmotionalRuntime(
                library=library,
                path=state_path,
                clock=lambda: NOW,
            )
            original.on_user_message("persist me", ["thanks", "praise"], now=NOW)
            original.on_reply(["happy", "playful"], intensity=65.0, now=NOW + 30.0)
            original.observe_feedback("liked_support", now=NOW + 40.0)
            event = next(iter(library.events))
            original.trigger(event, detail="persisted event", now=NOW + 50.0)

            self.assertTrue(state_path.is_file())
            restarted = EmotionalRuntime(
                library=library,
                path=state_path,
                clock=lambda: NOW + 60.0,
            )
            rust = RustEmotionShadow.create(
                library,
                NOW + 60.0,
                python_state=restarted._state,
            )
            self.assert_parity(restarted, rust, NOW + 60.0)

            def apply_pair(
                python_operation: Any,
                rust_operation: Any,
                *,
                compare_events: bool = True,
                at: float,
            ) -> None:
                python_operation()
                python_state_after_python = copy.deepcopy(restarted._state)
                persisted_after_python = state_path.read_bytes()
                rust_operation()
                # A shadow invocation may not mutate Python state or its persistence.
                self.assertEqual(restarted._state, python_state_after_python)
                self.assertEqual(state_path.read_bytes(), persisted_after_python)
                self.assert_parity(
                    restarted,
                    rust,
                    at,
                    compare_events=compare_events,
                )

            user_at = NOW + 90.0
            apply_pair(
                lambda: restarted.on_user_message(
                    "after restart", ["down", "stressed"], now=user_at
                ),
                lambda: rust.observe_user_message(["down", "stressed"], user_at),
                at=user_at,
            )

            model_at = NOW + 100.0
            apply_pair(
                lambda: restarted.on_model_signals(["gaming", "down"], now=model_at),
                lambda: rust.on_model_signals(["gaming", "down"], model_at),
                at=model_at,
            )

            reply_at = NOW + 110.0
            apply_pair(
                lambda: restarted.on_reply(
                    ["happy", "affectionate"], intensity=62.5, now=reply_at
                ),
                lambda: rust.observe_reply(
                    ["happy", "affectionate"], reply_at, intensity=62.5
                ),
                at=reply_at,
            )

            feedback_at = NOW + 120.0
            apply_pair(
                lambda: restarted.observe_feedback("liked_curiosity", now=feedback_at),
                lambda: rust.observe_feedback("liked_curiosity", feedback_at),
                compare_events=False,
                at=feedback_at,
            )

            trigger_at = NOW + 130.0
            continued_event = next(iter(library.events))
            apply_pair(
                lambda: restarted.trigger(
                    continued_event, detail="continued after restart", now=trigger_at
                ),
                lambda: rust.trigger(
                    continued_event, trigger_at, detail="continued after restart"
                ),
                compare_events=False,
                at=trigger_at,
            )

    def test_non_default_policy_and_python_state_restore_match(self) -> None:
        library = FixtureEmotionLibrary(rules={"emotional_runtime": {
            "emotion_half_life_s": 900.0,
            "behavior_half_life_s": 1_800.0,
            "energy_recovery_per_second": 0.01,
            "user_message_energy_cost": 0.8,
            "reply_energy_cost": 0.4,
            "relationship_tension_recovery_per_day": 3.0,
            "wait_after_s": 60.0,
            "away_after_s": 120.0,
            "very_long_away_s": 240.0,
            "event_limit": 40,
            "relationship_deltas": {"thanks_closeness": 0.5},
        }})
        python, _fresh_shadow = self.make_pair(library=library)
        python.on_user_message("seed", ["thanks"], now=NOW)
        python._state["relationship"]["tension"] = 20.0
        python_state = dict(python._state)
        restore_at = NOW + 900.0
        restored = RustEmotionShadow.create(library, restore_at, python_state=python_state)
        # 900s distinguishes the configured 900s/1800s half-lives from defaults,
        # and verifies the custom 3-points/day relationship tension recovery.
        self.assert_parity(python, restored, restore_at)


    def test_character_snapshot_bridge_persists_self_model_memory_and_runtime_policy(self) -> None:
        library = FixtureEmotionLibrary(rules={"emotional_runtime": {
            "emotion_half_life_s": 900.0,
            "behavior_half_life_s": 1800.0,
            "event_limit": 40,
        }})
        with tempfile.TemporaryDirectory(prefix="kira-character-state-") as directory:
            original = create_rust_character_state(
                "kira", "Kira", library, NOW, baseline_traits={"warmth": 0.7}
            )
            original.observe_user_signals_json(json.dumps(["praise"]), NOW)
            original.replace_self_model_json(json.dumps({
                "capabilities": [{
                    "capability": "tool_verification",
                    "confidence": 0.9,
                    "evidence_count": 3,
                    "evidence_status": "verified",
                    "last_verified_at": int(NOW),
                }],
                "active_hint": None,
                "uncertainty_count": 7,
                "verified_corrections": 2,
            }), int(NOW))
            original.create_emotional_memory_json(json.dumps({
                "character_id": "kira",
                "id": "kira-memory-1",
                "kind": "interaction",
                "provenance": {"user_interaction": {"signal": "achievement"}},
                "text": "The user shared an important achievement",
                "created_at": int(NOW),
                "reinforced_at": int(NOW),
                "last_recalled_at": 0,
                "recall_count": 0,
                "reinforcements": 0,
                "speaker": "user",
                "impact": 22.0,
            }), int(NOW))

            store = RustCharacterStatePersistence(directory, "kira")
            store.save(original, NOW)

            restored = create_rust_character_state(
                "kira", "Kira", library, NOW + 60.0, baseline_traits={"warmth": 0.7}
            )
            self.assertEqual(store.restore(restored, NOW + 60.0), NOW)
            self.assertEqual(
                json.loads(restored.self_model_json())["uncertainty_count"], 7
            )
            self.assertEqual(
                len(json.loads(restored.emotional_memories_json(int(NOW + 60.0)))), 1
            )
            self.assertEqual(
                json.loads(restored.runtime_config_json())["emotion_half_life_s"], 900.0
            )
            self.assertIn("praise", restored.emotional_state_json())

    def test_shared_self_awareness_registry_isolates_all_private_domains_concurrently(self) -> None:
        with tempfile.TemporaryDirectory(prefix="kira-rust-three-character-") as directory:
            facade = RustSelfAwarenessShadow.create(directory)
            profiles = (
                ("kira", "Kira", 0.31, "liked_support", "kira_only_capability", "praise"),
                ("ren", "Ren", 0.57, "disliked_teasing", "ren_only_capability", "hostile"),
                ("mika", "Mika", 0.83, "liked_curiosity", "mika_only_capability", "apology"),
            )
            for character_id, display_name, warmth, _feedback, _capability, _signal in profiles:
                facade.register(
                    character_id,
                    display_name,
                    {"warmth": warmth},
                    NOW,
                )

            barrier = threading.Barrier(len(profiles))
            failures: list[BaseException] = []

            def mutate_character(profile: tuple[str, str, float, str, str, str]) -> None:
                character_id, _display_name, _warmth, feedback, capability, signal = profile
                try:
                    barrier.wait(timeout=3.0)
                    facade.observe_user_turn(character_id, [signal], [], 0.0, NOW + 0.5)
                    facade.observe_feedback(character_id, feedback, NOW + 1.0)
                    facade.record_user_confirmed_capability(
                        character_id,
                        capability,
                        f"{character_id}-confirmation",
                        NOW + 2.0,
                        confidence=1.0,
                        limit=f"{character_id} scoped limit",
                        correction=True,
                    )
                    facade.observe_memory(
                        character_id,
                        "interaction",
                        f"private memory for {character_id}",
                        12.0,
                        NOW + 3.0,
                        "praise",
                    )
                except BaseException as error:
                    failures.append(error)

            workers = [
                threading.Thread(target=mutate_character, args=(profile,))
                for profile in profiles
            ]
            for worker in workers:
                worker.start()
            for worker in workers:
                worker.join(timeout=5.0)

            self.assertTrue(all(not worker.is_alive() for worker in workers))
            self.assertEqual(failures, [])

            observed_warmth = set()
            observed_relationships = set()
            for character_id, display_name, warmth, _feedback, capability, _signal in profiles:
                view = facade.view(character_id, NOW + 4.0)
                emotion_state = json.loads(view["emotional_state_json"])
                learning_traits = view["learning"]["profile"]["traits"]
                memories = facade.recall_memories(character_id, None, NOW + 4.0, limit=4)

                self.assertEqual(view["character_id"], character_id)
                self.assertEqual(view["display_name"], display_name)
                self.assertEqual(view["verified_capabilities"], [capability])
                self.assertEqual(view["limits"], [capability])
                self.assertEqual(view["memory_count"], 1)
                self.assertEqual(view["learning"]["character_id"], character_id)
                self.assertAlmostEqual(learning_traits["warmth"], warmth, places=6)
                self.assertEqual(
                    [item["text"] for item in memories],
                    [f"private memory for {character_id}"],
                )
                self.assertTrue({
                    "trust", "closeness", "familiarity", "comfort", "tension",
                }.issubset(emotion_state["relationship"]))
                observed_warmth.add(learning_traits["warmth"])
                observed_relationships.add(
                    tuple(sorted(emotion_state["relationship"].items()))
                )

            self.assertEqual(len(observed_warmth), 3)
            self.assertEqual(len(observed_relationships), 3)
            for character_id, *_ in profiles:
                other_ids = {item[0] for item in profiles if item[0] != character_id}
                own_memories = facade.recall_memories(character_id, None, NOW + 4.0, limit=8)
                self.assertFalse(any(
                    other_id in item["text"]
                    for item in own_memories
                    for other_id in other_ids
                ))

    def test_character_snapshot_bridge_keeps_kira_ren_mika_isolated_after_restart(self) -> None:
        with tempfile.TemporaryDirectory(prefix="kira-character-isolation-") as directory:
            states = {}
            for character_id, display_name, uncertainty, signal in (
                ("kira", "Kira", 3, "praise"),
                ("ren", "Ren", 5, "thanks"),
                ("mika", "Mika", 8, "achievement"),
            ):
                state = create_rust_character_state(
                    character_id, display_name, FixtureEmotionLibrary(), NOW
                )
                state.observe_user_signals_json(json.dumps([signal]), NOW)
                state.replace_self_model_json(json.dumps({
                    "capabilities": [],
                    "active_hint": None,
                    "uncertainty_count": uncertainty,
                    "verified_corrections": 0,
                }), int(NOW))
                RustCharacterStatePersistence(directory, character_id).save(state, NOW)
                states[character_id] = (display_name, uncertainty, signal)

            for character_id, (display_name, uncertainty, signal) in states.items():
                restored = create_rust_character_state(
                    character_id, display_name, FixtureEmotionLibrary(), NOW + 1.0
                )
                RustCharacterStatePersistence(directory, character_id).restore(
                    restored, NOW + 1.0
                )
                self.assertEqual(
                    json.loads(restored.self_model_json())["uncertainty_count"], uncertainty
                )
                self.assertIn(signal, restored.emotional_state_json())


    def test_python_and_rust_emotional_memory_create_reinforce_recall_and_expiry_match(self) -> None:
        base = 50_000.0
        library = FixtureEmotionLibrary()
        with tempfile.TemporaryDirectory(prefix="kira-rust-memory-parity-") as directory:
            python = EmotionalRuntime(
                library=library,
                path=Path(directory) / "python-state.json",
                clock=lambda: base,
            )
            facade = RustSelfAwarenessShadow.create(directory)
            facade.register(
                "kira", "Kira", python.base_traits, base,
                library=library, python_state=python._state,
            )

            def create_pair(kind: str, text: str, impact: float, at: float, signal: str | None) -> None:
                with python._lock:
                    python._memory(kind, text, impact, at, signal=signal)
                facade.observe_memory("kira", kind, text, impact, at, signal)

            create_pair(
                "interaction", "The user felt stressed before an exam",
                16.0, base, "stressed",
            )
            create_pair(
                "interaction", "An exam result made the user excited",
                9.0, base + 1.0, "excited",
            )
            create_pair(
                "kira_emotion", "Kira replied gently about the exam",
                20.0, base + 2.0, None,
            )
            # Repeated identical experiences reinforce the same record on both sides.
            create_pair(
                "interaction", "The user felt stressed before an exam",
                5.0, base + 3.0, "stressed",
            )

            comparison = facade.compare_memories(
                "kira", python._state["memories"], base + 3.0
            )
            self.assertTrue(
                comparison["equal"],
                json.dumps(comparison["differences"], ensure_ascii=False),
            )

            python_recall = python.recall_memories("exam", now=base + 3.0, limit=8)
            rust_recall = facade.recall_memories("kira", "exam", base + 3.0, limit=8)
            self.assertEqual(
                [item["text"] for item in rust_recall],
                [item["text"] for item in python_recall],
            )

            expired_at = base + 90.0 * 86_400.0 + 4.0
            python_expired = python.recall_memories("exam", now=expired_at, limit=8)
            rust_expired = facade.recall_memories("kira", "exam", expired_at, limit=8)
            self.assertEqual(python_expired, [])
            self.assertEqual(rust_expired, [])


    def test_corrupt_character_snapshot_is_rejected_without_restore_or_overwrite(self) -> None:
        with tempfile.TemporaryDirectory(prefix="kira-rust-corrupt-snapshot-") as directory:
            state = create_rust_character_state(
                "kira", "Kira", FixtureEmotionLibrary(), NOW
            )
            store = RustCharacterStatePersistence(directory, "kira")
            store.save(state, NOW)
            original_state = state.emotional_state_json()
            original_self_model = state.self_model_json()
            original_memories = state.emotional_memories_json(int(NOW))

            store.path.write_text("{corrupt-json", encoding="utf-8")
            with self.assertRaises(RustSnapshotPersistenceError):
                store.restore(state, NOW + 1.0)

            self.assertEqual(state.emotional_state_json(), original_state)
            self.assertEqual(state.self_model_json(), original_self_model)
            self.assertEqual(
                state.emotional_memories_json(int(NOW)), original_memories
            )

            class MustNotSerialize:
                character_id = "kira"

                @staticmethod
                def snapshot_json(_now):
                    raise AssertionError("corrupt disk state must be rejected before Rust advances")

            with self.assertRaises(RustSnapshotPersistenceError):
                store.save(MustNotSerialize(), NOW + 1.0)



if __name__ == "__main__":
    unittest.main()
