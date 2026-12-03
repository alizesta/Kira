import unittest
from unittest import mock

from kira.ui import web_shell


class Window:
    _web_shell = None


class UiEnginePersistenceTests(unittest.TestCase):
    def test_legacy_choice_is_saved(self):
        settings = {"ui_engine": "web"}
        with mock.patch.object(web_shell, "save_settings") as save:
            self.assertTrue(web_shell.switch_ui_engine(Window(), "legacy", settings=settings))
        save.assert_called_once_with(settings)
        self.assertEqual(settings["ui_engine"], "legacy")

    def test_failed_web_start_saves_legacy(self):
        settings = {"ui_engine": "legacy"}
        with mock.patch.object(web_shell, "save_settings") as save, \
                mock.patch.object(web_shell, "install_web_shell", return_value=False):
            self.assertFalse(web_shell.switch_ui_engine(Window(), "web", object(), settings))
        save.assert_called_once_with(settings)
        self.assertEqual(settings["ui_engine"], "legacy")


if __name__ == "__main__":
    unittest.main()
