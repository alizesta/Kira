"""Offline speech engines used by Kira. No network recognition or synthesis fallback lives here.

TTS only (ASR is owned by Rust): Piper ONNX or the bundled Persian Piper runtime.
"""
from __future__ import annotations

import gc
import io
import os
import subprocess
import re
import unicodedata
import threading
import time
import wave
from pathlib import Path

# Keep model/runtime caches beside Kira's persistent data, not on C: or
# inside the replaceable application folder.
from .storage import configure_cache_environment, default_data_dir
from .dependency_health import only_intentionally_omitted_dependencies
from .voice_prosody import apply_audio_effects, expand_persian_numbers, resolve_prosody

_DATA_ROOT = default_data_dir(Path(__file__).resolve().parents[1])
configure_cache_environment(_DATA_ROOT)

_tts_lock = threading.RLock()
_piper_setup_lock = threading.Lock()
_tts = None  # Keep only the currently selected voice in memory.
_tts_model_path = ""
_tts_model_label = ""
_tts_model_signature = None
_tts_error = None




_PERSIAN_TTS_TRANSLATION = str.maketrans({
    "ي": "ی",
    "ى": "ی",
    "ك": "ک",
    "ـ": None,
    "\u200b": None,
    "\u200d": None,
    "\u200e": None,
    "\u200f": None,
    "\u202a": None,
    "\u202b": None,
    "\u202c": None,
    "\u202d": None,
    "\u202e": None,
    "\u2066": None,
    "\u2067": None,
    "\u2068": None,
    "\u2069": None,
})

_PERSIAN_TTS_TERMS = {
    "chatgpt": "چت‌جی‌پی‌تی",
    "kira": "کیرا",
    "gemini": "جِمِنای",
    "ollama": "اُلاما",
    "elevenlabs": "اِلِوِن‌لَبز",
    "openai": "اوپن‌ای‌آی",
    "deepseek": "دیپ‌سیک",
    "vulkan": "وولکان",
    "openrouter": "اوپن‌روتر",
    "cloudflare": "کلادفلر",
    "mistral": "میسترال",
    "grok": "گراک",
    "claude": "کلود",
    "codex": "کُدِکس",
    "opencode": "اوپن‌کُد",
    "ffmpeg": "اِف‌اِف‌اِم‌پِگ",
    "onnx": "اُن‌اِن‌اِکس",
    "wav": "وَو",
    "mp3": "اِم‌پی‌تری",
    "fps": "اِف‌پی‌اِس",
    "piper": "پایپر",
    "python": "پایتون",
    "windows": "ویندوز",
    "linux": "لینوکس",
    "wi-fi": "وای‌فای",
    "gpu": "جی‌پی‌یو",
    "cpu": "سی‌پی‌یو",
    "ram": "رَم",
    "vram": "وی‌رَم",
    "api": "اِی‌پی‌آی",
    "asr": "اِی‌اِس‌آر",
    "stt": "اِس‌تی‌تی",
    "tts": "تی‌تی‌اِس",
    "llm": "اِل‌اِل‌اِم",
    "json": "جِی‌سان",
    "gui": "جی‌یو‌آی",
    "ui": "یو‌آی",
    "usb": "یو‌اِس‌بی",
    "ssd": "اِس‌اِس‌دی",
    "amd": "اِی‌اِم‌دی",
}

_PERSIAN_TTS_TERM_PATTERN = re.compile(
    r"(?<![A-Za-z0-9])(" + "|".join(
        re.escape(term) for term in sorted(_PERSIAN_TTS_TERMS, key=len, reverse=True)
    ) + r")(?![A-Za-z0-9])",
    re.IGNORECASE,
)


