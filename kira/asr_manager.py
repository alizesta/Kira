"""Single authority for local ASR selection and engine lifecycle."""
from __future__ import annotations
from threading import RLock
from typing import Any, Protocol

from .native_shenava import NativeASRError
from .voice_performance import measure as measure_voice_stage
from .voice_backend.native_flags import resolve_native_flag


class ASRError(RuntimeError):
    """ASR failure with a stable category for UI and diagnostics."""
    def __init__(self, code: str, message: str, *, engine_id: str = "", model_id: str = ""):
        super().__init__(message)
        self.code, self.engine_id, self.model_id = str(code), str(engine_id), str(model_id)


class ASRAdapter(Protocol):
    engine_id: str
    display_name: str
    default_model: str
    capabilities: frozenset[str]
    def catalog_entry(self) -> dict[str, Any]: ...
    def inspect(self, model_id: str) -> dict[str, Any]: ...
    def validate(self, model_id: str) -> None: ...
    def initialize(self, model_id: str) -> None: ...
    def transcribe(self, audio: Any, sample_rate: int, model_id: str) -> str: ...
    def transcribe_file(self, path: str, model_id: str) -> str: ...
    def install(self, model_id: str, cancel_event=None) -> str: ...
    def shutdown(self) -> None: ...


class ShenavaASRAdapter:
    """Shenava offline CTC adapter with an opt-in isolated native worker."""
    engine_id = "shenava"
    display_name = "Shenava Koochik"
    # Offline CTC does not expose genuine incremental transcript hypotheses.
    capabilities = frozenset({"offline", "persian", "microphone", "final_transcripts"})

    def __init__(self):
        from .native_shenava import ShenavaNativeWorker
        self._worker = ShenavaNativeWorker()
        self._runtime_worker = None
        self._backend_kind = None
        self._settings: dict[str, Any] = {}

    def set_settings(self, settings=None):
        if settings is not None:
            self._settings = settings if isinstance(settings, dict) else {}

    def _native_flag(self):
        return resolve_native_flag("asr", self._settings)

    def _native_enabled(self):
        return self._native_flag().enabled

    def configuration_key(self, settings=None):
        if settings is not None:
            self.set_settings(settings)
        return self._native_flag().enabled

    @property
    def default_model(self) -> str:
        from . import local_voice
        return local_voice.SHENAVA_INT8_REPO_ID

    def catalog_entry(self):
        from . import local_voice
        labels = {
            local_voice.SHENAVA_INT8_REPO_ID: "Shenava INT8 · سبک‌تر",
            local_voice.SHENAVA_FP32_REPO_ID: "Shenava FP32 · نسخه کامل",
        }
        backend = "native Sherpa-ONNX worker" if self._native_enabled() else "Python sherpa-onnx"
        return {
            "id": self.engine_id, "name": self.display_name,
            "label": f"{self.display_name} · {backend}",
            "default_model": self.default_model,
            "models": [
                {"id": mid, "label": labels.get(mid, mid), "size_mb": size}
                for mid, size in local_voice.SHENAVA_MODEL_SIZES_MB.items()
            ],
            "capabilities": sorted(self.capabilities),
        }

    def _runtime_status(self):
        if self._native_enabled():
            flag = self._native_flag()
            if not flag.available:
                return False, "", "runtime_missing"
            from .native_shenava import RustRuntimeShenavaWorker, ShenavaNativeWorker
            if RustRuntimeShenavaWorker.available():
                return True, "kira_voice_asr_bridge", ""
            try:
                host = ShenavaNativeWorker.resolve_host_path()
            except FileNotFoundError:
                return False, "", "runtime_missing"
            return True, str(host), ""

        from importlib.metadata import PackageNotFoundError, version
        from . import local_voice
        if not local_voice.shenava_ready():
            return False, "", "runtime_missing"
        try:
            installed_version = version("sherpa-onnx")
        except PackageNotFoundError:
            return True, "", "runtime_version_unknown"
        try:
            from packaging.version import Version
            compatible = Version("2.0.2") <= Version(installed_version) < Version("3")
        except Exception:
            compatible = False
        return True, installed_version, "" if compatible else "runtime_incompatible"

    def inspect(self, model_id: str):
        from . import local_voice
        installed, runtime_version, runtime_error = self._runtime_status()
        cached = {
            str(item.get("id") or "")
            for item in local_voice.discover_cached_models().get("asr", [])
        }
        ready, error = False, ""
        try:
            local_voice._resolve_shenava_model_files(model_id)
            ready = True
        except (OSError, RuntimeError, ValueError) as exc:
            error = str(exc)
        code = runtime_error or ("" if ready else "model_missing")
        if not code:
            message = ""
        elif code == "runtime_missing":
            message = "باینری موتور native ساخته نشده است." if self._native_enabled() else "بستهٔ sherpa-onnx نصب نیست."
        elif code == "runtime_incompatible":
            message = "نسخهٔ sherpa-onnx با این نسخهٔ Kira سازگار نیست."
        elif code == "runtime_version_unknown":
            message = "نسخهٔ نصب‌شدهٔ sherpa-onnx قابل تشخیص نیست."
        else:
            message = error or "فایل‌های مدل انتخاب‌شده در دسترس نیستند."
        return {
            "engine_id": self.engine_id, "engine_name": self.display_name,
            "model_id": model_id, "runtime_installed": installed,
            "runtime_version": runtime_version, "model_ready": ready,
            "ready": installed and ready and not runtime_error,
            "cached": model_id in cached, "capabilities": sorted(self.capabilities),
            "error_code": code, "error_message": message,
        }

    def validate(self, model_id: str):
        from . import local_voice
        installed, runtime_path, runtime_error = self._runtime_status()
        if not installed:
            message = "باینری موتور native شنوا ساخته نشده است." if self._native_enabled() else "موتور ASR شنوا نصب نیست."
            raise ASRError("runtime_missing", message, engine_id=self.engine_id, model_id=model_id)
        if runtime_error:
            message = ("نسخهٔ sherpa-onnx با Kira سازگار نیست."
                       if runtime_error == "runtime_incompatible" else
                       "نسخهٔ sherpa-onnx قابل تشخیص نیست.")
            raise ASRError(runtime_error, f"{message} (نسخه/مسیر: {runtime_path or 'نامشخص'})",
                           engine_id=self.engine_id, model_id=model_id)
        try:
            local_voice._resolve_shenava_model_files(model_id)
        except (OSError, RuntimeError, ValueError) as exc:
            raise ASRError("model_missing", f"مدل انتخاب‌شده آماده نیست: {exc}",
                           engine_id=self.engine_id, model_id=model_id) from exc

    def initialize(self, model_id: str):
        if not self._native_enabled():
            from . import local_voice
            self._backend_kind = "python"
            return local_voice.load_shenava(model_id)
        try:
            from .native_shenava import RustRuntimeShenavaWorker
            if RustRuntimeShenavaWorker.available():
                self._runtime_worker = RustRuntimeShenavaWorker()
                self._backend_kind = "rust_runtime"
                return self._runtime_worker.initialize(model_id)
            self._backend_kind = "native_host"
            return self._worker.initialize(model_id)
        except FileNotFoundError as exc:
            self._backend_kind = None
            raise ASRError("runtime_missing", str(exc), engine_id=self.engine_id, model_id=model_id) from exc
        except NativeASRError as exc:
            self._backend_kind = None
            raise ASRError(exc.code, str(exc), engine_id=self.engine_id, model_id=model_id) from exc
        except Exception as exc:
            self._backend_kind = None
            raise ASRError("initialization_failed", f"راه‌اندازی موتور native شنوا ناموفق بود: {exc}",
                           engine_id=self.engine_id, model_id=model_id) from exc

    def transcribe(self, audio, sample_rate, model_id):
        if self._backend_kind == "python" or (
            self._backend_kind is None and not self._native_enabled()
        ):
            from . import local_voice
            return local_voice.transcribe_shenava(audio, sample_rate, model_id)
        try:
            worker = self._runtime_worker or self._worker
            return worker.transcribe(audio, sample_rate, model_id)
        except NativeASRError as exc:
            raise ASRError(exc.code, str(exc), engine_id=self.engine_id, model_id=model_id) from exc
        except Exception as exc:
            raise ASRError("inference_failed", f"اجرای شنوا ناموفق بود: {type(exc).__name__}: {exc}",
                           engine_id=self.engine_id, model_id=model_id) from exc

    def submit_async(self, audio, sample_rate, model_id):
        worker = self._runtime_worker
        if worker is None:
            return None
        try:
            return worker.submit_async(audio, sample_rate, model_id)
        except NativeASRError as exc:
            raise ASRError(exc.code, str(exc), engine_id=self.engine_id, model_id=model_id) from exc

    def poll_events(self):
        worker = self._runtime_worker
        return worker.poll_events() if worker is not None else []

    @property
    def supports_async(self):
        return self._runtime_worker is not None

    def transcribe_file(self, path, model_id):
        if self._backend_kind == "python" or (
            self._backend_kind is None and not self._native_enabled()
        ):
            from . import local_voice
            return local_voice.transcribe_shenava_file(path, model_id)
        from . import local_voice
        samples = local_voice.read_pcm_wav(path)
        return self.transcribe(samples, local_voice.SHENAVA_SAMPLE_RATE, model_id)

    def install(self, model_id, cancel_event=None):
        from . import local_voice
        return local_voice.install_and_download_shenava_asr(
            model_id, cancel_event=cancel_event, install_runtime=not self._native_enabled()
        )

    def cancel_current(self):
        if self._backend_kind == "python" or (
            self._backend_kind is None and not self._native_enabled()
        ):
            return False
        worker = self._runtime_worker or self._worker
        return worker.cancel_current()

    def diagnostics(self) -> dict[str, Any]:
        """Return native ASR counters without triggering engine initialization."""
        if self._backend_kind != "rust_runtime" or self._runtime_worker is None:
            return {"backend": self._backend_kind or "inactive", "available": False}
        getter = getattr(self._runtime_worker, "metrics", None)
        if not callable(getter):
            return {"backend": "rust_runtime", "available": False}
        try:
            return {"backend": "rust_runtime", "available": True, **dict(getter())}
        except Exception as exc:
            return {"backend": "rust_runtime", "available": False,
                    "error": f"{type(exc).__name__}: {exc}"}

    def shutdown(self):
        backend_kind = self._backend_kind
        if backend_kind in {"rust_runtime", "native_host"}:
            worker, self._runtime_worker = self._runtime_worker, None
            if worker is not None:
                worker.shutdown()
            else:
                self._worker.shutdown()
        elif backend_kind == "python":
            from . import local_voice
            local_voice.unload_shenava()
        else:
            # No backend was initialized, but retain the legacy cleanup semantics.
            if self._native_enabled():
                self._worker.shutdown()
            else:
                from . import local_voice
                local_voice.unload_shenava()
        self._backend_kind = None


