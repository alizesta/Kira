"""Optional ONNX ALBERT preprocessing for Persian ezafe in local TTS.

The detector is isolated from Piper, uses Kira's single configured Hugging Face
cache, retries transient initialization failures with bounded backoff, and
never prevents Piper from speaking the original text.
"""
from __future__ import annotations

import atexit
from collections import deque
import json
import logging
import os
import queue
import re
import subprocess
import threading
import time
from pathlib import Path

_MODEL_ID = "abreza/persian-ezafe-albert"
_MODEL_REVISION = "45e02535444a1bdc00c6bae05443bacc1acb1d6a"
_MODEL_FILE = Path("quantized") / "model_quantized.onnx"
_MAX_TOKENS = 512
_EZAFE = "\u0650"
_TRAILING_PUNCTUATION = frozenset("،؛:,.!?؟…)]}»\\\"'")
_FALSE_VALUES = frozenset({"0", "false", "no", "off", "disabled"})
_RETRY_BASE_SECONDS = 5.0
_RETRY_MAX_SECONDS = 300.0

_log = logging.getLogger(__name__)
_lock = threading.RLock()
_predictor = None
_load_failures = 0
_retry_after = 0.0
_last_error = ""

_rust_worker = None
_rust_worker_lines = None
_rust_worker_reader = None
_rust_load_failures = 0
_rust_retry_after = 0.0
_rust_last_error = ""
_rust_load_ms = None
_rust_inference_ms = None
_ezafe_inference_samples_ms: deque[float] = deque(maxlen=512)


def _record_inference_ms(value: float | None) -> None:
    if value is None:
        return
    try:
        duration = float(value)
    except (TypeError, ValueError, OverflowError):
        return
    if not (duration >= 0.0 and duration < float("inf")):
        return
    with _lock:
        _ezafe_inference_samples_ms.append(duration)


def _inference_metrics_locked() -> dict[str, object]:
    values = sorted(_ezafe_inference_samples_ms)
    if not values:
        return {"samples": 0, "p50_ms": 0.0, "p95_ms": 0.0, "p99_ms": 0.0, "max_ms": 0.0, "samples_ms": []}

    def percentile(numerator: int) -> float:
        rank = (len(values) * numerator + 99) // 100
        return values[max(0, min(len(values) - 1, rank - 1))]

    return {
        "samples": len(values),
        "p50_ms": percentile(50),
        "p95_ms": percentile(95),
        "p99_ms": percentile(99),
        "max_ms": values[-1],
        "samples_ms": list(_ezafe_inference_samples_ms),
    }


def is_enabled() -> bool:
    """Whether neural ezafe insertion is enabled (enabled by default)."""
    return str(os.environ.get("KIRA_TTS_EZAFE", "1")).strip().casefold() not in _FALSE_VALUES


def _cache_directory() -> Path:
    """Return the same Hugging Face hub cache used by the rest of Kira."""
    configured = (
        os.environ.get("HF_HUB_CACHE")
        or os.environ.get("HUGGINGFACE_HUB_CACHE")
        or (str(Path(os.environ["HF_HOME"]) / "hub") if os.environ.get("HF_HOME") else "")
    )
    if configured:
        path = Path(configured).expanduser()
    else:
        # Import the central storage policy only when no cache has been configured.
        from .storage import configure_cache_environment, default_data_dir

        data_dir = default_data_dir(Path(__file__).resolve().parents[1])
        configure_cache_environment(data_dir)
        path = Path(os.environ["HF_HUB_CACHE"])
    path.mkdir(parents=True, exist_ok=True)
    # Keep all supported Hugging Face variables aligned; do not create a second cache.
    value = str(path)
    os.environ["HF_HUB_CACHE"] = value
    os.environ["HUGGINGFACE_HUB_CACHE"] = value
    return path


