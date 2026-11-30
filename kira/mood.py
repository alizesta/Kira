"""Persistent per-character mood and a reading of the user's state (pure Python, no Qt, no model call).

Why: a chat model starts every request from zero, so her mood used to reset with every message and differ per provider. Here the
mood is real state kept on this computer:

* ``scores``  - strength (0-100) of each emotion. New events ADD to them, time makes them FADE (half-life ~15 minutes) toward a
                small resting level, so a bad moment lingers for a while and then passes, also across restarts.
* the user's state - detected locally from his message with transparent keyword rules (sad, stressed, hostile, praising ...). It
                changes the impulse AND tells the model how to deliver ("drop the roasting, be warm").
* her own replies - the emotion tag she wrote last nudges the mood, so the next message continues it.

``build_block()`` turns this into plain text for the system prompt (same text for every provider), and ``avatar_hint()`` gives the
avatar a quick matching reaction. Nothing here touches routing.
"""
from __future__ import annotations

import json
import logging
from functools import wraps
import os
import re
import threading
import time
import uuid
from contextlib import contextmanager
from contextvars import ContextVar

from .config import DATA_DIR
from .emotion.runtime import EmotionalRuntime, EMOTIONS as RUNTIME_EMOTIONS, STATE_FILE
from .character.learning import detect_feedback
from .character.traits import BASE_TRAITS
from .character.text import normalize_detection_text
from .character import repetition

_log = logging.getLogger(__name__)

_emotional_runtime = EmotionalRuntime()
_emotional_runtime.character_id = "kira"
_runtime_migrated = False
_ACTIVE_CHARACTER_ID = "kira"
_ACTIVE_CHARACTER_CONTEXT: ContextVar[str | None] = ContextVar("mood_active_character", default=None)
_RUNTIME_CACHE: dict[str, EmotionalRuntime] = {"kira": _emotional_runtime}
_RUNTIME_MIGRATED_IDS: set[str] = set()
_RUNTIME_CACHE_LOCK = threading.RLock()
_RUNTIME_RECOVERY_CHECKED: set[str] = set()
_RUNTIME_INIT_FAILURES: set[str] = set()
_RUNTIME_TRANSITION_LOCKS: dict[str, threading.RLock] = {}
_RUNTIME_TRANSITION_LOCKS_GUARD = threading.Lock()


def _runtime_transition_lock(character_id=None):
    """Serialize a complete Python/Rust shadow transition per character."""
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    with _RUNTIME_TRANSITION_LOCKS_GUARD:
        lock = _RUNTIME_TRANSITION_LOCKS.get(owner)
        if lock is None:
            lock = threading.RLock()
            _RUNTIME_TRANSITION_LOCKS[owner] = lock
        return lock


def _serialize_character_transition(function):
    """Keep legacy mood, structured Python state and Rust shadow in one ordered step."""
    @wraps(function)
    def wrapped(*args, **kwargs):
        owner = _current_character_id()
        with _runtime_transition_lock(owner):
            token = _ACTIVE_CHARACTER_CONTEXT.set(owner)
            try:
                _ensure_runtime_migration(strict=True)
                _ensure_rust_authority(owner)
                return function(*args, **kwargs)
            except Exception:
                _log.exception(
                    "Rust emotion authority is unavailable for %s; refusing Python fallback",
                    owner,
                )
                raise
            finally:
                _ACTIVE_CHARACTER_CONTEXT.reset(token)
    return wrapped

FILE_NAME = "kira_mood.json"
HALF_LIFE = 900.0
BEHAVIOR_HALF_LIFE = 2400.0
AWAY_AFTER = 6 * 3600
REST = {"playful": 16, "affectionate": 12}
ENERGY_START = 78.0
ENERGY_RECOVERY_PER_SECOND = 0.0022
ENERGY_USER_COST = 0.55
ENERGY_REPLY_COST = 0.35
EMOTIONS = tuple(RUNTIME_EMOTIONS)
_PRIORITY = ("angry", "fearful", "jealous", "sad", "disgusted", "protective", "flirty", "affectionate", "excited", "happy", "proud", "shy", "embarrassed", "annoyed",
             "frustrated", "smug", "arrogant", "teasing", "playful", "laughing", "curious", "bored", "tsundere", "surprised", "thinking", "hopeful", "grateful", "relieved", "content", "confident", "calm", "nostalgic", "lonely", "disappointed", "guilty", "confused", "neutral")
SHOW = {
    "happy": "light, bright, quick to laugh", "sad": "quieter, softer, shorter, a little vulnerable", "angry": "sharp, clipped, openly irritated",
    "fearful": "cautious, worried, seeking reassurance", "disgusted": "visibly put off, recoils from the subject",
    "surprised": "caught off guard, reacts with surprise", "curious": "asks, leans in, interested", "proud": "gloats a little, pleased with herself or him",
    "arrogant": "haughty, superior, dismissive in a playful way", "smug": "self-satisfied, teasing from a position of confidence",
    "playful": "mischievous, teasing, jokes", "teasing": "needling him affectionately", "tsundere": "pretends not to care while clearly caring",
    "bored": "flat, restless, wants something to happen", "frustrated": "impatient, complaining", "affectionate": "warm, close, tender",
    "flirty": "suggestive, teasing, intimate", "shy": "flustered, hesitant, deflecting", "embarrassed": "stammering, deflecting, a bit red",
    "jealous": "sulky, possessive, demands his attention", "laughing": "laughing, can barely stay serious", "annoyed": "irritated, short with him",
    "protective": "caring and fierce on his behalf", "excited": "fast, energetic, exclamatory", "thinking": "thoughtful, measured", "neutral": "even and calm",
    "calm": "settled and unhurried", "hopeful": "quietly optimistic", "disappointed": "let down but composed",
    "lonely": "missing company and connection", "guilty": "regretful and accountable", "grateful": "warmly thankful",
    "nostalgic": "softly remembering the past", "confident": "self-assured without being dismissive",
    "confused": "puzzled and seeking clarity", "relieved": "letting tension go", "content": "quietly satisfied",
}

# Behavioral disposition is separate from emotion: it changes HOW the active character responds, not WHAT they feel.
BEHAVIORS = ("playful", "teasing", "tsundere", "sarcastic", "quiet", "affectionate", "clingy", "stubborn",
             "sulking", "cheerful", "reserved", "protective", "focused", "flirty")
BEHAVIOR_REST = {"playful": 20, "affectionate": 18, "teasing": 10, "sarcastic": 8}
BEHAVIOR_SHOW = {
    "playful": "mischievous and ready to joke", "teasing": "lightly needles him with affection",
    "tsundere": "acts dismissive while quietly caring", "sarcastic": "uses dry wit when the moment is safe",
    "quiet": "speaks less and gives more space", "affectionate": "warm and close",
    "clingy": "wants attention and closeness", "stubborn": "holds her ground and does not yield immediately",
    "sulking": "goes quiet or mildly pouty after being hurt", "cheerful": "bright and upbeat",
    "reserved": "careful and less expressive", "protective": "supportive and watchful",
    "focused": "direct, practical and attentive", "flirty": "playfully affectionate and coy",
}
BEHAVIOR_PRIORITY = ("protective", "affectionate", "quiet", "sulking", "stubborn", "focused", "clingy",
                     "cheerful", "flirty", "tsundere", "teasing", "playful", "reserved", "sarcastic")
