"""Voice page / legacy-settings bridge contract tests; no Qt widgets are required."""
import unittest

from kira.voice_backend.settings_map import (
    VOICE_SETTING_KEYS,
    VOICE_SETTING_SPECS,
    apply_page_values,
    apply_voice_settings,
    collect_page_values,
    voice_settings_snapshot,
)


class FakeControl:
    def __init__(self, value=None, *, data=None, text=None, checked=None):
        self._value = value
        self._data = data
        self._text = text
        self._checked = checked

    def value(self):
        return self._value

    def currentData(self):
        return self._data

    def currentText(self):
        return self._text

    def isChecked(self):
        return self._checked


class FakeVoicePage:
    rate = FakeControl(125)
    volume = FakeControl(73)
    out_device = FakeControl(data="USB Speakers")
    mic_device = FakeControl(data="kira-pa-v1:mic")
    mic_gain = FakeControl(125)
    mic_sens = FakeControl(90)
    stt_lang = FakeControl(text="fa")
    stream_chk = FakeControl(checked=True)
    voice_engine = FakeControl(data="local")
    tts_engine = FakeControl(data="kitten")
    tts_backend = FakeControl(data="gemini_cloud")
    gemini_voice = FakeControl(data="Zephyr")
    kitten_model = FakeControl(data="mini")
    gemini_provider = FakeControl(data="google_primary")
    gemini_model = FakeControl(text="gemini-live-model")
    local_fallback_chk = FakeControl(checked=True)
    asr_backend = FakeControl(data="shenava")
    asr_model = FakeControl(data="model-int8")
    real_time_asr_chk = FakeControl(checked=True)
    barge_chk = FakeControl(checked=False)
    wake_timeout = FakeControl(31)
    speak_chk = FakeControl(checked=True)
    local_asr_chk = FakeControl(checked=True)
    local_tts_chk = FakeControl(checked=False)
    local_tts_model = FakeControl(data="mana.onnx")


class VoiceSettingsMapTests(unittest.TestCase):
    def test_map_covers_existing_collect_voice_settings_fields(self):
        keys = set(VOICE_SETTING_KEYS)
        expected = {
            "voice_rate", "voice_volume", "output_device", "mic_device",
            "mic_gain", "mic_sensitivity", "stt_language", "stream_speech",
            "voice_engine", "tts_engine", "default_tts_backend", "gemini_voice",
            "kitten_model", "gemini_live_provider", "gemini_live_model",
            "voice_local_fallback", "local_voice_asr_backend",
            "local_voice_asr_model", "realtime_asr_enabled",
        }
        self.assertTrue(expected.issubset(keys))

    def test_map_covers_additional_voice_controls_and_native_components(self):
        keys = set(VOICE_SETTING_KEYS)
        expected = {
            "barge_in", "wake_timeout", "speak_replies", "local_voice_asr",
            "local_voice_tts", "local_voice_asr_backend", "local_voice_asr_model",
            "local_voice_tts_model", "kitten_model", "gemini_live_provider",
            "gemini_live_model", "gemini_live_proactive_audio", "gemini_tts_model",
            "voice_local_fallback", "realtime_asr_enabled", "voice_native_components",
        }
        self.assertTrue(expected.issubset(keys))
        self.assertTrue(all(spec.setting_key for spec in VOICE_SETTING_SPECS))

    def test_every_mapped_page_control_is_collected_without_qt(self):
        page = FakeVoicePage()
        values = collect_page_values(page)
        expected = {spec.setting_key for spec in VOICE_SETTING_SPECS if spec.control}
        self.assertEqual(set(values), expected)
        self.assertEqual(values["gemini_live_model"], "gemini-live-model")
        self.assertEqual(values["local_voice_asr_backend"], "shenava")
        self.assertEqual(values["realtime_asr_enabled"], True)
        self.assertEqual(values["speak_replies"], True)
        self.assertEqual(values["barge_in"], False)

    def test_page_values_round_trip_legacy_keys_and_transform_volume(self):
        settings = {"tts_engine": "piper", "character_tts_profiles": {"mika": {"engine": "kitten"}}}
        profiles = settings["character_tts_profiles"]
        apply_page_values(settings, FakeVoicePage())
        self.assertEqual(settings["voice_rate"], 125)
        self.assertEqual(settings["voice_volume"], 0.73)
        self.assertEqual(settings["mic_device"], "kira-pa-v1:mic")
        self.assertEqual(settings["mic_sensitivity"], 90)
        self.assertEqual(settings["default_tts_backend"], "gemini_cloud")
        # Legacy local-engine callers keep the last local engine when cloud is selected.
        self.assertEqual(settings["tts_engine"], "piper")
        self.assertFalse(settings["barge_in"])
        self.assertEqual(settings["wake_timeout"], 31)
        self.assertFalse(settings["local_voice_tts"])
        self.assertIs(settings["character_tts_profiles"], profiles)

    def test_unselected_controls_keep_legacy_defaults(self):
        page = FakeVoicePage()
        page.out_device = FakeControl(data=None)
        page.mic_device = FakeControl(data=None)
        page.voice_engine = FakeControl(data=None)
        page.gemini_voice = FakeControl(data=None)
        page.kitten_model = FakeControl(data=None)
        page.gemini_provider = FakeControl(data=None)
        page.gemini_model = FakeControl(text="   ")
        page.asr_backend = FakeControl(data=None)
        page.asr_model = FakeControl(data=None)
        page.local_tts_model = FakeControl(data=None)
        page.tts_backend = FakeControl(data=None)
        settings = {"default_tts_backend": "kitten", "tts_engine": "kitten"}
        apply_page_values(settings, page)
        self.assertEqual(settings["output_device"], "")
        self.assertEqual(settings["mic_device"], "")
        self.assertEqual(settings["voice_engine"], "local")
        self.assertEqual(settings["default_tts_backend"], "kitten")
        self.assertEqual(settings["tts_engine"], "kitten")
        self.assertEqual(settings["gemini_voice"], "Zephyr")
        self.assertEqual(settings["kitten_model"], "mini")
        self.assertEqual(settings["gemini_live_provider"], "")
        self.assertEqual(settings["gemini_live_model"], "gemini-3.8-live")
        self.assertEqual(settings["local_voice_asr_backend"], "")
        self.assertEqual(settings["local_voice_asr_model"], "")
        self.assertEqual(settings["local_voice_tts_model"], "")

    def test_local_tts_backend_updates_legacy_engine_key(self):
        page = FakeVoicePage()
        page.tts_backend = FakeControl(data="kitten")
        settings = {"tts_engine": "piper"}
        apply_page_values(settings, page)
        self.assertEqual(settings["default_tts_backend"], "kitten")
        self.assertEqual(settings["tts_engine"], "kitten")

    def test_snapshot_and_apply_do_not_touch_character_profiles_or_unrelated_keys(self):
        profiles = {"kira": {"engine": "piper"}}
        settings = {"voice_rate": 100, "character_tts_profiles": profiles, "theme": "pink"}
        snapshot = voice_settings_snapshot(settings)
        self.assertEqual(snapshot, {"voice_rate": 100})
        apply_voice_settings(settings, {
            "voice_rate": 140,
            "character_tts_profiles": {"mika": {"engine": "kitten"}},
            "theme": "blue",
        })
        self.assertEqual(settings["voice_rate"], 140)
        self.assertIs(settings["character_tts_profiles"], profiles)
        self.assertEqual(settings["theme"], "pink")


if __name__ == "__main__":
    unittest.main()
