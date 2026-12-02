from unittest import TestCase
from unittest.mock import Mock

from PySide6.QtCore import QObject, Signal

from kira.ui.application_adapters import QtSpeakerAdapter
from kira.ui.lazy_speaker import LazySpeaker


class FakeSpeaker(QObject):
    started = Signal()
    finished = Signal()
    cancelled = Signal()
    level = Signal(float)
    error = Signal(str)

    def __init__(self):
        super().__init__()
        self.settings = {}
        self.calls = []

    def speak(self, text, rate=None, pitch=None, cache=False, *, character_id=None, emotion=None, voice_id=None, **options):
        self.calls.append(("speak", text, rate, pitch, cache, character_id, emotion, voice_id, options))

    def speak_with_synthesizer(self, text, synthesizer, **kwargs):
        self.calls.append(("speak_with_synthesizer", text, synthesizer, kwargs))
        return "cloud-queued"

    def prepare_generated_audio(self, audio, tag):
        self.calls.append(("prepare_generated_audio", audio, tag))
        return (f"{tag}.wav", [])

    def set_emotion(self, emotions=(), intensity=None):
        self.calls.append(("set_emotion", emotions, intensity))

    def stop(self):
        self.calls.append(("stop",))

    def stream_reset(self, character_id=None):
        self.calls.append(("stream_reset", character_id))

    def stream_text(self, text, final=False, *, character_id=None):
        self.calls.append(("stream_text", text, final, character_id))

    def stream_end(self):
        self.calls.append(("stream_end",))

    def play_file(self, path):
        self.calls.append(("play_file", path))


class LazySpeakerTests(TestCase):
    def test_construction_and_idle_checks_do_not_load_audio_backend(self):
        factory = Mock(side_effect=FakeSpeaker)
        speaker = LazySpeaker(factory, settings={"voice": "test"})
        self.assertFalse(speaker.initialized)
        self.assertEqual(speaker.settings, {"voice": "test"})
        self.assertTrue(speaker.is_idle())
        self.assertFalse(speaker.is_speaking())
        speaker.stop()
        factory.assert_not_called()

    def test_first_speech_constructs_once_and_preserves_signal_contract(self):
        actual = FakeSpeaker()
        factory = Mock(return_value=actual)
        speaker = LazySpeaker(factory, settings={})
        observed = []
        speaker.started.connect(lambda: observed.append("started"))
        speaker.speak("hello", cache=True)
        actual.started.emit()
        self.assertEqual(factory.call_count, 1)
        self.assertEqual(actual.calls, [("speak", "hello", None, None, True, "kira", None, None, {})])
        self.assertEqual(observed, ["started"])
        self.assertTrue(speaker.initialized)

    def test_character_voice_id_reaches_the_local_tts_engine(self):
        actual = FakeSpeaker()
        adapter = QtSpeakerAdapter(LazySpeaker(lambda: actual, settings={}))
        adapter.speak("سلام", character_id="mika", emotion="happy", voice_id="mana")
        self.assertEqual(
            actual.calls,
            [("speak", "سلام", None, None, False, "mika", "happy", "mana", {})],
        )

    def test_cloud_tts_methods_reach_the_lazy_speaker(self):
        actual = FakeSpeaker()
        adapter = QtSpeakerAdapter(LazySpeaker(lambda: actual, settings={}))
        synthesizer = lambda _text, _session: ("audio.wav", [])
        self.assertEqual(
            adapter.speak_with_synthesizer(
                "hello", synthesizer, character_id="kira", voice_id="Kore"
            ),
            "cloud-queued",
        )
        self.assertEqual(
            adapter.prepare_generated_audio(b"wav", "cloud-audio"),
            ("cloud-audio.wav", []),
        )
        adapter.set_emotion(["happy"], 70)
        self.assertEqual(actual.calls[1], ("prepare_generated_audio", b"wav", "cloud-audio"))
        self.assertEqual(actual.calls[2], ("set_emotion", ["happy"], 70))

    def test_character_and_emotion_metadata_reach_the_real_speaker(self):
        actual = FakeSpeaker()
        adapter = QtSpeakerAdapter(LazySpeaker(lambda: actual, settings={}))
        adapter.speak("میکا", character_id="mika", emotion="happy")
        self.assertEqual(
            actual.calls,
            [("speak", "میکا", None, None, False, "mika", "happy", None, {})],
        )