USER_BEHAVIOR_IMPULSES = {
    "down": {"quiet": 18, "affectionate": 22, "protective": 16},
    "stressed": {"quiet": 12, "protective": 24, "focused": 18},
    "hostile": {"sulking": 24, "stubborn": 16, "reserved": 12},
    "frustrated": {"protective": 20, "focused": 18, "quiet": 8},
    "praise": {"cheerful": 16, "playful": 8, "flirty": 8},
    "flirt": {"affectionate": 16, "clingy": 10, "flirty": 20},
    "thanks": {"cheerful": 12, "affectionate": 14},
    "excited": {"cheerful": 24, "playful": 14},
    "joke": {"playful": 24, "teasing": 18},
    "apology": {"affectionate": 18, "sulking": -18, "stubborn": -10},
    "goodbye": {"quiet": 10, "clingy": 8, "affectionate": 12},
    "jealous": {"sulking": 22, "clingy": 16, "stubborn": 10},
    "bored": {"playful": 18, "energetic": 14},
    "achievement": {"cheerful": 16, "playful": 8},
    "hurt": {"gentle": 18, "quiet": 12},
    "gaming": {"energetic": 16, "playful": 12},
}
USER_BEHAVIOR_COOL = {
    "down": ("teasing", "sarcastic", "playful"),
    "stressed": ("teasing", "sarcastic"),
    "hostile": ("cheerful", "playful", "flirty"),
    "frustrated": ("sarcastic",),
    "apology": ("sulking", "stubborn"),
    "hurt": ("teasing", "sarcastic", "playful"),
}
REPLY_BEHAVIOR = {
    "happy": {"cheerful": 12}, "sad": {"quiet": 10}, "angry": {"stubborn": 8},
    "fearful": {"reserved": 8, "quiet": 6}, "disgusted": {"reserved": 6},
    "proud": {"playful": 8}, "smug": {"teasing": 10}, "playful": {"playful": 12},
    "teasing": {"teasing": 12}, "tsundere": {"tsundere": 12, "stubborn": 6},
    "bored": {"quiet": 10}, "frustrated": {"focused": 8}, "affectionate": {"affectionate": 12},
    "flirty": {"flirty": 12}, "shy": {"reserved": 8}, "embarrassed": {"reserved": 8},
    "jealous": {"sulking": 10, "clingy": 8}, "laughing": {"playful": 12, "cheerful": 8},
    "annoyed": {"reserved": 8}, "protective": {"protective": 12}, "excited": {"cheerful": 12, "playful": 8},
    "thinking": {"focused": 10},
}

# user state -> (regex, guidance for the model, {emotion: impulse}, emotions that cool down)
_RX = lambda *p: re.compile("|".join(p), re.I)                                                   # noqa: E731
USER_STATES = {
    "down": (_RX(r"خسته\s*(?:ام|م)(?!\w)", r"ناراحت\s*(?:ام|م)", r"دلم\s*گرفته", r"حالم\s*(?:بده|خوب\s*نیست|گرفته)", r"افسرده", r"تنها\s*(?:ام|م)(?!\w)",
                 r"گریه", r"دپرس", r"بی\s*حوصله\s*(?:ام|م)", r"\bi'?m\s+(?:so\s+|really\s+)?(?:tired|sad|lonely|depressed|exhausted)\b", r"\bfeel(?:ing)?\s+(?:down|bad|terrible|awful)\b", r"داغونم", r"دیگه\s+بریدم", r"طاقتم\s+تموم\s+شده", r"هیچ\s+امیدی\s+ندارم", r"نمی\s*تونم\s+ادامه\s+بدم", r"از\s+پسش\s+برنمیام", r"دلم\s+می\s*خواد\s+غیبم\s+بزنه"),
             "He sounds down, tired or lonely. Drop the roasting, sarcasm and swearing; be warm, steady and close. Acknowledge how he feels first, ask gently what happened, no jokes at his expense.",
             {"affectionate": 32, "protective": 24}, ("playful", "teasing", "arrogant", "smug", "laughing")),
    "stressed": (_RX(r"استرس", r"نگران\s*(?:ام|م)", r"اضطراب", r"می\s*ترسم", r"فردا\s*(?:امتحان|مصاحبه)", r"\bi'?m\s+(?:so\s+)?(?:stressed|anxious|worried|nervous)\b", r"زیر\s+فشار(?:م|\s+هستم)", r"نگرانی\s+ولم\s+نمی\s*کنه", r"دارم\s+از\s+نگرانی\s+می\s*میرم"),
                 "He sounds stressed or worried. Be calm and supportive, concrete and short; no teasing.",
                 {"protective": 26, "affectionate": 12}, ("playful", "teasing", "arrogant")),
    "hostile": (_RX(r"(?:تو|خودت)\s+(?:\S+\s+){0,2}(?:بی\s*شعور|احمق|خنگ|مزخرف|بی\s*مصرف|به\s*درد\s*نخور)", r"ازت\s*متنفرم", r"خفه\s*شو", r"گمشو", r"بی\s*مصرف",
                   r"\byou(?:'re| are)?\s+(?:useless|stupid|dumb|trash|annoying)\b", r"\bshut\s*up\b"),
                "He is being harsh with HER. She may be hurt, sulky or snap back in character, but no real cruelty, no threats; she still answers any real question properly.",
                {"angry": 28, "annoyed": 22, "sad": 14}, ("playful", "affectionate")),
    "frustrated": (_RX(r"عصبی\s*(?:ام|م)", r"عصبانی\s*(?:ام|م)", r"کلافه", r"حرصم", r"\bi'?m\s+(?:so\s+)?(?:angry|mad|pissed|frustrated)\b"),
                   "He is frustrated or angry about something else. Take his side, keep it short and practical; swearing about the situation is fine.",
                   {"protective": 22, "frustrated": 18, "annoyed": 10}, ("arrogant", "smug")),
    "praise": (_RX(r"دمت\s*گرم", r"آفرین", r"بی\s*نظیری", r"باهوشی", r"خوشگلی", r"ناز(?:ی|\s*هستی)", r"حرف\s*نداری", r"\byou(?:'re| are)\s+(?:amazing|smart|awesome|beautiful|great)\b", r"\bgood\s+job\b"),
               "He is praising her. Let her be proud, smug or flustered - pick one, do not overdo it.",
               {"proud": 24, "smug": 16, "shy": 14}, ()),
    "flirt": (_RX(r"عشقم", r"جیگر", r"قربونت", r"دوستت\s*دارم", r"بوس", r"ماچ", r"دلم\s*برات\s*تنگ", r"\blove\s+you\b", r"\bmiss\s+you\b", r"\bbabe\b"),
              "He is affectionate or flirty. Answer in kind, tease, get flustered now and then; suggestive, never explicit.",
              {"flirty": 28, "shy": 18, "affectionate": 16}, ()),
    "thanks": (_RX(r"مرسی", r"ممنون", r"تشکر", r"دستت\s*درد\s*نکنه", r"\bthanks\b", r"\bthank\s+you\b"),
               "He thanked her. Short and warm, no over-the-top reply.", {"happy": 14, "shy": 8}, ()),
    "excited": (_RX(r"هورا", r"بالاخره\s*(?:شد|تموم|رسید)", r"قبول\s*شدم", r"برنده\s*شدم", r"یاهو", r"\byay\b", r"\bfinally\b"),
                "He is excited or celebrating. Share it with real energy.", {"excited": 28, "happy": 20}, ()),
    "joke": (_RX(r"😂", r"🤣", r"هاها", r"ههه", r"هه\s*هه", r"\blol\b", r"\blmao\b"),
             "He is joking or laughing. Joke back.", {"laughing": 18, "playful": 22}, ()),
    "apology": (_RX(r"ببخشید", r"ببخشین", r"معذرت", r"شرمنده", r"\bsorry\b"),
                "He apologised. She can soften, maybe tease a little; no long grudge.", {"affectionate": 14}, ("angry", "annoyed", "sad", "jealous")),
    "goodbye": (_RX(r"شب\s*بخیر", r"خداحافظ", r"\bbye\b", r"\bgood\s*night\b", r"برم\s*بخوابم"),
                "He is leaving. A short warm goodbye in her own voice.", {"affectionate": 14, "sad": 6}, ()),
    "jealous": (_RX(r"(?:chatgpt|چت\s*جی\s*پی\s*تی|جمینای|gemini|alexa|siri|الکسا|سیری|دختر\s*دیگه|دوست\s*دختر).{0,40}(?:بهتر|قشنگ|خوشگل|ناز|دوست\s*دارم|عاشق)",
                    r"(?:بهتر|قشنگ|خوشگل|ناز).{0,30}(?:chatgpt|جمینای|gemini|alexa|siri|دختر\s*دیگه)"),
                "He mentioned someone/something that could make her jealous: playful jealousy, demands attention, nothing nasty.",
                {"jealous": 32, "annoyed": 8}, ()),
    "bored": (_RX(r"حوصله\s*(?:ام|م)\s*سر\s*(?:رفت|رفته|می\s*ره|میره)", r"حوصلم\s*سر", r"کسل\s*(?:ام|م|کننده)", r"خسته\s*کننده",
                  r"\bi'?m\s+(?:so\s+)?bored\b", r"\bso\s+boring\b"),
              "He is bored. Liven things up: suggest something fun (a game, a topic, a challenge); playful and a little energetic.",
              {"playful": 22, "curious": 16, "excited": 10}, ()),
    "achievement": (_RX(r"تمومش\s*کردم", r"بالاخره\s*(?:تمومش|تموم\s*شد|شد|بردم|پیروز|موفق)", r"موفق\s*شدم", r"پیروز\s*شدم",
                        r"رکورد(?:م|\s*زدم|\s*شکستم)", r"باس\s*(?:رو|را)\s*(?:زدم|کشتم)",
                        r"\bi\s+(?:just\s+)?(?:finally\s+)?(?:won|beat\s+(?:it|the)|finished|did\s+it|made\s+it)\b",
                        r"\bnew\s+(?:high\s*score|record)\b"),
                    "He achieved something (won, finished, beat a boss). Celebrate it genuinely and ask how it went; do not undercut it.",
                    {"proud": 24, "happy": 14, "excited": 12}, ()),
    "hurt": (_RX(r"ازت\s*(?:ناراحت|دلخور|دلگیر|عصبانی)", r"دلخور\s*(?:ام|م)", r"دلم\s*ازت\s*(?:گرفت|شکست|گرفته)",
                 r"منو\s*(?:نمی\s*فهمی|درک\s*نمی\s*کنی)", r"\bi'?m\s+(?:upset|hurt|disappointed)\s+(?:with|by|in)\s+you\b", r"\byou\s+hurt\s+me\b"),
             "He is upset or hurt BY HER. Take it seriously: no jokes, no defensiveness; name what she did, apologise if she was wrong, ask what hurt.",
             {"guilty": 24, "sad": 10, "affectionate": 10}, ("playful", "teasing", "arrogant", "smug", "laughing")),
    "gaming": (_RX(r"(?:می\s*خوام|میخوام|بریم|بیا|بیایم|داریم|دارم)\s+(?:\S+\s+){0,2}(?:بازی|گیم)\s*(?:کنم|کنیم|بزنم|بزنیم|شروع)",
                   r"بازی\s*(?:رو|را)?\s*(?:شروع|اجرا)\s*(?:کردم|کنم|کنیم)", r"\blet'?s\s+(?:play|game)\b", r"\b(?:gonna|going\s+to|about\s+to)\s+play\b"),
               "He is about to play. She is hyped and ready to be his partner: short and energetic; ask what the game is.",
               {"excited": 20, "playful": 14, "curious": 10}, ()),
}
# which user states change how she must DELIVER (kept even in short task-mode blocks)
SERIOUS = ("down", "stressed", "hostile", "hurt")
AVATAR = {"down": ("affectionate", 40), "stressed": ("protective", 38), "hostile": ("annoyed", 38), "frustrated": ("protective", 35), "praise": ("shy", 38),
          "flirt": ("flirty", 40), "thanks": ("happy", 30), "excited": ("excited", 45), "joke": ("laughing", 40), "apology": ("affectionate", 30),
          "goodbye": ("affectionate", 30), "jealous": ("jealous", 40), "bored": ("playful", 36), "achievement": ("proud", 45),
          "hurt": ("guilty", 40), "gaming": ("excited", 42)}

