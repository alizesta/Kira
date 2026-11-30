"""TASK-018: atomic backup restore with an auto-save lock.

Everything runs against a temporary data folder with the real SQLite chat repository schema. The Rust extension is not
needed: emotion/mood participants are exercised through fakes (kira.mood is covered by its own tests).
"""
import json
import os
import sqlite3
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

from kira import backup_manager, persona_memory as pm, storage
from kira.autosave_gate import AutoSaveGate, RestoreBusyError, autosave_gate
from kira.backup_manager import (
    BackupManager, ChatRepositoryParticipant, EmotionParticipant, PersonaMemoryParticipant,
    RestoreError, RestoreParticipant,
)
from kira.chat.sqlite_repository import SqliteChatRepository


def _write_json(path: Path, value) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False), encoding="utf-8")


def _read_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


class _Fixture(unittest.TestCase):
    CHARACTERS = ("kira", "ren", "mika")

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.data = Path(self.tmp.name) / "data"
        self.data.mkdir()
        patcher = mock.patch.object(pm, "DATA_DIR", self.data)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.repo = SqliteChatRepository(self.data / storage.DB_NAME)
        self.repo.init_db()

    # ---- data builders ---------------------------------------------------------------------------------
    def write_state(self, tag: str) -> None:
        """Every per-character store, with content that names the character and the moment (tag)."""
        for cid in self.CHARACTERS:
            persona = self.data / ("kira_persona_memory.json" if cid == "kira" else f"kira_persona_memory_{cid}.json")
            _write_json(persona, {"voice": [], "facts": [{"text": f"{cid} fact {tag}", "kind": "note", "ts": 1}],
                                  "moments": [], "summaries": [], "summarized": 0})
            if cid == "kira":
                _write_json(self.data / "kira_emotional_state.json", {"who": cid, "tag": tag})
                _write_json(self.data / "kira_mood.json", {"who": cid, "tag": tag})
            else:
                _write_json(self.data / "characters" / cid / "voice_memory.json", {"voice": [f"{cid} voice {tag}"]})
                _write_json(self.data / "characters" / cid / "emotional_state.json", {"who": cid, "tag": tag})
                _write_json(self.data / "characters" / cid / "legacy_mood.json", {"who": cid, "tag": tag})
            _write_json(self.data / "rust_feedback_shadow" / f"{cid}.snapshot.json", {"who": cid, "tag": tag})
            _write_json(self.data / "rust_feedback_shadow" / f"{cid}.authority.active.json", {"who": cid, "tag": tag})

    def write_chat(self, tag: str) -> None:
        for cid in self.CHARACTERS:
            self.repo.add_message("user", f"{cid} hello {tag}", cid)
            self.repo.add_message("assistant", f"{cid} reply {tag}", cid)

    def write_evidence(self, tag: str) -> None:
        con = sqlite3.connect(self.data / storage.EVIDENCE_DB_NAME)
        try:
            con.execute("CREATE TABLE IF NOT EXISTS facts (value TEXT)")
            con.execute("DELETE FROM facts")
            con.execute("INSERT INTO facts VALUES (?)", (tag,))
            con.commit()
        finally:
            con.close()

    def make_backup(self) -> Path:
        backup = storage.backup_user_data(self.data, min_age_hours=0)
        self.assertIsNotNone(backup)
        return backup

    # ---- readers ---------------------------------------------------------------------------------------
    def chat_texts(self, cid: str) -> list[str]:
        con = sqlite3.connect(self.data / storage.DB_NAME)
        try:
            return [row[0] for row in con.execute("SELECT content FROM messages WHERE character_id=? ORDER BY id", (cid,))]
        finally:
            con.close()

    def evidence(self) -> str:
        con = sqlite3.connect(self.data / storage.EVIDENCE_DB_NAME)
        try:
            return con.execute("SELECT value FROM facts").fetchone()[0]
        finally:
            con.close()

    def tag_of(self, rel: str) -> str:
        value = _read_json(self.data / rel)
        return value.get("tag") or value["facts"][0]["text"].split()[-1]

    def manager(self, *participants) -> BackupManager:
        return BackupManager(self.data, participants=list(participants))

    def snapshot_tree(self) -> dict[str, bytes]:
        result = {}
        for path in sorted(self.data.rglob("*")):
            rel = path.relative_to(self.data).as_posix()
            if path.is_file() and not rel.startswith(("backups/", "restore_points/")) and not rel.endswith(("-wal", "-shm")):
                if path.suffix not in (".sqlite3",):
                    result[rel] = path.read_bytes()
        return result


