"""Legacy VoiceBackend adapter contract tests using injected, hardware-free doubles."""
import unittest

from kira.voice_backend.contracts import EndpointId, Levels, RouteState
from kira.voice_backend.legacy import LegacyVoiceBackend
from kira.voice_backend.native_flags import NativeFlagResolver


class FakeSignal:
    def __init__(self):
        self.callbacks = []

    def connect(self, callback):
        self.callbacks.append(callback)

    def emit(self, *args):
        for callback in list(self.callbacks):
            callback(*args)

    def disconnect(self, callback):
        self.callbacks.remove(callback)


class FakeSpeaker:
    def __init__(self):
        self.started = FakeSignal()
        self.finished = FakeSignal()
        self.cancelled = FakeSignal()
        self.level = FakeSignal()
        self.error = FakeSignal()
        self.settings = {}
        self.spoken = []
        self.stopped = 0

    def speak(self, text, **kwargs):
        self.spoken.append((text, kwargs))

    def stop(self):
        self.stopped += 1


class FakeASRManager:
    def __init__(self):
        self.calls = []
        self.events = []

    def catalog(self, settings=None):
        return [{"id": "shenava", "name": "Shenava", "capabilities": ["offline"]}]

    def discover(self, settings):
        return {
            "engine_id": "shenava", "engine_name": "Shenava", "model_id": "int8",
            "ready": True, "initialized": True, "state": "ready",
            "capabilities": ["offline"], "error_code": "", "error_message": "",
        }

    def transcribe_file(self, path, settings):
        self.calls.append((path, settings))
        return "سلام"

    def poll_events(self):
        events, self.events = self.events, []
        return events

    def set_settings(self, settings):
        self.settings = settings


class FakeVoiceService:
    def __init__(self, settings):
        self.speaker = FakeSpeaker()
        self.settings = settings
        self.asr_manager = FakeASRManager()
        self.tts_bridge = type("Bridge", (), {"backends": {}})()
        self.is_active = False

    def speak(self, text, *, character_id=None, emotion=None):
        self.speaker.speak(text, character_id=character_id, emotion=emotion)
        return True

    def stream_reset(self, character_id=None):
        self.stream_character = character_id

    def stream_text(self, text, final=False, *, character_id=None):
        self.stream_value = (text, final, character_id)

    def stream_end(self):
        self.stream_finished = True

    def set_character_tts_profile(self, character_id, profile):
        self.profile_value = (character_id, profile)

    def start_recording(self):
        self.recording = True

    def stop_recording(self):
        self.recording = False

    def stop_speaking(self):
        self.speaker.stop()

    def release_output_for_live_route(self):
        self.speaker.stop()
        self.output_releases = getattr(self, "output_releases", 0) + 1

    def is_speaking(self):
        return self.is_active


class FakeListener:
    def __init__(self):
        self.heard = FakeSignal()
        self.partial_heard = FakeSignal()
        self.interrupted = FakeSignal()
        self.state = FakeSignal()
        self.note = FakeSignal()
        self.error = FakeSignal()
        self.finished = FakeSignal()
        self.running = False
        self.stopped = False

    def start(self):
        self.running = True

    def stop(self):
        self.stopped = True
        self.running = False
        self.finished.emit()

    def isRunning(self):
        return self.running


