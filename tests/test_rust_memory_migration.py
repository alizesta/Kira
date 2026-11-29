import json
import unittest

from kira.emotion.rust_memory_migration import (
    MAX_MEMORIES,
    apply_legacy_memories,
    memory_id,
    migrate_legacy_memories,
)

NOW = 10_000.0


def legacy(**over):
    base = {"kind": "interaction", "signal": "down", "speaker": "user", "text": "I felt low",
            "impact": 16.0, "created": 100.0, "reinforced_at": 200.0, "last_recalled": 300.0,
            "recall_count": 2, "reinforcements": 1}
    base.update(over)
    return base


class LegacyMemoryMigrationTests(unittest.TestCase):
    def test_preserves_fields_order_and_provenance(self):
        payload, report = migrate_legacy_memories(
            "kira", [legacy(), legacy(kind="kira_emotion", signal=None, text="She smiled")], NOW)
        records = json.loads(payload)
        self.assertTrue(report.lossless)
        self.assertEqual([r["text"] for r in records], ["I felt low", "She smiled"])
        first = records[0]
        self.assertEqual(first["provenance"], {"user_interaction": {"signal": "down"}})
        self.assertEqual((first["created_at"], first["reinforced_at"], first["last_recalled_at"]), (100, 200, 300))
        self.assertEqual((first["recall_count"], first["reinforcements"], first["impact"]), (2, 1, 16.0))
        self.assertEqual(records[1]["provenance"], "character_reply")
        self.assertEqual(records[1]["speaker"], "assistant")

    def test_ids_are_deterministic_and_scoped(self):
        self.assertEqual(memory_id("kira", "interaction", "down", "x"), memory_id("kira", "interaction", "down", "x"))
        self.assertNotEqual(memory_id("kira", "interaction", "down", "x"), memory_id("ren", "interaction", "down", "x"))

    def test_malformed_records_are_dropped_and_reported(self):
        bad = [
            "text", legacy(kind="other"), legacy(text="  "), legacy(impact=float("nan")),
            legacy(created=-1), legacy(created=NOW + 1), legacy(created=500, reinforced_at=100),
            legacy(recall_count=-1), legacy(recall_count=True),
        ]
        payload, report = migrate_legacy_memories("kira", bad + [legacy()], NOW)
        self.assertEqual(len(json.loads(payload)), 1)
        reasons = [d["reason"] for d in report.dropped]
        self.assertEqual(len(reasons), len(bad))
        self.assertFalse(report.lossless)

    def test_adjustments_are_reported_not_silent(self):
        payload, report = migrate_legacy_memories(
            "kira", [legacy(impact=140.0, signal="mystery", text="x" * 400)], NOW)
        record = json.loads(payload)[0]
        self.assertEqual(record["impact"], 100.0)
        self.assertEqual(record["provenance"], {"user_interaction": {"signal": None}})
        self.assertEqual(len(record["text"]), 280)
        self.assertEqual({a["field"] for a in report.adjusted}, {"impact", "signal", "text"})

    def test_duplicates_and_capacity(self):
        _p, report = migrate_legacy_memories("kira", [legacy(), legacy()], NOW)
        self.assertEqual(report.migrated, 1)
        many = [legacy(text=f"m{i}") for i in range(MAX_MEMORIES + 5)]
        payload, report = migrate_legacy_memories("kira", many, NOW)
        records = json.loads(payload)
        self.assertEqual(len(records), MAX_MEMORIES)
        self.assertEqual(records[0]["text"], "m5")

    def test_invalid_scope_and_clock_are_rejected(self):
        for cid in ("", "bad id", "x" * 81, None):
            with self.assertRaises(ValueError):
                migrate_legacy_memories(cid, [], NOW)
        for now in (-1, float("inf"), True, "1"):
            with self.assertRaises(ValueError):
                migrate_legacy_memories("kira", [], now)
        with self.assertRaises(ValueError):
            migrate_legacy_memories("kira", "abc", NOW)

    def test_apply_uses_scoped_restore(self):
        class Fake:
            payload = None
            def restore_emotional_memories_json(self, payload, now):
                self.payload, self.now = payload, now
        fake = Fake()
        report = apply_legacy_memories(fake, "kira", [legacy()], NOW)
        self.assertEqual(report.migrated, 1)
        self.assertEqual(fake.now, 10000)
        self.assertEqual(json.loads(fake.payload)[0]["character_id"], "kira")


if __name__ == "__main__":
    unittest.main()