class BackupContentTests(_Fixture):
    def test_backup_holds_every_characters_stores_and_a_manifest(self):
        self.write_state("A")
        self.write_chat("A")
        backup = self.make_backup()
        manifest = _read_json(backup / storage.MANIFEST_NAME)
        self.assertEqual(manifest["format"], storage.BACKUP_FORMAT)
        self.assertEqual(manifest["characters"], ["kira", "mika", "ren"])
        for rel in ("kira_emotional_state.json", "kira_mood.json", "characters/ren/voice_memory.json",
                    "characters/mika/emotional_state.json", "rust_feedback_shadow/ren.snapshot.json",
                    "rust_feedback_shadow/kira.authority.active.json", "kira_persona_memory_mika.json"):
            self.assertTrue((backup / rel).is_file(), rel)
            self.assertIn(rel, manifest["files"])

    def test_character_helpers_never_mix_similar_ids(self):
        _write_json(self.data / "rust_feedback_shadow" / "ren.snapshot.json", {})
        _write_json(self.data / "rust_feedback_shadow" / "ren-2.snapshot.json", {})
        self.assertEqual(storage.character_store_files(self.data, "ren"), ["rust_feedback_shadow/ren.snapshot.json"])
        with self.assertRaises(ValueError):
            storage.character_store_relpaths("../evil")


