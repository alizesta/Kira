"""Behavior of WebShell opt-in failures and rollback, using a real offscreen QMainWindow."""
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtWidgets import QApplication, QLabel, QMainWindow, QWidget

from kira import config
from kira.ui import web_shell

APP = QApplication.instance() or QApplication([])


class FakeShell(QWidget):
    def __init__(self, window, runtime):
        super().__init__()
        self.fallback = None
        self.stopped = 0

    def set_fallback_callback(self, callback):
        self.fallback = callback

    def shutdown(self):
        self.stopped += 1


class RollbackTests(unittest.TestCase):
    def setUp(self):
        self.window = QMainWindow()
        self.legacy = QLabel("legacy")
        self.window.setCentralWidget(self.legacy)
        self.bundle = Path(__file__)
        env = mock.patch.dict(os.environ, {}, clear=False)
        env.start()
        self.addCleanup(env.stop)
        os.environ.pop("KIRA_UI_ENGINE", None)

    def install(self, *, available=True, bundle=None, shell=FakeShell):
        with mock.patch.object(web_shell, "WEB_ENGINE_AVAILABLE", available), \
                mock.patch.object(web_shell, "_DEFAULT_BUNDLE", bundle or self.bundle), \
                mock.patch.object(web_shell, "WebShell", shell):
            return web_shell.install_web_shell(self.window, object(), settings={"ui_engine": "web"})

    def assert_legacy(self):
        self.assertIs(self.window.centralWidget(), self.legacy)
        self.assertEqual(self.window._ui_engine_active, "legacy")

    def test_unavailable_engine_keeps_legacy(self):
        self.assertFalse(self.install(available=False))
        self.assert_legacy()

    def test_missing_bundle_keeps_legacy(self):
        self.assertFalse(self.install(bundle=Path("/nonexistent/index.html")))
        self.assert_legacy()

    def test_startup_exception_restores_legacy(self):
        self.assertFalse(self.install(shell=mock.Mock(side_effect=RuntimeError("boom"))))
        self.assert_legacy()

    def test_load_failure_callback_rolls_back_once(self):
        self.assertTrue(self.install())
        shell = self.window._web_shell
        shell.fallback("load failed")
        self.assert_legacy()
        self.assertEqual(shell.stopped, 1)
        self.assertFalse(web_shell.rollback_web_shell(self.window))

    def test_choice_survives_reload_from_disk(self):
        with tempfile.TemporaryDirectory() as folder, \
                mock.patch.object(config, "DATA_DIR", Path(folder)), \
                mock.patch.object(config, "CONFIG_PATH", Path(folder) / "settings.json"):
            settings = config.load_settings()
            with mock.patch.object(web_shell, "install_web_shell", return_value=True):
                self.assertTrue(web_shell.switch_ui_engine(self.window, "web", object(), settings))
            self.assertEqual(config.load_settings()["ui_engine"], "web")
            self.assertTrue(web_shell.switch_ui_engine(self.window, "legacy", settings=settings))
            self.assertEqual(config.load_settings()["ui_engine"], "legacy")


if __name__ == "__main__":
    unittest.main()
