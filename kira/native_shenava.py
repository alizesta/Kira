"""Supervisor for the process-isolated native Shenava CTC worker.

The native recognizer is never loaded into the PySide or device-runtime process.
A timed-out/cancelled decode is stopped by killing its worker process; the next
request recreates the process from the already-cached model files.
"""
from __future__ import annotations

import json
import os
import queue
import subprocess
import threading
import time
from pathlib import Path
from typing import Any


class NativeASRError(RuntimeError):
    def __init__(self, code: str, message: str):
        super().__init__(message)
        self.code = str(code)


class RustRuntimeShenavaWorker:
    """Typed-event adapter to the Rust-owned ASR scheduler and isolated host."""

    def __init__(self) -> None:
        self._engine = None
        self._state_lock = threading.RLock()
        self._pending_epochs: set[int] = set()
        self._next_epoch = time.monotonic_ns() & ((1 << 63) - 1)

    @staticmethod
    def available() -> bool:
        try:
            import kira_voice_asr_bridge  # noqa: F401
            return True
        except (ImportError, OSError):
            return False

    def initialize(self, model_id: str) -> dict[str, Any]:
        from . import local_voice

        import kira_voice_asr_bridge

        host = ShenavaNativeWorker.resolve_host_path()
        model, tokens = local_voice._resolve_shenava_model_files(model_id)
        try:
            threads = max(1, min(8, int(os.environ.get("KIRA_ASR_THREADS", "4"))))
        except (TypeError, ValueError):
            threads = 4
        try:
            timeout = max(5, min(120, int(float(os.environ.get("KIRA_ASR_TIMEOUT_SECONDS", "30")))))
        except (TypeError, ValueError, OverflowError):
            timeout = 30
        engine = kira_voice_asr_bridge.SherpaAsrEngine(
            str(host), str(model), str(tokens), threads, timeout
        )
        with self._state_lock:
            previous, self._engine = self._engine, engine
            self._pending_epochs.clear()
        if previous is not None:
            previous.close()
        return {
            "ready": True,
            "backend": "rust-runtime",
            "capabilities": ["offline", "persian", "microphone", "final_transcripts"],
            "supports_partial": False,
        }

    def submit_async(self, audio: Any, sample_rate: int, model_id: str) -> int:
        import numpy as np
        from . import local_voice

        samples = local_voice._resample_mono_float32(audio, sample_rate, 16_000)
        samples = np.asarray(samples, dtype=np.float32).reshape(-1)
        if samples.size == 0:
            return 0
        if samples.size > ShenavaNativeWorker.MAX_SAMPLES:
            raise NativeASRError("validation_failed", "Shenava segments are limited to 25 seconds")
        samples = np.clip(np.nan_to_num(samples, nan=0.0, posinf=0.0, neginf=0.0), -1.0, 1.0)

        with self._state_lock:
            engine = self._engine
            if engine is None:
                raise NativeASRError("runtime_missing", "Rust ASR runtime bridge is not initialized")
            epoch = self._next_epoch
            self._next_epoch = 1 if epoch >= (1 << 63) - 1 else epoch + 1
            self._pending_epochs.add(epoch)

        try:
            engine.start_turn(epoch)
            # Transfer the completed utterance once. Rust owns the bounded job
            # queue, process I/O, cancellation and inference deadline.
            engine.submit(epoch, samples.tolist())
            engine.finish_turn(epoch)
            return epoch
        except Exception as exc:
            try:
                engine.cancel_turn(epoch)
            except Exception:
                pass
            with self._state_lock:
                self._pending_epochs.discard(epoch)
            if isinstance(exc, NativeASRError):
                raise
            detail = f"{type(exc).__name__}: {exc}"
            code = "queue_full" if "queue is full" in str(exc).casefold() else "inference_failed"
            raise NativeASRError(code, f"Rust ASR submission failed: {detail}") from exc

    def metrics(self) -> dict[str, Any]:
        with self._state_lock:
            engine = self._engine
        if engine is None:
            return {}
        getter = getattr(engine, "metrics", None)
        if not callable(getter):
            return {}
        try:
            return dict(getter())
        except Exception as exc:
            return {"error": f"{type(exc).__name__}: {exc}"}

    def poll_events(self) -> list[dict[str, Any]]:
        with self._state_lock:
            engine = self._engine
        if engine is None:
            return []
        try:
            events = engine.poll_events()
        except Exception as exc:
            raise NativeASRError("runtime_incompatible", f"Rust ASR event bridge failed: {exc}") from exc
        accepted = []
        with self._state_lock:
            for event in events:
                try:
                    epoch = int(event.get("turn_epoch", -1))
                except (TypeError, ValueError):
                    continue
                if epoch not in self._pending_epochs:
                    continue
                if event.get("type") in {"transcript_final", "error"}:
                    self._pending_epochs.discard(epoch)
                    accepted.append(dict(event))
        return accepted

    def transcribe(self, audio: Any, sample_rate: int, model_id: str) -> str:
        epoch = self.submit_async(audio, sample_rate, model_id)
        if epoch == 0:
            return ""
        deadline = time.monotonic() + ShenavaNativeWorker._read_timeout() + 5.0
        while time.monotonic() < deadline:
            for event in self.poll_events():
                if int(event.get("turn_epoch", -1)) != epoch:
                    continue
                if event.get("type") == "transcript_final":
                    return str(event.get("text") or "").strip()
                if event.get("type") == "error":
                    raise NativeASRError(
                        str(event.get("code") or "inference_failed"),
                        str(event.get("message") or "Native Shenava inference failed"),
                    )
            time.sleep(0.01)
        self.cancel_current(epoch)
        raise NativeASRError("inference_timeout", "Rust ASR runtime did not return a final transcript before its deadline")

    def cancel_current(self, turn_epoch: int | None = None) -> bool:
        with self._state_lock:
            engine = self._engine
            epochs = ([turn_epoch] if turn_epoch is not None else list(self._pending_epochs))
        if engine is None or not epochs:
            return False
        cancelled = False
        for epoch in epochs:
            try:
                engine.cancel_turn(int(epoch))
                cancelled = True
            except Exception:
                continue
            with self._state_lock:
                self._pending_epochs.discard(int(epoch))
        return cancelled

    def shutdown(self) -> None:
        with self._state_lock:
            engine, self._engine = self._engine, None
            epochs = list(self._pending_epochs)
            self._pending_epochs.clear()
        if engine is not None:
            for epoch in epochs:
                try:
                    engine.cancel_turn(epoch)
                except Exception:
                    pass
            engine.close()