def normalize_persian_tts_text(text: str) -> str:
    """Normalize Persian text and pronounce common technical names before local synthesis."""
    value = unicodedata.normalize("NFC", str(text or "")).translate(_PERSIAN_TTS_TRANSLATION)
    value = value.replace("\r\n", "\n").replace("\r", "\n")
    value = re.sub(r"[ \t\u00a0\u2009]+", " ", value)
    value = re.sub(r"\s*\u200c\s*", "\u200c", value)
    value = re.sub(r"(?<!\S)(ن?می)\s+([آ-ی])", r"\1‌\2", value)
    value = re.sub(
        r"(?<=[آ-ی])\s+(ها|های|هایی|تر|ترین)(?=$|[\s،؛؟.!,:;])",
        r"‌\1",
        value,
    )
    if re.search(r"[\u0600-\u06ff]", value):
        value = _PERSIAN_TTS_TERM_PATTERN.sub(
            lambda match: _PERSIAN_TTS_TERMS[match.group(0).casefold()],
            value,
        )
        value = re.sub(r"(?<!\d),(?!\d)", "،", value)
        value = value.replace(";", "؛").replace("?", "؟")
    value = re.sub(r"\s+([،؛؟!,:;])", r"\1", value)
    value = re.sub(r"([،؛؟!])(?=\S)", r"\1 ", value)
    return re.sub(r" {2,}", " ", value).strip()


def tts_model_files_ready(model_path="") -> bool:
    """Return whether a selected Piper model has its ONNX weights and native .onnx.json sidecar."""
    if not model_path:
        return True
    path = Path(str(model_path)).expanduser()
    return bool(
        path.is_file()
        and path.suffix.lower() == ".onnx"
        and Path(str(path) + ".json").is_file()
    )


def tts_ready(model_path="") -> bool:
    """Check the local Piper runtime and, for custom voices, the selected ONNX file."""
    if model_path and not tts_model_files_ready(model_path):
        return False
    try:
        import piper  # noqa: F401
        return True
    except ImportError:
        return False


def ensure_piper_runtime(cancel_event=None) -> bool:
    """Install Piper into Kira's active environment on demand, exactly once.

    The installer uses the project's pinned dependency constraints and verifies
    the resulting environment with pip check. This function is safe to call from
    the background warm-up and from the first synthesis request concurrently.
    """
    global _tts_error
    if tts_ready():
        return True
    with _piper_setup_lock:
        if tts_ready():
            return True
        if cancel_event is not None and cancel_event.is_set():
            raise RuntimeError("نصب Piper به‌دلیل لغو عملیات متوقف شد.")
        try:
            _install_voice_package("piper-tts>=1.3.0,<2", cancel_event)
            if not tts_ready():
                raise RuntimeError("Piper پس از نصب در محیط فعال Python قابل بارگذاری نیست.")
            _tts_error = None
            return True
        except Exception as exc:
            _tts_error = exc
            raise RuntimeError(f"نصب خودکار موتور Piper ناموفق بود: {type(exc).__name__}: {exc}") from exc



















def _resolve_tts_model_path(model_path="") -> tuple[Path, str]:
    """Resolve either the selected Piper ONNX file or Kira's bundled Mana model.

    Keep the Hugging Face snapshot path (do not resolve its Windows symlink); Piper
    can fail to open a resolved blob target on Windows.
    """
    selected = str(model_path or "").strip()
    if selected:
        path = Path(selected).expanduser().absolute()
        if not path.is_file() or path.suffix.lower() != ".onnx":
            raise RuntimeError(f"Custom Piper model does not exist: {path}")
        if not Path(str(path) + ".json").is_file():
            raise RuntimeError(f"Custom Piper model configuration is missing: {path}.json")
        return path, str(path)

    repo_id = "MahtaFetrat/Mana-Persian-Piper"
    filename = "fa_IR-mana-medium.onnx"
    cache_dir = os.environ.get("HF_HUB_CACHE") or str(Path(_DATA_ROOT) / "huggingface" / "hub")
    Path(cache_dir).mkdir(parents=True, exist_ok=True)
    try:
        from huggingface_hub import snapshot_download
    except ImportError as exc:
        raise RuntimeError("برای صدای پیش‌فرض Mana به huggingface_hub نیاز است.") from exc

    # Reuse the model already prepared by Kira when offline; download only when
    # the snapshot is genuinely absent or incomplete.
    try:
        snapshot = snapshot_download(repo_id=repo_id, cache_dir=cache_dir, local_files_only=True)
    except Exception:
        snapshot = snapshot_download(repo_id=repo_id, cache_dir=cache_dir, local_files_only=False)
    path = Path(snapshot) / filename
    if not path.is_file():
        raise RuntimeError(f"مدل پیش‌فرض Mana در snapshot پیدا نشد: {path}")
    if not Path(str(path) + ".json").is_file():
        raise RuntimeError(f"فایل پیکربندی مدل Mana پیدا نشد: {path}.json")
    return path, "bundled"


