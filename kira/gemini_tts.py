"""Concrete Google Gemini cloud TTS backend for the unified per-character bridge.

The adapter reuses the Google API connection already selected for Gemini Live;
it never stores or copies API credentials into character profiles.
"""
from __future__ import annotations

import base64
import io
import re
import uuid
import wave
from typing import Any, Callable


class GeminiTTSBackend:
    """Synthesize WAV audio with Google's Gemini TTS API and play it through Speaker."""

    ENGINE_ID = "gemini_cloud"
    DEFAULT_MODEL = "gemini-2.5-flash-preview-tts"
    VOICES = (
        {"id": "Achernar", "name": "Achernar"},
        {"id": "Achird", "name": "Achird"},
        {"id": "Algenib", "name": "Algenib"},
        {"id": "Algieba", "name": "Algieba"},
        {"id": "Alnilam", "name": "Alnilam"},
        {"id": "Aoede", "name": "Aoede"},
        {"id": "Autonoe", "name": "Autonoe"},
        {"id": "Callirrhoe", "name": "Callirrhoe"},
        {"id": "Charon", "name": "Charon"},
        {"id": "Despina", "name": "Despina"},
        {"id": "Enceladus", "name": "Enceladus"},
        {"id": "Erinome", "name": "Erinome"},
        {"id": "Fenrir", "name": "Fenrir"},
        {"id": "Gacrux", "name": "Gacrux"},
        {"id": "Iapetus", "name": "Iapetus"},
        {"id": "Kore", "name": "Kore"},
        {"id": "Laomedeia", "name": "Laomedeia"},
        {"id": "Leda", "name": "Leda"},
        {"id": "Orus", "name": "Orus"},
        {"id": "Pulcherrima", "name": "Pulcherrima"},
        {"id": "Puck", "name": "Puck"},
        {"id": "Rasalgethi", "name": "Rasalgethi"},
        {"id": "Sadachbia", "name": "Sadachbia"},
        {"id": "Sadaltager", "name": "Sadaltager"},
        {"id": "Schedar", "name": "Schedar"},
        {"id": "Sulafat", "name": "Sulafat"},
        {"id": "Umbriel", "name": "Umbriel"},
        {"id": "Vindemiatrix", "name": "Vindemiatrix"},
        {"id": "Zephyr", "name": "Zephyr"},
        {"id": "Zubenelgenubi", "name": "Zubenelgenubi"},
    )
    CHARACTER_VOICES = {"kira": "Kore", "ren": "Charon", "mika": "Aoede"}

    def __init__(
        self,
        speaker: Any,
        settings_getter: Callable[[], dict[str, Any]],
        *,
        client_factory: Callable[[str], Any] | None = None,
    ) -> None:
        if speaker is None or not callable(getattr(speaker, "speak_with_synthesizer", None)):
            raise TypeError("Gemini TTS requires a Speaker with speak_with_synthesizer()")
        if not callable(getattr(speaker, "prepare_generated_audio", None)):
            raise TypeError("Gemini TTS requires a Speaker with prepare_generated_audio()")
        if not callable(settings_getter):
            raise TypeError("settings_getter must be callable")
        self.speaker = speaker
        self._settings_getter = settings_getter
        self._client_factory = client_factory

    def get_speakers(self) -> list[dict[str, str]]:
        return [dict(item, engine=self.ENGINE_ID) for item in self.VOICES]

    def _connection(self) -> tuple[str, str]:
        settings = self._settings_getter()
        if not isinstance(settings, dict):
            raise RuntimeError("تنظیمات Google Gemini در دسترس نیست.")
        provider_id = str(settings.get("gemini_live_provider") or "").strip()
        providers = settings.get("providers")
        provider = providers.get(provider_id) if provider_id and isinstance(providers, dict) else None
        if not isinstance(provider, dict):
            raise RuntimeError("ابتدا یک اتصال Google AI در تنظیمات صدا انتخاب کن.")
        is_google = (
            provider_id.lower() == "google"
            or provider_id.lower().startswith("google_")
            or str(provider.get("service") or "").strip().lower() == "google"
            or "generativelanguage.googleapis.com" in str(provider.get("base_url") or "").lower()
        )
        if not is_google:
            raise RuntimeError("اتصال انتخاب‌شده برای Gemini TTS یک Provider گوگل نیست.")
        api_key = str(provider.get("api_key") or "").strip()
        if not api_key:
            raise RuntimeError("کلید API اتصال Google AI خالی است.")
        model = str(settings.get("gemini_tts_model") or self.DEFAULT_MODEL).strip()
        if not model:
            model = self.DEFAULT_MODEL
        return api_key, model

    def _client(self, api_key: str):
        if self._client_factory is not None:
            return self._client_factory(api_key)
        try:
            from google import genai
            from google.genai import types
        except ImportError as exc:
            raise RuntimeError("بستهٔ google-genai نصب نیست؛ وابستگی‌های اصلی Kira را به‌روز کن.") from exc
        return genai.Client(
            api_key=api_key,
            http_options=types.HttpOptions(timeout=30000),
        )

    @staticmethod
    def _extract_audio(response: Any) -> bytes:
        candidates = getattr(response, "candidates", None) or []
        for candidate in candidates:
            content = getattr(candidate, "content", None)
            for part in (getattr(content, "parts", None) or []):
                inline_data = getattr(part, "inline_data", None)
                data = getattr(inline_data, "data", None) if inline_data is not None else None
                mime_type = str(getattr(inline_data, "mime_type", "") or "").lower()
                if isinstance(data, str):
                    try:
                        data = base64.b64decode(data, validate=True)
                    except (ValueError, TypeError):
                        continue
                if not isinstance(data, (bytes, bytearray)) or not data:
                    continue
                payload = bytes(data)
                if payload.startswith(b"RIFF"):
                    return payload
                if mime_type and not any(token in mime_type for token in ("audio/l16", "audio/pcm", "audio/raw")):
                    continue
                # Gemini Developer API returns mono 16-bit PCM at 24 kHz by
                # default; Speaker's playback queue deliberately accepts WAV.
                rate_match = re.search(r"(?:rate|sample-rate)=(\d+)", mime_type)
                sample_rate = int(rate_match.group(1)) if rate_match else 24000
                if len(payload) % 2:
                    continue
                output = io.BytesIO()
                with wave.open(output, "wb") as wav:
                    wav.setnchannels(1)
                    wav.setsampwidth(2)
                    wav.setframerate(sample_rate)
                    wav.writeframes(payload)
                return output.getvalue()
        raise RuntimeError("Gemini TTS پاسخ صوتی WAV/PCM معتبر برنگرداند.")

    @staticmethod
    def _map_api_error(exc: Exception) -> RuntimeError:
        code = getattr(exc, "status_code", None)
        if code is None:
            code = getattr(exc, "code", None)
        try:
            status = int(code) if code is not None else None
        except (TypeError, ValueError):
            status = None
        error = RuntimeError(
            f"درخواست Gemini TTS ناموفق بود ({status or type(exc).__name__})."
        )
        error.status_code = status
        error.kind = "server" if status is not None and status >= 500 else "network"
        transport_failure = isinstance(exc, (TimeoutError, ConnectionError)) or any(
            token in type(exc).__name__.lower()
            for token in ("timeout", "connecterror", "connectionerror")
        )
        error.retryable = (
            status >= 500 or status in (408, 425)
            if status is not None else transport_failure
        )
        error.same_target_retryable = True
        return error

    @staticmethod
    def _style_for_emotion(emotion) -> str:
        if isinstance(emotion, dict):
            emotions = emotion.get("emotions") or ()
        else:
            emotions = emotion
        if isinstance(emotions, str):
            emotions = (emotions,)
        elif not isinstance(emotions, (list, tuple, set)):
            emotions = ()
        from .voice_prosody import EMOTION_STYLE

        styles = {
            "neutral": "",
            "bright": "bright and cheerful",
            "excited": "energetic and expressive",
            "sad": "gentle and subdued",
            "angry": "firm and intense",
            "shy": "soft and hesitant",
            "curious": "curious and thoughtful",
            "warm": "warm and affectionate",
            "thinking": "thoughtful and measured",
            "calm": "relaxed and soothing",
            "playful": "playful and lightly teasing",
            "flat": "restrained and low-energy",
        }
        for emotion_id in emotions:
            key = str(emotion_id or "").strip().lower()
            style_key = EMOTION_STYLE.get(key, key)
            style = styles.get(style_key)
            if style:
                return style
        return ""

    def _synthesize(self, text: str, *, voice_id: str, emotion=None) -> bytes:
        api_key, model = self._connection()
        style = self._style_for_emotion(emotion)
        contents = (
            f"Say the following text in a {style} tone. Do not read this instruction: {text}"
            if style else text
        )
        client = None
        try:
            client = self._client(api_key)
            response = client.models.generate_content(
                model=model,
                contents=contents,
                config={
                    "response_modalities": ["AUDIO"],
                    "speech_config": {
                        "voice_config": {
                            "prebuilt_voice_config": {"voice_name": voice_id}
                        }
                    },
                },
            )
            return self._extract_audio(response)
        except RuntimeError:
            raise
        except Exception as exc:
            raise self._map_api_error(exc) from exc
        finally:
            close = getattr(client, "close", None)
            if callable(close):
                try:
                    close()
                except Exception:
                    pass

    def speak(
        self,
        text: str,
        *,
        character_id: str,
        emotion=None,
        voice_id: str | None = None,
        **options,
    ):
        cid = str(character_id or "").strip().lower()
        selected_voice = str(voice_id or self.CHARACTER_VOICES.get(cid) or "Zephyr").strip()
        available = {item["id"] for item in self.VOICES}
        if selected_voice not in available:
            raise ValueError(f"Gemini TTS voice is not available: {selected_voice}")

        def synthesize_sentence(sentence: str, session):
            audio = self._synthesize(sentence, voice_id=selected_voice, emotion=emotion)
            return self.speaker.prepare_generated_audio(
                audio, f"gemini_cloud_{session.gen}_{uuid.uuid4().hex[:12]}"
            )

        return self.speaker.speak_with_synthesizer(
            text,
            synthesize_sentence,
            character_id=cid,
            voice_id=selected_voice,
            emotion=emotion,
            rate=options.get("rate"),
            pitch=options.get("pitch"),
            cache=options.get("cache", False),
        )