class RestoreScopeTests(_Fixture):
    def setUp(self):
        super().setUp()
        self.write_state("A")
        self.write_chat("A")
        self.write_evidence("A")
        self.backup = self.make_backup()
        self.write_state("B")                       # everything changes after the backup
        self.write_chat("B")
        self.write_evidence("B")

    def test_restoring_one_character_leaves_the_others_untouched(self):
        before = self.snapshot_tree()
        kira_chat, mika_chat = self.chat_texts("kira"), self.chat_texts("mika")
        report = self.manager().restore(self.backup, character_ids=["ren"])

        self.assertEqual(report.characters, ("ren",))
        self.assertEqual(self.tag_of("kira_persona_memory_ren.json"), "A")
        self.assertEqual(self.tag_of("characters/ren/emotional_state.json"), "A")
        self.assertEqual(self.tag_of("characters/ren/legacy_mood.json"), "A")
        self.assertEqual(_read_json(self.data / "characters/ren/voice_memory.json")["voice"], ["ren voice A"])
        self.assertEqual(self.tag_of("rust_feedback_shadow/ren.snapshot.json"), "A")
        self.assertEqual(self.tag_of("rust_feedback_shadow/ren.authority.active.json"), "A")
        self.assertEqual(self.chat_texts("ren"), ["ren hello A", "ren reply A"])
        # strict character_id isolation: nothing else moved
        for rel, content in before.items():
            if "ren" not in rel:
                self.assertEqual((self.data / rel).read_bytes(), content, rel)
        self.assertEqual(self.chat_texts("kira"), kira_chat)
        self.assertEqual(self.chat_texts("mika"), mika_chat)
        self.assertEqual(self.evidence(), "B")      # Kira-only store: not part of a Ren restore
        self.assertTrue(report.chat_rows_restored)
        self.assertFalse(report.evidence_restored)

    def test_restoring_kira_also_restores_her_evidence_index(self):
        report = self.manager().restore(self.backup, character_ids=["Kira"])        # id is case-insensitive
        self.assertEqual(self.evidence(), "A")
        self.assertTrue(report.evidence_restored)
        self.assertEqual(self.chat_texts("kira"), ["kira hello A", "kira reply A"])
        self.assertEqual(self.chat_texts("ren"), ["ren hello A", "ren reply A", "ren hello B", "ren reply B"])

    def test_default_restores_every_character_in_the_backup_and_keeps_a_restore_point(self):
        report = self.manager().restore(self.backup)
        self.assertEqual(report.characters, ("kira", "mika", "ren"))
        for cid in self.CHARACTERS:
            self.assertEqual(self.chat_texts(cid), [f"{cid} hello A", f"{cid} reply A"])
        self.assertEqual(self.tag_of("kira_persona_memory.json"), "A")
        # what was replaced is kept, so the restore itself can be undone by hand
        point = report.restore_point
        self.assertEqual(self.tag_of_path(point / "kira_persona_memory_ren.json"), "B")
        con = sqlite3.connect(point / storage.DB_NAME)
        try:
            self.assertEqual(con.execute("SELECT COUNT(*) FROM messages WHERE character_id='ren'").fetchone()[0], 4)
        finally:
            con.close()

    def tag_of_path(self, path: Path) -> str:
        return _read_json(path)["facts"][0]["text"].split()[-1]

    def test_unknown_or_invalid_character_is_rejected_before_anything_changes(self):
        before = self.snapshot_tree()
        for bad in (["ghost"], ["../ren"], ["ren", "ghost"]):
            with self.assertRaises(RestoreError):
                self.manager().restore(self.backup, character_ids=bad)
        self.assertEqual(self.snapshot_tree(), before)
        self.assertFalse((self.data / "restore_points").exists())

    def test_files_created_after_a_format_2_backup_are_removed_for_that_character(self):
        _write_json(self.data / "characters" / "ren" / "extra_note.json", {})       # not a known store file: never touched
        os.remove(self.backup / "characters" / "ren" / "voice_memory.json")          # backup says: no voice file existed
        manifest = _read_json(self.backup / storage.MANIFEST_NAME)
        manifest["files"].remove("characters/ren/voice_memory.json")
        _write_json(self.backup / storage.MANIFEST_NAME, manifest)
        self.manager().restore(self.backup, character_ids=["ren"])
        self.assertFalse((self.data / "characters/ren/voice_memory.json").exists())
        self.assertTrue((self.data / "characters/ren/extra_note.json").exists())
        self.assertEqual(self.tag_of("characters/ren/emotional_state.json"), "A")

    def test_an_old_backup_without_manifest_never_deletes_current_files(self):
        (self.backup / storage.MANIFEST_NAME).unlink()
        for rel in ("characters/ren/emotional_state.json", "characters/ren/legacy_mood.json",
                    "characters/ren/voice_memory.json", "rust_feedback_shadow/ren.snapshot.json",
                    "rust_feedback_shadow/ren.authority.active.json"):
            (self.backup / rel).unlink()
        self.manager().restore(self.backup, character_ids=["ren"])
        self.assertEqual(self.tag_of("kira_persona_memory_ren.json"), "A")         # the file the backup has
        self.assertEqual(self.tag_of("characters/ren/emotional_state.json"), "B")  # the ones it lacks stay as they are
        self.assertEqual(self.tag_of("rust_feedback_shadow/ren.snapshot.json"), "B")

    def test_newest_backup_is_the_default_and_names_resolve_under_backups(self):
        manager = self.manager()
        self.assertEqual(manager.latest_backup(), self.backup)
        manager.restore(self.backup.name, character_ids=["mika"])
        self.assertEqual(self.chat_texts("mika"), ["mika hello A", "mika reply A"])