def _load_predictor():
    """Load the quantized ONNX model and tokenizer with retryable, serialized initialization."""
    global _predictor, _load_failures, _retry_after, _last_error
    with _lock:
        if _predictor is not None:
            return _predictor
        now = time.monotonic()
        if now < _retry_after:
            remaining = max(0.0, _retry_after - now)
            raise RuntimeError(
                f"ALBERT initialization is cooling down after a failure; retry in {remaining:.1f}s: {_last_error}"
            )
        try:
            predictor = _initialize_predictor()
            _predictor = predictor
            _load_failures = 0
            _retry_after = 0.0
            _last_error = ""
            return predictor
        except Exception as exc:
            _load_failures += 1
            delay = min(_RETRY_MAX_SECONDS, _RETRY_BASE_SECONDS * (2 ** min(_load_failures - 1, 6)))
            _retry_after = now + delay
            _last_error = f"{type(exc).__name__}: {exc}"[:500]
            _log.warning("Persian ezafe model initialization failed; retry in %.1fs: %s", delay, _last_error)
            raise


def _load_fast_tokenizer(tokenizer_path: Path):
    """Load tokenizer.json with the `tokenizers` library directly.

    This avoids transformers' AutoTokenizer, which needs PyTorch/TensorFlow-era
    machinery and fails here (vocab_file is None) when only tokenizer.json ships.
    The returned callable mimics the subset of the HF tokenizer API used below.
    """
    import numpy as np
    from tokenizers import Tokenizer

    core = Tokenizer.from_file(str(tokenizer_path))
    core.no_padding()
    core.enable_truncation(max_length=_MAX_TOKENS)

    def encode(text, **_ignored):
        enc = core.encode(text)
        return {
            "input_ids": np.asarray([enc.ids], dtype=np.int64),
            "attention_mask": np.asarray([enc.attention_mask], dtype=np.int64),
            "token_type_ids": np.asarray([enc.type_ids], dtype=np.int64),
            "offset_mapping": np.asarray([enc.offsets], dtype=np.int64),
        }

    return encode


def _initialize_predictor():
    """Build the tokenizer and CPU ONNX session in Kira's shared HF cache."""
    import numpy as np
    import onnxruntime as ort
    from huggingface_hub import snapshot_download

    cache_dir = str(_cache_directory())
    kwargs = {
        "repo_id": _MODEL_ID,
        "revision": _MODEL_REVISION,
        "cache_dir": cache_dir,
        "allow_patterns": ["quantized/*"],
    }
    try:
        snapshot = snapshot_download(local_files_only=True, **kwargs)
    except Exception:
        snapshot = snapshot_download(local_files_only=False, **kwargs)

    model_dir = Path(snapshot) / "quantized"
    model_path = model_dir / _MODEL_FILE.name
    tokenizer_path = model_dir / "tokenizer.json"
    if not model_path.is_file():
        raise FileNotFoundError(f"ALBERT ONNX weights not found: {model_path}")
    if not tokenizer_path.is_file():
        raise FileNotFoundError(f"Fast tokenizer JSON not found: {tokenizer_path}")

    tokenizer = _load_fast_tokenizer(tokenizer_path)

    options = ort.SessionOptions()
    options.intra_op_num_threads = max(1, min(4, os.cpu_count() or 1))
    session = ort.InferenceSession(
        str(model_path), sess_options=options, providers=["CPUExecutionProvider"]
    )
    input_names = {item.name for item in session.get_inputs()}
    if "input_ids" not in input_names or "attention_mask" not in input_names:
        raise RuntimeError(f"Unexpected ALBERT ONNX inputs: {sorted(input_names)}")
    return tokenizer, session, input_names, np


def _word_spans(text: str):
    return list(re.finditer(r"\S+", text, flags=re.UNICODE))


def _insert_marks(text: str, spans, offsets, predictions) -> str:
    """Map first-subtoken labels back to complete whitespace-delimited Persian words."""
    insertions = []
    for word in spans:
        start, end = word.span()
        token_indices = [
            index for index, (token_start, token_end) in enumerate(offsets)
            if token_end > token_start and token_start < end and token_end > start
        ]
        if not token_indices or int(predictions[token_indices[0]]) != 1:
            continue

        mark_at = end
        while mark_at > start and text[mark_at - 1] in _TRAILING_PUNCTUATION:
            mark_at -= 1
        if mark_at <= start:
            continue
        word_text = text[start:mark_at]
        if _EZAFE in word_text:
            continue
        insertions.append(mark_at)

    result = text
    for position in reversed(insertions):
        result = result[:position] + _EZAFE + result[position:]
    return result



def _is_rust_backend_enabled() -> bool:
    """Select the isolated native worker explicitly; Python remains the default."""
    return str(os.environ.get("KIRA_TTS_EZAFE_RUST", "0")).strip().casefold() not in _FALSE_VALUES


