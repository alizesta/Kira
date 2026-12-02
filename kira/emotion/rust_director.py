"""Rust-backed emotion director.

Rust is the sole authority for emotional state and transitions. This adapter only:
- parses the model's transport metadata (it never infers emotions from reply keywords),
- submits events/replies to the injected Rust-backed MoodService,
- projects the current Rust snapshot into avatar face/pose presentation data.

No Python emotion engine, score map, decay, blending, priority or persistence lives here.
"""
from __future__ import annotations

import logging
import time
from types import SimpleNamespace
from typing import Callable

from .library import Library
from .parser import parse_reply as _parse_reply


_log = logging.getLogger(__name__)


class _EnginePresentationCompat:
    """Tiny compatibility surface used by the avatar renderer; it stores no emotion state."""

    def __init__(self) -> None:
        self.serial = 0

    def changed(self) -> None:
        self.serial += 1

    @staticmethod
    def seed_face(_face) -> None:
        return None


class RustEmotionDirector:
    def __init__(
        self,
        mood_service,
        *,
        character_id: Callable[[], str],
        library: Library | None = None,
        clock: Callable[[], float] = time.time,
    ) -> None:
        if mood_service is None:
            raise TypeError("mood_service is required")
        if not callable(character_id):
            raise TypeError("character_id must be callable")
        self.mood_service = mood_service
        self.character_id = character_id
        self.library = library or Library.load()
        self.clock = clock
        self.engine = _EnginePresentationCompat()
        self._speaking = False
        self._listening = False
        self._last_signature = None
        self._last_frame = self._neutral_frame()
        self._preview = None

    @classmethod
    def from_default(cls, mood_service, *, character_id: Callable[[], str]):
        return cls(mood_service, character_id=character_id)

    def _cid(self) -> str:
        value = str(self.character_id() or "kira")
        if not value or len(value) > 80 or not all(c.isascii() and (c.isalnum() or c in "_-") for c in value):
            raise ValueError("invalid active character id for Rust emotion director")
        return value

    def _neutral_frame(self):
        neutral = self.library.reactions.get("neutral") or {
            "face": {"lid": 0.0, "raise": 0.0, "open": 0.0, "blush": 0.0, "smile": 0.35},
            "gesture": "idle",
            "base_mood": "neutral",
        }
        return SimpleNamespace(
            face=dict(neutral.get("face") or {}),
            pose={},
            base_mood=str(neutral.get("base_mood") or "neutral"),
            active=False,
            dominant="neutral",
            members=[],
            speaking=self._speaking,
            listening=self._listening,
        )

    def parse_reply(self, raw):
        # Tags are a transport contract from the model, not a Python emotion classifier.
        return _parse_reply(raw, self.library, keyword_fallback=False)

    def format_hint(self) -> str:
        ids = [item.id for item in self.library.emotions.values() if item.id != "neutral"] + ["neutral"]
        return (
            " OUTPUT FORMAT (avatar metadata, never shown to the user): begin every reply with one "
            "emotion tag alone on the first line, written [emotion:intensity], for example [smug:70]. "
            "Intensity is 0-100. Up to three emotions may be combined with +, for example "
            "[shy+affectionate:55]. Allowed emotions: " + ", ".join(ids) + ". "
            "Choose the character's actual emotional response. Write the real reply on the next line. "
            "Optionally add one [user:state] line only when the user's state is clear; omit it when unsure."
        )

    def on_reply(self, meta, now=None):
        """Apply reply metadata when possible; a Rust checkpoint failure cannot discard the reply."""
        if meta is None or not meta.emotions:
            return False
        try:
            self.mood_service.on_reply(
                meta.emotions,
                meta.intensity,
                now=now,
                text=meta.text,
                character_id=self._cid(),
            )
        except Exception as error:
            try:
                character_id = self._cid()
            except Exception:
                character_id = "unknown"
            _log.exception(
                "Rust reply emotion could not be persisted for character %s; continuing completed chat response: %s",
                character_id,
                error,
            )
            return False
        finally:
            self.engine.changed()
        return True

    def event(self, name, now=None):
        """Apply an optional Rust event without allowing persistence failures to block chat.

        Speaking/listening are presentation state, not durable emotion state. Update
        them before the native call so a failed checkpoint cannot leave the avatar in
        a stale listening/thinking state.
        """
        # User messages are already submitted by MoodService.on_user_message.
        # vision_unclear is submitted with its richer "eye" detail by the caller.
        if name in ("tts_started", "response_started"):
            self._speaking = name == "tts_started"
        elif name in ("tts_stopped", "response_finished", "response_failed", "response_cancelled", "user_interrupt"):
            self._speaking = False
        if name == "user_message":
            self._listening = True
        elif name in ("response_started", "response_finished", "response_failed", "response_cancelled", "user_interrupt"):
            self._listening = False

        try:
            if name not in ("user_message", "vision_unclear"):
                self.mood_service.on_event(name, character_id=self._cid())
        except Exception as error:
            # mood.py and RustEmotionIntegration log the full underlying exception
            # chain; this boundary deliberately converts the failed event to a
            # non-fatal presentation warning so the provider request can continue.
            try:
                character_id = self._cid()
            except Exception:
                character_id = "unknown"
            _log.warning(
                "Rust emotion event %s could not be persisted for character %s; continuing chat: %s",
                name,
                character_id,
                error,
            )
        finally:
            self.engine.changed()

    def request_direct(self, name, intensity=None, hold=None):
        emotion_id = self.library.resolve_name(name)
        if emotion_id is None:
            return False
        level = 65 if intensity is None else max(0.0, min(100.0, float(intensity)))
        expiry = None if hold is None else self.clock() + max(0.0, float(hold))
        self._preview = (emotion_id, level, expiry)
        self.engine.changed()
        return True

    def release_direct(self, now=None):
        self._preview = None
        self.engine.changed()

    def set_speaking(self, on):
        self._speaking = bool(on)
        self.engine.changed()

    def base_mood(self, now=None):
        return str(self.mood_service.current(character_id=self._cid()).get("emotion", "neutral") or "neutral")

    def tick(self, now=None):
        timestamp = self.clock() if now is None else float(now)
        preview = self._preview
        if preview is not None and (preview[2] is None or timestamp < preview[2]):
            emotion_id, intensity, _expiry = preview
        else:
            self._preview = None
            state = self.mood_service.current(now=timestamp, character_id=self._cid())
            emotion_id = self.library.resolve_name(state.get("emotion", "neutral")) or "neutral"
            intensity = max(0.0, min(100.0, float(state.get("intensity", 0.0) or 0.0)))
        emotion = self.library.get(emotion_id)
        if emotion is None:
            return self._neutral_frame()

        reaction = self.library.reaction_for(emotion)
        neutral = self.library.reactions.get("neutral") or {"face": {}}
        neutral_face = neutral.get("face") or {}
        reaction_face = reaction.get("face") or {}
        strength = intensity / 100.0
        face = {
            key: float(neutral_face.get(key, 0.0))
            + (float(reaction_face.get(key, neutral_face.get(key, 0.0))) - float(neutral_face.get(key, 0.0))) * strength
            for key in ("lid", "raise", "open", "blush", "smile")
        }
        gesture = self.library.gesture(reaction.get("gesture"))
        pose = {}
        for item in gesture.get("pose", []):
            part, channel = item.get("part"), item.get("channel")
            if part and channel:
                key = (part, channel)
                pose[key] = pose.get(key, 0.0) + float(item.get("value", 0.0)) * strength

        signature = (self._cid(), emotion_id, round(intensity, 2), tuple(sorted(pose.items())))
        if signature != self._last_signature:
            self.engine.changed()
            self._last_signature = signature
        frame = SimpleNamespace(
            face=face,
            pose=pose,
            base_mood=str(reaction.get("base_mood") or emotion_id),
            active=emotion_id != "neutral" and intensity >= float(self.library.rules.get("min_visible_intensity", 6)),
            dominant=emotion_id,
            members=[(emotion, intensity, 1.0)],
            speaking=self._speaking,
            listening=self._listening,
        )
        self._last_frame = frame
        return frame
