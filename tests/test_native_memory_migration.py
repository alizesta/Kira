"""Synthetic acceptance tests for the Rust long-term-memory migration adapter.

These tests use temporary directories only; they never inspect or modify live user data.
"""
from __future__ import annotations

import json
import sqlite3
import tempfile
import unittest
from pathlib import Path

from kira.memory_migration import build_legacy_bundle, migrate_character


def _write_json(path: Path, payload: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")


def _make_evidence_db(path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with sqlite3.connect(path) as connection:
        connection.executescript(
            """
            CREATE TABLE facts (
                id TEXT PRIMARY KEY, persona_id TEXT, supersedes TEXT,
                subject TEXT, predicate TEXT, value TEXT, text TEXT,
                category TEXT, status TEXT, tier TEXT, valid_from INTEGER,
                valid_to INTEGER, created_at INTEGER, updated_at INTEGER
            );
            CREATE TABLE evidence (
                id INTEGER PRIMARY KEY, fact_id TEXT, message_id TEXT,
                speaker TEXT, quote TEXT, created_at INTEGER
            );
            CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
            CREATE TABLE quarantine (
                id INTEGER PRIMARY KEY, reason TEXT, payload TEXT, created_at INTEGER
            );
            INSERT INTO facts VALUES (
                'fact-db-1', 'persona-1', '[]', 'user', 'likes', 'tea',
                'User likes tea', 'permanent', 'active', 'active',
                100, NULL, 100, 110
            );
            INSERT INTO facts VALUES (
                'fact-db-2', 'persona-1', '[]', 'user', 'likes', 'tea',
                'User likes tea', 'permanent', 'active', 'active',
                100, NULL, 100, 110
            );
            INSERT INTO evidence VALUES (1, 'fact-db-1', 'msg-7', 'user', 'I like tea', 105);
            INSERT INTO evidence VALUES (2, 'fact-db-2', 'msg-8', 'user', 'I like tea', 106);
            INSERT INTO meta VALUES ('seen_upto', '77');
            INSERT INTO meta VALUES ('writer_upto', '88');
            INSERT INTO quarantine VALUES (1, 'bad source', '{"x":1}', 120);
            """
        )


class _FakeEngine:
    def __init__(self, *, reject: int = 0, verification_override: dict | None = None):
        self.cursor = None
        self.reject = reject
        self.verification_override = verification_override
        self.bundle = None
        self.marker_writes = []

    def get_cursor(self, key: str):
        return self.cursor

    def import_legacy_bundle_json(self, raw: str, _now: int) -> str:
        self.bundle = json.loads(raw)
        return json.dumps({
            "facts": len(self.bundle["facts"]),
            "summaries": len(self.bundle["summaries"]),
            "voice": len(self.bundle["voice"]),
            "quarantine": len(self.bundle["quarantine"]),
            "rejected": self.reject,
        })

    def verification_json(self) -> str:
        bundle = self.bundle
        value = {
            "fact_origins": [row["legacy_id"] for row in bundle["facts"]],
            "evidence": sum(len(row.get("evidence", [])) for row in bundle["facts"]),
            "summary_ids": [row["id"] for row in bundle["summaries"]],
            "voice_ids": [row["id"] for row in bundle["voice"]],
            "quarantine": len(bundle["quarantine"]),
            "habits": bool(bundle.get("habits")),
        }
        if self.verification_override:
            value.update(self.verification_override)
        return json.dumps(value)

    def set_cursor(self, key: str, value: str) -> None:
        self.marker_writes.append((key, value))
        self.cursor = value


class NativeMemoryMigrationTests(unittest.TestCase):
    def test_kira_bundle_preserves_persona_and_evidence_records(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            _write_json(root / "kira_persona_memory.json", {
                "facts": [{"id": "persona-1", "kind": "preference", "text": "Tea", "ts": 90}],
                "moments": [{"id": "moment-1", "kind": "promise", "text": "Call tomorrow", "ts": 100}],
                "summaries": [{"id": "summary-1", "text": "Prefers tea", "source_ids": ["persona-1"]}],
                "voice": ["Warm tone", "Warm tone", "Short answers"],
                "habits": {
                    "hours": [1] * 24, "messages": 12, "chars": 300,
                    "first_seen": 1000, "first_seen_date": "2025-01-02",
                },
                "summarized": 55,
            })
            db = root / "kira_evidence.sqlite3"
            _make_evidence_db(db)
            before = db.read_bytes()

            bundle, counts = build_legacy_bundle(root, "kira")

            self.assertEqual(counts["facts"], 2)  # persona fact + distinct moment; evidence row merges with persona-1
            self.assertEqual(counts["evidence"], 1)
            self.assertEqual(counts["summaries"], 1)
            self.assertEqual(counts["voice"], 2)
            self.assertEqual(counts["quarantine"], 1)
            self.assertEqual(bundle["facts"][0]["legacy_id"], "persona-1")
            self.assertEqual(bundle["facts"][0]["evidence"][0]["quote"], "I like tea")
            self.assertEqual(bundle["metadata"]["history_watermark"], "77")
            self.assertEqual(bundle["metadata"]["writer_cursor"], "88")
            self.assertEqual(bundle["habits"]["first_seen"], 1000)
            self.assertEqual(bundle["habits"]["first_seen_date"], "2025-01-02")
            self.assertEqual(db.read_bytes(), before)  # source DB remains untouched

    def test_missing_habits_remain_absent_in_the_bundle(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            _write_json(root / "kira_persona_memory.json", {"facts": []})

            bundle, counts = build_legacy_bundle(root, "kira")

            self.assertIsNone(bundle["habits"])
            self.assertFalse(counts["habits"])

    def test_conflicting_persona_fact_ids_fail_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            _write_json(root / "kira_persona_memory.json", {
                "facts": [
                    {"id": "same-id", "text": "Tea"},
                    {"id": "same-id", "text": "Coffee"},
                ],
            })

            with self.assertRaisesRegex(RuntimeError, "Conflicting persona facts"):
                build_legacy_bundle(root, "kira")

    def test_malformed_legacy_supersedes_json_fails_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            db = root / "kira_evidence.sqlite3"
            _make_evidence_db(db)
            with sqlite3.connect(db) as connection:
                connection.execute(
                    "UPDATE facts SET supersedes='not-json' WHERE id='fact-db-1'"
                )

            with self.assertRaisesRegex(RuntimeError, "malformed supersedes"):
                build_legacy_bundle(root, "kira")

    def test_conflicting_evidence_facts_with_same_persona_id_fail_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            db = root / "kira_evidence.sqlite3"
            _make_evidence_db(db)
            with sqlite3.connect(db) as connection:
                connection.execute(
                    "UPDATE facts SET value='coffee' WHERE id='fact-db-2'"
                )

            with self.assertRaisesRegex(RuntimeError, "Conflicting legacy evidence facts"):
                build_legacy_bundle(root, "kira")

    def test_voice_samples_are_not_silently_truncated(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            samples = [f"voice sample {index}" for index in range(35)]
            _write_json(root / "kira_persona_memory.json", {"voice": samples})

            bundle, counts = build_legacy_bundle(root, "kira")

            self.assertEqual(counts["voice"], 35)
            self.assertEqual(len(bundle["voice"]), 35)
            self.assertEqual(bundle["voice"][0]["text"], samples[0])

    def test_ren_and_mika_read_only_their_own_memory_directories(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for character in ("ren", "mika"):
                _write_json(root / f"kira_persona_memory_{character}.json", {
                    "facts": [{"id": f"{character}-fact", "text": character}],
                    "voice": ["persona voice must not override character voice"],
                })
                _write_json(root / "characters" / character / "voice_memory.json", {
                    "voice": [f"{character} voice"],
                })
                _make_evidence_db(root / "characters" / character / "kira_evidence.sqlite3")

            ren, _ = build_legacy_bundle(root, "ren")
            mika, _ = build_legacy_bundle(root, "mika")

            self.assertEqual([row["legacy_id"] for row in ren["facts"]], ["persona-1", "ren-fact"])
            self.assertEqual([row["text"] for row in ren["voice"]], ["ren voice"])
            self.assertEqual([row["text"] for row in mika["voice"]], ["mika voice"])
            self.assertNotEqual(ren["facts"][-1]["legacy_id"], mika["facts"][-1]["legacy_id"])

    def test_corrupt_persona_json_fails_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "kira_persona_memory.json").write_text("{broken", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "Cannot safely migrate"):
                build_legacy_bundle(root, "kira")

    def test_missing_facts_table_fails_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            db = root / "kira_evidence.sqlite3"
            with sqlite3.connect(db) as connection:
                connection.execute("CREATE TABLE unrelated (id INTEGER)")
            with self.assertRaisesRegex(RuntimeError, "no facts table"):
                build_legacy_bundle(root, "kira")

    def test_malformed_persona_collections_fail_closed(self):
        cases = (
            ({"facts": "not-a-list"}, "facts"),
            ({"moments": [None]}, "moments record 0"),
            ({"summaries": [None]}, "summary record 0"),
            ({"voice": [123]}, "voice records"),
            ({"habits": {"hours": [1]}}, "24 counters"),
            ({"habits": {"hours": [0] * 24, "days": ["2025-02-30"]}}, "habit day"),
            ({"habits": {"hours": [0] * 24, "first_seen_date": "2025-02-30"}}, "first_seen_date"),
            ({"summaries": [{"id": "s1", "text": "one", "source_ids": "broken-json"}]}, "malformed source_ids"),
        )
        for payload, expected_error in cases:
            with self.subTest(payload=payload), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                _write_json(root / "kira_persona_memory.json", payload)
                with self.assertRaisesRegex(RuntimeError, expected_error):
                    build_legacy_bundle(root, "kira")

    def test_conflicting_duplicate_summary_ids_fail_closed(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            _write_json(root / "kira_persona_memory.json", {
                "summaries": [
                    {"id": "same-id", "text": "first"},
                    {"id": "same-id", "text": "different"},
                ],
            })
            with self.assertRaisesRegex(RuntimeError, "Conflicting legacy summaries"):
                build_legacy_bundle(root, "kira")

    def test_migration_marker_is_written_only_after_verification(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            _write_json(root / "kira_persona_memory.json", {
                "facts": [{"id": "f1", "text": "Keep this"}],
            })
            engine = _FakeEngine()

            result = migrate_character(engine, root, "kira")

            self.assertEqual(result["status"], "migrated")
            self.assertEqual(engine.marker_writes, [("legacy_migration_v1", "complete")])

    def test_rejected_records_do_not_seal_migration_marker(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            _write_json(root / "kira_persona_memory.json", {
                "facts": [{"id": "f1", "text": "Keep this"}],
            })
            engine = _FakeEngine(reject=1)

            with self.assertRaisesRegex(RuntimeError, "rejected 1"):
                migrate_character(engine, root, "kira")

            self.assertEqual(engine.marker_writes, [])

    def test_verification_mismatch_does_not_seal_migration_marker(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            _write_json(root / "kira_persona_memory.json", {
                "facts": [{"id": "f1", "text": "Keep this"}],
            })
            engine = _FakeEngine(verification_override={"fact_origins": []})

            with self.assertRaisesRegex(RuntimeError, "verification failed"):
                migrate_character(engine, root, "kira")

            self.assertEqual(engine.marker_writes, [])

    def test_completed_migration_is_a_no_op(self):
        with tempfile.TemporaryDirectory() as temp:
            engine = _FakeEngine()
            engine.cursor = "complete"

            result = migrate_character(engine, Path(temp), "kira")

            self.assertEqual(result, {"status": "already_migrated"})
            self.assertIsNone(engine.bundle)
            self.assertEqual(engine.marker_writes, [])


if __name__ == "__main__":
    unittest.main()