class LegacyVoiceBackendTests(unittest.TestCase):
    def setUp(self):
        self.profiles = {"mika": {"engine": "kitten"}}
        self.settings = {
            "voice_engine": "local",
            "mic_device": "",
            "output_device": "",
            "character_tts_profiles": self.profiles,
            "voice_native_components": {},
        }
        self.service = FakeVoiceService(self.settings)
        self.input_entries = [{
            "index": 4, "name": "USB Microphone", "hostapi": "WASAPI",
            "label": "USB Microphone — WASAPI", "value": "kira-pa-v1:usb-mic",
            "is_default": True,
        }]
        self.output_entries = [{
            "name": "Speakers (USB)", "label": "Speakers (USB)", "is_default": True,
        }]
        self.listener = FakeListener()
        self.backend = LegacyVoiceBackend(
            self.service,
            self.settings,
            input_devices_provider=lambda: self.input_entries,
            output_devices_provider=lambda: self.output_entries,
            listener_factory=lambda _settings: self.listener,
            route_setter=lambda route, reason: RouteState(route, reason),
            levels_provider=lambda: {"input_rms": 0.25, "output_rms": 0.5},
            native_flags=NativeFlagResolver(
                environ={},
                probes={
                    key: (lambda: (True, ""))
                    for key in ("asr", "tts", "voice_text", "gemini_live_audio", "gemini_live_transport")
                },
            ),
            clock=lambda: 10.0,
        )

    def test_lists_devices_from_injected_providers_without_hardware(self):
        devices = self.backend.list_devices()
        self.assertEqual(len(devices), 2)
        mic = next(item for item in devices if item.direction == "input")
        speaker = next(item for item in devices if item.direction == "output")
        self.assertEqual(mic.endpoint.name, "USB Microphone")
        self.assertEqual(mic.setting_value, "kira-pa-v1:usb-mic")
        self.assertTrue(mic.is_default)
        self.assertEqual(speaker.setting_value, "Speakers (USB)")

    def test_select_devices_preserves_legacy_input_token_and_output_name(self):
        self.backend.select_devices(
            EndpointId(host_api="WASAPI", name="USB Microphone", index=4),
            EndpointId(host_api="Qt", name="Speakers (USB)"),
        )
        self.assertEqual(self.settings["mic_device"], "kira-pa-v1:usb-mic")
        self.assertEqual(self.settings["output_device"], "Speakers (USB)")
        self.assertIs(self.settings["character_tts_profiles"], self.profiles)

    def test_settings_update_preserves_character_profiles_and_syncs_services(self):
        self.backend.update_settings({"voice_rate": 130, "character_tts_profiles": {"bad": {}}})
        self.assertEqual(self.settings["voice_rate"], 130)
        self.assertIs(self.settings["character_tts_profiles"], self.profiles)
        self.assertIs(self.service.settings, self.settings)
        self.assertIs(self.service.asr_manager.settings, self.settings)

    def test_record_route_state_does_not_invoke_runtime_route_setter(self):
        calls = []
        self.backend.route_setter = lambda route, reason: calls.append((route, reason))
        state = self.backend.record_route_state("gemini_live", "connected")
        self.assertEqual(state, RouteState("gemini_live", "connected"))
        self.assertEqual(calls, [])
        self.assertEqual(self.settings["voice_engine"], "gemini_live")
        event = self.backend.drain_events()[-1]
        self.assertEqual(event.type, "RouteChanged")
        self.assertEqual(event.details["route"], "gemini_live")

    def test_route_speech_interrupt_and_events_use_typed_contract(self):
        state = self.backend.set_route("gemini_live", "user selected")
        self.assertEqual(state, RouteState("gemini_live", "user selected"))
        self.backend.speak_test("سلام", character_id="mika")
        self.assertEqual(self.service.speaker.spoken[0][0], "سلام")
        self.assertTrue(self.backend.interrupt())
        events = self.backend.drain_events()
        kinds = [event.type for event in events]
        self.assertIn("RouteChanged", kinds)
        self.assertIn("PlaybackInterrupted", kinds)

    def test_live_route_failure_uses_only_explicit_local_fallback(self):
        calls = []

        def route_setter(route, reason):
            calls.append((route, reason))
            if route == "gemini_live":
                raise RuntimeError("live connection unavailable")
            return RouteState(route, reason)

        self.backend.route_setter = route_setter
        self.settings["voice_local_fallback"] = True
        state = self.backend.set_route("gemini_live")
        self.assertEqual(state.route, "local")
        self.assertIn("gemini_live_unavailable", state.reason)
        self.assertEqual([route for route, _ in calls], ["gemini_live", "local"])
        events = self.backend.drain_events()
        self.assertIn("RouteFallback", [event.type for event in events])

        calls.clear()
        self.settings["voice_local_fallback"] = False
        with self.assertRaisesRegex(RuntimeError, "fallback is disabled"):
            self.backend.set_route("gemini_live")
        self.assertEqual([route for route, _ in calls], ["gemini_live"])

    def test_versioned_settings_snapshot_preserves_character_profiles(self):
        snapshot = self.backend.settings_snapshot()
        self.assertEqual(snapshot["schema_version"], 1)
        self.assertNotIn("character_tts_profiles", snapshot["values"])
        self.assertNotIn("active_character_id", snapshot["values"])
        self.backend.apply_settings_snapshot({
            "schema_version": 1,
            "values": {"voice_rate": 137, "mic_sensitivity": 85},
        })
        self.assertEqual(self.settings["voice_rate"], 137)
        self.assertEqual(self.settings["mic_sensitivity"], 85)
        self.assertIs(self.settings["character_tts_profiles"], self.profiles)
        with self.assertRaisesRegex(ValueError, "version"):
            self.backend.apply_settings_snapshot({"schema_version": 99, "values": {}})

    def test_typed_facade_exposes_speech_streaming_and_character_profile_commands(self):
        self.backend.speak("سلام", character_id="mika", emotion={"happy": 0.8})
        self.assertEqual(self.service.speaker.spoken[-1][0], "سلام")
        self.backend.stream_reset("ren")
        self.backend.stream_text("درود", final=True, character_id="ren")
        self.backend.stream_end()
        self.backend.set_character_profile("mika", {"engine": "kitten"})
        self.assertEqual(self.service.stream_character, "ren")
        self.assertEqual(self.service.stream_value, ("درود", True, "ren"))
        self.assertTrue(self.service.stream_finished)
        self.assertEqual(self.service.profile_value, ("mika", {"engine": "kitten"}))

    def test_typed_facade_capture_commands_do_not_interrupt_playback(self):
        self.assertTrue(self.backend.start_capture())
        self.assertTrue(self.service.recording)
        self.assertTrue(self.backend.stop_capture())
        self.assertFalse(self.service.recording)
        self.assertEqual(self.service.speaker.stopped, 0)
        kinds = [event.type for event in self.backend.drain_events()]
        self.assertIn("CommandStarted", kinds)
        self.assertIn("CommandCompleted", kinds)

    def test_typed_facade_stop_stops_capture_and_interrupts_playback(self):
        self.assertTrue(self.backend.start())
        self.assertTrue(self.service.recording)
        self.assertTrue(self.backend.stop())
        self.assertFalse(self.service.recording)
        self.assertGreaterEqual(self.service.speaker.stopped, 1)

    def test_controller_command_failure_emits_typed_error_and_reraises(self):
        def fail():
            raise RuntimeError("live startup failed")

        with self.assertRaisesRegex(RuntimeError, "live startup failed"):
            self.backend.run_controller_command(
                "gemini_live_start", fail, route="gemini_live"
            )
        error = next(
            event for event in self.backend.drain_events() if event.type == "Error"
        )
        self.assertEqual(error.details["operation"], "gemini_live_start")
        self.assertEqual(error.details["code"], "controller_command_failed")

    def test_live_handoff_releases_local_output_through_backend(self):
        self.assertTrue(self.backend.release_output_for_live_route())
        self.assertEqual(self.service.output_releases, 1)
        events = self.backend.drain_events()
        self.assertIn("CommandStarted", [event.type for event in events])
        self.assertIn("CommandCompleted", [event.type for event in events])

    def test_asr_file_transcription_and_levels(self):
        self.assertEqual(self.backend.transcribe_file("sample.wav"), "سلام")
        self.assertEqual(self.service.asr_manager.calls[0][0], "sample.wav")
        self.assertEqual(self.backend.poll_levels(), Levels(input_rms=0.25, output_rms=0.5))

    def test_mic_test_lifecycle_is_injected(self):
        self.assertTrue(self.backend.start_mic_test())
        self.listener.heard.emit("متن")
        self.assertEqual(self.backend.drain_events()[0].type, "TranscriptFinal")
        self.assertTrue(self.backend.stop_mic_test())
        self.assertTrue(self.listener.stopped)

    def test_engine_catalog_reports_selected_asr_runtime(self):
        engines = self.backend.engine_catalog()
        shenava = next(item for item in engines if item.engine_id == "shenava")
        self.assertTrue(shenava.ready)
        self.assertEqual(shenava.state, "ready")

    def test_device_selection_events_match_runtime_payload(self):
        self.backend.select_devices(input_device="kira-pa-v1:usb-mic")
        events = self.backend.drain_events()
        selected = next(event for event in events if event.type == "DeviceSelected")
        self.assertEqual(selected.details, {"input": True, "device_id": "kira-pa-v1:usb-mic"})

    def test_dispose_stops_mic_test_and_disconnects_signal_handlers(self):
        self.assertTrue(self.backend.start_mic_test())
        self.assertTrue(self.backend.dispose())
        self.assertTrue(self.listener.stopped)
        self.backend.drain_events()
        self.service.speaker.started.emit()
        self.assertEqual(self.backend.drain_events(), [])
        self.assertFalse(self.backend.start_mic_test())

    def test_speaker_signals_become_runtime_shaped_events(self):
        self.service.speaker.started.emit()
        self.service.speaker.level.emit(0.75)
        events = self.backend.drain_events()
        self.assertEqual([event.type for event in events], ["PlaybackStarted", "MetricsSnapshot"])
        self.assertEqual(events[0].timestamp, 10.0)
        self.assertIn("turn_epoch", events[0].details)


if __name__ == "__main__":
    unittest.main()