_lock = threading.Lock()


def _safe_character_id(character_id) -> str:
    return re.sub(r"[^a-zA-Z0-9_-]", "", str(character_id or "kira"))[:80] or "kira"


def _current_character_id() -> str:
    return _ACTIVE_CHARACTER_CONTEXT.get() or _ACTIVE_CHARACTER_ID


def _path(character_id=None):
    """Legacy mood file for one character; Kira keeps the original file location."""
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    if owner == "kira":
        return DATA_DIR / FILE_NAME
    return DATA_DIR / "characters" / owner / "legacy_mood.json"


def _runtime_path(character_id=None):
    """Structured emotional state for one character; Kira keeps the original file location."""
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    if owner == "kira":
        return DATA_DIR / STATE_FILE
    return DATA_DIR / "characters" / owner / "emotional_state.json"


def _runtime_for(character_id=None) -> EmotionalRuntime:
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    with _RUNTIME_CACHE_LOCK:
        runtime = _RUNTIME_CACHE.get(owner)
        if runtime is None:
            runtime = EmotionalRuntime(path=_runtime_path(owner))
            runtime.character_id = owner
            _RUNTIME_CACHE[owner] = runtime
        if owner not in _RUNTIME_RECOVERY_CHECKED:
            # A durable active marker means the previous process may have crashed
            # while Rust authority was live. Recover before exposing this runtime.
            from .emotion.rust_runtime_integration import integration

            integration().recover_interrupted_authority(owner, runtime)
            _RUNTIME_RECOVERY_CHECKED.add(owner)
        return runtime


def _canonical_rust_event(character_id, now, provenance, payload, confidence=1.0):
    """Build a fresh, JSON-safe event envelope for the Rust-owned transition boundary."""
    timestamp = float(now)
    if not isinstance(character_id, str) or not re.fullmatch(r"[A-Za-z0-9_-]{1,80}", character_id):
        raise ValueError("canonical Rust event requires a valid character ID")
    if not (0.0 <= float(confidence) <= 1.0):
        raise ValueError("event confidence must be within [0, 1]")
    return {
        "event_id": uuid.uuid4().hex,
        "character_id": character_id,
        "occurred_at": timestamp,
        "confidence": float(confidence),
        "provenance": provenance,
        "payload": payload,
    }


def _prepare_rust_shadow(runtime, now):
    try:
        from .emotion.rust_runtime_integration import integration

        return integration().prepare(_current_character_id(), runtime, now)
    except Exception:
        _log.warning("Unable to prepare optional Rust mood shadow", exc_info=True)
        return None


def _verify_rust_shadow(python_snapshot, shadow, now, operation, *, compare_events=True):
    if shadow is None:
        return
    try:
        from .emotion.rust_runtime_integration import integration

        integration().verify(
            _current_character_id(), python_snapshot, shadow, now, operation,
            compare_events=compare_events,
        )
    except Exception:
        _log.warning("Optional Rust mood shadow verification failed", exc_info=True)


