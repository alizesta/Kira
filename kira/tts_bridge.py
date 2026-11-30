"""Provider-neutral, per-character TTS routing.

Concrete engines are injected at composition time. The bridge owns character-to-engine
selection and keeps callers independent from Piper, Kitten, or cloud SDKs.
"""
from __future__ import annotations

from pathlib import Path
from typing import Any, Callable, Protocol


class TTSBackend(Protocol):
    """Minimal contract implemented by local and cloud synthesis backends."""

    def get_speakers(self) -> list[dict[str, Any]]: ...

    def speak(
        self, text: str, *, character_id: str, emotion: Any = None,
        voice_id: str | None = None, **options: Any,
    ) -> Any: ...


class CallableTTSBackend:
    """Adapt an external/cloud TTS integration without importing its SDK here."""

    def __init__(
        self,
        get_speakers: Callable[[], list[dict[str, Any]]],
        speak: Callable[..., Any],
    ) -> None:
        if not callable(get_speakers) or not callable(speak):
            raise TypeError("get_speakers and speak callbacks are required")
        self._get_speakers = get_speakers
        self._speak = speak

    def get_speakers(self) -> list[dict[str, Any]]:
        speakers = self._get_speakers()
        if not isinstance(speakers, (list, tuple)):
            raise TypeError("TTS get_speakers() must return a list")
        return [dict(item) for item in speakers if isinstance(item, dict)]

    def speak(self, text: str, *, character_id: str, emotion=None, voice_id=None, **options):
        return self._speak(
            text, character_id=character_id, emotion=emotion, voice_id=voice_id, **options
        )


class LocalSpeakerBackend:
    """Adapter for Kira's existing Qt Speaker and its local Piper/Kitten engines."""

    ENGINE_ID = "piper"

    def __init__(self, speaker: Any, engine_id: str = "piper") -> None:
        if speaker is None:
            raise TypeError("a local Speaker instance is required")
        engine = str(engine_id or "piper").strip().lower()
        if engine not in ("piper", "kitten"):
            raise ValueError("Local TTS engine must be 'piper' or 'kitten'")
        self.speaker = speaker
        self.engine_id = engine

    def get_speakers(self) -> list[dict[str, Any]]:
        settings = getattr(self.speaker, "settings", {}) or {}
        if not isinstance(settings, dict):
            settings = {}
        if self.engine_id == "kitten":
            from . import kitten_tts
            return [dict(item, engine=self.engine_id) for item in kitten_tts.get_speakers()]
        model_path = str(settings.get("local_voice_tts_model") or "").strip()
        speakers = [{
            "id": model_path or "mana",
            "name": "Custom Piper voice" if model_path else "Mana (Persian)",
            "engine": self.engine_id,
        }]
        profiles = settings.get("character_tts_profiles") or {}
        if isinstance(profiles, dict):
            known = {item["id"] for item in speakers}
            for profile in profiles.values():
                if not isinstance(profile, dict) or str(profile.get("engine") or "").lower() != "piper":
                    continue
                voice_id = str(profile.get("voice_id") or "").strip()
                if voice_id and voice_id not in known:
                    speakers.append({
                        "id": voice_id,
                        "name": "Character Piper voice",
                        "engine": self.engine_id,
                    })
                    known.add(voice_id)
        return speakers

    def speak(self, text: str, *, character_id: str, emotion=None, voice_id=None, **options):
        speak = getattr(self.speaker, "speak", None)
        if not callable(speak):
            raise TypeError("The configured local speaker does not support synthesis")
        return speak(text, character_id=character_id, emotion=emotion, voice_id=voice_id, **options)