def _resolve_model_files() -> tuple[Path, Path]:
    """Resolve the quantized model and matching fast-tokenizer JSON in Kira's shared HF cache."""
    from huggingface_hub import snapshot_download

    cache_dir = str(_cache_directory())
    kwargs = {
        "repo_id": _MODEL_ID,
        "revision": _MODEL_REVISION,
        "cache_dir": cache_dir,
        "allow_patterns": ["quantized/*"],
    }
    try:
        snapshot = snapshot_download(local_files_only=True, **kwargs)
    except Exception:
        snapshot = snapshot_download(local_files_only=False, **kwargs)

    model_dir = Path(snapshot) / "quantized"
    model_path = model_dir / _MODEL_FILE.name
    tokenizer_path = model_dir / "tokenizer.json"
    if not model_path.is_file():
        raise FileNotFoundError(f"ALBERT ONNX weights not found: {model_path}")
    if not tokenizer_path.is_file():
        raise FileNotFoundError(f"Fast tokenizer JSON not found: {tokenizer_path}")
    return model_path, tokenizer_path


def _resolve_rust_host_path() -> Path:
    configured = str(os.environ.get("KIRA_VOICE_EZAFE_HOST", "")).strip()
    if configured:
        host = Path(configured).expanduser()
        if not host.is_file():
            raise FileNotFoundError(f"Configured Persian ezafe Rust host does not exist: {host}")
        return host

    root = Path(__file__).resolve().parents[1]
    suffix = ".exe" if os.name == "nt" else ""
    host_name = f"kira_voice_ezafe_host{suffix}"
    candidates = (
        root / "rust" / "target" / "release" / host_name,
        root / "rust" / "target" / "debug" / host_name,
    )
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    raise FileNotFoundError(
        "Persian ezafe Rust worker is not built; run scripts/build_rust_extension.bat "
        "or set KIRA_VOICE_EZAFE_HOST to its executable path."
    )


_RUST_WORKER_READY_TIMEOUT_SECONDS = 120.0
_RUST_WORKER_INFERENCE_TIMEOUT_SECONDS = 15.0


def _start_rust_worker_reader(process):
    """Drain worker stdout on a daemon thread so native inference has a hard timeout."""
    output = queue.Queue(maxsize=2)

    def pump():
        stream = process.stdout
        if stream is None:
            output.put((False, "Rust ALBERT worker stdout pipe is unavailable"))
            return
        try:
            for line in stream:
                output.put((True, line))
        except Exception as exc:
            output.put((False, f"{type(exc).__name__}: {exc}"))
        else:
            output.put((False, "Rust ALBERT worker closed stdout"))

    reader = threading.Thread(
        target=pump,
        name="Kira-Persian-Ezafe-Worker-Reader",
        daemon=True,
    )
    reader.start()
    return output, reader


def _read_rust_worker_line_locked(timeout: float) -> str:
    """Read one worker line with a deadline; the caller owns _lock."""
    if _rust_worker_lines is None:
        raise RuntimeError("Rust ALBERT worker stdout reader is unavailable")
    try:
        ok, payload = _rust_worker_lines.get(timeout=timeout)
    except queue.Empty as exc:
        raise TimeoutError(f"Rust ALBERT worker response exceeded {timeout:.1f}s") from exc
    if not ok:
        raise RuntimeError(str(payload))
    return str(payload)


def _close_rust_worker() -> None:
    """Close the persistent child cleanly; stdin EOF tells the worker to exit."""
    global _rust_worker, _rust_worker_lines, _rust_worker_reader
    with _lock:
        process, _rust_worker = _rust_worker, None
        _rust_worker_lines, _rust_worker_reader = None, None
        if process is None:
            return
        try:
            if process.stdin is not None:
                process.stdin.close()
        except (OSError, ValueError):
            pass
        try:
            process.wait(timeout=2.0)
        except subprocess.TimeoutExpired:
            process.terminate()
            try:
                process.wait(timeout=2.0)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def _schedule_rust_retry_locked(error: BaseException) -> None:
    """Apply bounded exponential backoff after a worker load, IPC, or inference failure."""
    global _rust_load_failures, _rust_retry_after, _rust_last_error
    _rust_load_failures += 1
    delay = min(_RETRY_MAX_SECONDS, _RETRY_BASE_SECONDS * (2 ** min(_rust_load_failures - 1, 6)))
    _rust_retry_after = time.monotonic() + delay
    _rust_last_error = f"{type(error).__name__}: {error}"[:500]