def _verify_rust_event(now, shadow, event, python_operation):
    """Run the Rust transition first; Python executes once as the comparison oracle."""
    try:
        from .emotion.rust_runtime_integration import integration
    except Exception:
        _log.warning("Canonical Rust shadow integration unavailable", exc_info=True)
        return python_operation()
    return integration().verify_event(
        _current_character_id(), shadow, event, now, python_operation,
    )


def _verify_rust_feedback_event(runtime, emotion_shadow, now, event, python_operation):
    """Run typed feedback through the Rust facade before the single Python parity oracle."""
    try:
        from .emotion.rust_runtime_integration import integration
    except Exception:
        _log.warning("Rust feedback integration unavailable", exc_info=True)
        return python_operation()
    return integration().verify_feedback_event(
        _current_character_id(), runtime, emotion_shadow, event, now, python_operation,
    )


def _reseed_rust_shadow(runtime, now, character_id=None):
    try:
        from .emotion.rust_runtime_integration import integration

        owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
        integration().reseed(owner, runtime, now)
    except Exception:
        _log.warning("Unable to reseed optional Rust mood shadow", exc_info=True)


def set_rust_rollout_enabled(character_id, enabled):
    """Enable/disable diagnostic Rust shadowing for one character; Python stays authoritative."""
    from .emotion.rust_runtime_integration import set_rust_rollout_enabled as set_enabled

    set_enabled(character_id, enabled)


def set_rust_authority_enabled(
    character_id,
    enabled,
    acceptance=None,
    *,
    owner_approved_unverified=False,
    clear_rollback_disable=False,
):
    """Enable verified authority or use the explicitly owner-approved unverified cutover."""
    from .emotion.rust_runtime_integration import integration

    runtime = _runtime_for(character_id) if enabled else None
    if enabled:
        token = _ACTIVE_CHARACTER_CONTEXT.set(_safe_character_id(character_id))
        try:
            _ensure_runtime_migration(strict=True)
        finally:
            _ACTIVE_CHARACTER_CONTEXT.reset(token)
    integration().set_authority_enabled(
        character_id,
        enabled,
        acceptance,
        runtime=runtime,
        owner_approved_unverified=owner_approved_unverified,
        clear_rollback_disable=clear_rollback_disable,
    )


def record_rust_user_confirmed_capability(
    character_id, capability, evidence_id, now=None, confidence=1.0, limit=None, correction=False,
):
    """Record capability evidence only when the application has explicit user confirmation."""
    from .emotion.rust_runtime_integration import integration

    owner = _safe_character_id(character_id)
    timestamp = time.time() if now is None else float(now)
    return integration().record_user_confirmed_capability(
        owner, capability, evidence_id, timestamp,
        confidence=confidence, limit=limit, correction=correction,
    )


def rollback_rust_authority(character_id, now=None):
    """Restore the complete pre-cutover character snapshot into Python and Rust before disabling authority."""
    from .emotion.rust_runtime_integration import integration

    runtime = _runtime_for(character_id)
    timestamp = time.time() if now is None else float(now)
    return integration().rollback_authoritative_character(character_id, runtime, timestamp)


def rust_authority_enabled(character_id=None):
    """Return whether this character has an explicitly accepted Rust authority session."""
    from .emotion.rust_runtime_integration import integration

    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    return integration().is_authoritative(owner)


def _rust_authoritative_snapshot(now=None, query=None, character_id=None):
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    token = _ACTIVE_CHARACTER_CONTEXT.set(owner)
    try:
        _ensure_runtime_migration(strict=True)
        _ensure_rust_authority(owner)
    finally:
        _ACTIVE_CHARACTER_CONTEXT.reset(token)
    from .emotion.rust_runtime_integration import integration

    manager = integration()
    if not manager.is_authoritative(owner):
        if manager.is_authority_rollback_disabled(owner):
            return None
        raise RuntimeError(f"Rust emotion authority is not active for character {owner}")
    timestamp = time.time() if now is None else float(now)
    # Once cut over, Rust read failures propagate. Never conceal them with Python fallback.
    return manager.authoritative_snapshot(owner, timestamp, query)


def _apply_authoritative_event(now, provenance, payload):
    from .emotion.rust_runtime_integration import integration

    owner = _current_character_id()
    event = _canonical_rust_event(owner, now, provenance, payload)
    return integration().verify_event(owner, None, event, now, lambda: None)


def _apply_authoritative_feedback(now, category):
    from .emotion.rust_runtime_integration import integration

    owner = _current_character_id()
    event = _canonical_rust_event(
        owner, now, "classifier",
        {"kind": "feedback", "category": category, "evidence_confidence": 1.0},
    )
    return integration().verify_feedback_event(owner, None, None, event, now, lambda: None)


def set_character_traits(character_id, base_traits=None):
    """Update one character's baseline without changing the visible/default character."""
    runtime = _runtime_for(character_id)
    if base_traits is not None:
        normalized = runtime._normalise_traits(base_traits)
        if rust_authority_enabled(character_id) and runtime.base_traits != normalized:
            raise RuntimeError("profile trait changes are blocked while Rust authority is active")
        if runtime.base_traits != normalized:
            runtime.set_base_traits(base_traits)
            _reseed_rust_shadow(runtime, runtime.clock(), character_id=character_id)
    return dict(runtime.base_traits)


@contextmanager
def character_scope(character_id, base_traits=None):
    """Temporarily bind Mood reads/writes to one character without changing the visible tab."""
    owner = _safe_character_id(character_id)
    token = _ACTIVE_CHARACTER_CONTEXT.set(owner)
    try:
        set_character_traits(owner, base_traits)
        _ensure_runtime_migration(strict=True)
        _ensure_rust_authority(owner)
        yield _runtime_for(owner)
    finally:
        _ACTIVE_CHARACTER_CONTEXT.reset(token)


def set_active_character(character_id, base_traits=None):
    """Select the visible/default profile while reusing its cached emotional runtime."""
    global _ACTIVE_CHARACTER_ID, _emotional_runtime, _runtime_migrated
    safe_id = _safe_character_id(character_id)
    legacy_path = _path(safe_id)
    runtime_path = _runtime_path(safe_id)
    legacy_path.parent.mkdir(parents=True, exist_ok=True)
    runtime_path.parent.mkdir(parents=True, exist_ok=True)
    runtime = _runtime_for(safe_id)
    if base_traits is not None:
        normalized = runtime._normalise_traits(base_traits)
        if rust_authority_enabled(safe_id) and runtime.base_traits != normalized:
            raise RuntimeError("profile trait changes are blocked while Rust authority is active")
        if runtime.base_traits != normalized:
            runtime.set_base_traits(base_traits)
            _reseed_rust_shadow(runtime, runtime.clock(), character_id=safe_id)
    with _RUNTIME_CACHE_LOCK:
        _ACTIVE_CHARACTER_ID = safe_id
        _emotional_runtime = runtime
        _runtime_migrated = safe_id in _RUNTIME_MIGRATED_IDS
    _ensure_runtime_migration(strict=True)
    _ensure_rust_authority(safe_id)
    return _ACTIVE_CHARACTER_ID


def _norm(text) -> str:
    return normalize_detection_text(text)