def _file_signature(path: Path):
    try:
        stat = path.stat()
        return (stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns)
    except OSError:
        # Tests and some virtual filesystems may not expose stat metadata.
        return (None, None, None)


def _model_file_signature(path: Path):
    """Invalidate the active voice when the ONNX weights or Piper sidecar change."""
    sidecar = Path(str(path) + ".json")
    return (str(path), _file_signature(path), _file_signature(sidecar))


def tts_cache_identity(model_path=""):
    """Return a stable cache identity that changes with model weights or voice metadata."""
    if not model_path and _tts is not None and _tts_model_path:
        path = Path(_tts_model_path)
    else:
        path, _label = _resolve_tts_model_path(model_path)
    return _model_file_signature(path)


def _is_memory_pressure(exc: BaseException) -> bool:
    message = str(exc).casefold()
    return isinstance(exc, MemoryError) or any(
        token in message
        for token in ("out of memory", "memory allocation", "not enough memory", "failed to allocate",
                      "cannot allocate memory", "bad_alloc", "not enough system resources")
    )


def _load_tts_voice(model_path=""):
    """Load one active Piper voice, retrying memory-starved switches without retaining two models."""
    global _tts, _tts_model_path, _tts_model_label, _tts_model_signature, _tts_error
    path, label = _resolve_tts_model_path(model_path)
    key = str(path)
    signature = _model_file_signature(path)
    if _tts is not None and _tts_model_path == key and _tts_model_signature == signature:
        return _tts

    from piper import PiperVoice
    previous = (_tts, _tts_model_path, _tts_model_label, _tts_model_signature)
    previous_path, previous_label, previous_signature = previous[1], previous[2], previous[3]
    try:
        voice = PiperVoice.load(str(path))
    except Exception as first_error:
        if previous[0] is None or not _is_memory_pressure(first_error):
            raise

        # Keep the previous voice on ordinary load failures. Only a memory-pressure
        # failure justifies releasing it and retrying the requested model.
        _tts = None
        _tts_model_path = ""
        _tts_model_label = ""
        _tts_model_signature = None
        del previous
        gc.collect()
        try:
            voice = PiperVoice.load(str(path))
        except Exception as retry_error:
            # Best-effort restoration preserves the old voice whenever its source
            # file is still available. The original failure is retained as context.
            try:
                if not previous_path:
                    raise RuntimeError("Previous voice path is unavailable")
                restored = PiperVoice.load(str(previous_path))
            except Exception as restore_error:
                _tts_error = RuntimeError(
                    f"Voice switch ran out of memory and previous voice could not be restored: {restore_error}"
                )
                raise RuntimeError(
                    f"Voice switch failed after memory recovery attempt: {retry_error}"
                ) from first_error
            _tts = restored
            _tts_model_path = previous_path
            _tts_model_label = previous_label
            _tts_model_signature = previous_signature
            raise RuntimeError(
                f"Voice switch failed after releasing previous model; previous voice restored: {retry_error}"
            ) from first_error

    _tts = voice
    _tts_model_path = key
    _tts_model_label = label
    _tts_model_signature = signature
    _tts_error = None
    return voice