def _load_rust_worker_locked():
    """Start and handshake with the isolated ORT process while holding the worker lock."""
    global _rust_worker, _rust_worker_lines, _rust_worker_reader
    global _rust_load_failures, _rust_retry_after, _rust_last_error
    global _rust_load_ms, _rust_inference_ms

    now = time.monotonic()
    if now < _rust_retry_after:
        remaining = max(0.0, _rust_retry_after - now)
        raise RuntimeError(
            f"Rust ALBERT worker is cooling down after a failure; retry in {remaining:.1f}s: {_rust_last_error}"
        )

    if _rust_worker is not None and _rust_worker.poll() is None:
        return _rust_worker

    process = None
    try:
        model_path, tokenizer_path = _resolve_model_files()
        host_path = _resolve_rust_host_path()
        root = Path(__file__).resolve().parents[1]
        creationflags = getattr(subprocess, "CREATE_NO_WINDOW", 0) if os.name == "nt" else 0
        process = subprocess.Popen(
            [
                str(host_path),
                "--model",
                str(model_path),
                "--tokenizer",
                str(tokenizer_path),
            ],
            cwd=str(root),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            encoding="utf-8",
            bufsize=1,
            creationflags=creationflags,
        )
        if process.stdin is None or process.stdout is None:
            raise RuntimeError("Rust ALBERT worker did not expose its JSON-lines pipes")
        _rust_worker_lines, _rust_worker_reader = _start_rust_worker_reader(process)

        ready_line = _read_rust_worker_line_locked(_RUST_WORKER_READY_TIMEOUT_SECONDS)
        ready = json.loads(ready_line)
        if not isinstance(ready, dict) or not ready.get("ready"):
            detail = ready.get("error", "worker rejected initialization") if isinstance(ready, dict) else ready
            raise RuntimeError(f"Rust ALBERT worker initialization failed: {detail}")

        _rust_worker = process
        _rust_load_ms = float(ready.get("load_ms") or 0.0)
        _rust_inference_ms = None
        # Keep the consecutive-failure counter until an inference succeeds.
        # Repeated worker crashes must increase the cooldown up to its cap.
        return process
    except Exception as exc:
        _rust_worker_lines, _rust_worker_reader = None, None
        if process is not None:
            try:
                process.terminate()
                process.wait(timeout=2.0)
            except (OSError, subprocess.TimeoutExpired):
                try:
                    process.kill()
                except OSError:
                    pass
        _schedule_rust_retry_locked(exc)
        _log.warning(
            "Rust Persian ezafe worker initialization failed; retry in %.1fs: %s",
            max(0.0, _rust_retry_after - time.monotonic()),
            _rust_last_error,
        )
        raise


def _predict_with_rust_worker(text: str) -> str:
    """Send one text request to the persistent worker and return its native result."""
    global _rust_worker, _rust_worker_lines, _rust_worker_reader
    global _rust_inference_ms, _rust_load_failures, _rust_retry_after
    global _rust_last_error
    with _lock:
        process = _load_rust_worker_locked()
        if process.stdin is None or process.stdout is None:
            error = RuntimeError("Rust ALBERT worker pipes are unavailable")
            _rust_worker = None
            _rust_worker_lines, _rust_worker_reader = None, None
            try:
                process.terminate()
                process.wait(timeout=2.0)
            except (OSError, subprocess.TimeoutExpired):
                try:
                    process.kill()
                except OSError:
                    pass
            _schedule_rust_retry_locked(error)
            raise error

        try:
            process.stdin.write(json.dumps({"text": text}, ensure_ascii=False) + "\n")
            process.stdin.flush()
            response_line = _read_rust_worker_line_locked(_RUST_WORKER_INFERENCE_TIMEOUT_SECONDS)
            response = json.loads(response_line)
        except (OSError, ValueError, json.JSONDecodeError, BrokenPipeError, RuntimeError, TimeoutError) as exc:
            _rust_worker = None
            _rust_worker_lines, _rust_worker_reader = None, None
            try:
                process.terminate()
                process.wait(timeout=2.0)
            except (OSError, subprocess.TimeoutExpired):
                try:
                    process.kill()
                except OSError:
                    pass
            error = RuntimeError(f"Rust ALBERT worker IPC failed: {exc}")
            _schedule_rust_retry_locked(error)
            raise error from exc

        if not isinstance(response, dict) or not response.get("ok"):
            detail = response.get("error", "invalid worker response") if isinstance(response, dict) else response
            error = RuntimeError(f"Rust ALBERT inference failed: {detail}")
            _schedule_rust_retry_locked(error)
            raise error
        result = response.get("text")
        if not isinstance(result, str):
            error = RuntimeError("Rust ALBERT worker returned no text result")
            _schedule_rust_retry_locked(error)
            raise error
        value = response.get("inference_ms")
        _rust_inference_ms = float(value) if value is not None else None
        _record_inference_ms(_rust_inference_ms)
        _rust_load_failures = 0
        _rust_retry_after = 0.0
        _rust_last_error = ""
        return result


