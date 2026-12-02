"""Regression tests for the supported local STT selection."""
import os
import unittest
from pathlib import Path
import ast
from types import SimpleNamespace

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtWidgets import QApplication
from kira.ui.pages.voice_page import VoicePage


class VoicePageModelSelectionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QApplication.instance() or QApplication([])

    def test_unsupported_saved_engine_is_preserved_without_page_side_effects(self):
        settings = {
            "local_voice_asr_backend": "qwen3",
            "local_voice_asr_model": "Qwen/Qwen3-ASR-0.6B",
        }
        before = dict(settings)
        page = VoicePage(settings, lambda key: key)
        self.assertEqual(page.asr_backend.currentData(), "qwen3")
        self.assertIn("پشتیبانی نمی‌شود", page.asr_backend.currentText())
        self.assertEqual(page.asr_model.currentData(), "Qwen/Qwen3-ASR-0.6B")
        self.assertEqual(settings, before)

    def test_adapter_catalog_populates_engine_and_supported_models(self):
        from kira.asr_manager import ASRManager
        settings = {
            "local_voice_asr_backend": "shenava",
            "local_voice_asr_model": "SajjadMajdi/shenava-koochik-fa-int8",
        }
        page = VoicePage(settings, lambda key: key, asr_catalog=ASRManager().catalog())
        self.assertEqual(page.asr_backend.currentData(), "shenava")
        self.assertEqual(page.asr_model.currentData(), settings["local_voice_asr_model"])
        self.assertEqual(page.asr_model.count(), 2)

    def test_gemini_live_remains_available(self):
        page = VoicePage({}, lambda key: key)
        self.assertEqual(page.voice_engine.currentData(), "gemini_live")
        self.assertEqual(page.gemini_model.currentText(), "gemini-3.8-live")

    def test_gemini_provider_refresh_does_not_replace_a_deleted_selection(self):
        settings = {
            "gemini_live_provider": "deleted-google",
            "providers": {
                "google-secondary": {
                    "service": "google", "label": "Secondary account", "api_key": "secondary-secret"
                },
            },
        }
        page = VoicePage(settings, lambda key: key)
        page.refresh_gemini_providers(settings)
        self.assertEqual(page.gemini_provider.currentData(), "deleted-google")
        self.assertIn("جایگزین نشد", page.gemini_provider.currentText())

    def test_gemini_provider_refresh_keeps_selected_connection_when_its_key_is_empty(self):
        settings = {
            "gemini_live_provider": "google-primary",
            "providers": {
                "google-primary": {"service": "google", "label": "Primary account", "api_key": ""},
                "google-secondary": {"service": "google", "label": "Secondary account", "api_key": "secondary-secret"},
            },
        }
        page = VoicePage(settings, lambda key: key)
        page.refresh_gemini_providers(settings)
        self.assertEqual(page.gemini_provider.currentData(), "google-primary")
        self.assertIn("کلید API خالی است", page.gemini_provider.currentText())

    def test_lifecycle_settings_no_longer_reads_removed_whisper_widget(self):
        from pathlib import Path
        import kira

        source = (
            Path(kira.__file__).resolve().parent
            / "ui"
            / "main_window_lifecycle.py"
        ).read_text(encoding="utf-8")
        self.assertNotIn("voice_page.whisper", source)
        self.assertIn("voice_page.stt_lang", source)

    def test_chat_tts_backend_is_visible_in_output_card_not_legacy_local_selector(self):
        page = VoicePage({}, lambda key: key)
        try:
            row, column = page.output_form.getWidgetPosition(page.tts_backend)
            self.assertGreaterEqual(row, 0)
            self.assertEqual(page.tts_backend.currentData(), "piper")
            self.assertIsNotNone(page.local_tts_chk)
            self.assertIsNotNone(page.tts_engine)
            self.assertFalse(page.tts_engine.isVisible())
        finally:
            page.deleteLater()
            self.app.processEvents()

    def test_collect_voice_settings_uses_chat_backend_not_legacy_tts_engine(self):
        source = (
            Path(__file__).resolve().parents[1]
            / "kira" / "ui" / "main_window_voice_settings.py"
        ).read_text(encoding="utf-8")
        tree = ast.parse(source)
        controller = next(
            node for node in tree.body
            if isinstance(node, ast.ClassDef) and node.name == "VoiceSettingsController"
        )
        method = next(
            node for node in controller.body
            if isinstance(node, ast.FunctionDef) and node.name == "collect_voice_settings"
        )
        module = ast.fix_missing_locations(ast.Module(body=[method], type_ignores=[]))
        namespace = {}
        exec(compile(module, "main_window_voice_settings.py", "exec"), namespace)

        class Field:
            def __init__(self, value):
                self._value = value
            def value(self):
                return self._value
            def currentData(self):
                return self._value
            def currentText(self):
                return self._value
            def isChecked(self):
                return self._value

        settings = {
            "default_tts_backend": "gemini_cloud",
            "tts_engine": "kitten",
            "providers": {},
        }
        page = SimpleNamespace(
            rate=Field(0), volume=Field(90), out_device=Field(""),
            mic_device=Field(""), mic_gain=Field(150), mic_sens=Field(100),
            stt_lang=Field("fa"), stream_chk=Field(True), voice_engine=Field("local"),
            tts_backend=Field("piper"), gemini_voice=Field("Zephyr"),
            kitten_model=Field("mini"), gemini_provider=Field(""),
            gemini_model=Field("gemini-3.8-live"), local_fallback_chk=Field(True),
            asr_backend=Field("shenava"),
            asr_model=Field("SajjadMajdi/shenava-koochik-fa-int8"),
            real_time_asr_chk=Field(True),
        )
        controller = SimpleNamespace(context=SimpleNamespace(
            services=SimpleNamespace(settings=settings),
            views=SimpleNamespace(voice_page=page),
        ))

        namespace["collect_voice_settings"](controller)

        self.assertEqual(settings["default_tts_backend"], "piper")
        self.assertEqual(settings["tts_engine"], "piper")
        self.assertEqual(settings["voice_engine"], "local")
        self.assertTrue(settings["local_voice_tts"] if "local_voice_tts" in settings else True)

    def test_cloud_chat_tts_keeps_local_piper_fallback_setting(self):
        source = (
            Path(__file__).resolve().parents[1]
            / "kira" / "ui" / "main_window_voice_settings.py"
        ).read_text(encoding="utf-8")
        tree = ast.parse(source)
        controller = next(
            node for node in tree.body
            if isinstance(node, ast.ClassDef) and node.name == "VoiceSettingsController"
        )
        method = next(
            node for node in controller.body
            if isinstance(node, ast.FunctionDef) and node.name == "collect_voice_settings"
        )
        module = ast.fix_missing_locations(ast.Module(body=[method], type_ignores=[]))
        namespace = {}
        exec(compile(module, "main_window_voice_settings.py", "exec"), namespace)

        class Field:
            def __init__(self, value): self._value = value
            def value(self): return self._value
            def currentData(self): return self._value
            def currentText(self): return self._value
            def isChecked(self): return self._value

        settings = {"default_tts_backend": "piper", "tts_engine": "piper", "providers": {}}
        page = SimpleNamespace(
            rate=Field(0), volume=Field(90), out_device=Field(""), mic_device=Field(""),
            mic_gain=Field(100), mic_sens=Field(100), stt_lang=Field("fa"),
            stream_chk=Field(True), voice_engine=Field("local"), tts_backend=Field("gemini_cloud"),
            gemini_voice=Field("Zephyr"), kitten_model=Field("mini"), gemini_provider=Field(""),
            gemini_model=Field("gemini-3.8-live"), local_fallback_chk=Field(True),
            asr_backend=Field("shenava"), asr_model=Field("shenava-model"),
            real_time_asr_chk=Field(True),
        )
        controller = SimpleNamespace(context=SimpleNamespace(
            services=SimpleNamespace(settings=settings),
            views=SimpleNamespace(voice_page=page),
        ))

        namespace["collect_voice_settings"](controller)

        self.assertEqual(settings["default_tts_backend"], "gemini_cloud")
        self.assertEqual(settings["tts_engine"], "piper")

    def test_local_voice_controls_are_embedded_in_stt_and_tts_sections(self):
        page = VoicePage({}, lambda key: key)
        self.assertTrue(hasattr(page, "local_asr_chk"))
        self.assertTrue(hasattr(page, "local_tts_chk"))
        self.assertEqual(page.local_tts_model.count(), 1)
        self.assertTrue(hasattr(page, "piper_download_btn"))
        self.assertTrue(hasattr(page, "piper_test_btn"))
        self.assertTrue(hasattr(page, "piper_file_btn"))
        self.assertEqual(page.kitten_model.count(), 3)
        self.assertEqual(page.kitten_model.itemData(0), "pico")
        self.assertEqual(page.kitten_model.itemData(1), "nano")
        self.assertEqual(page.kitten_model.itemData(2), "mini")
        self.assertTrue(hasattr(page, "kitten_test_btn"))
        self.assertTrue(hasattr(page, "kitten_result"))
        self.assertFalse(hasattr(page, "local_model_tabs"))


if __name__ == "__main__":
    unittest.main()