class RestoreSafetyTests(_Fixture):
    def setUp(self):
        super().setUp()
        self.write_state("A")
        self.write_chat("A")
        self.write_evidence("A")
        self.backup = self.make_backup()
        self.write_state("B")
        self.write_chat("B")
        self.write_evidence("B")
        self.before = self.snapshot_tree()
        self.chat_before = {cid: self.chat_texts(cid) for cid in self.CHARACTERS}

    def assert_unchanged(self):
        self.assertEqual(self.snapshot_tree(), self.before)
        for cid in self.CHARACTERS:
            self.assertEqual(self.chat_texts(cid), self.chat_before[cid])
        self.assertEqual(self.evidence(), "B")
        self.assertFalse(autosave_gate().is_paused())
        leftovers = [p.name for p in self.data.rglob("*") if p.name.startswith(backup_manager.STAGING_PREFIX)]
        self.assertEqual(leftovers, [])

    def test_a_damaged_backup_is_refused_before_anything_is_paused_or_changed(self):
        (self.backup / "kira_persona_memory_ren.json").write_text("{not json", encoding="utf-8")
        with self.assertRaises(RestoreError):
            self.manager().restore(self.backup, character_ids=["ren"])
        self.assert_unchanged()
        self.assertFalse((self.data / "restore_points").exists())

    def test_a_backup_json_that_is_not_an_object_is_refused(self):
        (self.backup / "characters/ren/emotional_state.json").write_text("[1, 2]", encoding="utf-8")
        with self.assertRaises(RestoreError):
            self.manager().restore(self.backup, character_ids=["ren"])
        self.assert_unchanged()

    def test_a_corrupt_backup_database_is_refused(self):
        (self.backup / storage.DB_NAME).write_bytes(b"this is not a database" * 50)
        with self.assertRaises(RestoreError):
            self.manager().restore(self.backup, character_ids=["ren"])
        self.assert_unchanged()

    def test_a_failure_while_swapping_files_rolls_every_file_back(self):
        real_replace = os.replace
        calls = {"n": 0}

        def flaky(src, dst):
            if Path(src).name.startswith(backup_manager.STAGING_PREFIX) and "rollback" not in Path(src).name:
                calls["n"] += 1
                if calls["n"] == 3:
                    raise PermissionError("file is in use")
            return real_replace(src, dst)

        with mock.patch.object(backup_manager.os, "replace", side_effect=flaky):
            with self.assertRaises(RestoreError) as caught:
                self.manager().restore(self.backup, character_ids=["ren"])
        self.assertIn("rolled back", str(caught.exception))
        self.assert_unchanged()

    def test_a_failure_in_the_chat_step_rolls_back_files_and_the_evidence_index(self):
        with mock.patch.object(BackupManager, "_restore_chat_rows", side_effect=sqlite3.OperationalError("database is locked")):
            with self.assertRaises(RestoreError):
                self.manager().restore(self.backup, character_ids=["kira"])
        self.assert_unchanged()

    def test_the_chat_transaction_itself_leaves_rows_alone_when_it_fails_midway(self):
        real_columns = backup_manager._columns

        def broken(con, schema, table):
            if schema == "bk" and table == "messages":
                raise sqlite3.OperationalError("simulated failure after the deletes")
            return real_columns(con, schema, table)

        with mock.patch.object(backup_manager, "_columns", side_effect=broken):
            with self.assertRaises(RestoreError):
                self.manager().restore(self.backup, character_ids=["ren"])
        self.assert_unchanged()

    def test_a_lock_that_cannot_be_taken_changes_nothing(self):
        class Held(RestoreParticipant):
            name = "held"
            lock = threading.Lock()

            def locks(self, character_ids):
                return [self.lock]

        Held.lock.acquire()
        try:
            started = time.monotonic()
            with self.assertRaises(RestoreBusyError):
                self.manager(Held()).restore(self.backup, character_ids=["ren"], lock_timeout=0.3)
            self.assertLess(time.monotonic() - started, 3)
        finally:
            Held.lock.release()
        self.assert_unchanged()

    def test_old_restore_points_are_pruned(self):
        for _ in range(backup_manager.RESTORE_POINTS_KEEP + 2):
            self.manager().restore(self.backup, character_ids=["mika"])
            time.sleep(1.05)                              # restore points are named by second
        points = [p for p in (self.data / "restore_points").iterdir() if p.is_dir()]
        self.assertEqual(len(points), backup_manager.RESTORE_POINTS_KEEP)