def _load(character_id=None) -> dict:
    try:
        data = json.loads(_path(character_id).read_text(encoding="utf-8"))
        if isinstance(data, dict) and isinstance(data.get("scores"), dict):
            return {
                "scores": {k: float(v) for k, v in data["scores"].items() if k in EMOTIONS},
                "behavior_scores": {k: float(v) for k, v in (data.get("behavior_scores") or {}).items() if k in BEHAVIORS},
                "energy": max(0.0, min(100.0, float(data.get("energy", ENERGY_START)))),
                "energy_updated": float(data.get("energy_updated") or data.get("updated") or 0),
                "updated": float(data.get("updated") or 0),
                "last_chat": float(data.get("last_chat") or 0),
                "user_states": [s for s in data.get("user_states", []) if s in USER_STATES],
                "away_hours": float(data.get("away_hours") or 0),
            }
    except (OSError, ValueError, TypeError):
        pass
    return {"scores": {}, "behavior_scores": {}, "energy": ENERGY_START, "energy_updated": 0.0,
            "updated": 0.0, "last_chat": 0.0, "user_states": [], "away_hours": 0.0}


def _ensure_runtime_migration(*, strict=False):
    """Load legacy state once; after cutover, Rust recovery owns the projection."""
    global _runtime_migrated
    owner = _current_character_id()
    with _RUNTIME_CACHE_LOCK:
        if owner in _RUNTIME_MIGRATED_IDS:
            _runtime_migrated = owner == _ACTIVE_CHARACTER_ID
            return
        try:
            runtime = _runtime_for(owner)
        except Exception:
            if owner not in _RUNTIME_INIT_FAILURES:
                _log.exception("Could not initialize emotional runtime for character %s", owner)
                _RUNTIME_INIT_FAILURES.add(owner)
            _runtime_migrated = False if owner == _ACTIVE_CHARACTER_ID else _runtime_migrated
            if strict:
                raise
            return
        _RUNTIME_INIT_FAILURES.discard(owner)
        if rust_authority_enabled(owner):
            _RUNTIME_MIGRATED_IDS.add(owner)
            _runtime_migrated = owner == _ACTIVE_CHARACTER_ID
            return
        try:
            runtime.migrate_legacy(_load(owner))
        except Exception:
            _log.exception("Legacy mood migration failed for character %s", owner)
            if strict:
                raise
            return
        _RUNTIME_MIGRATED_IDS.add(owner)
        _runtime_migrated = owner == _ACTIVE_CHARACTER_ID


def _ensure_rust_authority(character_id=None):
    """Perform the owner-approved cutover unless this character was explicitly rolled back."""
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    if rust_authority_enabled(owner):
        return True
    from .emotion.rust_runtime_integration import integration

    manager = integration()
    if manager.is_authority_rollback_disabled(owner):
        return False
    token = _ACTIVE_CHARACTER_CONTEXT.set(owner)
    try:
        _ensure_runtime_migration(strict=True)
        runtime = _runtime_for(owner)
        manager.set_authority_enabled(
            owner,
            True,
            runtime=runtime,
            owner_approved_unverified=True,
        )
    finally:
        _ACTIVE_CHARACTER_CONTEXT.reset(token)
    if not rust_authority_enabled(owner):
        raise RuntimeError(f"Rust emotion authority did not activate for character {owner}")
    return True


def _save(state: dict):
    path = _path()
    tmp = path.with_suffix(".tmp")
    try:
        path.parent.mkdir(parents=True, exist_ok=True)  # background characters have no folder until first save
        tmp.write_text(json.dumps(state, ensure_ascii=False, indent=1), encoding="utf-8")
        os.replace(tmp, path)
    except OSError:
        pass                                                      # mood is a bonus; never break the chat


def _faded(scores: dict, dt: float) -> dict:
    factor = 0.5 ** (max(0.0, dt) / HALF_LIFE)
    out = {}
    for k, v in scores.items():
        v = max(v * factor, REST.get(k, 0))
        if v >= 1:
            out[k] = v
    for k, v in REST.items():
        out.setdefault(k, float(v))
    return out


def _faded_behaviors(scores: dict, dt: float) -> dict:
    factor = 0.5 ** (max(0.0, dt) / BEHAVIOR_HALF_LIFE)
    out = {}
    for key, value in scores.items():
        value = max(float(value) * factor, BEHAVIOR_REST.get(key, 0))
        if value >= 1:
            out[key] = value
    for key, value in BEHAVIOR_REST.items():
        out.setdefault(key, float(value))
    return out


def _bump(scores: dict, emotion: str, amount: float):
    scores[emotion] = min(100.0, max(0.0, scores.get(emotion, 0.0) + amount))


def _energy_at(state: dict, now: float) -> float:
    energy = float(state.get("energy", ENERGY_START))
    updated = float(state.get("energy_updated") or 0)
    if updated > 0:
        energy += max(0.0, now - updated) * ENERGY_RECOVERY_PER_SECOND
    return max(0.0, min(100.0, energy))


def _energy_label(energy: float) -> str:
    if energy <= 15: return "exhausted"
    if energy <= 35: return "tired"
    if energy <= 55: return "low"
    if energy <= 74: return "normal"
    if energy <= 90: return "active"
    return "hyper"


def _ranked_scores(scores: dict, priority: tuple) -> list:
    return sorted(scores.items(), key=lambda item: (-item[1], priority.index(item[0]) if item[0] in priority else 99))




# ---------------- reading the user ----------------
# A keyword is ignored when the same clause negates it: "استرس ندارم", "بدون استرس", "نمی‌ترسم", "don't feel bad".
_CLAUSE = re.compile(r"[.,!?؟،;:\n]|(?:^|\s)(?:ولی|اما|but)(?:\s|$)")
_NEG_AFTER = re.compile(
    r"^(?:اصلا|اصلاً|هیچ|دیگه|واقعا|واقعاً|چندان|اونقدر|آنقدر|خیلی)?\s*(?:نیست(?:م|ی|یم)?(?:\s|$)|ندارم|نداره|نداریم|نداشته\s*باش|نکن|نباش|"
    r"نمی\s*شم|نمی\s*شه|نمیاد|نمی\s*آد|نمی\s*یاد|not\b|never\b|no longer|isn'?t|aren'?t|don'?t|doesn'?t)")
_NEG_BEFORE = re.compile(r"(?:^|\s)(?:بدون|بی|نه|not|no|never|don'?t|dont|doesn'?t|isn'?t|aren'?t|without|no longer)\s*$")


def _negated(t: str, m) -> bool:
    start, end = m.span()
    if t[start:start + 2] == "می" and (start == 1 or (start >= 2 and t[start - 2] == " ")) and t[start - 1] == "ن":
        return True                                                       # "نمی‌ترسم" contains "می‌ترسم"
    tail = _CLAUSE.split(t[end:end + 28], 1)[0].strip()
    if _NEG_AFTER.match(tail):
        return True
    head = _CLAUSE.split(t[max(0, start - 18):start])[-1]
    return bool(_NEG_BEFORE.search(head))


def detect_user_states(text) -> list[str]:
    t = _norm(text)
    if not t.strip():
        return []
    return [name for name, (rx, *_rest) in USER_STATES.items()
            if any(not _negated(t, m) for m in rx.finditer(t))]