def preload_tts(model_path="") -> bool:
    """Load the selected local Piper ONNX voice before the first spoken response."""
    global _tts_error
    try:
        with _tts_lock:
            _load_tts_voice(model_path)
            _tts_error = None
        return True
    except Exception as exc:
        _tts_error = exc
        raise RuntimeError(f"Piper preload failed: {type(exc).__name__}: {exc}") from exc


def warmup_tts(model_path="") -> bool:
    """Warm Piper and the optional Persian ezafe detector without making either failure fatal."""
    global _tts_error
    try:
        ready = bool(preload_tts(model_path))
    except Exception as exc:
        _tts_error = exc
        return False

    # ALBERT is optional and runs independently of Piper. A missing model or
    # unavailable network must never disable the working TTS engine.
    try:
        from . import persian_ezafe
        persian_ezafe.warmup()
    except Exception:
        import logging
        logging.getLogger(__name__).exception("Optional Persian ezafe warmup failed")
    return ready


def ensure_tts_ready(model_path="", cancel_event=None) -> bool:
    """Install Piper if needed, load the selected/default Persian voice and warm it up."""
    global _tts_error
    ensure_piper_runtime(cancel_event=cancel_event)
    selected = str(model_path or "").strip()
    if selected:
        path = Path(selected).expanduser()
        if not path.is_file() or path.suffix.lower() != ".onnx":
            raise RuntimeError(f"مدل Piper انتخاب‌شده وجود ندارد یا ONNX نیست: {path}")
        if not Path(str(path) + ".json").is_file():
            raise RuntimeError(f"فایل تنظیمات مدل Piper پیدا نشد: {path}.json")
    if not warmup_tts(selected):
        detail = str(_tts_error) if _tts_error else "علت مشخصی گزارش نشد."
        raise RuntimeError(f"آماده‌سازی صدای محلی Piper ناموفق بود: {detail}")
    return True

def synthesize_persian(text: str, model_path="", rate=0, prosody=None, postprocess=True) -> bytes:
    """Synthesize Persian speech with Piper's native timing controls.

    Piper's length_scale changes phoneme duration directly. Altering only the WAV
    sample-rate header changes both speed and pitch, so the active voice now uses
    the same native synthesis path for Mana and user-selected ONNX models.
    """
    global _tts_error
    clean = expand_persian_numbers(normalize_persian_tts_text(text))
    if not clean:
        return b""

    # Insert context-predicted Persian ezafe marks before Piper phonemization.
    # The detector has its own lazy ONNX cache and safely returns the source
    # text unchanged whenever it is disabled or unavailable.
    if re.search(r"[\u0600-\u06ff]", clean):
        try:
            from .persian_ezafe import add_persian_ezafe
            clean = add_persian_ezafe(clean)
        except Exception:
            import logging
            logging.getLogger(__name__).exception(
                "Optional Persian ezafe preprocessing failed; using normalized source text"
            )

    selected = str(model_path or "").strip()
    speed = max(0.5, min(1.5, 1.0 + float(rate or 0) / 100.0))
    profile = resolve_prosody() if prosody is None else dict(prosody)
    length_scale = max(0.5, min(1.5, float(profile.get("length_scale", 1.0)) / speed))
    noise_scale = max(0.5, min(0.9, float(profile.get("noise_scale", 0.667))))
    noise_w = max(0.6, min(0.95, float(profile.get("noise_w", 0.8))))

    try:
        with _tts_lock:
            voice = _load_tts_voice(selected)
            from piper import SynthesisConfig

            output = io.BytesIO()
            config = SynthesisConfig(
                length_scale=length_scale,
                noise_scale=noise_scale,
                noise_w_scale=noise_w,
            )
            with wave.open(output, "wb") as wav_file:
                voice.synthesize_wav(clean, wav_file, syn_config=config)
            payload = output.getvalue()
            _tts_error = None
    except Exception as exc:
        _tts_error = exc
        model_label = selected or "Mana Persian Piper"
        raise RuntimeError(
            f"Piper synthesis failed for {model_label}: {type(exc).__name__}: {exc}"
        ) from exc

    if not isinstance(payload, (bytes, bytearray)) or not payload.startswith(b"RIFF"):
        raise RuntimeError("Persian Piper returned invalid WAV data")
    if not postprocess:
        return bytes(payload)
    try:
        return apply_audio_effects(bytes(payload), profile)
    except Exception:
        import logging
        logging.getLogger(__name__).exception("Optional emotional audio post-processing failed; using native Piper audio")
        return bytes(payload)


