"""Native Shenava supervisor protocol, bounds and isolation regression tests."""
import io
import json
import os
import queue
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

import numpy as np

from kira.asr_manager import ASRManager, ShenavaASRAdapter
from kira.native_shenava import NativeASRError, ShenavaNativeWorker


class NativeShenavaTests(unittest.TestCase):
    def test_native_audio_limit_matches_the_rust_vad_segment_limit(self):
        self.assertEqual(ShenavaNativeWorker.MAX_AUDIO_SECONDS, 25)
        self.assertEqual(ShenavaNativeWorker.MAX_SAMPLES, 400_000)

    def test_timeout_is_clamped_to_the_supported_range(self):
        with mock.patch.dict(os.environ, {"KIRA_ASR_TIMEOUT_SECONDS": "1"}):
            self.assertEqual(ShenavaNativeWorker._read_timeout(), 5.0)
        with mock.patch.dict(os.environ, {"KIRA_ASR_TIMEOUT_SECONDS": "500"}):
            self.assertEqual(ShenavaNativeWorker._read_timeout(), 120.0)
        with mock.patch.dict(os.environ, {"KIRA_ASR_TIMEOUT_SECONDS": "invalid"}):
            self.assertEqual(ShenavaNativeWorker._read_timeout(), 30.0)

    def test_configured_host_path_must_exist(self):
        with tempfile.TemporaryDirectory() as temp:
            host = Path(temp) / "kira_voice_asr_host.exe"
            host.write_bytes(b"fixture")
            with mock.patch.dict(os.environ, {"KIRA_VOICE_ASR_HOST": str(host)}):
                self.assertEqual(ShenavaNativeWorker.resolve_host_path(), host)
            with mock.patch.dict(os.environ, {"KIRA_VOICE_ASR_HOST": str(host) + ".missing"}):
                with self.assertRaises(FileNotFoundError):
                    ShenavaNativeWorker.resolve_host_path()

    def test_transcribe_sends_bounded_json_line_and_validates_turn_identity(self):
        worker = ShenavaNativeWorker()
        stdin = io.StringIO()
        process = SimpleNamespace(stdin=stdin, poll=lambda: None)
        worker._lines = queue.Queue(maxsize=2)
        worker._lines.put((True, json.dumps({
            "kind": "result", "ok": True, "job_id": 1,
            "turn_epoch": 1, "text": "سلام",
        })))
        with mock.patch.object(worker, "_start_locked", return_value=process), \
             mock.patch("kira.local_voice._resample_mono_float32",
                        return_value=np.asarray([0.25, -0.25], dtype=np.float32)):
            result = worker.transcribe([0.25, -0.25], 16_000, "fixture-model")

        self.assertEqual(result, "سلام")
        request = json.loads(stdin.getvalue())
        self.assertEqual(request["op"], "transcribe")
        self.assertEqual(request["sample_rate"], 16_000)
        self.assertEqual(request["job_id"], request["turn_epoch"])
        self.assertEqual(request["samples"], [0.25, -0.25])

    def test_oversized_audio_is_rejected_before_starting_the_native_process(self):
        worker = ShenavaNativeWorker()
        with mock.patch("kira.local_voice._resample_mono_float32",
                        return_value=np.zeros(worker.MAX_SAMPLES + 1, dtype=np.float32)), \
             mock.patch.object(worker, "_start_locked") as start:
            with self.assertRaises(NativeASRError) as caught:
                worker.transcribe([0.0], 16_000, "fixture-model")
        self.assertEqual(caught.exception.code, "validation_failed")
        start.assert_not_called()

    def test_worker_timeout_keeps_a_specific_error_code(self):
        worker = ShenavaNativeWorker()
        worker._lines = queue.Queue(maxsize=2)
        with self.assertRaises(NativeASRError) as caught:
            worker._read_line(0.001)
        self.assertEqual(caught.exception.code, "inference_timeout")

    def test_cancelled_native_decode_has_a_distinct_error_code(self):
        worker = ShenavaNativeWorker()
        process = SimpleNamespace(stdin=io.StringIO(), poll=lambda: None, kill=mock.Mock())
        worker._process = process
        with mock.patch.object(worker, "_start_locked", return_value=process), \
             mock.patch.object(worker, "_discard_process"), \
             mock.patch("kira.local_voice._resample_mono_float32",
                        return_value=np.asarray([0.1], dtype=np.float32)):
            def cancel_while_waiting(_timeout):
                worker.cancel_current()
                raise NativeASRError("runtime_incompatible", "child terminated")
            with mock.patch.object(worker, "_read_line", side_effect=cancel_while_waiting):
                with self.assertRaises(NativeASRError) as caught:
                    worker.transcribe([0.1], 16_000, "fixture-model")
        self.assertEqual(caught.exception.code, "cancelled")
        process.kill.assert_called_once_with()

    def test_response_reader_rejects_an_oversized_json_line(self):
        class FakeStream:
            def readline(self, limit):
                return "x" * limit

        worker = ShenavaNativeWorker()
        output = queue.Queue(maxsize=2)
        process = SimpleNamespace(stdout=FakeStream())
        with mock.patch.object(ShenavaNativeWorker, "MAX_PROTOCOL_LINE_BYTES", 8):
            worker._reader_loop(process, output)
        ok, message = output.get_nowait()
        self.assertFalse(ok)
        self.assertIn("bounded", message)


    def test_mismatched_response_turn_destroys_the_worker(self):
        worker = ShenavaNativeWorker()
        stdin = io.StringIO()
        process = SimpleNamespace(stdin=stdin, poll=lambda: None)
        worker._lines = queue.Queue(maxsize=2)
        worker._lines.put((True, json.dumps({
            "kind": "result", "ok": True, "job_id": 1,
            "turn_epoch": 99, "text": "stale",
        })))
        with mock.patch.object(worker, "_start_locked", return_value=process), \
             mock.patch.object(worker, "_discard_process") as discard, \
             mock.patch("kira.local_voice._resample_mono_float32",
                        return_value=np.asarray([0.1], dtype=np.float32)):
            with self.assertRaises(NativeASRError) as caught:
                worker.transcribe([0.1], 16_000, "fixture-model")
        self.assertEqual(caught.exception.code, "runtime_incompatible")
        discard.assert_called_once_with()

    def test_native_errors_keep_the_existing_asr_error_categories(self):
        worker = ShenavaNativeWorker()
        stdin = io.StringIO()
        process = SimpleNamespace(stdin=stdin, poll=lambda: None)
        worker._lines = queue.Queue(maxsize=2)
        worker._lines.put((True, json.dumps({
            "kind": "result", "ok": False, "job_id": 1,
            "turn_epoch": 1, "error_code": "validation_failed",
            "error": "invalid fixture",
        })))
        with mock.patch.object(worker, "_start_locked", return_value=process), \
             mock.patch("kira.local_voice._resample_mono_float32",
                        return_value=np.asarray([0.1], dtype=np.float32)):
            with self.assertRaises(NativeASRError) as caught:
                worker.transcribe([0.1], 16_000, "fixture-model")
        self.assertEqual(caught.exception.code, "validation_failed")

    def test_shenava_truthfully_advertises_final_transcripts_without_partials(self):
        adapter = ShenavaASRAdapter()
        self.assertIn("final_transcripts", adapter.capabilities)
        self.assertNotIn("partial_transcripts", adapter.capabilities)
        manager = ASRManager(adapters=[adapter])
        self.assertFalse(manager.supports_partial)
        self.assertNotIn("partial_transcripts", manager.catalog()[0]["capabilities"])

    def test_native_backend_remains_opt_in_until_owner_build_and_parity_probes_pass(self):
        with mock.patch.dict(os.environ, {"KIRA_ASR_RUST": "0"}):
            self.assertFalse(ShenavaASRAdapter._native_enabled())
        with mock.patch.dict(os.environ, {"KIRA_ASR_RUST": "1"}):
            self.assertTrue(ShenavaASRAdapter._native_enabled())


if __name__ == "__main__":
    unittest.main()