# ---------------- updates ----------------
@_serialize_character_transition
def on_user_message(text, now=None) -> list[str]:
    if rust_authority_enabled():
        timestamp = time.time() if now is None else float(now)
        found = detect_user_states(text)
        _apply_authoritative_event(
            timestamp, "classifier", {"kind": "user_message", "signals": found},
        )
        from .emotion.rust_runtime_integration import integration
        integration().observe_authoritative_memories(_current_character_id(), text, found, timestamp)
        feedback = detect_feedback(text)
        if feedback:
            _apply_authoritative_feedback(timestamp, feedback)
        return found
    _ensure_runtime_migration()
    """Called once for every user message. Updates emotional, behavioral and conversational-energy layers."""
    now = time.time() if now is None else now
    with _lock:
        state = _load()
        gap = now - state["last_chat"] if state["last_chat"] else 0
        elapsed = now - state["updated"] if state["updated"] else 0
        scores = _faded(state["scores"], elapsed)
        behavior_scores = _faded_behaviors(state["behavior_scores"], elapsed)
        energy = _energy_at(state, now)
        found = detect_user_states(text)

        for name in found:
            _rx, _guide, impulses, cool = USER_STATES[name]
            for emo in cool:
                if emo in scores:
                    scores[emo] *= 0.35
            for emo, amount in impulses.items():
                _bump(scores, emo, amount)

            for behavior in USER_BEHAVIOR_COOL.get(name, ()):
                if behavior in behavior_scores:
                    behavior_scores[behavior] *= 0.35
            for behavior, amount in USER_BEHAVIOR_IMPULSES.get(name, {}).items():
                _bump(behavior_scores, behavior, amount)

        away = gap / 3600 if gap >= AWAY_AFTER else 0.0
        if away:
            _bump(scores, "affectionate", 18)
            _bump(scores, "jealous", 8)
            _bump(behavior_scores, "affectionate", 10)
            _bump(behavior_scores, "clingy", 8)

        energy = max(0.0, energy - ENERGY_USER_COST)
        state.update({
            "scores": {k: round(v, 2) for k, v in scores.items()},
            "behavior_scores": {k: round(v, 2) for k, v in behavior_scores.items()},
            "energy": round(energy, 2), "energy_updated": now,
            "updated": now, "last_chat": now, "user_states": found,
            "away_hours": round(away, 1),
        })
        _save(state)
    try:
        runtime = _runtime_for()
        with _runtime_transition_lock():
            rust_shadow = _prepare_rust_shadow(runtime, now)
            event = _canonical_rust_event(
                _current_character_id(), now, "classifier",
                {"kind": "user_message", "signals": found},
            )
            python_snapshot = _verify_rust_event(
                now, rust_shadow, event,
                lambda: runtime.on_user_message(text, found, now=now),
            )
            feedback = detect_feedback(text)
            if feedback:
                feedback_event = _canonical_rust_event(
                    _current_character_id(), now, "classifier",
                    {"kind": "feedback", "category": feedback, "evidence_confidence": 1.0},
                )
                _verify_rust_feedback_event(
                    runtime, rust_shadow, now, feedback_event,
                    lambda: runtime.observe_feedback(feedback, text=text, now=now),
                )
    except Exception:
        _log.warning("Unable to update user mood or feedback", exc_info=True)
    return found


MODEL_STATE_WEIGHT = 0.6        # a state inferred by the model is less certain than a local keyword match


@_serialize_character_transition
def on_model_user_states(states, now=None) -> list[str]:
    """States the MODEL read from the user's last message (the [user:state] reply tag). Only states the local keyword
    detector did not already find for that message are applied, at reduced strength, without an energy cost."""
    if rust_authority_enabled():
        timestamp = time.time() if now is None else float(now)
        wanted = [s for s in dict.fromkeys(states or ()) if s in USER_STATES]
        current_state = _rust_authoritative_snapshot(timestamp) or {}
        seen = set(current_state.get("user_states") or [])
        new = [signal for signal in wanted if signal not in seen]
        if new:
            _apply_authoritative_event(
                timestamp, "model_inference",
                {"kind": "model_signals", "signals": new, "weight": MODEL_STATE_WEIGHT},
            )
        return new
    _ensure_runtime_migration()
    now = time.time() if now is None else now
    wanted = [s for s in dict.fromkeys(states or ()) if s in USER_STATES]
    if not wanted:
        return []
    with _lock:
        state = _load()
        new = [s for s in wanted if s not in state["user_states"]]
        if not new:
            return []
        elapsed = now - state["updated"] if state["updated"] else 0
        scores = _faded(state["scores"], elapsed)
        behavior_scores = _faded_behaviors(state["behavior_scores"], elapsed)
        for name in new:
            _rx, _guide, impulses, cool = USER_STATES[name]
            for emo in cool:
                if emo in scores:
                    scores[emo] *= 0.5
            for emo, amount in impulses.items():
                _bump(scores, emo, amount * MODEL_STATE_WEIGHT)
            for behavior in USER_BEHAVIOR_COOL.get(name, ()):
                if behavior in behavior_scores:
                    behavior_scores[behavior] *= 0.5
            for behavior, amount in USER_BEHAVIOR_IMPULSES.get(name, {}).items():
                _bump(behavior_scores, behavior, amount * MODEL_STATE_WEIGHT)
        state.update({
            "scores": {k: round(v, 2) for k, v in scores.items()},
            "behavior_scores": {k: round(v, 2) for k, v in behavior_scores.items()},
            "updated": now, "user_states": list(dict.fromkeys(list(state["user_states"]) + new)),
        })
        _save(state)
    try:
        runtime = _runtime_for()
        with _runtime_transition_lock():
            rust_shadow = _prepare_rust_shadow(runtime, now)
            event = _canonical_rust_event(
                _current_character_id(), now, "model_inference",
                {"kind": "model_signals", "signals": new, "weight": MODEL_STATE_WEIGHT},
            )
            python_snapshot = _verify_rust_event(
                now, rust_shadow, event,
                lambda: runtime.on_model_signals(new, now=now),
            )
    except Exception:
        _log.warning("Unable to apply model-read user state", exc_info=True)
    return new


@_serialize_character_transition
def on_reply(emotions, intensity=None, now=None, text=""):
    if rust_authority_enabled():
        timestamp = time.time() if now is None else float(now)
        valid = [emotion for emotion in (emotions or []) if emotion in EMOTIONS and emotion != "neutral"][:3]
        level = max(0.0, min(100.0, float(intensity))) if intensity is not None else 35.0
        try:
            repetition.record(_current_character_id(), text)
        except Exception:
            pass
        result = _apply_authoritative_event(
            timestamp, "character_runtime",
            {"kind": "reply", "emotions": valid, "intensity": level},
        )
        if text and level >= 50.0 and any(
            emotion in valid for emotion in ("sad", "angry", "fearful", "disappointed")
        ):
            from .emotion.rust_runtime_integration import integration
            integration().observe_authoritative_memory(
                _current_character_id(), "kira_emotion", str(text), level * 0.25,
                timestamp, None,
            )
        return result
    _ensure_runtime_migration()
    """Carry the active character's reply emotions forward and update their behavioral disposition."""
    now = time.time() if now is None else now
    emotions = [e for e in (emotions or []) if e in EMOTIONS and e != "neutral"]
    level = max(0.0, min(100.0, float(intensity))) if intensity is not None else 35.0
    with _lock:
        state = _load()
        elapsed = now - state["updated"] if state["updated"] else 0
        scores = _faded(state["scores"], elapsed)
        behavior_scores = _faded_behaviors(state["behavior_scores"], elapsed)
        for i, emo in enumerate(emotions[:3]):
            scores[emo] = max(scores.get(emo, 0.0), level * (0.85, 0.6, 0.42)[i])
            for behavior, amount in REPLY_BEHAVIOR.get(emo, {}).items():
                _bump(behavior_scores, behavior, amount * (level / 60.0))
        energy = max(0.0, _energy_at(state, now) - ENERGY_REPLY_COST)
        state.update({
            "scores": {k: round(v, 2) for k, v in scores.items()},
            "behavior_scores": {k: round(v, 2) for k, v in behavior_scores.items()},
            "energy": round(energy, 2), "energy_updated": now, "updated": now,
        })
        _save(state)
    try:
        repetition.record(_current_character_id(), text)
    except Exception:  # noqa: BLE001 - a guard must never break replies
        pass
    try:
        runtime = _runtime_for()
        with _runtime_transition_lock():
            rust_shadow = _prepare_rust_shadow(runtime, now)
            event = _canonical_rust_event(
                _current_character_id(), now, "character_runtime",
                {"kind": "reply", "emotions": emotions[:3], "intensity": level},
            )
            python_snapshot = _verify_rust_event(
                now, rust_shadow, event,
                lambda: runtime.on_reply(emotions, intensity, now=now, text=text),
            )
    except Exception:
        _log.warning("Unable to update reply mood", exc_info=True)