atexit.register(_close_rust_worker)

def add_persian_ezafe(text: str) -> str:
    """Insert predicted kasra-ezafe marks; on any inference failure return source text."""
    global _last_error, _rust_last_error
    source = str(text or "")
    if not source.strip() or not is_enabled():
        return source

    if _is_rust_backend_enabled():
        try:
            return _predict_with_rust_worker(source)
        except Exception as exc:
            _rust_last_error = f"{type(exc).__name__}: {exc}"[:500]
            _log.warning("Rust Persian ezafe inference failed; original text will be synthesized: %s", _rust_last_error)
            return source

    try:
        tokenizer, session, input_names, np = _load_predictor()
        inference_started = time.perf_counter()
        encoded = tokenizer(
            source,
            return_tensors="np",
            return_offsets_mapping=True,
            truncation=True,
            max_length=_MAX_TOKENS,
        )
        offsets = encoded.pop("offset_mapping")[0].tolist()
        inputs = {
            name: np.asarray(encoded[name])
            for name in input_names
            if name in encoded
        }
        if not inputs:
            raise RuntimeError("ALBERT tokenizer produced no supported ONNX inputs")
        logits = session.run(None, inputs)[0]
        predictions = np.asarray(logits).argmax(axis=-1)[0]
        spans = _word_spans(source)
        covered_end = max((end for start, end in offsets if end > start), default=0)
        # A tokenization boundary inside a word is not sufficient evidence to edit it.
        covered_spans = [span for span in spans if span.end() <= covered_end]
        _last_error = ""
        result = _insert_marks(source, covered_spans, offsets, predictions)
        _record_inference_ms((time.perf_counter() - inference_started) * 1000.0)
        return result
    except Exception as exc:
        _last_error = f"{type(exc).__name__}: {exc}"[:500]
        _log.warning("Persian ezafe inference failed; original text will be synthesized: %s", _last_error)
        return source


def warmup() -> bool:
    """Load the selected optional detector without making its failure fatal to Piper."""
    if not is_enabled():
        return False
    if _is_rust_backend_enabled():
        try:
            with _lock:
                _load_rust_worker_locked()
            return True
        except Exception:
            return False
    try:
        _load_predictor()
        return True
    except Exception:
        return False


def status() -> dict:
    """Return diagnostics without triggering model loading or network access."""
    with _lock:
        rust_selected = _is_rust_backend_enabled()
        rust_loaded = _rust_worker is not None and _rust_worker.poll() is None
        loaded = rust_loaded if rust_selected else _predictor is not None
        retry_at = _rust_retry_after if rust_selected else _retry_after
        retry_in = max(0.0, retry_at - time.monotonic()) if retry_at else 0.0
        return {
            "enabled": is_enabled(),
            "backend": "rust-worker" if rust_selected else "python-onnx",
            "loaded": loaded,
            "model": _MODEL_ID if loaded else "",
            "error": (_rust_last_error if rust_selected else _last_error)[:240],
            "load_failures": _rust_load_failures if rust_selected else _load_failures,
            "retry_in_seconds": round(retry_in, 1),
            "load_ms": _rust_load_ms if rust_selected else None,
            "inference_ms": _rust_inference_ms if rust_selected else None,
            "inference_metrics": _inference_metrics_locked(),
            "cache_dir": str(_cache_directory()) if loaded else "",
        }