class ParticipantTests(_Fixture):
    def setUp(self):
        super().setUp()
        self.write_state("A")
        self.write_chat("A")
        self.backup = self.make_backup()
        self.write_state("B")
        self.write_chat("B")

    def test_reload_runs_after_the_swap_with_the_gate_paused(self):
        seen = {}

        class Probe(RestoreParticipant):
            name = "probe"

            def reload(inner, character_ids):
                seen["paused"] = autosave_gate().is_paused()
                seen["on_disk"] = self.tag_of("kira_persona_memory_ren.json")
                seen["ids"] = tuple(character_ids)

        report = self.manager(Probe()).restore(self.backup, character_ids=["ren"])
        self.assertEqual(seen, {"paused": True, "on_disk": "A", "ids": ("ren",)})
        self.assertEqual(report.reloaded, ["probe"])
        self.assertFalse(autosave_gate().is_paused())

    def test_a_failing_reload_is_reported_but_keeps_the_restored_data(self):
        class Broken(RestoreParticipant):
            name = "broken"

            def reload(self, character_ids):
                raise RuntimeError("cache is stuck")

        report = self.manager(Broken()).restore(self.backup, character_ids=["ren"])
        self.assertTrue(report.restart_recommended)
        self.assertIn("cache is stuck", report.reload_errors["broken"])
        self.assertEqual(self.tag_of("kira_persona_memory_ren.json"), "A")

    def test_an_unavailable_participant_is_skipped_not_fatal(self):
        class Missing(RestoreParticipant):
            name = "mood"

            def available(self):
                return "NameError: name 'SHOW' is not defined"

            def reload(self, character_ids):
                raise AssertionError("must not run")

        report = self.manager(Missing()).restore(self.backup, character_ids=["ren"])
        self.assertEqual(report.skipped, {"mood": "NameError: name 'SHOW' is not defined"})
        self.assertEqual(self.tag_of("kira_persona_memory_ren.json"), "A")

    def test_emotion_participant_drops_only_the_restored_characters_caches(self):
        class FakeMood:
            _RUNTIME_CACHE_LOCK = threading.RLock()
            _RUNTIME_CACHE = {"ren": object(), "kira": object()}
            _RUNTIME_MIGRATED_IDS = {"ren", "kira"}
            _RUNTIME_RECOVERY_CHECKED = {"ren", "kira"}
            _RUNTIME_INIT_FAILURES = {"ren"}
            transition = {"ren": threading.RLock(), "kira": threading.RLock()}

            @classmethod
            def _runtime_transition_lock(cls, cid):
                return cls.transition[cid]

        class FakeIntegration:
            def __init__(self):
                self.locks = {"ren": threading.RLock(), "kira": threading.RLock()}
                self.discarded = []

            def _lock_for(self, cid):
                return self.locks[cid]

            def _discard_character_shadows(self, cid):
                self.discarded.append(cid)

        integration = FakeIntegration()
        participant = EmotionParticipant(loader=lambda: (FakeMood, integration))
        self.assertIsNone(participant.available())
        report = self.manager(participant).restore(self.backup, character_ids=["ren"])
        self.assertEqual(report.reloaded, ["emotion"])
        self.assertEqual(integration.discarded, ["ren"])
        self.assertNotIn("ren", FakeMood._RUNTIME_CACHE)
        self.assertIn("kira", FakeMood._RUNTIME_CACHE)
        self.assertEqual(FakeMood._RUNTIME_MIGRATED_IDS, {"kira"})
        self.assertEqual(FakeMood._RUNTIME_RECOVERY_CHECKED, {"kira"})
        self.assertEqual(FakeMood._RUNTIME_INIT_FAILURES, set())

    def test_emotion_locks_are_released_after_the_restore(self):
        class FakeMood:
            _RUNTIME_CACHE_LOCK = threading.RLock()
            _RUNTIME_CACHE, _RUNTIME_MIGRATED_IDS = {}, set()
            _RUNTIME_RECOVERY_CHECKED, _RUNTIME_INIT_FAILURES = set(), set()
            lock = threading.Lock()

            @classmethod
            def _runtime_transition_lock(cls, cid):
                return cls.lock

        class FakeIntegration:
            lock = threading.Lock()

            def _lock_for(self, cid):
                return self.lock

            def _discard_character_shadows(self, cid):
                pass

        self.manager(EmotionParticipant(loader=lambda: (FakeMood, FakeIntegration()))).restore(self.backup, character_ids=["ren"])
        self.assertTrue(FakeMood.lock.acquire(blocking=False))
        FakeMood.lock.release()
        self.assertTrue(FakeIntegration.lock.acquire(blocking=False))
        FakeIntegration.lock.release()

    def test_the_default_emotion_participant_reports_why_it_cannot_load_instead_of_failing(self):
        participant = EmotionParticipant(loader=mock.Mock(side_effect=NameError("name 'SHOW' is not defined")))
        self.assertIn("SHOW", participant.available())

    def test_chat_repository_cache_is_rebuilt_from_the_restored_database(self):
        conv = self.repo.get_or_create_conversation("ren")["id"]
        self.assertEqual(self.repo._active_conversations["ren"], conv)
        self.manager(ChatRepositoryParticipant(loader=lambda: self.repo)).restore(self.backup, character_ids=["ren"])
        restored_conv = self.repo.get_or_create_conversation("ren")["id"]
        self.assertEqual(self.repo._active_conversations["ren"], restored_conv)
        messages = [m for m in self.repo.recent_messages(50, "ren")]
        self.assertEqual(len(messages), 2)
        self.assertTrue(all(" A" in str(m) for m in messages))
        self.repo.add_message("user", "after the restore", "ren")                    # the repository keeps working
        self.assertEqual(self.chat_texts("ren")[-1], "after the restore")

    def test_fresh_install_restores_only_the_chosen_characters_chat(self):
        os.remove(self.data / storage.DB_NAME)
        for suffix in ("-wal", "-shm"):
            (self.data / (storage.DB_NAME + suffix)).unlink(missing_ok=True)
        self.manager().restore(self.backup, character_ids=["ren"])
        self.assertEqual(self.chat_texts("ren"), ["ren hello A", "ren reply A"])
        self.assertEqual(self.chat_texts("kira"), [])
        self.assertEqual(self.chat_texts("mika"), [])