class ShenavaNativeWorker:
    MAX_PROTOCOL_LINE_BYTES = 16 * 1024 * 1024
    STARTUP_TIMEOUT_SECONDS = 120.0
    MAX_AUDIO_SECONDS = 25
    MAX_SAMPLES = 16_000 * MAX_AUDIO_SECONDS

    def __init__(self) -> None:
        self._lock = threading.RLock()
        self._process: subprocess.Popen[str] | None = None
        self._lines: queue.Queue[tuple[bool, str]] | None = None
        self._reader: threading.Thread | None = None
        self._next_job_id = 1
        self._cancel_generation = 0
        self._timeout_seconds = self._read_timeout()

    @staticmethod
    def _read_timeout() -> float:
        try:
            return max(5.0, min(120.0, float(os.environ.get("KIRA_ASR_TIMEOUT_SECONDS", "30"))))
        except (TypeError, ValueError):
            return 30.0

    @staticmethod
    def resolve_host_path() -> Path:
        configured = str(os.environ.get("KIRA_VOICE_ASR_HOST", "")).strip()
        if configured:
            host = Path(configured).expanduser()
            if host.is_file():
                return host
            raise FileNotFoundError(f"Native Shenava worker does not exist: {host}")

        root = Path(__file__).resolve().parents[1]
        suffix = ".exe" if os.name == "nt" else ""
        name = f"kira_voice_asr_host{suffix}"
        for candidate in (
            root / "rust" / "target" / "release" / name,
            root / "rust" / "target" / "debug" / name,
        ):
            if candidate.is_file():
                return candidate
        raise FileNotFoundError(
            "Native Shenava worker is not built; run scripts/build_rust_extension.bat "
            "or set KIRA_VOICE_ASR_HOST to its executable path."
        )

    @staticmethod
    def _reader_loop(process: subprocess.Popen[str], output: queue.Queue[tuple[bool, str]]) -> None:
        stream = process.stdout
        if stream is None:
            output.put((False, "Native ASR worker stdout pipe is unavailable"))
            return
        try:
            while True:
                line = stream.readline(ShenavaNativeWorker.MAX_PROTOCOL_LINE_BYTES + 1)
                if not line:
                    output.put((False, "Native ASR worker closed stdout"))
                    return
                if len(line.encode("utf-8")) > ShenavaNativeWorker.MAX_PROTOCOL_LINE_BYTES or not line.endswith("\n"):
                    output.put((False, "Native ASR worker exceeded the bounded JSON-line response size"))
                    return
                output.put((True, line))
        except Exception as exc:
            output.put((False, f"{type(exc).__name__}: {exc}"))

    def _read_line(self, timeout: float) -> dict[str, Any]:
        if self._lines is None:
            raise NativeASRError("runtime_missing", "Native Shenava worker output is unavailable")
        try:
            ok, payload = self._lines.get(timeout=timeout)
        except queue.Empty as exc:
            raise NativeASRError("inference_timeout", f"Native Shenava response exceeded {timeout:.1f}s") from exc
        if not ok:
            raise NativeASRError("runtime_incompatible", payload)
        try:
            value = json.loads(payload)
        except (TypeError, json.JSONDecodeError) as exc:
            raise NativeASRError("runtime_incompatible", f"Native Shenava returned invalid JSON: {exc}") from exc
        if not isinstance(value, dict):
            raise NativeASRError("runtime_incompatible", "Native Shenava returned a non-object response")
        return value

    @staticmethod
    def _stop_process(process: subprocess.Popen[str], *, graceful: bool) -> None:
        if graceful and process.poll() is None and process.stdin is not None:
            try:
                process.stdin.write(json.dumps({"op": "shutdown"}) + "\n")
                process.stdin.flush()
            except (OSError, ValueError, BrokenPipeError):
                pass
            try:
                process.stdin.close()
            except (OSError, ValueError):
                pass
            try:
                process.wait(timeout=2.0)
                return
            except subprocess.TimeoutExpired:
                pass
        if process.poll() is None:
            try:
                process.terminate()
                process.wait(timeout=2.0)
            except (OSError, subprocess.TimeoutExpired):
                try:
                    process.kill()
                    process.wait(timeout=2.0)
                except (OSError, subprocess.TimeoutExpired):
                    pass

    def _discard_process(self, *, graceful: bool = False) -> None:
        process, self._process = self._process, None
        self._lines, self._reader = None, None
        if process is not None:
            self._stop_process(process, graceful=graceful)

    def _start_locked(self, model_id: str) -> subprocess.Popen[str]:
        from . import local_voice

        current = self._process
        if current is not None and current.poll() is None:
            return current
        self._discard_process()
        host = self.resolve_host_path()
        model_file, tokens_file = local_voice._resolve_shenava_model_files(model_id)
        try:
            threads = max(1, min(8, int(os.environ.get("KIRA_ASR_THREADS", "4"))))
        except (TypeError, ValueError):
            threads = 4
        root = Path(__file__).resolve().parents[1]
        flags = getattr(subprocess, "CREATE_NO_WINDOW", 0) if os.name == "nt" else 0
        process = subprocess.Popen(
            [
                str(host), "--model", str(model_file), "--tokens", str(tokens_file),
                "--threads", str(threads),
            ],
            cwd=str(root),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            bufsize=1,
            creationflags=flags,
        )
        if process.stdin is None or process.stdout is None:
            self._stop_process(process, graceful=False)
            raise NativeASRError("runtime_incompatible", "Native Shenava worker did not expose JSON-lines pipes")

        lines: queue.Queue[tuple[bool, str]] = queue.Queue(maxsize=2)
        reader = threading.Thread(
            target=self._reader_loop,
            args=(process, lines),
            name="Kira-Shenava-Native-Reader",
            daemon=True,
        )
        self._process, self._lines, self._reader = process, lines, reader
        reader.start()
        try:
            ready = self._read_line(self.STARTUP_TIMEOUT_SECONDS)
            if ready.get("kind") != "ready" or not ready.get("ok"):
                code = str(ready.get("error_code") or "initialization_failed")
                if code not in {
                    "runtime_missing", "runtime_incompatible", "model_missing",
                    "validation_failed", "initialization_failed", "inference_failed",
                    "inference_timeout", "cancelled", "protocol_error",
                }:
                    code = "initialization_failed"
                raise NativeASRError(
                    code,
                    str(ready.get("error") or "Native Shenava worker initialization failed"),
                )
            if ready.get("supports_partial") is True:
                raise NativeASRError(
                    "runtime_incompatible",
                    "Shenava CTC host must not advertise incremental partial transcripts",
                )
        except Exception:
            self._discard_process()
            raise
        return process

    def initialize(self, model_id: str) -> dict[str, Any]:
        with self._lock:
            cancel_generation = self._cancel_generation
            try:
                self._start_locked(model_id)
            except NativeASRError as exc:
                if self._cancel_generation != cancel_generation:
                    raise NativeASRError("cancelled", "Native Shenava initialization was cancelled") from exc
                raise
            return {"ready": True, "capabilities": ["offline", "persian", "microphone", "final_transcripts"]}

    def transcribe(self, audio: Any, sample_rate: int, model_id: str) -> str:
        import numpy as np
        from . import local_voice

        samples = local_voice._resample_mono_float32(audio, sample_rate, 16_000)
        samples = np.asarray(samples, dtype=np.float32).reshape(-1)
        if samples.size == 0:
            return ""
        if samples.size > self.MAX_SAMPLES:
            raise NativeASRError("validation_failed", "Shenava segments are limited to 25 seconds")
        samples = np.nan_to_num(samples, nan=0.0, posinf=0.0, neginf=0.0)
        samples = np.clip(samples, -1.0, 1.0)
        values = samples.tolist()

        with self._lock:
            cancel_generation = self._cancel_generation
            try:
                process = self._start_locked(model_id)
            except NativeASRError as exc:
                if self._cancel_generation != cancel_generation:
                    raise NativeASRError("cancelled", "Native Shenava startup was cancelled") from exc
                raise
            if process.stdin is None:
                self._discard_process()
                raise NativeASRError("runtime_incompatible", "Native Shenava stdin pipe is unavailable")
            job_id = self._next_job_id
            self._next_job_id = 1 if job_id >= (2**63 - 1) else job_id + 1
            request = {
                "op": "transcribe",
                "job_id": job_id,
                "turn_epoch": job_id,
                "sample_rate": 16_000,
                "samples": values,
            }
            try:
                payload = json.dumps(request, separators=(",", ":"), allow_nan=False)
                if len(payload.encode("utf-8")) + 1 > self.MAX_PROTOCOL_LINE_BYTES:
                    raise NativeASRError("validation_failed", "Native Shenava request exceeds the bounded IPC line size")
                process.stdin.write(payload + "\n")
                process.stdin.flush()
                response = self._read_line(self._timeout_seconds)
            except NativeASRError as exc:
                self._discard_process()
                if self._cancel_generation != cancel_generation:
                    raise NativeASRError("cancelled", "Native Shenava inference was cancelled") from exc
                raise
            except (OSError, ValueError, BrokenPipeError) as exc:
                self._discard_process()
                if self._cancel_generation != cancel_generation:
                    raise NativeASRError("cancelled", "Native Shenava inference was cancelled") from exc
                raise NativeASRError("runtime_incompatible", f"Native Shenava IPC failed: {exc}") from exc

            if (
                response.get("kind") != "result"
                or response.get("job_id") != job_id
                or response.get("turn_epoch") != job_id
            ):
                self._discard_process()
                raise NativeASRError("runtime_incompatible", "Native Shenava returned a mismatched job/turn response")
            if not response.get("ok"):
                code = str(response.get("error_code") or "inference_failed")
                if code not in {
                    "runtime_missing", "runtime_incompatible", "model_missing",
                    "validation_failed", "initialization_failed", "inference_failed",
                    "inference_timeout", "cancelled", "protocol_error",
                }:
                    code = "inference_failed"
                raise NativeASRError(
                    code,
                    str(response.get("error") or "Native Shenava inference failed"),
                )
            text = response.get("text")
            if not isinstance(text, str):
                raise NativeASRError("inference_failed", "Native Shenava returned no transcript")
            return text.strip()

    def cancel_current(self) -> bool:
        # Deliberately does not acquire _lock: transcribe() holds that lock while
        # waiting for native inference. A generation change distinguishes a user
        # cancellation from an unexpected child crash or IPC failure.
        self._cancel_generation += 1
        process = self._process
        if process is None or process.poll() is not None:
            return False
        try:
            process.kill()
            return True
        except OSError:
            return False

    def shutdown(self) -> None:
        with self._lock:
            self._discard_process(graceful=True)

