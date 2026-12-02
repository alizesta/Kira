"""Qt-free tests for Voice application lifecycle orchestration."""
import unittest

from kira.app.voice_application import VoiceApplicationService


class _Signal:
    def __init__(self):
        self.callbacks = []

    def connect(self, callback):
        self.callbacks.append(callback)

    def emit(self, *args):
        for callback in tuple(self.callbacks):
            callback(*args)


class _Listener:
    def __init__(self):
        self.heard = _Signal()
        self.partial_heard = _Signal()
        self.interrupted = _Signal()
        self.state = _Signal()
        self.error = _Signal()
        self.note = _Signal()
        self.finished = _Signal()
        self.running = False
        self.stop_called = False
        self.speaking_started = False
        self.speaking_ended = False
        self.muted = True
        self.kira_level = 0.0
        self._event_signals = {
            "heard": self.heard,
            "partial": self.partial_heard,
            "interrupted": self.interrupted,
            "state": self.state,
            "error": self.error,
            "note": self.note,
            "finished": self.finished,
        }

    def subscribe(self, event, callback):
        signal = self._event_signals[event]
        signal.connect(callback)
        return lambda: None

    def start(self):
        self.running = True

    def stop(self):
        self.stop_called = True

    def is_running(self):
        return self.running

    def begin_speaking(self):
        self.speaking_started = True

    def end_speaking(self):
        self.speaking_ended = True

    def set_muted(self, muted):
        self.muted = bool(muted)

    def finish(self):
        self.running = False
        self.finished.emit()


class _Speaker:
    def __init__(self):
        self._began = False
        self.spoken = []
        self.speech_context = []
        self.stopped = 0
        self.native_closed = 0
        self.streamed = []
        self.stream_characters = []
        self.stream_reset_character = None
        self.played = []
        self.reset_count = 0
        self.end_count = 0
        self.emotions = []
        self.settings = {"voice_volume": 70}
        self.idle = True

    def is_idle(self):
        return self.idle

    def set_emotion(self, emotions=(), intensity=None):
        self.emotions.append((list(emotions or ()), intensity))

    def speak(self, text, rate=None, pitch=None, cache=False, **_tts_context):
        self.spoken.append((text, rate, pitch, cache))
        self.speech_context.append(dict(_tts_context))

    def stop(self):
        self.stopped += 1

    def _close_native_tts(self):
        self.native_closed += 1

    def stream_reset(self, character_id=None):
        self.reset_count += 1
        self.stream_reset_character = character_id

    def stream_text(self, text, final=False, *, character_id=None):
        self.streamed.append((text, final))
        self.stream_characters.append(character_id)

    def stream_end(self):
        self.end_count += 1

    def play_file(self, path):
        self.played.append(path)

    def is_speaking(self):
        return self._began

    def speak_with_synthesizer(self, text, synthesizer, **kwargs):
        self.cloud_speech = (text, synthesizer, kwargs)
        return "cloud queued"

    def prepare_generated_audio(self, audio, tag):
        return (f"{tag}.wav", [])