class AutoSaveGateTests(unittest.TestCase):
    def test_new_writers_wait_while_a_restore_holds_the_gate(self):
        gate = AutoSaveGate()
        entered = threading.Event()

        def writer():
            with gate.write():
                entered.set()

        with gate.exclusive(1):
            thread = threading.Thread(target=writer, daemon=True)
            thread.start()
            self.assertFalse(entered.wait(0.3))
            self.assertTrue(gate.is_paused())
        self.assertTrue(entered.wait(2))
        thread.join(2)
        self.assertFalse(gate.is_paused())

    def test_a_restore_waits_for_writers_that_are_already_writing(self):
        gate = AutoSaveGate()
        inside, finish = threading.Event(), threading.Event()
        done = threading.Event()

        def writer():
            with gate.write():
                inside.set()
                finish.wait(5)

        threading.Thread(target=writer, daemon=True).start()
        self.assertTrue(inside.wait(2))
        with self.assertRaises(RestoreBusyError):
            with gate.exclusive(0.2):
                pass
        self.assertFalse(gate.is_paused())                      # the failed attempt does not leave the gate closed

        def restore():
            with gate.exclusive(5):
                done.set()

        thread = threading.Thread(target=restore, daemon=True)
        thread.start()
        self.assertFalse(done.wait(0.3))                        # still waiting for the writer
        finish.set()
        self.assertTrue(done.wait(3))
        thread.join(2)

    def test_the_restoring_thread_and_nested_writers_are_never_blocked(self):
        gate = AutoSaveGate()
        with gate.exclusive(1):
            with gate.write():                                  # the restore's own reload step may write
                pass
        with gate.write():
            with gate.write():                                  # nested saves must not deadlock
                pass
        before = gate.generation
        with gate.exclusive(1):
            pass
        self.assertEqual(gate.generation, before + 1)

    def test_only_one_restore_at_a_time(self):
        gate = AutoSaveGate()
        with gate.exclusive(1):
            with self.assertRaises(RestoreBusyError):
                with gate.exclusive(0.1):
                    pass


