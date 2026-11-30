"""TASK-017: every character owns a separate evidence index; a query can never see another character's rows."""
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from kira import evidence_memory as em
from kira import persona_memory as pm


def _like(value, content=None):
    quote = content or f"I like {value}"
    return {"kind": "like", "label": f"He likes {value}", "value": value, "quote": quote, "uncertain": False, "correction": False}, quote


class EvidenceCharacterIsolationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        patches = [
            mock.patch.object(em, "DATA_DIR", Path(self.temp.name)),
            mock.patch.object(pm, "DATA_DIR", Path(self.temp.name)),
            mock.patch.object(em, "_ready_path", None),
            mock.patch.object(em, "_ready_paths", set()),
            mock.patch.object(em, "_enabled", True),
            mock.patch.object(em, "_settings", {}),
            mock.patch.object(em, "_find_message_id", return_value=None),
            mock.patch.object(em, "_embedding_config", return_value=None),
        ]
        for patcher in patches:
            patcher.start()
            self.addCleanup(patcher.stop)
        self.addCleanup(self.temp.cleanup)

    def _store(self, character_id, value):
        fact, quote = _like(value)
        with em.character_scope(character_id):
            return em.record_user_message(quote, facts=[fact], now=1000)

    def test_default_scope_is_kira_with_legacy_database_path(self):
        self.assertEqual(em.current_character_id(), "kira")
        self.assertEqual(em._path(), Path(self.temp.name) / em.DB_NAME)

    def test_other_characters_use_their_own_database_file(self):
        with em.character_scope("ren"):
            ren_path = em._path()
        with em.character_scope("mika"):
            mika_path = em._path()
        self.assertEqual(ren_path, Path(self.temp.name) / "characters" / "ren" / em.DB_NAME)
        self.assertEqual(mika_path, Path(self.temp.name) / "characters" / "mika" / em.DB_NAME)
        self.assertNotEqual(ren_path, mika_path)

    def test_unsafe_character_id_cannot_escape_the_characters_folder(self):
        with em.character_scope("../../evil"):
            path = em._path()
        self.assertEqual(path.parent, Path(self.temp.name) / "characters" / "evil")

    def test_scope_is_restored_after_the_block(self):
        with em.character_scope("ren"):
            self.assertEqual(em.current_character_id(), "ren")
        self.assertEqual(em.current_character_id(), "kira")

    def test_retrieval_never_returns_another_characters_facts(self):
        self.assertEqual(self._store("kira", "jazz music"), 1)
        self.assertEqual(self._store("ren", "mountain climbing"), 1)
        self.assertEqual(self._store("mika", "watercolor painting"), 1)
        for character_id, own, others in (
            ("kira", "jazz", ("mountain", "watercolor")),
            ("ren", "mountain", ("jazz", "watercolor")),
            ("mika", "watercolor", ("jazz", "mountain")),
        ):
            with em.character_scope(character_id):
                texts = " ".join(item["text"].lower() for item in em.retrieve(f"{own} {' '.join(others)}"))
            self.assertIn(own, texts)
            for other in others:
                self.assertNotIn(other, texts)

    def test_forgetting_one_character_keeps_the_others(self):
        self._store("kira", "jazz music")
        self._store("ren", "mountain climbing")
        with mock.patch.object(em, "_chat_max_id", return_value=0), em.character_scope("ren"):
            em.forget_all()
            self.assertEqual(em.retrieve("mountain climbing"), [])
        with em.character_scope("kira"):
            self.assertTrue(em.retrieve("jazz music"))

    def test_token_cache_is_keyed_by_character(self):
        cache = em._tok_cache
        with em.character_scope("ren"):
            cache["same-id"] = (1.0, ["a"])
        with em.character_scope("mika"):
            self.assertIsNone(cache.get("same-id"))
            cache["same-id"] = (2.0, ["b"])
            cache.clear()
        with em.character_scope("ren"):
            self.assertEqual(cache.get("same-id"), (1.0, ["a"]))
            cache.clear()
            self.assertIsNone(cache.get("same-id"))

    def test_background_work_inherits_the_character_scope(self):
        seen = []
        done = em.threading.Event()

        def worker():
            seen.append(em.current_character_id())
            done.set()

        with em.character_scope("mika"):
            em._start_background(worker)
        self.assertTrue(done.wait(5))
        self.assertEqual(seen, ["mika"])

    def test_persona_memory_recalls_only_the_active_characters_evidence(self):
        for character_id, text in (("ren", "I like mountain climbing"), ("mika", "I like watercolor painting")):
            with pm.character_scope(character_id):
                pm.observe("user", text, now=1000)
            with em.character_scope(character_id), em._lock, em._db() as con:
                em._meta_set(con, "backfilled", "1")
        with pm.character_scope("ren"):
            ren_block = pm.build_block(query="what do I like mountain watercolor")
        with pm.character_scope("mika"):
            mika_block = pm.build_block(query="what do I like mountain watercolor")
        self.assertIn("mountain", ren_block)
        self.assertNotIn("watercolor", ren_block)
        self.assertIn("watercolor", mika_block)
        self.assertNotIn("mountain", mika_block)


if __name__ == "__main__":
    unittest.main()