class ASRManager:
    """Registry, selected-engine authority and serialized ASR lifecycle."""
    def __init__(self, adapters=None):
        self._lock = RLock()
        self._adapters: dict[str, ASRAdapter] = {}
        self._active_adapter = None
        self._active_model = ""
        self._state = "idle"
        self._last_error: ASRError | None = None
        self._settings: dict[str, Any] = {}
        self._active_config_key = None
        for adapter in adapters if adapters is not None else (ShenavaASRAdapter(),):
            self.register(adapter)

    def set_settings(self, settings=None):
        """Share the live Voice settings with adapters that expose optional configuration."""
        with self._lock:
            if settings is not None:
                self._settings = settings if isinstance(settings, dict) else {}
            for adapter in self._adapters.values():
                setter = getattr(adapter, "set_settings", None)
                if callable(setter):
                    setter(self._settings)

    @staticmethod
    def _configuration_key(adapter, settings):
        resolver = getattr(adapter, "configuration_key", None)
        return resolver(settings) if callable(resolver) else None

    def register(self, adapter: ASRAdapter):
        engine_id = str(getattr(adapter, "engine_id", "") or "").strip().lower()
        methods = ("catalog_entry", "inspect", "validate", "initialize",
                   "transcribe", "transcribe_file", "install", "shutdown")
        if not engine_id or any(not callable(getattr(adapter, name, None)) for name in methods):
            raise TypeError("ASR adapter does not satisfy the lifecycle contract")
        with self._lock:
            if self._active_adapter is not None and self._active_adapter.engine_id == engine_id:
                raise RuntimeError("Cannot replace the active ASR adapter")
            self._adapters[engine_id] = adapter

    def catalog(self, settings=None):
        self.set_settings(settings)
        with self._lock:
            return [dict(adapter.catalog_entry()) for adapter in self._adapters.values()]

    def select(self, settings=None):
        values = settings if settings is not None else self._settings
        engine_id = str(values.get("local_voice_asr_backend") or "shenava").strip().lower()
        adapter = self._adapters.get(engine_id)
        model_id = str(values.get("local_voice_asr_model") or "").strip()
        if adapter is None:
            raise ASRError("unsupported_engine", f"موتور ASR «{engine_id or '(خالی)'}» پشتیبانی نمی‌شود.",
                           engine_id=engine_id, model_id=model_id)
        model_id = model_id or adapter.default_model
        if not model_id:
            raise ASRError("model_missing", "مدل ASR انتخاب نشده است.", engine_id=engine_id)
        return engine_id, model_id

    def discover(self, settings=None):
        self.set_settings(settings)
        values = settings if settings is not None else self._settings
        try:
            engine_id, model_id = self.select(values)
        except ASRError as exc:
            return {"engine_id": exc.engine_id, "engine_name": "موتور پشتیبانی‌نشده",
                    "model_id": exc.model_id, "runtime_installed": False, "model_ready": False,
                    "ready": False, "initialized": False, "state": "unavailable",
                    "capabilities": [], "error_code": exc.code, "error_message": str(exc)}
        adapter = self._adapters[engine_id]
        config_key = self._configuration_key(adapter, values)
        try:
            snapshot = dict(adapter.inspect(model_id))
        except Exception as exc:
            snapshot = {"engine_id": engine_id, "engine_name": adapter.display_name,
                        "model_id": model_id, "runtime_installed": False, "model_ready": False,
                        "ready": False, "capabilities": sorted(adapter.capabilities),
                        "error_code": "discovery_failed", "error_message": f"{type(exc).__name__}: {exc}"}
        with self._lock:
            active = (
                self._active_adapter is adapter
                and self._active_model == model_id
                and self._active_config_key == config_key
            )
            error_matches_selection = bool(
                self._last_error is not None
                and self._last_error.engine_id == engine_id
                and self._last_error.model_id == model_id
            )
            cleanup_pending = bool(
                self._state == "failed"
                and self._last_error is not None
                and self._last_error.code in {"shutdown_failed", "initialization_cleanup_failed"}
                and self._active_adapter is not None
            )
            failed = self._state == "failed" and (
                error_matches_selection or cleanup_pending
            )
            snapshot.update(
                initialized=active and not cleanup_pending,
                state="failed" if failed else ("ready" if active else
                       ("available" if snapshot.get("ready") else "unavailable")),
                last_error=(
                    str(self._last_error)
                    if error_matches_selection or cleanup_pending else ""
                ),
            )
            if cleanup_pending:
                snapshot["error_code"] = self._last_error.code
                snapshot["error_message"] = (
                    f"آزادسازی منابع موتور «{self._last_error.engine_id}» ناموفق بود؛ "
                    f"تا پاک‌سازی آن، موتور دیگری قابل بارگذاری نیست: {self._last_error}"
                )
            if failed:
                snapshot["ready"] = False
        return snapshot

    def selected_engine_label(self, settings=None):
        try:
            engine_id, _model = self.select(settings)
            return self._adapters[engine_id].display_name
        except ASRError as exc:
            return f"ASR نامعتبر · {exc.engine_id or 'unknown'}"

    def initialize(self, settings=None):
        self.set_settings(settings)
        values = settings if settings is not None else self._settings
        with self._lock:
            try:
                engine_id, model_id = self.select(values)
            except ASRError as exc:
                if self._active_adapter is not None:
                    self._shutdown_locked()
                self._state, self._last_error = "failed", exc
                raise
            adapter = self._adapters[engine_id]
            config_key = self._configuration_key(adapter, values)
            if (self._active_adapter is adapter and self._active_model == model_id
                    and self._active_config_key == config_key and self._state != "failed"):
                return self.discover(values)
            if self._active_adapter is not None:
                self._shutdown_locked()
            self._state = "validating"
            try:
                adapter.validate(model_id)
            except ASRError as exc:
                self._state, self._last_error = "failed", exc
                raise
            except Exception as exc:
                error = ASRError("validation_failed", f"اعتبارسنجی ASR ناموفق بود: {exc}",
                                 engine_id=engine_id, model_id=model_id)
                self._state, self._last_error = "failed", error
                raise error from exc
            self._state = "initializing"
            try:
                adapter.initialize(model_id)
            except Exception as exc:
                cleanup_error = None
                try:
                    # Adapters may allocate native/runtime resources before initialization fails.
                    adapter.shutdown()
                except Exception as cleanup_exc:
                    cleanup_error = cleanup_exc
                message = f"بارگذاری ASR ناموفق بود: {type(exc).__name__}: {exc}"
                error_code = "initialization_failed"
                if cleanup_error is not None:
                    message += f"؛ آزادسازی منابع پس از خطا نیز ناموفق بود: {type(cleanup_error).__name__}: {cleanup_error}"
                    # Keep ownership so a later shutdown can retry the incomplete cleanup.
                    self._active_adapter, self._active_model = adapter, model_id
                    error_code = "initialization_cleanup_failed"
                error = ASRError(error_code, message,
                                 engine_id=engine_id, model_id=model_id)
                self._state, self._last_error = "failed", error
                raise error from exc
            self._active_adapter, self._active_model = adapter, model_id
            self._active_config_key = config_key
            self._state, self._last_error = "ready", None
            return self.discover(values)

    def _ensure_selected(self, settings):
        self.set_settings(settings)
        values = settings if settings is not None else self._settings
        with self._lock:
            cleanup_pending = bool(
                self._state == "failed"
                and self._last_error is not None
                and self._last_error.code in {"shutdown_failed", "initialization_cleanup_failed"}
                and self._active_adapter is not None
            )
            if cleanup_pending:
                # Never run inference while a previous adapter may still own native resources.
                # Retry cleanup even when the newly selected engine is unsupported.
                self._shutdown_locked()
            engine_id, model_id = self.select(values)
            adapter = self._adapters[engine_id]
            config_key = self._configuration_key(adapter, values)
            if (self._active_adapter is None or self._active_adapter.engine_id != engine_id
                    or self._active_model != model_id
                    or self._active_config_key != config_key):
                self.initialize(values)
        return engine_id, model_id

    def transcribe(self, audio, sample_rate, settings=None):
        self.set_settings(settings)
        values = settings if settings is not None else self._settings
        with self._lock:
            engine_id, model_id = self._ensure_selected(values)
            try:
                with measure_voice_stage("legacy_asr_inference"):
                    result = str(self._active_adapter.transcribe(audio, int(sample_rate), model_id) or "").strip()
                self._state, self._last_error = "ready", None
                return result
            except ASRError as error:
                self._state, self._last_error = "failed", error
                raise
            except Exception as exc:
                error = ASRError("inference_failed", f"اجرای ASR ناموفق بود: {type(exc).__name__}: {exc}",
                                 engine_id=engine_id, model_id=model_id)
                self._state, self._last_error = "failed", error
                raise error from exc

    def diagnostics(self) -> dict[str, Any]:
        with self._lock:
            adapter = self._active_adapter
            engine_id = str(getattr(adapter, "engine_id", "") or "")
            state = self._state
            getter = getattr(adapter, "diagnostics", None) if adapter is not None else None
            if callable(getter):
                try:
                    details = dict(getter())
                except Exception as exc:
                    details = {"available": False, "error": f"{type(exc).__name__}: {exc}"}
            else:
                details = {"available": False}
        return {"engine_id": engine_id, "state": state, **details}

    @property
    def supports_async(self):
        with self._lock:
            return bool(getattr(self._active_adapter, "supports_async", False))

    def submit_async(self, audio, sample_rate, settings=None):
        with self._lock:
            engine_id, model_id = self._ensure_selected(settings)
            adapter = self._active_adapter
            submit = getattr(adapter, "submit_async", None)
            if not callable(submit):
                return None
            try:
                return submit(audio, int(sample_rate), model_id)
            except ASRError:
                raise
            except Exception as exc:
                raise ASRError(
                    "inference_failed",
                    f"ارسال قطعه به صف native ASR ناموفق بود: {type(exc).__name__}: {exc}",
                    engine_id=engine_id,
                    model_id=model_id,
                ) from exc

    def poll_events(self):
        with self._lock:
            adapter = self._active_adapter
            poll = getattr(adapter, "poll_events", None) if adapter is not None else None
            if not callable(poll):
                return []
            return poll()

    def transcribe_file(self, path, settings=None):
        self.set_settings(settings)
        values = settings if settings is not None else self._settings
        with self._lock:
            engine_id, model_id = self._ensure_selected(values)
            try:
                with measure_voice_stage("legacy_asr_file_inference"):
                    result = str(self._active_adapter.transcribe_file(str(path), model_id) or "").strip()
                self._state, self._last_error = "ready", None
                return result
            except ASRError as error:
                self._state, self._last_error = "failed", error
                raise
            except Exception as exc:
                error = ASRError("inference_failed", f"تشخیص فایل ناموفق بود: {type(exc).__name__}: {exc}",
                                 engine_id=engine_id, model_id=model_id)
                self._state, self._last_error = "failed", error
                raise error from exc

    def install_selected(self, settings=None, *, cancel_event=None):
        self.set_settings(settings)
        values = settings if settings is not None else self._settings
        with self._lock:
            try:
                engine_id, model_id = self.select(values)
            except ASRError as exc:
                if self._active_adapter is not None:
                    self._shutdown_locked()
                self._state, self._last_error = "failed", exc
                raise
            if self._active_adapter is not None:
                self._shutdown_locked()
            self._state = "installing"
            try:
                result = str(self._adapters[engine_id].install(model_id, cancel_event=cancel_event))
            except Exception as exc:
                error = ASRError("installation_failed",
                                 f"نصب ASR ناموفق بود: {type(exc).__name__}: {exc}",
                                 engine_id=engine_id, model_id=model_id)
                self._state, self._last_error = "failed", error
                raise error from exc
            self._state, self._last_error = "idle", None
            return result

    def _shutdown_locked(self):
        adapter = self._active_adapter
        if adapter is None:
            self._active_model = ""
            self._state, self._last_error = "idle", None
            return
        self._state = "shutting_down"
        try:
            adapter.shutdown()
        except Exception as exc:
            error = ASRError("shutdown_failed", f"بستن ASR ناموفق بود: {type(exc).__name__}: {exc}",
                             engine_id=adapter.engine_id, model_id=self._active_model)
            # Retain the adapter/model pair: releasing its resources was not confirmed,
            # so callers must be able to retry shutdown before any new inference.
            self._state, self._last_error = "failed", error
            raise error from exc
        self._active_adapter, self._active_model = None, ""
        self._active_config_key = None
        self._state, self._last_error = "idle", None

    def shutdown(self):
        with self._lock:
            self._shutdown_locked()

    @property
    def supports_partial(self):
        # Offline Shenava's CTC decoder has no incremental transcript API.
        adapter = self._active_adapter or self._adapters.get("shenava")
        return bool(adapter is not None and "partial_transcripts" in adapter.capabilities)

    def cancel_current(self):
        # Do not acquire _lock: transcribe() owns it while waiting for the worker.
        adapter = self._active_adapter
        cancel = getattr(adapter, "cancel_current", None) if adapter is not None else None
        if not callable(cancel):
            return False
        try:
            return bool(cancel())
        except Exception:
            return False

    @property
    def active_engine_id(self):
        with self._lock:
            return self._active_adapter.engine_id if self._active_adapter else ""

    @property
    def active_model_id(self):
        with self._lock:
            return self._active_model

    @property
    def state(self):
        with self._lock:
            return self._state