class VoiceApplicationServiceTests(unittest.TestCase):
    def setUp(self):
        self.speaker = _Speaker()
        self.created = []
        self.events = []
        self.waiting = []
        self.service = VoiceApplicationService(
            speaker=self.speaker,
            listener_factory=lambda: self.created.append(_Listener()) or self.created[-1],
            on_heard=lambda text: self.events.append(("heard", text)),
            on_partial=lambda text: self.events.append(("partial", text)),
            on_interrupted=lambda: self.events.append(("interrupted",)),
            on_state=lambda state: self.events.append(("state", state)),
            on_error=lambda message: self.events.append(("error", message)),
            on_note=lambda message: self.events.append(("note", message)),
            on_finished=lambda listener, was_current, restart: self.events.append(
                ("finished", listener, was_current, restart)
            ),
            on_waiting=lambda: self.waiting.append("waiting"),
        )

    def test_live_route_release_cancels_speech_and_closes_native_output_owner(self):
        self.service.release_output_for_live_route()
        self.assertEqual(self.speaker.stopped, 1)
        self.assertEqual(self.speaker.native_closed, 1)

    def test_gemini_cloud_tts_is_registered_and_exposes_character_voice_routing(self):
        self.assertIn("gemini_cloud", self.service.tts_bridge.backends)
        self.service.set_character_tts_profile(
            "ren", {"engine": "gemini_cloud", "voice_id": "Charon"}
        )
        speakers = self.service.get_speakers("ren")
        self.assertIn("Charon", [item["id"] for item in speakers])
        self.assertTrue(all(item["engine"] == "gemini_cloud" for item in speakers))

    def test_character_voice_overrides_are_isolated_and_allowlisted(self):
        shared = {"voice_rate": 100, "voice_volume": 0.5, "api_key": "never-copy"}
        effective = self.service.apply_character_settings(
            shared,
            {"voice_rate": 140, "voice_volume": 0.8, "api_key": "ignored"},
        )
        self.assertEqual(effective, {"voice_rate": 140, "voice_volume": 0.8, "api_key": "never-copy"})
        self.assertEqual(self.speaker.settings, effective)
        self.assertEqual(shared["voice_rate"], 100)
        self.assertEqual(effective["api_key"], "never-copy")
        self.assertNotEqual(effective["api_key"], "ignored")

    def test_transcript_policy_ignores_speech_without_wake_word_when_asleep(self):
        decision = self.service.interpret_transcript(
            "هوا چطوره؟", wake_enabled=True, awake=False
        )
        self.assertEqual(decision.action, "ignore")

    def test_transcript_policy_wakes_without_forwarding_short_wake_phrase(self):
        decision = self.service.interpret_transcript(
            "سلام کیرا", wake_enabled=True, awake=False
        )
        self.assertEqual(decision.action, "wake_only")

    def test_transcript_policy_extracts_command_after_wake_word(self):
        decision = self.service.interpret_transcript(
            "کیرا هوا چطوره؟", wake_enabled=True, awake=False
        )
        self.assertEqual(decision.action, "wake_submit")
        self.assertEqual(decision.text, "هوا چطوره؟")

    def test_transcript_policy_handles_sleep_stop_and_normal_submission(self):
        self.assertEqual(
            self.service.interpret_transcript(
                "بخواب", wake_enabled=True, awake=True
            ).action,
            "sleep",
        )
        self.assertEqual(
            self.service.interpret_transcript(
                "بس کن", wake_enabled=False, awake=True
            ).action,
            "stop",
        )
        normal = self.service.interpret_transcript(
            "سلام", wake_enabled=False, awake=False
        )
        self.assertEqual((normal.action, normal.text), ("submit", "سلام"))


    def test_emotion_metadata_is_forwarded_to_optional_speaker_capability(self):
        self.service.set_emotion(["sad"], 82)
        self.assertEqual(self.speaker.emotions, [(["sad"], 82)])

    def test_emotion_forwarding_remains_compatible_with_legacy_speakers(self):
        service = VoiceApplicationService(
            speaker=object(),
            listener_factory=lambda: None,
            on_heard=lambda _text: None,
            on_interrupted=lambda: None,
            on_state=lambda _state: None,
            on_error=lambda _message: None,
            on_note=lambda _message: None,
            on_finished=lambda *_args: None,
            on_waiting=lambda: None,
        )
        service.set_emotion(["happy"], 60)

    def test_voice_service_implements_speech_and_recording_ports(self):
        self.service.start_recording()
        listener = self.service.listener
        self.assertIsNotNone(listener)
        self.assertEqual(len(self.created), 1)
        self.assertTrue(self.created[0].running)

        self.service.speak("hello")
        self.service.stop_speaking()

        self.assertEqual(self.speaker.spoken, [("hello", None, None, False)])
        self.assertEqual(self.speaker.stopped, 1)

    def test_character_tts_profile_routes_to_registered_cloud_backend(self):
        from kira.tts_bridge import CallableTTSBackend

        cloud_calls = []
        cloud = CallableTTSBackend(
            lambda: [{"id": "ren-voice", "name": "Ren"}],
            lambda text, **kwargs: cloud_calls.append((text, kwargs)) or "cloud-result",
        )
        service = VoiceApplicationService(
            speaker=self.speaker,
            listener_factory=lambda: _Listener(),
            on_heard=lambda _text: None,
            on_interrupted=lambda: None,
            on_state=lambda _state: None,
            on_error=lambda _message: None,
            on_note=lambda _message: None,
            on_finished=lambda *_args: None,
            on_waiting=lambda: None,
            tts_backends={"cloud": cloud},
        )
        settings_ref = self.speaker.settings
        service.set_character_tts_profile("ren", {"engine": "cloud", "voice_id": "ren-voice"})
        self.assertIs(service.settings, settings_ref)
        result = service.speak("hello", character_id="ren", emotion="sad")
        self.assertEqual(result, "cloud-result")
        self.assertEqual(cloud_calls[0][0], "hello")
        self.assertEqual(cloud_calls[0][1]["character_id"], "ren")
        self.assertEqual(cloud_calls[0][1]["emotion"], "sad")
        self.assertEqual(cloud_calls[0][1]["voice_id"], "ren-voice")
        self.assertEqual(service.settings["character_tts_profiles"]["ren"]["engine"], "cloud")

    def test_live_ui_engine_changes_refresh_bridge_before_discovery(self):
        self.service.apply_character_settings(
            self.service.settings, {"voice_rate": 125, "voice_volume": 0.7}
        )
        self.service.settings["tts_engine"] = "kitten"
        speakers = self.service.get_speakers()
        self.assertEqual(self.service.tts_bridge.default_engine, "kitten")
        self.assertEqual([item["id"] for item in speakers], ["pico", "nano", "mini"])
        self.assertEqual(self.speaker.settings["default_tts_backend"], "kitten")
        self.assertEqual(self.speaker.settings["voice_rate"], 125)
        self.assertEqual(self.speaker.settings["voice_volume"], 0.7)

    def test_backend_registration_activates_preconfigured_default_engine(self):
        from kira.tts_bridge import CallableTTSBackend

        self.service.settings["tts_engine"] = "cloud"
        calls = []
        cloud = CallableTTSBackend(
            lambda: [{"id": "cloud-default", "name": "Cloud"}],
            lambda text, **kwargs: calls.append((text, kwargs)) or "ok",
        )
        self.service.register_tts_backend("cloud", cloud)
        self.service.speak("hello", character_id="kira")
        self.assertEqual(self.service.tts_bridge.default_engine, "cloud")
        self.assertEqual(calls[0][0], "hello")

    def test_switching_chat_tts_back_to_piper_restores_local_speech_and_streaming(self):
        from kira.tts_bridge import CallableTTSBackend

        cloud_calls = []
        cloud = CallableTTSBackend(
            lambda: [{"id": "cloud-voice", "name": "Cloud"}],
            lambda text, **kwargs: cloud_calls.append((text, kwargs)) or "cloud-result",
        )
        self.service.register_tts_backend("cloud", cloud)
        self.service.set_default_tts_backend("cloud")
        self.service.stream_reset(character_id="kira")
        self.service.stream_text("Cloud reply", character_id="kira")
        self.service.stream_end()
        self.assertEqual(cloud_calls[0][0], "Cloud reply")

        self.service.set_default_tts_backend("piper")
        self.assertEqual(self.service.settings["default_tts_backend"], "piper")
        self.assertEqual(self.service.settings["tts_engine"], "piper")
        self.service.speak("پاسخ فارسی با پایپر", character_id="kira")
        self.service.stream_reset(character_id="kira")
        self.service.stream_text("پاسخ جریانی پایپر", character_id="kira")
        self.service.stream_end()

        self.assertEqual(self.speaker.spoken[-1][0], "پاسخ فارسی با پایپر")
        self.assertEqual(self.speaker.streamed[-1], ("پاسخ جریانی پایپر", False))
        self.assertEqual(self.speaker.end_count, 1)

    def test_default_backend_can_be_switched_after_cloud_registration(self):
        from kira.tts_bridge import CallableTTSBackend

        calls = []
        cloud = CallableTTSBackend(
            lambda: [{"id": "default-cloud", "name": "Cloud"}],
            lambda text, **kwargs: calls.append((text, kwargs)) or "ok",
        )
        self.service.register_tts_backend("cloud", cloud)
        self.service.set_default_tts_backend("cloud")
        self.service.speak("hello", character_id="kira")
        self.assertEqual(calls[0][0], "hello")
        self.assertEqual(calls[0][1]["character_id"], "kira")
        self.assertEqual(self.service.settings["default_tts_backend"], "cloud")

    def test_invalid_character_piper_voice_rolls_back_settings(self):
        with self.assertRaisesRegex(ValueError, "ONNX model"):
            self.service.set_character_tts_profile(
                "ren", {"engine": "piper", "voice_id": "missing-ren.onnx"}
            )
        self.assertNotIn("ren", self.speaker.settings.get("character_tts_profiles", {}))

    def test_cloud_stream_buffers_growth_and_synthesizes_only_final_text(self):
        from kira.tts_bridge import CallableTTSBackend

        cloud_calls = []
        cloud = CallableTTSBackend(
            lambda: [{"id": "ren-voice", "name": "Ren"}],
            lambda text, **kwargs: cloud_calls.append((text, kwargs)) or "queued",
        )
        service = VoiceApplicationService(
            speaker=self.speaker,
            listener_factory=lambda: _Listener(),
            on_heard=lambda _text: None,
            on_interrupted=lambda: None,
            on_state=lambda _state: None,
            on_error=lambda _message: None,
            on_note=lambda _message: None,
            on_finished=lambda *_args: None,
            on_waiting=lambda: None,
            tts_backends={"cloud": cloud},
        )
        service.set_character_tts_profile("ren", {"engine": "cloud", "voice_id": "ren-voice"})
        service.stream_reset(character_id="ren")
        service.set_emotion(["sad"], 82)
        service.stream_text("Hello", character_id="ren")
        service.stream_text("Hello there.", character_id="ren")
        self.assertEqual(cloud_calls, [])
        service.stream_end()
        self.assertEqual(len(cloud_calls), 1)
        self.assertEqual(cloud_calls[0][0], "Hello there.")
        self.assertEqual(cloud_calls[0][1]["character_id"], "ren")
        self.assertEqual(cloud_calls[0][1]["voice_id"], "ren-voice")
        self.assertEqual(cloud_calls[0][1]["emotion"], {
            "emotions": ["sad"], "intensity": 82,
        })

    def test_stopping_cloud_stream_discards_buffer_without_synthesis(self):
        from kira.tts_bridge import CallableTTSBackend

        calls = []
        cloud = CallableTTSBackend(
            lambda: [{"id": "ren-voice", "name": "Ren"}],
            lambda text, **kwargs: calls.append((text, kwargs)),
        )
        service = VoiceApplicationService(
            speaker=self.speaker,
            listener_factory=lambda: _Listener(),
            on_heard=lambda _text: None,
            on_interrupted=lambda: None,
            on_state=lambda _state: None,
            on_error=lambda message: self.events.append(("error", message)),
            on_note=lambda _message: None,
            on_finished=lambda *_args: None,
            on_waiting=lambda: None,
            tts_backends={"cloud": cloud},
        )
        service.set_character_tts_profile("ren", {"engine": "cloud", "voice_id": "ren-voice"})
        service.stream_reset(character_id="ren")
        service.stream_text("private partial text", character_id="ren")
        service.stop_speaking()
        service.stream_end()
        self.assertEqual(calls, [])
        self.assertEqual(service._stream_cloud_text, "")

    def test_switching_from_cloud_stream_to_local_discards_cloud_buffer(self):
        from kira.tts_bridge import CallableTTSBackend

        calls = []
        cloud = CallableTTSBackend(
            lambda: [{"id": "ren-voice", "name": "Ren"}],
            lambda text, **kwargs: calls.append((text, kwargs)),
        )
        service = VoiceApplicationService(
            speaker=self.speaker,
            listener_factory=lambda: _Listener(),
            on_heard=lambda _text: None,
            on_interrupted=lambda: None,
            on_state=lambda _state: None,
            on_error=lambda _message: None,
            on_note=lambda _message: None,
            on_finished=lambda *_args: None,
            on_waiting=lambda: None,
            tts_backends={"cloud": cloud},
        )
        service.set_character_tts_profile("ren", {"engine": "cloud", "voice_id": "ren-voice"})
        service.stream_reset(character_id="ren")
        service.stream_text("old cloud reply", character_id="ren")
        service.stream_reset(character_id="kira")
        service.stream_text("new local reply", character_id="kira")
        service.stream_end()
        self.assertEqual(calls, [])
        self.assertEqual(self.speaker.streamed[-1], ("new local reply", False))
        self.assertEqual(self.speaker.end_count, 1)
        self.assertEqual(service._stream_cloud_text, "")

    def test_get_speakers_defaults_to_active_character_and_settings_replace_profiles(self):
        from kira.tts_bridge import CallableTTSBackend

        cloud = CallableTTSBackend(
            lambda: [{"id": "ren-voice", "name": "Ren"}],
            lambda *_args, **_kwargs: None,
        )
        self.service.register_tts_backend("cloud", cloud)
        self.service.settings = {
            "active_character_id": "ren",
            "character_tts_profiles": {
                "ren": {"engine": "cloud", "voice_id": "ren-voice"}
            },
        }
        self.assertEqual(self.service.get_speakers()[0]["id"], "ren-voice")

        self.service.settings = {"active_character_id": "ren"}
        self.assertEqual(
            self.service.get_speakers(),
            [{"id": "mana", "name": "Mana (Persian)", "engine": "piper"}],
        )
        self.assertNotIn("ren", self.service.tts_bridge.profiles)

    def test_get_speakers_uses_character_backend_mapping(self):
        from kira.tts_bridge import CallableTTSBackend

        cloud = CallableTTSBackend(
            lambda: [{"id": "mika-voice", "name": "Mika"}],
            lambda *_args, **_kwargs: None,
        )
        self.service.register_tts_backend("cloud", cloud)
        self.service.set_character_tts_profile("mika", {"engine": "cloud", "voice_id": "mika-voice"})
        self.assertEqual(self.service.get_speakers("mika"), [
            {"id": "mika-voice", "name": "Mika", "engine": "cloud"}
        ])

    def test_streaming_settings_and_file_playback_are_delegated(self):
        self.service.speak("local", -5, -3, cache=True)
        self.service.stream_reset()
        self.service.stream_text("partial")
        self.service.stream_text("final", final=True)
        self.service.stream_end()
        self.service.play_file("test.wav")

        self.assertEqual(self.speaker.spoken[-1], ("local", -5, -3, True))
        self.assertEqual(self.speaker.reset_count, 1)
        self.assertEqual(self.speaker.streamed, [("partial", False), ("final", True)])
        self.assertEqual(self.speaker.end_count, 1)
        self.assertEqual(self.speaker.played, ["test.wav"])
        self.assertIs(self.service.settings, self.speaker.settings)

    def test_speech_and_streaming_preserve_explicit_character_scope(self):
        self.service.speak("hello", character_id="ren", emotion=["sad"])
        self.assertEqual(self.speaker.speech_context[-1]["character_id"], "ren")
        self.assertEqual(self.speaker.speech_context[-1]["emotion"], ["sad"])
        self.service.stream_reset(character_id="mika")
        self.service.stream_text("hello", character_id="mika")
        self.assertEqual(self.speaker.stream_reset_character, "mika")
        self.assertEqual(self.speaker.stream_characters, ["mika"])

    def test_is_speaking_exposes_only_the_playback_state(self):
        self.assertFalse(self.service.is_speaking())
        self.speaker._began = True
        self.assertTrue(self.service.is_speaking())

    def test_listener_signals_are_forwarded_to_application_callbacks(self):
        self.service.start_recording()
        listener = self.created[0]

        listener.partial_heard.emit("سلام د")
        listener.heard.emit("سلام دنیا")
        listener.interrupted.emit()
        listener.state.emit("listening")
        listener.error.emit("device error")
        listener.note.emit("fallback")

        self.assertEqual(
            self.events,
            [
                ("partial", "سلام د"),
                ("heard", "سلام دنیا"),
                ("interrupted",),
                ("state", "listening"),
                ("error", "device error"),
                ("note", "fallback"),
            ],
        )

    def test_start_waits_for_stopping_listener_before_creating_replacement(self):
        self.service.start_recording()
        old = self.created[0]

        self.service.stop_recording()
        self.assertIsNone(self.service.listener)
        self.assertIs(self.service.stopping_listener, old)
        self.assertTrue(old.stop_called)

        self.service.start_recording()
        self.assertIsNone(self.service.listener)
        self.assertEqual(len(self.created), 1)
        self.assertEqual(self.waiting, ["waiting"])

        old.finish()
        self.assertIsNone(self.service.stopping_listener)
        self.assertEqual(self.events[-1], ("finished", old, False, True))

    def test_finish_reports_current_listener_and_does_not_request_restart_when_not_pending(self):
        self.service.start_recording()
        listener = self.created[0]

        listener.finish()

        self.assertIsNone(self.service.listener)
        self.assertEqual(self.events[-1], ("finished", listener, True, False))

    def test_speech_state_is_forwarded_to_active_listener(self):
        self.service.start_recording()
        listener = self.created[0]

        self.service.begin_speaking()
        self.service.end_speaking()
        self.service.unmute_if_idle()

        self.assertTrue(listener.speaking_started)
        self.assertTrue(listener.speaking_ended)
        self.assertFalse(listener.muted)

    def test_unmute_does_not_override_active_speaker_playback(self):
        self.service.start_recording()
        listener = self.created[0]
        self.speaker._began = True

        self.service.unmute_if_idle()

        self.assertTrue(listener.muted)

    def test_start_replaces_stale_deleted_listener_without_crashing(self):
        class DeletedListener:
            def is_running(self):
                raise RuntimeError("deleted")

        self.service.stopping_listener = DeletedListener()
        self.service.start_recording()
        self.assertIsNotNone(self.service.listener)
        self.assertIsNone(self.service.stopping_listener)
        self.assertEqual(len(self.created), 1)

    def test_listener_start_failure_does_not_leave_a_false_active_listener(self):
        class BrokenListener(_Listener):
            def start(self):
                raise RuntimeError("device unavailable")

        self.service.listener_factory = BrokenListener
        with self.assertRaisesRegex(RuntimeError, "device unavailable"):
            self.service.start_recording()
        self.assertIsNone(self.service.listener)

    def test_dispose_waits_for_listener_exit_and_is_idempotent(self):
        self.service.start_recording()
        listener = self.created[0]

        self.assertFalse(self.service.dispose())
        self.assertTrue(listener.stop_called)
        self.assertIs(self.service.stopping_listener, listener)

        listener.finish()

        self.assertTrue(self.service.dispose())
        self.assertTrue(self.service.dispose())
        self.assertIsNone(self.service.listener)
        self.assertIsNone(self.service.stopping_listener)
        self.assertEqual(self.speaker.stopped, 2)
        with self.assertRaisesRegex(RuntimeError, "disposed"):
            self.service.start_recording()

    def test_dispose_waits_until_synthesis_threads_are_idle(self):
        self.speaker.idle = False

        self.assertFalse(self.service.dispose())
        self.assertFalse(self.service._disposed)
        self.assertEqual(self.speaker.stopped, 1)

        self.speaker.idle = True
        self.assertTrue(self.service.dispose())
        self.assertTrue(self.service._disposed)

    def test_stop_all_stops_both_microphone_and_speaker(self):
        self.service.start_recording()
        listener = self.created[0]

        self.service.stop_all()

        self.assertTrue(listener.stop_called)
        self.assertEqual(self.speaker.stopped, 1)


if __name__ == "__main__":
    unittest.main()