def _terminate_process_tree(process) -> None:
    """Stop an installer and its descendants without opening a Windows console."""
    if process.poll() is None and os.name == "nt":
        try:
            subprocess.run(
                ["taskkill", "/PID", str(process.pid), "/T", "/F"],
                capture_output=True, text=True, timeout=5, check=False,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        except (OSError, subprocess.SubprocessError):
            pass
    if process.poll() is None:
        try:
            process.terminate()
            process.wait(timeout=2)
        except (OSError, subprocess.SubprocessError):
            try:
                process.kill()
                process.wait(timeout=3)
            except (OSError, subprocess.SubprocessError):
                pass


def _run_install_command(command, *, timeout: float, cancel_event=None):
    """Run pip invisibly on Windows and terminate it promptly when UI shutdown requests cancellation."""
    import subprocess

    if cancel_event is not None and cancel_event.is_set():
        raise RuntimeError("عملیات نصب موتور صوتی لغو شد.")
    options = {}
    if os.name == "nt":
        options["creationflags"] = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    process = subprocess.Popen(
        command, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        text=True, encoding="utf-8", errors="replace", **options,
    )
    deadline = time.monotonic() + float(timeout)
    while True:
        if cancel_event is not None and cancel_event.is_set():
            _terminate_process_tree(process)
            raise RuntimeError("عملیات نصب موتور صوتی به‌دلیل خروج برنامه لغو شد.")
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            _terminate_process_tree(process)
            raise subprocess.TimeoutExpired(command, timeout)
        try:
            stdout, stderr = process.communicate(timeout=min(0.25, remaining))
            return subprocess.CompletedProcess(command, process.returncode, stdout, stderr)
        except subprocess.TimeoutExpired:
            continue


def _dependency_constraint_args(*filenames: str) -> list[str]:
    """Build pip constraint arguments from the shared, shipped dependency contracts."""
    root = Path(__file__).resolve().parents[1]
    selected = filenames or ("constraints.txt", "constraints-voice.txt")
    args = []
    for filename in selected:
        path = root / filename
        if not path.is_file():
            raise RuntimeError(f"فایل محدودیت وابستگی پیدا نشد: {path}")
        args.extend(["--constraint", str(path)])
    return args


def _run_dependency_install(
    requirements,
    *,
    extra_args=(),
    constraints_files=("constraints.txt", "constraints-voice.txt"),
    timeout=3600,
    cancel_event=None,
    check=True,
):
    """Resolve a complete optional voice graph before installing it, then verify pip's environment."""
    import sys
    import tempfile

    constraints = _dependency_constraint_args(*constraints_files)
    base = [
        sys.executable, "-m", "pip", "install",
        "--retries", "5", "--timeout", "60",
        *constraints,
    ]
    requested = [str(item) for item in requirements]
    options = [str(item) for item in extra_args]

    with tempfile.TemporaryDirectory(prefix="kira-voice-resolution-") as temp_dir:
        report = str(Path(temp_dir) / "resolution.json")
        preflight = _run_install_command(
            [*base, "--dry-run", "--report", report, *options, *requested],
            timeout=timeout,
            cancel_event=cancel_event,
        )
        if preflight.returncode:
            detail = (preflight.stderr or preflight.stdout or "dependency resolution failed")[-3500:]
            raise RuntimeError(f"حل تعارض وابستگی‌های صوتی ناموفق بود: {detail}")

        result = _run_install_command(
            [*base, *options, *requested],
            timeout=timeout,
            cancel_event=cancel_event,
        )
        if result.returncode:
            detail = (result.stderr or result.stdout or "pip installation failed")[-3500:]
            raise RuntimeError(f"نصب وابستگی‌های صوتی ناموفق بود: {detail}")

        if check:
            checked = _run_install_command(
                [sys.executable, "-m", "pip", "check"],
                timeout=min(180, timeout),
                cancel_event=cancel_event,
            )
            if checked.returncode:
                check_output = checked.stdout or checked.stderr or "pip check failed"
                if not only_intentionally_omitted_dependencies(check_output):
                    detail = check_output[-3500:]
                    raise RuntimeError(f"پس از نصب، ناسازگاری وابستگی‌ها شناسایی شد: {detail}")

    return result


def _ensure_pillow_compatible(cancel_event=None) -> None:
    """Force Gradio-compatible Pillow into Kira's active Python and verify it."""
    from importlib.metadata import PackageNotFoundError, version

    try:
        installed = version("Pillow")
    except PackageNotFoundError:
        installed = ""

    try:
        if installed and int(installed.split(".", 1)[0]) < 13:
            return
    except (TypeError, ValueError):
        pass

    # Repair only Pillow, but resolve its chosen version against shared constraints.
    _run_dependency_install(
        ["Pillow>=8,<13"],
        extra_args=("--force-reinstall", "--no-deps"),
        timeout=1800,
        cancel_event=cancel_event,
    )

    try:
        fixed = version("Pillow")
        if int(fixed.split(".", 1)[0]) >= 13:
            raise RuntimeError(f"نسخه ناسازگار Pillow هنوز نصب است: {fixed}")
    except PackageNotFoundError as exc:
        raise RuntimeError("پس از نصب، Pillow در محیط پایتون Kira پیدا نشد.") from exc


def _install_voice_package(package: str, cancel_event=None) -> None:
    """Install a voice runtime, then enforce Gradio's Pillow<13 requirement."""
    # Apply both the shared core pins and the voice-specific Hugging Face/Pillow
    # constraints before touching the active environment.
    _run_dependency_install([package], timeout=3600, cancel_event=cancel_event)
    _ensure_pillow_compatible(cancel_event)


def _download_voice_repo(repo_id: str) -> str:
    from huggingface_hub import snapshot_download

    selected = str(repo_id or "").strip()
    if "/" not in selected or "\\" in selected:
        raise ValueError("شناسه مدل باید به شکل owner/repository باشد.")
    cache_dir = os.environ.get("HF_HUB_CACHE") or str(Path(_DATA_ROOT) / "huggingface" / "hub")
    Path(cache_dir).mkdir(parents=True, exist_ok=True)
    return str(Path(snapshot_download(
        repo_id=selected, cache_dir=cache_dir, local_files_only=False,
    )).resolve())


def install_and_download_piper_voice(repo_id: str, *, cancel_event=None) -> str:
    """Install Piper runtime and download a Piper ONNX voice."""
    _ensure_pillow_compatible(cancel_event)
    try:
        import piper  # noqa: F401
    except ImportError:
        _install_voice_package("piper-tts>=1.3.0,<2", cancel_event)
    if cancel_event is not None and cancel_event.is_set():
        raise RuntimeError("دانلود مدل به‌دلیل خروج برنامه لغو شد.")
    return _download_voice_repo(repo_id)



def download_hf_model(repo_id: str) -> str:
    """Download a public speech model into Kira's configured Hugging Face cache."""
    return _download_voice_repo(repo_id)


def cache_directory() -> str:
    """Return the exact directory where Hugging Face model snapshots are stored."""
    return str(Path(os.environ.get("HF_HUB_CACHE") or (Path(_DATA_ROOT) / "huggingface" / "hub")).resolve())





