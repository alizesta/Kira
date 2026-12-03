import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from kira.startup_health import signal_startup_healthy


class StartupHealthTests(unittest.TestCase):
    def test_signal_requires_launcher_nonce_and_writes_exact_revision(self):
        with tempfile.TemporaryDirectory() as temporary:
            guard = Path(temporary) / "startup_guard"
            guard.mkdir()
            target = guard / "HEALTHY.json"
            env = {
                "KIRA_STARTUP_HEALTH_FILE": str(target),
                "KIRA_STARTUP_GUARD_DIR": str(guard),
                "KIRA_STARTUP_NONCE": "a" * 32,
                "KIRA_STARTUP_REVISION": "b" * 40,
            }
            with mock.patch.dict(os.environ, env, clear=False):
                self.assertTrue(signal_startup_healthy())
            payload = json.loads(target.read_text(encoding="utf-8"))
            self.assertEqual(payload["status"], "healthy")
            self.assertEqual(payload["nonce"], "a" * 32)
            self.assertEqual(payload["revision"], "b" * 40)
            self.assertEqual(payload["pid"], os.getpid())

    def test_symlink_guard_directory_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            real_guard = root / "real_guard"
            real_guard.mkdir()
            linked_guard = root / "linked_guard"
            try:
                linked_guard.symlink_to(real_guard, target_is_directory=True)
            except (OSError, NotImplementedError):
                self.skipTest("directory symlinks are unavailable")
            target = linked_guard / "HEALTHY.json"
            env = {
                "KIRA_STARTUP_HEALTH_FILE": str(target),
                "KIRA_STARTUP_GUARD_DIR": str(linked_guard),
                "KIRA_STARTUP_NONCE": "a" * 32,
                "KIRA_STARTUP_REVISION": "b" * 40,
            }
            with mock.patch.dict(os.environ, env, clear=False):
                self.assertFalse(signal_startup_healthy())
            self.assertFalse((real_guard / "HEALTHY.json").exists())

    def test_missing_nonce_or_wrong_target_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            guard = Path(temporary) / "startup_guard"
            guard.mkdir()
            env = {
                "KIRA_STARTUP_HEALTH_FILE": str(guard / "other.json"),
                "KIRA_STARTUP_GUARD_DIR": str(guard),
                "KIRA_STARTUP_NONCE": "",
                "KIRA_STARTUP_REVISION": "b" * 40,
            }
            with mock.patch.dict(os.environ, env, clear=False):
                self.assertFalse(signal_startup_healthy())
            self.assertFalse((guard / "other.json").exists())


if __name__ == "__main__":
    unittest.main()