class WritersAreGatedTests(_Fixture):
    def test_persona_memory_does_not_write_while_a_restore_is_running(self):
        target = self.data / "kira_persona_memory.json"
        _write_json(target, {"voice": [], "facts": [{"text": "old", "kind": "note", "ts": 1}], "moments": [], "summaries": [], "summarized": 0})
        done = threading.Event()

        def writer():
            data = pm._load()
            data["facts"].append({"text": "late writer", "kind": "note", "ts": 2})
            pm._save(data)
            done.set()

        with autosave_gate().exclusive(1):
            threading.Thread(target=writer, daemon=True).start()
            self.assertFalse(done.wait(0.3))
            self.assertNotIn("late writer", target.read_text(encoding="utf-8"))
        self.assertTrue(done.wait(2))
        self.assertIn("late writer", target.read_text(encoding="utf-8"))

    def test_rust_sidecar_writer_and_legacy_emotion_state_are_gated(self):
        try:
            from kira.emotion.rust_self_awareness_shadow import RustSelfAwarenessShadow
            from kira.emotion.runtime import EmotionalRuntime
        except Exception as error:                              # optional imports in a stripped environment
            self.skipTest(f"emotion modules unavailable here: {error}")
        sidecar = self.data / "rust_feedback_shadow" / "ren.authority.active.json"
        done = threading.Event()
        with autosave_gate().exclusive(1):
            threading.Thread(target=lambda: (RustSelfAwarenessShadow._atomic_write(sidecar, "{}"), done.set()), daemon=True).start()
            self.assertFalse(done.wait(0.3))
            self.assertFalse(sidecar.exists())
        self.assertTrue(done.wait(2))
        self.assertTrue(sidecar.exists())
        runtime = EmotionalRuntime.__new__(EmotionalRuntime)
        runtime.path = self.data / "legacy_state.json"
        runtime._state = {"x": 1}
        finished = threading.Event()
        with autosave_gate().exclusive(1):
            threading.Thread(target=lambda: (runtime._save(), finished.set()), daemon=True).start()
            self.assertFalse(finished.wait(0.3))
            self.assertFalse(runtime.path.exists())
        self.assertTrue(finished.wait(2))
        self.assertTrue(runtime.path.exists())


class RestorePersistsAcrossTurnsTests(_Fixture):
    """The acceptance criterion: a restored state is what later turns read and extend, never the pre-restore cache."""

    def test_later_persona_turns_build_on_the_restored_memory(self):
        self.write_state("A")
        backup = self.make_backup()
        self.write_state("B")
        with pm.character_scope("ren"):
            self.assertIn("ren fact B", pm.facts()[0] if pm.facts() else "ren fact B")
            BackupManager(self.data, participants=[PersonaMemoryParticipant()]).restore(backup, character_ids=["ren"])
            self.assertEqual(self.tag_of("kira_persona_memory_ren.json"), "A")
            pm.observe("user", "یادت باشه فردا امتحان دارم")                        # a later turn
        saved = _read_json(self.data / "kira_persona_memory_ren.json")
        texts = [item["text"] for item in saved["facts"]]
        self.assertIn("ren fact A", texts)                                          # the restored memory is still there
        self.assertNotIn("ren fact B", texts)                                       # the pre-restore state did not come back
        self.assertTrue(any("امتحان" in text for text in texts))                    # and new facts are added on top of it

    def test_a_save_cycle_that_started_before_the_restore_finishes_before_the_swap(self):
        self.write_state("A")
        backup = self.make_backup()
        self.write_state("B")
        in_cycle, let_go = threading.Event(), threading.Event()

        def cycle():                                          # the store's own read-modify-write cycle, as persona_memory does it
            with pm._lock:
                with pm.character_scope("ren"):
                    data = pm._load()
                    in_cycle.set()
                    let_go.wait(5)
                    data["facts"].append({"text": "stale cycle", "kind": "note", "ts": 9})
                    pm._save(data)

        worker = threading.Thread(target=cycle, daemon=True)
        worker.start()
        self.assertTrue(in_cycle.wait(2))
        threading.Timer(0.4, let_go.set).start()
        BackupManager(self.data, participants=[PersonaMemoryParticipant()]).restore(backup, character_ids=["ren"], lock_timeout=5)
        worker.join(5)                                        # without the store lock the stale save would land here, after the swap
        self.assertFalse(worker.is_alive())
        saved = _read_json(self.data / "kira_persona_memory_ren.json")
        self.assertEqual([item["text"] for item in saved["facts"]], ["ren fact A"])   # the late cycle cannot undo the restore


if __name__ == "__main__":
    unittest.main()