@_serialize_character_transition
def on_event(name, detail=None):
    """Record application/avatar events in the provider-independent emotional runtime."""
    if rust_authority_enabled():
        now = time.time()
        runtime = _runtime_for()
        from .emotion.rust_policy import build_trigger_effects_json
        effects = json.loads(build_trigger_effects_json(runtime.library, name))
        return _apply_authoritative_event(
            now, "emotion_library",
            {"kind": "library_event", "name": str(name), "detail": str(detail) if detail else None,
             "effects": effects},
        )
    _ensure_runtime_migration()
    try:
        runtime = _runtime_for()
        now = time.time()
        with _runtime_transition_lock():
            rust_shadow = _prepare_rust_shadow(runtime, now)
            from .emotion.rust_policy import build_trigger_effects_json
            effects = json.loads(build_trigger_effects_json(runtime.library, name))
            event = _canonical_rust_event(
                _current_character_id(), now, "emotion_library",
                {"kind": "library_event", "name": str(name), "detail": str(detail) if detail else None,
                 "effects": effects},
            )
            return _verify_rust_event(
                now, rust_shadow, event,
                lambda: runtime.trigger(name, detail, now=now),
            )
    except Exception:
        _log.warning("Unable to record emotional event %s", name, exc_info=True)
        return None


@_serialize_character_transition
def on_character_initiative(kind, intensity, now=None):
    """Apply an explicit character initiative through the canonical per-character event boundary."""
    if rust_authority_enabled():
        timestamp = time.time() if now is None else float(now)
        return _apply_authoritative_event(
            timestamp, "system",
            {"kind": "initiative", "initiative_kind": str(kind), "intensity": float(intensity)},
        )
    _ensure_runtime_migration()
    timestamp = time.time() if now is None else float(now)
    try:
        runtime = _runtime_for()
        with _runtime_transition_lock():
            rust_shadow = _prepare_rust_shadow(runtime, timestamp)
            event = _canonical_rust_event(
                _current_character_id(), timestamp, "system",
                {"kind": "initiative", "initiative_kind": str(kind), "intensity": float(intensity)},
            )
            return _verify_rust_event(
                timestamp, rust_shadow, event,
                lambda: runtime.on_initiative(kind, intensity, now=timestamp),
            )
    except Exception:
        _log.warning("Unable to apply character initiative", exc_info=True)
        return None


@_serialize_character_transition
def mark_initiative_sent(memory_id=None, now=None):
    if rust_authority_enabled():
        timestamp = time.time() if now is None else float(now)
        _apply_authoritative_event(
            timestamp, "system",
            {"kind": "initiative", "initiative_kind": "check_in", "intensity": 0.0,
             "detail": str(memory_id)[:64] if memory_id else None},
        )
        return timestamp
    _ensure_runtime_migration()
    try:
        runtime = _runtime_for()
        timestamp = time.time() if now is None else now
        with _runtime_transition_lock():
            rust_shadow = _prepare_rust_shadow(runtime, timestamp)
            result_holder = {}
            event = _canonical_rust_event(
                _current_character_id(), timestamp, "system",
                {"kind": "initiative", "initiative_kind": "check_in", "intensity": 0.0,
                 "detail": str(memory_id)[:64] if memory_id else None},
            )
            def apply_python_initiative():
                result_holder["value"] = runtime.mark_initiative_sent(memory_id=memory_id, now=timestamp)
                return runtime.snapshot(timestamp)
            _verify_rust_event(
                timestamp, rust_shadow, event, apply_python_initiative,
            )
            return result_holder.get("value")
    except Exception:
        _log.warning("Unable to persist proactive emotional initiative", exc_info=True)
        return None


@_serialize_character_transition
def reset():
    timestamp = time.time()
    if rust_authority_enabled():
        _apply_authoritative_event(timestamp, "system", {"kind": "reset"})
        return
    with _lock:
        _save({"scores": {}, "behavior_scores": {}, "energy": ENERGY_START, "energy_updated": timestamp,
               "updated": timestamp, "last_chat": 0.0, "user_states": [], "away_hours": 0.0})
    try:
        runtime = _runtime_for()
        with _runtime_transition_lock():
            rust_shadow = _prepare_rust_shadow(runtime, timestamp)
            event = _canonical_rust_event(
                _current_character_id(), timestamp, "system", {"kind": "reset"},
            )
            def apply_python_reset():
                runtime.reset(now=timestamp)
                return runtime.snapshot(timestamp)
            _verify_rust_event(timestamp, rust_shadow, event, apply_python_reset)
    except Exception:
        _log.warning("Unable to reset structured emotional state", exc_info=True)


# ---------------- reading the state ----------------
def current(now=None, query=None) -> dict:
    """Snapshot of current emotion, energy, behavioral disposition and the user's detected state."""
    now = time.time() if now is None else now
    authoritative = _rust_authoritative_snapshot(now, query)
    if authoritative is not None:
        return authoritative
    _ensure_runtime_migration()
    with _lock:
        state = _load()
    elapsed = now - state["updated"] if state["updated"] else 0
    scores = _faded(state["scores"], elapsed)
    behaviors = _faded_behaviors(state["behavior_scores"], elapsed)
    ranked = _ranked_scores(scores, _PRIORITY)
    top = ranked[0] if ranked else ("playful", 16.0)
    secondary = [(e, int(round(v))) for e, v in ranked[1:] if v >= 20][:2]
    behavior_ranked = _ranked_scores(behaviors, BEHAVIOR_PRIORITY)
    active_behaviors = [(key, int(round(value))) for key, value in behavior_ranked if value >= 16][:3]
    dominant_behavior = active_behaviors[0][0] if active_behaviors else "balanced"
    energy = int(round(_energy_at(state, now)))
    return {
        "emotion": top[0], "intensity": int(round(top[1])),
        "secondary": secondary[0][0] if secondary else "",
        "secondary_emotions": secondary,
        "user_states": state["user_states"], "away_hours": state["away_hours"],
        "age": (now - state["last_chat"]) if state["last_chat"] else 1e9,
        "energy": energy, "energy_label": _energy_label(energy),
        "behavior": dominant_behavior, "dominant_behavior": dominant_behavior,
        "behaviors": active_behaviors,
        "behavior_scores": {k: int(round(v)) for k, v in behaviors.items()},
        **_runtime_snapshot(now, query=query),
    }


def _profile_trait_fallback(character_id=None):
    """Use the built-in profile baseline when its runtime is unavailable."""
    owner = _safe_character_id(character_id or _current_character_id())
    try:
        from .personas import CHARACTERS
        profile = CHARACTERS.get(owner) or {}
        traits = profile.get("traits")
        if isinstance(traits, dict) and traits:
            return dict(traits)
    except Exception:
        _log.exception("Could not resolve built-in traits for character %s", owner)
    return dict(BASE_TRAITS)


