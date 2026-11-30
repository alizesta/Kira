"""Focused regression tests for Rust integration lock lifecycle and ordering."""
from __future__ import annotations

import gc
import tempfile
import unittest
import weakref
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch

from kira import mood as mood_module
from kira.emotion.rust_runtime_integration import RustMoodShadowIntegration


class RustIntegrationLockSafetyTests(unittest.TestCase):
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
                self.assertEqual(
                    manager.classify_feedback("kira", "liked_support"),
                    "liked_support",
                )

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


if __name__ == "__main__":
    unittest.main()