class TTSBridge:
    """Route speech through one registered engine using explicit character profiles.

    Profile shape:
      {"kira": {"engine": "piper", "voice_id": "mana"},
       "ren": {"engine": "cloud", "voice_id": "voice-123"}}
    """

    def __init__(
        self,
        backends: dict[str, TTSBackend],
        profiles: dict[str, dict[str, Any]] | None = None,
        *,
        default_character_id: str = "kira",
        default_engine: str = "piper",
    ) -> None:
        self.backends = {
            str(key).strip().lower(): value
            for key, value in (backends or {}).items()
            if str(key).strip() and value is not None
        }
        for engine_id, backend in self.backends.items():
            if not callable(getattr(backend, "get_speakers", None)) or not callable(getattr(backend, "speak", None)):
                raise TypeError(f"TTS backend '{engine_id}' must implement get_speakers() and speak()")
        self.profiles: dict[str, dict[str, str]] = {}
        self.set_profiles(profiles or {})
        self.default_character_id = self._normalise_character_id(default_character_id)
        self.default_engine = str(default_engine or "local").strip().lower()
        if not self.backends:
            raise ValueError("At least one TTS backend must be registered")
        if self.default_engine not in self.backends:
            raise ValueError(f"Default TTS backend is not registered: {self.default_engine}")

    def set_profiles(self, profiles: dict[str, dict[str, Any]]) -> None:
        """Replace the complete persisted profile map, including deleted characters."""
        normalized: dict[str, dict[str, str]] = {}
        if isinstance(profiles, dict):
            for character_id, profile in profiles.items():
                if not isinstance(profile, dict):
                    continue
                try:
                    cid = self._normalise_character_id(character_id)
                except ValueError:
                    continue
                normalized[cid] = {
                    "engine": str(profile.get("engine") or "").strip().lower(),
                    "voice_id": str(profile.get("voice_id") or "").strip(),
                }
        self.profiles = normalized

    @staticmethod
    def _normalise_character_id(character_id: str | None) -> str:
        value = str(character_id or "").strip().lower()
        if not value or len(value) > 80:
            raise ValueError("character_id must be a non-empty identifier")
        return value

    def get_speakers(self, character_id: str | None = None) -> list[dict[str, Any]]:
        cid = self._normalise_character_id(character_id or self.default_character_id)
        profile = self.profiles.get(cid, {})
        selected_engine = str(profile.get("engine") or self.default_engine).strip().lower()
        if selected_engine not in self.backends:
            raise ValueError(f"TTS backend '{selected_engine}' is not registered for character '{cid}'")
        engines = [selected_engine]
        result = []
        for engine_id in engines:
            backend = self.backends[engine_id]
            getter = getattr(backend, "get_speakers", None)
            if not callable(getter):
                continue
            for speaker in getter():
                if not isinstance(speaker, dict) or not speaker.get("id"):
                    continue
                item = dict(speaker)
                item.setdefault("engine", engine_id)
                item["engine"] = engine_id
                result.append(item)
        return result

    def speak(self, text: str, character_id: str, emotion=None, **options):
        cid = self._normalise_character_id(character_id)
        value = str(text or "")
        if not value.strip():
            return None
        profile = self.profiles.get(cid, {})
        engine_id = str(profile.get("engine") or self.default_engine).strip().lower()
        backend = self.backends.get(engine_id)
        if backend is None:
            raise ValueError(f"TTS backend '{engine_id}' is not registered for character '{cid}'")
        voice_id = str(profile.get("voice_id") or "").strip() or None
        return backend.speak(
            value, character_id=cid, emotion=emotion, voice_id=voice_id, **options
        )

    def set_default_engine(self, engine_id: str) -> None:
        engine = str(engine_id or "").strip().lower()
        if engine not in self.backends:
            raise ValueError(f"TTS backend '{engine}' is not registered")
        self.default_engine = engine

    def set_character_profile(self, character_id: str, profile: dict[str, Any]) -> None:
        cid = self._normalise_character_id(character_id)
        if not isinstance(profile, dict):
            raise TypeError("TTS character profile must be a mapping")
        engine = str(profile.get("engine") or self.default_engine).strip().lower()
        if engine not in self.backends:
            raise ValueError(f"TTS backend '{engine}' is not registered")
        voice_id = str(profile.get("voice_id") or "").strip()
        if voice_id:
            available = {
                str(item["id"])
                for item in self.backends[engine].get_speakers()
                if isinstance(item, dict) and item.get("id")
            }
            if engine == "piper" and voice_id != "mana":
                model = Path(voice_id).expanduser()
                if (
                    not model.is_file()
                    or model.suffix.lower() != ".onnx"
                    or not Path(str(model) + ".json").is_file()
                ):
                    raise ValueError("Piper voice_id must be 'mana' or an existing ONNX model with its JSON sidecar")
            elif engine != "piper" and available and voice_id not in available:
                raise ValueError(f"Voice '{voice_id}' is not available from backend '{engine}'")
        self.profiles[cid] = {"engine": engine, "voice_id": voice_id}
