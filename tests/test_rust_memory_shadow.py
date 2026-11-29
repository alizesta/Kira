import json
import tempfile
import unittest
from pathlib import Path

from kira.emotion.runtime import EmotionalRuntime
from kira.emotion.rust_memory_shadow import RustMemoryShadow

NOW = 1_000.0


class FakeState:
    """Adapter-level stand-in for the PyO3 CharacterState (mirrors Rust create/dedup semantics)."""

    def __init__(self, fail_create=False):
        self.records, self.fail_create, self.recall_result = [], fail_create, []

    def restore_emotional_memories_json(self, payload, now):
        self.records = json.loads(payload)

    def create_emotional_memory_json(self, payload, now):
        if self.fail_create:
            raise ValueError("rejected")
        record = json.loads(payload)
        for saved in reversed(self.records):
            if (saved["kind"], saved["provenance"], saved["text"]) == (
                    record["kind"], record["provenance"], record["text"]):
                saved["impact"] = min(100.0, saved["impact"] + 4.0)
                saved["reinforced_at"] = now
                saved["reinforcements"] += 1
                return "reinforced"
        self.records.append(record)
        return "created"

    def emotional_memories_json(self, now):
        return json.dumps(self.records)

    def recall_emotional_memories_json(self, query, now, limit):
        return json.dumps(self.recall_result[:limit])


def make(python_memories, state=None):
    state = state or FakeState()
    from kira.emotion.rust_memory_migration import apply_legacy_memories
    apply_legacy_memories(state, "kira", python_memories, NOW)
    return RustMemoryShadow(state, "kira", lambda: python_memories), state


def legacy(text="I feel low", **over):
    base = {"kind": "interaction", "signal": "down", "speaker": "user", "text": text, "impact": 16.0,
            "created": 100.0, "reinforced_at": 100.0, "last_recalled": 0.0,
            "recall_count": 0, "reinforcements": 0}
    base.update(over)
    return base


class RustMemoryShadowTests(unittest.TestCase):
    def test_seeded_mirror_matches_python(self):
        shadow, _ = make([legacy(), legacy("second", signal="stressed")])
        self.assertTrue(shadow.compare(NOW)["equal"])

    def test_observe_creates_and_reinforces_like_python(self):
        python = [legacy()]
        shadow, state = make(python)
        shadow.observe("interaction", "new thing", 9, 200.0, "excited")
        shadow.observe("interaction", "I feel low", 16, 300.0, "down")
        python.append(legacy("new thing", signal="excited", impact=9.0, created=200.0, reinforced_at=200.0))
        python[0].update(impact=20.0, reinforced_at=300.0, reinforcements=1)
        self.assertTrue(shadow.compare(NOW)["equal"], shadow.compare(NOW))
        self.assertEqual(len(state.records), 2)

    def test_character_emotion_drops_signal_and_blank_text_is_ignored(self):
        shadow, state = make([])
        shadow.observe("kira_emotion", "She was upset", 5, 100.0, "down")
        shadow.observe("interaction", "   ", 5, 100.0, None)
        self.assertEqual(len(state.records), 1)
        self.assertEqual(state.records[0]["provenance"], "character_reply")

    def test_observer_failure_fails_closed(self):
        shadow, _ = make([], FakeState(fail_create=True))
        shadow.observe("interaction", "x", 9, 100.0, "excited")
        result = shadow.compare(NOW)
        self.assertFalse(result["equal"])
        self.assertEqual(result["differences"][0][0], "faulted")

    def test_missing_mirror_record_is_a_count_mismatch(self):
        python = [legacy()]
        shadow, _ = make(python)
        python.append(legacy("unmirrored"))
        result = shadow.compare(NOW)
        self.assertFalse(result["equal"])
        self.assertIn("count", [d[0] for d in result["differences"]])

    def test_unmigratable_python_record_is_reported(self):
        python = [legacy()]
        shadow, _ = make(python)
        python.append({"kind": "mystery", "text": "x"})
        self.assertIn("python_records_unmigratable", [d[0] for d in shadow.compare(NOW)["differences"]])

    def test_recall_order_parity(self):
        shadow, state = make([legacy()])
        state.recall_result = [{"text": "b"}, {"text": "a"}]
        self.assertTrue(shadow.compare_recall([{"text": "b"}, {"text": "a"}], "q", NOW)["equal"])
        self.assertFalse(shadow.compare_recall([{"text": "a"}, {"text": "b"}], "q", NOW)["equal"])

    def test_runtime_hook_notifies_observer_and_isolates_failures(self):
        with tempfile.TemporaryDirectory() as directory:
            runtime = EmotionalRuntime(path=Path(directory) / "state.json", clock=lambda: NOW)
            seen = []
            runtime.memory_observer = lambda *args: seen.append(args)
            runtime._memory("interaction", "I am stressed", 16, NOW, signal="stressed")
            runtime._memory("interaction", "I am stressed", 16, NOW + 1, signal="stressed")
            self.assertEqual(len(seen), 2)
            self.assertEqual(runtime._state["memories"][-1]["reinforcements"], 1)

            def boom(*_args):
                raise RuntimeError("observer bug")
            runtime.memory_observer = boom
            runtime._memory("interaction", "another memory", 9, NOW + 2, signal="excited")
            self.assertIsNone(runtime.memory_observer)
            self.assertEqual(runtime._state["memories"][-1]["text"], "another memory")


if __name__ == "__main__":
    unittest.main()
