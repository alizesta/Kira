"""Unit tests for Gemini Live credential selection and device resolution."""
import asyncio
import os
import unittest
from unittest import mock

from kira.gemini_live import (
    GeminiLiveWorker, LiveVideoFrameGate, resolve_google_api_key, _device_index,
    build_live_system_instruction, build_live_connect_config, build_native_live_setup_payload, live_language_code,
    INPUT_CHUNK_FRAMES, OUTPUT_CHUNK_FRAMES, _split_pcm_frames,
)


class _AudioDevices:
    @staticmethod
    def query_devices():
        return [
            {"name": "USB Headset", "max_input_channels": 1, "max_output_channels": 2},
            {"name": "HDMI Display", "max_input_channels": 0, "max_output_channels": 2},
        ]


class _DuplicateAudioDevices:
    @staticmethod
    def query_devices():
        return [
            {"name": "USB Headset", "hostapi": 0, "max_input_channels": 1},
            {"name": "USB Headset", "hostapi": 1, "max_input_channels": 1},
        ]

    @staticmethod
    def query_hostapis():
        return [{"name": "MME"}, {"name": "Windows WASAPI"}]


class _Clock:
    def __init__(self):
        self.value = 10.0

    def __call__(self):
        return self.value


class GeminiLiveTests(unittest.TestCase):
    def test_live_audio_packets_use_40ms_chunks(self):
        self.assertEqual(INPUT_CHUNK_FRAMES / 16000, 0.04)
        self.assertEqual(OUTPUT_CHUNK_FRAMES / 24000, 0.04)

    def test_live_output_payloads_are_split_into_sample_aligned_40ms_frames(self):
        chunks = _split_pcm_frames(b"x" * (OUTPUT_CHUNK_FRAMES * 2 * 2 + 2))
        self.assertEqual([len(chunk) for chunk in chunks], [OUTPUT_CHUNK_FRAMES * 2] * 2 + [2])
        self.assertTrue(all(len(chunk) % 2 == 0 for chunk in chunks))

    def test_live_language_selection_defaults_to_persian(self):
        self.assertEqual(live_language_code({}), "fa")
        self.assertEqual(live_language_code({"stt_language": "fa"}), "fa")

    def test_live_language_selection_respects_english_and_auto_modes(self):
        self.assertEqual(live_language_code({"stt_language": "en"}), "en-US")
        self.assertEqual(live_language_code({"stt_language": "auto"}), "")

    def test_live_system_instruction_uses_kiras_real_character_profile(self):
        prompt = build_live_system_instruction({
            "active_character_id": "kira",
            "stt_language": "fa",
        })
        self.assertIn("You are Kira.", prompt)
        self.assertIn("[KIRA — RELATIONSHIP & EVERYDAY VOICE]", prompt)
        self.assertIn("Kira's bond with the user is unusually close", prompt)
        self.assertIn("Respect toward the user is unconditional", prompt)
        self.assertIn("[OTHER CHARACTERS]", prompt)
        self.assertIn("RESPOND IN PERSIAN (FARSI, language code fa)", prompt)
        self.assertIn("not a separate generic assistant persona", prompt)
        self.assertIn("It has no chat tools", prompt)
        self.assertNotIn("You are a warm, attentive, natural voice companion.", prompt)

    def test_live_system_instruction_tracks_the_selected_character(self):
        prompt = build_live_system_instruction({
            "active_character_id": "mika",
            "stt_language": "fa",
        })
        self.assertIn("You are Mika", prompt)
        self.assertIn("[MIKA — EVERYDAY VOICE]", prompt)
        self.assertNotIn("[KIRA — RELATIONSHIP & EVERYDAY VOICE]", prompt)

    def test_live_system_instruction_includes_explicit_vision_limits(self):
        prompt = build_live_system_instruction(
            {"active_character_id": "kira", "stt_language": "fa"},
            vision_guidance="Only describe frames actually received.",
        )
        self.assertIn("Only describe frames actually received.", prompt)


    def test_live_connect_config_pins_persian_and_uses_short_turn_detection(self):
        from types import SimpleNamespace

        class Record:
            def __init__(self, **values):
                self.__dict__.update(values)

        fake_types = SimpleNamespace(
            VoiceConfig=Record,
            PrebuiltVoiceConfig=Record,
            SpeechConfig=Record,
            AudioTranscriptionConfig=Record,
            RealtimeInputConfig=Record,
            AutomaticActivityDetection=Record,
            LiveConnectConfig=Record,
            ProactivityConfig=Record,
            StartSensitivity=SimpleNamespace(START_SENSITIVITY_HIGH="start_high"),
            EndSensitivity=SimpleNamespace(END_SENSITIVITY_HIGH="end_high"),
            ActivityHandling=SimpleNamespace(START_OF_ACTIVITY_INTERRUPTS="interrupt"),
            TurnCoverage=SimpleNamespace(TURN_INCLUDES_ONLY_ACTIVITY="activity_only"),
        )
        config = build_live_connect_config(
            fake_types,
            {
                "stt_language": "fa",
                "gemini_voice": "Kore",
                "gemini_live_proactive_audio": False,
            },
            model="gemini-3.8-live",
            system_instruction="Kira's real profile",
        )

        self.assertEqual(config.speech_config.language_code, "fa")
        self.assertEqual(config.speech_config.voice_config.prebuilt_voice_config.voice_name, "Kore")
        self.assertEqual(config.input_audio_transcription.language_codes, ["fa"])
        self.assertEqual(config.realtime_input_config.automatic_activity_detection.silence_duration_ms, 480)
        self.assertEqual(config.realtime_input_config.automatic_activity_detection.prefix_padding_ms, 40)
        self.assertEqual(config.realtime_input_config.turn_coverage, "activity_only")
        self.assertEqual(config.system_instruction, "Kira's real profile")
        self.assertFalse(hasattr(config, "proactivity"))

    def test_auto_language_mode_does_not_send_a_forced_language_code(self):
        from types import SimpleNamespace

        class Record:
            def __init__(self, **values):
                self.__dict__.update(values)

        fake_types = SimpleNamespace(
            VoiceConfig=Record,
            PrebuiltVoiceConfig=Record,
            SpeechConfig=Record,
            AudioTranscriptionConfig=Record,
            RealtimeInputConfig=Record,
            AutomaticActivityDetection=Record,
            LiveConnectConfig=Record,
            StartSensitivity=SimpleNamespace(START_SENSITIVITY_HIGH="start_high"),
            EndSensitivity=SimpleNamespace(END_SENSITIVITY_HIGH="end_high"),
            ActivityHandling=SimpleNamespace(START_OF_ACTIVITY_INTERRUPTS="interrupt"),
            TurnCoverage=SimpleNamespace(TURN_INCLUDES_ONLY_ACTIVITY="activity_only"),
        )
        config = build_live_connect_config(
            fake_types, {"stt_language": "auto", "gemini_live_proactive_audio": False},
            model="gemini-3.8-live",
        )
        self.assertNotIn("language_code", config.speech_config.__dict__)
        self.assertNotIn("language_codes", config.input_audio_transcription.__dict__)

    def test_live_proactive_audio_is_enabled_by_default_and_can_be_disabled(self):
        from types import SimpleNamespace

        class Record:
            def __init__(self, **values):
                self.__dict__.update(values)

        fake_types = SimpleNamespace(
            VoiceConfig=Record,
            PrebuiltVoiceConfig=Record,
            SpeechConfig=Record,
            AudioTranscriptionConfig=Record,
            RealtimeInputConfig=Record,
            AutomaticActivityDetection=Record,
            LiveConnectConfig=Record,
            ProactivityConfig=Record,
            StartSensitivity=SimpleNamespace(START_SENSITIVITY_HIGH="start_high"),
            EndSensitivity=SimpleNamespace(END_SENSITIVITY_HIGH="end_high"),
            ActivityHandling=SimpleNamespace(START_OF_ACTIVITY_INTERRUPTS="interrupt"),
            TurnCoverage=SimpleNamespace(TURN_INCLUDES_ONLY_ACTIVITY="activity_only"),
        )
        default_config = build_live_connect_config(
            fake_types, {"stt_language": "fa"}, model="gemini-3.8-live"
        )
        disabled_config = build_live_connect_config(
            fake_types,
            {"stt_language": "fa", "gemini_live_proactive_audio": False},
            model="gemini-3.8-live",
        )
        self.assertTrue(default_config.proactivity.proactive_audio)
        self.assertFalse(hasattr(disabled_config, "proactivity"))

    def test_models_without_proactive_audio_do_not_receive_that_config(self):
        from types import SimpleNamespace

        class Record:
            def __init__(self, **values):
                self.__dict__.update(values)

        fake_types = SimpleNamespace(
            VoiceConfig=Record,
            PrebuiltVoiceConfig=Record,
            SpeechConfig=Record,
            AudioTranscriptionConfig=Record,
            RealtimeInputConfig=Record,
            AutomaticActivityDetection=Record,
            LiveConnectConfig=Record,
            ProactivityConfig=Record,
            StartSensitivity=SimpleNamespace(START_SENSITIVITY_HIGH="start_high"),
            EndSensitivity=SimpleNamespace(END_SENSITIVITY_HIGH="end_high"),
            ActivityHandling=SimpleNamespace(START_OF_ACTIVITY_INTERRUPTS="interrupt"),
            TurnCoverage=SimpleNamespace(TURN_INCLUDES_ONLY_ACTIVITY="activity_only"),
        )
        config = build_live_connect_config(
            fake_types, {"stt_language": "fa"},
            model="gemini-3.1-flash-live-preview",
        )
        self.assertFalse(hasattr(config, "proactivity"))

    def test_live_video_gate_limits_valid_jpeg_to_one_fps(self):
        clock = _Clock()
        gate = LiveVideoFrameGate(clock=clock)
        jpeg = b"\xff\xd8sample-frame\xff\xd9"
        self.assertTrue(gate.accept(jpeg))
        self.assertFalse(gate.accept(jpeg))
        clock.value += 0.999
        self.assertFalse(gate.accept(jpeg))
        clock.value += 0.002
        self.assertTrue(gate.accept(jpeg))

    def test_live_video_gate_rejects_invalid_and_oversized_frames(self):
        gate = LiveVideoFrameGate(max_bytes=12, clock=_Clock())
        self.assertFalse(gate.accept(b""))
        self.assertFalse(gate.accept(b"not-a-jpeg"))
        self.assertFalse(gate.accept(b"\xff\xd8" + b"x" * 20 + b"\xff\xd9"))

    def test_live_video_gate_reset_allows_immediate_next_frame(self):
        gate = LiveVideoFrameGate(clock=_Clock())
        jpeg = b"\xff\xd8sample\xff\xd9"
        self.assertTrue(gate.accept(jpeg))
        self.assertFalse(gate.accept(jpeg))
        gate.reset()
        self.assertTrue(gate.accept(jpeg))

    def test_selected_google_connection_key_is_used(self):
        settings = {
            "providers": {
                "google-ai": {"service": "google", "api_key": "google-secret"},
                "openrouter": {"service": "openrouter", "api_key": "other-secret"},
            }
        }
        self.assertEqual(resolve_google_api_key(settings, "google-ai"), "google-secret")

    def test_selected_missing_connection_does_not_leak_another_provider_key(self):
        settings = {
            "providers": {
                "google-ai": {"service": "google", "api_key": "google-secret"},
                "openrouter": {"service": "openrouter", "api_key": "other-secret"},
            }
        }
        self.assertEqual(resolve_google_api_key(settings, "deleted-google"), "")

    def test_selected_google_connection_with_empty_key_does_not_fall_back(self):
        settings = {
            "gemini_live_provider": "google-primary",
            "providers": {
                "google-primary": {"service": "google", "api_key": ""},
                "google-secondary": {"service": "google", "api_key": "secondary-secret"},
            },
        }
        self.assertEqual(resolve_google_api_key(settings), "")

    def test_auto_selection_only_uses_google_service_or_google_endpoint(self):
        settings = {
            "providers": {
                "openrouter": {"service": "openrouter", "api_key": "wrong"},
                "custom-google": {
                    "base_url": "https://generativelanguage.googleapis.com/v1beta",
                    "api_key": "google-secret",
                },
            }
        }
        self.assertEqual(resolve_google_api_key(settings), "google-secret")

    def test_missing_google_key_returns_empty(self):
        self.assertEqual(resolve_google_api_key({"providers": {}}), "")

    def test_live_output_falls_back_to_system_default_when_selected_device_fails(self):
        from kira.gemini_live import _open_output_stream

        attempted = []

        class FakeStream:
            def __init__(self, device):
                self.device = device
                self.started = False
            def start(self):
                self.started = True
            def close(self):
                pass

        class FakeSoundDevice:
            @staticmethod
            def OutputStream(*, device, **_kwargs):
                attempted.append(device)
                if device == 7:
                    raise OSError("cannot open selected device")
                return FakeStream(device)

        stream = _open_output_stream(FakeSoundDevice, 7, lambda *_args: None)
        self.assertEqual(attempted, [7, None])
        self.assertIsNone(stream.device)
        self.assertTrue(stream.started)

    def test_selected_audio_device_is_resolved_by_direction(self):
        self.assertEqual(
            _device_index(_AudioDevices, "USB Headset", input_device=True), 0
        )
        self.assertEqual(
            _device_index(_AudioDevices, "HDMI Display", input_device=False), 1
        )

    def test_missing_selected_audio_device_uses_system_default(self):
        self.assertIsNone(
            _device_index(_AudioDevices, "Missing Headset", input_device=True)
        )


    def test_gemini_live_uses_the_host_api_selected_in_voice_settings(self):
        from kira.audio_devices import input_device_entries

        entries = input_device_entries(_DuplicateAudioDevices)
        wasapi = next(entry for entry in entries if entry["hostapi"] == "Windows WASAPI")
        self.assertEqual(
            _device_index(_DuplicateAudioDevices, wasapi["value"], input_device=True),
            1,
        )


    def test_native_receive_stream_end_is_reported_for_reconnect(self):
        class ClosedSession:
            async def receive(self):
                if False:
                    yield None

        worker = GeminiLiveWorker(api_key="test-key", model="test-model", settings={})
        with self.assertRaises(ConnectionError):
            asyncio.run(worker._receive(ClosedSession()))

    def test_native_setup_payload_uses_camel_case_sdk_wire_serialization(self):
        class Config:
            def model_dump(self, *, mode, by_alias, exclude_none):
                self.options = (mode, by_alias, exclude_none)
                return {"responseModalities": ["AUDIO"], "speechConfig": {"languageCode": "fa"}}

        config = Config()
        payload = build_native_live_setup_payload(config, "gemini-3.8-live")
        self.assertEqual(config.options, ("json", True, True))
        self.assertEqual(payload["setup"]["model"], "models/gemini-3.8-live")
        self.assertEqual(payload["setup"]["responseModalities"], ["AUDIO"])
        self.assertEqual(payload["setup"]["speechConfig"]["languageCode"], "fa")

    def test_native_transport_mode_is_separately_opt_in(self):
        with mock.patch.dict(os.environ, {"KIRA_GEMINI_LIVE_TRANSPORT_RUST": "1"}):
            worker = GeminiLiveWorker(api_key="test-key", model="test-model", settings={})
        self.assertTrue(worker._use_rust_transport)

        with mock.patch.dict(os.environ, {"KIRA_GEMINI_LIVE_TRANSPORT_RUST": "0"}):
            worker = GeminiLiveWorker(api_key="test-key", model="test-model", settings={})
        self.assertFalse(worker._use_rust_transport)

    def test_native_rust_mode_is_explicitly_opt_in(self):
        with mock.patch.dict(os.environ, {"KIRA_GEMINI_LIVE_RUST": "1"}):
            worker = GeminiLiveWorker(api_key="test-key", model="test-model", settings={})
        self.assertTrue(worker._use_rust_audio)

        with mock.patch.dict(os.environ, {"KIRA_GEMINI_LIVE_RUST": "0"}):
            worker = GeminiLiveWorker(api_key="test-key", model="test-model", settings={})
        self.assertFalse(worker._use_rust_audio)

    def test_native_output_is_buffered_into_exact_40ms_packets(self):
        class RustAudioStub:
            def __init__(self):
                self.packets = []

            def submit_output_packet(self, payload):
                self.packets.append(bytes(payload))

        worker = GeminiLiveWorker(api_key="test-key", model="test-model", settings={})
        runtime = RustAudioStub()
        worker._rust_audio_runtime = runtime
        worker._queue_output_pcm(bytes((1, 0)) * (OUTPUT_CHUNK_FRAMES + 1))

        self.assertEqual(len(runtime.packets), 1)
        self.assertEqual(len(runtime.packets[0]), OUTPUT_CHUNK_FRAMES * 2)
        self.assertEqual(len(worker._rust_output_tail), 2)

        worker._flush_rust_output_tail()
        self.assertEqual(len(runtime.packets), 2)
        self.assertEqual(len(runtime.packets[1]), OUTPUT_CHUNK_FRAMES * 2)
        self.assertEqual(runtime.packets[1][:2], bytes((1, 0)))
        self.assertEqual(runtime.packets[1][2:], bytes(OUTPUT_CHUNK_FRAMES * 2 - 2))

    def test_native_interrupt_flushes_tail_and_advances_device_epoch(self):
        class RustAudioStub:
            def __init__(self):
                self.interrupts = 0

            def interrupt(self):
                self.interrupts += 1
                return self.interrupts + 1

        worker = GeminiLiveWorker(api_key="test-key", model="test-model", settings={})
        runtime = RustAudioStub()
        worker._rust_audio_runtime = runtime
        worker._rust_output_tail.extend(bytes((1, 0)))
        worker._clear_output()

        self.assertEqual(runtime.interrupts, 1)
        self.assertEqual(worker._rust_output_tail, bytearray())


if __name__ == "__main__":
    unittest.main()
