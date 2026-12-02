"""Tests for stable PortAudio microphone identities across Windows host APIs."""
import unittest

import numpy as np

from kira.audio_devices import input_device_entries, open_input_stream, resolve_input_device


class _SoundDevice:
    @staticmethod
    def query_devices():
        return [
            {"name": "Headset (B20)", "hostapi": 0, "max_input_channels": 1, "max_output_channels": 2},
            {"name": "Speakers", "hostapi": 0, "max_input_channels": 0, "max_output_channels": 2},
            {"name": "Headset (B20)", "hostapi": 1, "max_input_channels": 1, "max_output_channels": 2},
        ]

    @staticmethod
    def query_hostapis():
        return [{"name": "MME"}, {"name": "Windows WASAPI"}]


class _SoundDeviceWithWasapiDefault(_SoundDevice):
    class default:
        device = (2, 0)


class _ReorderedSoundDevice:
    @staticmethod
    def query_devices():
        return [
            {"name": "Speakers", "hostapi": 0, "max_input_channels": 0},
            {"name": "Headset (B20)", "hostapi": 1, "max_input_channels": 1},
            {"name": "Headset (B20)", "hostapi": 0, "max_input_channels": 1},
        ]

    @staticmethod
    def query_hostapis():
        return [{"name": "MME"}, {"name": "Windows WASAPI"}]


class AudioDeviceSelectionTests(unittest.TestCase):
    def test_same_name_input_endpoints_are_not_collapsed(self):
        entries = input_device_entries(_SoundDevice)
        self.assertEqual(len(entries), 2)
        self.assertEqual(
            [entry["label"] for entry in entries],
            ["Headset (B20) — MME", "Headset (B20) — Windows WASAPI"],
        )
        self.assertNotEqual(entries[0]["value"], entries[1]["value"])

    def test_saved_host_api_identity_selects_the_correct_duplicate(self):
        entries = input_device_entries(_SoundDevice)
        wasapi = next(entry for entry in entries if entry["hostapi"] == "Windows WASAPI")
        self.assertEqual(resolve_input_device(_SoundDevice, wasapi["value"]), 2)

    def test_host_api_identity_survives_device_index_reordering(self):
        entries = input_device_entries(_SoundDevice)
        wasapi = next(entry for entry in entries if entry["hostapi"] == "Windows WASAPI")
        self.assertEqual(resolve_input_device(_ReorderedSoundDevice, wasapi["value"]), 1)

    def test_legacy_name_only_setting_remains_supported(self):
        self.assertEqual(resolve_input_device(_SoundDevice, "Headset (B20)"), 0)

    def test_legacy_name_setting_prefers_the_current_system_default_endpoint(self):
        self.assertEqual(
            resolve_input_device(_SoundDeviceWithWasapiDefault, "Headset (B20)"),
            2,
        )

    def test_empty_or_disconnected_selection_uses_system_default(self):
        self.assertIsNone(resolve_input_device(_SoundDevice, ""))
        self.assertIsNone(resolve_input_device(_SoundDevice, "Headset removed"))


    def test_open_input_stream_retries_system_default_when_selected_endpoint_fails(self):
        attempted = []

        class FakeStream:
            def __init__(self, device, callback, blocksize, channels):
                self.device = device
                self.callback = callback
                self.blocksize = blocksize
                self.channels = channels
                self.closed = False
                self.started = False

            def start(self):
                if self.device == 7:
                    raise OSError("selected endpoint is unavailable")
                self.started = True
                self.callback(
                    np.zeros((self.blocksize, self.channels), dtype=np.float32),
                    self.blocksize, None, None,
                )

            def stop(self):
                pass

            def close(self):
                self.closed = True

        streams = []

        class FakeSoundDevice:
            @staticmethod
            def InputStream(*, device, callback, blocksize, channels, **_kwargs):
                attempted.append(device)
                stream = FakeStream(device, callback, blocksize, channels)
                streams.append(stream)
                return stream

        stream, used_device = open_input_stream(
            FakeSoundDevice,
            7,
            lambda *_args: None,
            samplerate=16000,
            channels=1,
            dtype="float32",
            blocksize=512,
        )
        self.assertEqual(attempted, [7, None])
        self.assertTrue(streams[0].closed)
        self.assertIs(stream, streams[1])
        self.assertTrue(stream.started)
        self.assertIsNone(used_device)

    def test_open_input_stream_uses_selected_endpoint_without_unneeded_fallback(self):
        attempted = []

        class FakeStream:
            def __init__(self, callback, blocksize, channels):
                self.callback = callback
                self.blocksize = blocksize
                self.channels = channels

            def start(self):
                self.callback(
                    np.zeros((self.blocksize, self.channels), dtype=np.float32),
                    self.blocksize, None, None,
                )

            def close(self):
                pass

            def stop(self):
                pass

        class FakeSoundDevice:
            @staticmethod
            def InputStream(*, device, callback, blocksize, channels, **_kwargs):
                attempted.append(device)
                return FakeStream(callback, blocksize, channels)

        _stream, used_device = open_input_stream(
            FakeSoundDevice, 4, lambda *_args: None,
            samplerate=16000, blocksize=512,
        )
        self.assertEqual(attempted, [4])
        self.assertEqual(used_device, 4)

    def test_open_input_stream_retries_default_when_selected_endpoint_has_no_callbacks(self):
        attempted = []
        streams = []

        class FakeStream:
            def __init__(self, device, callback, blocksize, channels):
                self.device = device
                self.callback = callback
                self.blocksize = blocksize
                self.channels = channels
                self.closed = False

            def start(self):
                if self.device is None:
                    self.callback(
                        np.zeros((self.blocksize, self.channels), dtype=np.float32),
                        self.blocksize, None, None,
                    )

            def stop(self):
                pass

            def close(self):
                self.closed = True

        class FakeSoundDevice:
            @staticmethod
            def InputStream(*, device, callback, blocksize, channels, **_kwargs):
                attempted.append(device)
                stream = FakeStream(device, callback, blocksize, channels)
                streams.append(stream)
                return stream

        stream, used_device = open_input_stream(
            FakeSoundDevice, 9, lambda *_args: None,
            samplerate=16000, blocksize=512, first_callback_timeout=0.01,
        )
        self.assertEqual(attempted, [9, None])
        self.assertTrue(streams[0].closed)
        self.assertIs(stream, streams[1])
        self.assertIsNone(used_device)

    def test_open_input_stream_reports_both_endpoint_failures(self):
        attempted = []

        class FakeSoundDevice:
            @staticmethod
            def InputStream(*, device, **_kwargs):
                attempted.append(device)
                raise OSError(f"device {device!r} rejected the stream")

        with self.assertRaisesRegex(RuntimeError, "پیش‌فرض ویندوز"):
            open_input_stream(
                FakeSoundDevice, 7, lambda *_args: None,
                samplerate=16000, blocksize=512,
            )
        self.assertEqual(attempted, [7, None])


if __name__ == "__main__":
    unittest.main()