def _runtime_snapshot(now=None, query=None):
    """Read runtime state while preserving the active profile if its state store fails."""
    authoritative = _rust_authoritative_snapshot(now, query)
    if authoritative is not None:
        return authoritative
    owner = _current_character_id()
    try:
        runtime = _runtime_for(owner)
        profile_traits = dict(getattr(runtime, "base_traits", {}) or _profile_trait_fallback(owner))
    except Exception:
        profile_traits = _profile_trait_fallback(owner)
        _log.exception("Could not resolve the emotional runtime for character %s", owner)
        return {"personality_traits": profile_traits}

    try:
        state = runtime.snapshot(now, query=query)
        return {"emotion": state["emotion"], "intensity": state["intensity"],
                "secondary": state["secondary_emotions"][0][0] if state["secondary_emotions"] else "",
                "secondary_emotions": state["secondary_emotions"], "behavior": state["behavior"],
                "dominant_behavior": state["behavior"], "behaviors": state["behaviors"],
                "energy": state["energy"], "energy_label": state["energy_label"],
                "behavior_scores": state["behavior_scores"], "relationship": state["relationship"],
                "emotional_memories": state.get("recalled_memories", state["memories"]),
                "emotional_memory_count": state.get("memory_count", len(state["memories"])),
                "personality_traits": state.get("personality_traits") or profile_traits,
                "emotional_components": state.get("emotional_components", []),
                "last_initiative": state.get("last_initiative", 0.0),
                "last_initiative_memory_id": state.get("last_initiative_memory_id", ""),
                "recent_events": state["recent_events"], "runtime_emotion": state["emotion"],
                "runtime_intensity": state["intensity"], "runtime_behaviors": state["behaviors"]}
    except Exception:
        _log.exception("Active character runtime snapshot failed; keeping profile-specific traits")
        return {"personality_traits": profile_traits}


def avatar_hint(now=None):
    """Return the runtime's current emotional expression for the avatar, if recent and meaningful."""
    authoritative = _rust_authoritative_snapshot(now)
    if authoritative is not None:
        state = authoritative
    else:
        _ensure_runtime_migration()
        try:
            state = _runtime_for().snapshot(now)
        except Exception:
            state = None
    if state is None:
        raise RuntimeError("Rust authoritative emotional snapshot unavailable")
    # Rust selects the semantic emotion; Python only applies the avatar freshness threshold.
    if state["age"] > 120:
        return None
    if state["intensity"] >= 12 and state["emotion"] != "neutral":
        return state["emotion"], max(18, state["intensity"])
    return None


def build_block(mode_name="chat", now=None, query=None) -> str:
    base = _build_block(mode_name, now, query)
    if mode_name != "chat":
        return base
    extra = repetition.note(_current_character_id())
    return f"{base}\n{extra}".strip() if extra else base


def _build_block(mode_name="chat", now=None, query=None) -> str:
    """The structured runtime is authoritative; legacy rules add only situational guidance."""
    if mode_name == "strict":
        return ""
    authoritative = _rust_authoritative_snapshot(now, query)
    if authoritative is not None:
        layered = ""
    else:
        _ensure_runtime_migration()
        try:
            layered = _runtime_for().build_prompt("task" if mode_name == "task" else "chat", now, query=query)
        except Exception:
            _log.exception("Emotional runtime prompt construction failed")
            layered = ""
    cur = current(now, query=query)
    states = cur["user_states"]

    if layered:
        guidance = []
        if mode_name == "chat":
            if cur["intensity"] >= 25:
                guidance.append("Emotional expression guidance: " + SHOW.get(cur["emotion"], "measured and natural") + ".")
            active = cur["behaviors"]
            if active:
                disposition = ", ".join(
                    f"{name} ({BEHAVIOR_SHOW.get(name, name)})" for name, _value in active[:2]
                )
                guidance.append("Behavior expression guidance: " + disposition + ".")
            if cur["away_hours"]:
                guidance.append(
                    f"He was away for about {cur['away_hours']:.0f} hours. "
                    "She may show once, naturally, that she noticed; do not turn it into a speech."
                )
        for name in states:
            if mode_name == "chat" or name in SERIOUS:
                guidance.append("Reading him right now: " + USER_STATES[name][1])
        if mode_name == "task" and guidance:
            guidance.insert(0, "Delivery note for this practical request (substance and accuracy unchanged):")
        legacy = "\n".join(guidance)
    else:
        # Compatibility fallback when the structured runtime cannot be read.
        lines = []
        if mode_name == "chat":
            emo, level = cur["emotion"], cur["intensity"]
            if level >= 25 or states:
                lines.append(
                    f"Mood now (persistent, gradual): {emo} ~{level}/100 - {SHOW.get(emo, '')}. "
                    "Keep emotional continuity; do not flip moods abruptly."
                )
            else:
                lines.append("Mood now: calm and balanced (low emotional intensity).")
            energy_guidance = {
                "exhausted": "very low conversational energy; be brief and gentle",
                "tired": "low conversational energy; keep the pace relaxed",
                "low": "somewhat low conversational energy; avoid forced excitement",
                "normal": "normal conversational energy",
                "active": "lively conversational energy",
                "hyper": "very high conversational energy; energetic but not chaotic",
            }
            lines.append(
                f"Energy: {cur['energy_label']} ({cur['energy']}/100) - "
                f"{energy_guidance[cur['energy_label']] }."
            )
            active = cur["behaviors"]
            if active:
                disposition = ", ".join(
                    f"{name} ({BEHAVIOR_SHOW.get(name, name)})" for name, _value in active[:2]
                )
                lines.append("Behavioral disposition (how to deliver, not a separate mood): " + disposition + ".")
            if cur["away_hours"]:
                lines.append(
                    f"He was away for about {cur['away_hours']:.0f} hours. "
                    "She may show once, naturally, that she noticed (missed him / a bit sulky); not a speech."
                )
        for name in states:
            if mode_name == "chat" or name in SERIOUS:
                lines.append("Reading him right now: " + USER_STATES[name][1])
        if mode_name == "task" and lines:
            lines.insert(0, "Delivery note for this practical request (substance and accuracy unchanged):")
        legacy = "\n".join(lines)

    if authoritative is not None:
        memories = authoritative.get("emotional_memories") or []
        if memories:
            memory_lines = [
                str(item.get("text") or "").strip()[:280]
                for item in memories[:4] if isinstance(item, dict) and str(item.get("text") or "").strip()
            ]
            if memory_lines:
                legacy = "\n".join(part for part in (
                    legacy,
                    "Relevant emotional memory (Rust CharacterState): " + " | ".join(memory_lines),
                ) if part)
        relationship = authoritative.get("relationship") or {}
        if isinstance(relationship, dict):
            relation = (
                f"trust {int(round(float(relationship.get('trust', 50))))}/100, "
                f"closeness {int(round(float(relationship.get('closeness', 28))))}/100, "
                f"tension {int(round(float(relationship.get('tension', 0))))}/100"
            )
            legacy = "\n".join(part for part in (legacy, "Relationship continuity (Rust): " + relation) if part)

    # Keep Task 02's deterministic character decision and safe fallback intact.
    decision_block = ""
    try:
        from .character.decision import DecisionEngine
        decision_engine = DecisionEngine(cur.get("personality_traits") or BASE_TRAITS)
        decision = decision_engine.decide(query or "", cur, mode_name)
        decision_block = decision_engine.build_prompt(decision)
    except Exception:
        _log.exception("Character DecisionEngine failed; using a safe neutral delivery policy")
        decision_block = (
            "[CHARACTER DECISION — SAFE FALLBACK]\n"
            "Use a clear, respectful and useful delivery. Keep the user's actual request primary. "
            "In serious or sensitive contexts be calm, caring and practical; do not joke, tease or flirt. "
            "Never let character style change accuracy, safety, privacy, tools, permissions or capabilities."
        )
    return "\n".join(part for part in (layered, legacy, decision_block) if part)
