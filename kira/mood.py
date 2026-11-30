"""Per-character adapter for Rust-owned emotional state.

Rust owns deterministic emotion, behavior, relationship, memory and learning state.
Rust performs typed input classification and owns all emotion transitions. Python only formats prompts and renders the avatar.
The legacy Python runtime is used only to import existing state once. It is never a production authority or fallback.
"""
from __future__ import annotations

import json
import logging
from functools import wraps
import re
import threading
import time
import uuid
from contextlib import contextmanager
from contextvars import ContextVar

from .config import DATA_DIR
from .emotion.runtime import EmotionalRuntime, EMOTIONS as RUNTIME_EMOTIONS, STATE_FILE
from .character.traits import BASE_TRAITS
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
    """Serialize one character's authority initialization and emotional transition."""
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    with _RUNTIME_TRANSITION_LOCKS_GUARD:
        lock = _RUNTIME_TRANSITION_LOCKS.get(owner)
        if lock is None:
            lock = threading.RLock()
            _RUNTIME_TRANSITION_LOCKS[owner] = lock
        return lock


def _serialize_character_transition(function):
    """Ensure Rust authority before any production mood mutation; legacy Python is rollback-only."""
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
# Behavioral response dynamics are owned by the Rust engine.

USER_STATES = {
    "down": (None, "He sounds down, tired or lonely. Be warm and steady; acknowledge how he feels before offering help."),
    "stressed": (None, "He sounds stressed or worried. Be calm, supportive and concrete; avoid teasing."),
    "hostile": (None, "He is being harsh with her. She may be hurt or firm, but never cruel or threatening."),
    "frustrated": (None, "He is frustrated about something. Take his side and keep the response practical."),
    "praise": (None, "He is praising her. Let her be proud or flustered without overdoing it."),
    "flirt": (None, "He is affectionate or flirty. Answer warmly and playfully, without becoming explicit."),
    "thanks": (None, "He thanked her. Keep the response short and warm."),
    "excited": (None, "He is excited or celebrating. Share the energy genuinely."),
    "joke": (None, "He is joking or laughing. A light response is appropriate."),
    "apology": (None, "He apologised. Soften naturally; do not hold a long grudge."),
    "goodbye": (None, "He is leaving. Give a short, warm goodbye."),
    "jealous": (None, "He mentioned someone or something that could make her jealous. Keep it playful, never nasty."),
    "bored": (None, "He is bored. Suggest something engaging and keep the tone lively."),
    "achievement": (None, "He achieved something. Celebrate it genuinely and ask how it went."),
    "hurt": (None, "He is hurt by her. Take it seriously, avoid defensiveness and apologise when appropriate."),
    "gaming": (None, "He is about to play. Be energetic and ready to join in.")
}

# which user states change how she must DELIVER (kept even in short task-mode blocks)
SERIOUS = ("down", "stressed", "hostile", "hurt")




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
    """Enable/disable diagnostic parity mirroring; production authority is managed separately."""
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

    owner = _safe_character_id(character_id)
    with _runtime_transition_lock(owner):
        token = _ACTIVE_CHARACTER_CONTEXT.set(owner)
        try:
            runtime = _runtime_for(owner) if enabled else None
            if enabled:
                _ensure_runtime_migration(strict=True)
            integration().set_authority_enabled(
                owner,
                enabled,
                acceptance,
                runtime=runtime,
                owner_approved_unverified=owner_approved_unverified,
                clear_rollback_disable=clear_rollback_disable,
            )
        finally:
            _ACTIVE_CHARACTER_CONTEXT.reset(token)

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
    """Python emotional authority has been retired; rollback to it is disabled."""
    raise RuntimeError("Python emotion rollback is disabled; Rust remains the sole authority.")

def rust_authority_enabled(character_id=None):
    """Return whether the character's Rust aggregate is the active production authority."""
    from .emotion.rust_runtime_integration import integration

    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    return integration().is_authoritative(owner)


def _rust_authoritative_snapshot(now=None, query=None, character_id=None):
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    with _runtime_transition_lock(owner):
        token = _ACTIVE_CHARACTER_CONTEXT.set(owner)
        try:
            _ensure_runtime_migration(strict=True)
            _ensure_rust_authority(owner)
        finally:
            _ACTIVE_CHARACTER_CONTEXT.reset(token)
        from .emotion.rust_runtime_integration import integration

        manager = integration()
        if not manager.is_authoritative(owner):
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
        with _runtime_transition_lock(owner):
            set_character_traits(owner, base_traits)
            _ensure_runtime_migration(strict=True)
            _ensure_rust_authority(owner)
            runtime = _runtime_for(owner)
        yield runtime
    finally:
        _ACTIVE_CHARACTER_CONTEXT.reset(token)


def set_active_character(character_id, base_traits=None):
    """Select the visible/default profile and complete its Rust cutover before use."""
    global _ACTIVE_CHARACTER_ID, _emotional_runtime, _runtime_migrated
    safe_id = _safe_character_id(character_id)
    with _runtime_transition_lock(safe_id):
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
        raise RuntimeError(
            f"Python emotion fallback is disabled for character {owner}; "
            "restore Rust authority before using emotional state"
        )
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
    """Classify the user's emotional signals in the native Rust engine."""
    from .emotion.rust_runtime_integration import integration

    return integration().classify_user_message(_current_character_id(), str(text or ""))


def detect_feedback(text):
    """Classify explicit style feedback in Rust; Python never decides learning categories."""
    from .emotion.rust_runtime_integration import integration

    return integration().classify_feedback(_current_character_id(), str(text or ""))


# ---------------- updates ----------------
@_serialize_character_transition
def on_user_message(text, now=None) -> list[str]:
    """Classify and apply one user turn through the character-scoped Rust aggregate."""
    timestamp = time.time() if now is None else float(now)
    found = detect_user_states(text)
    _apply_authoritative_event(
        timestamp, "classifier", {"kind": "user_message", "signals": found},
    )
    from .emotion.rust_runtime_integration import integration
    integration().observe_authoritative_memories(
        _current_character_id(), str(text or ""), found, timestamp,
    )
    feedback = detect_feedback(text)
    if feedback:
        _apply_authoritative_feedback(timestamp, feedback)
    return found


MODEL_STATE_WEIGHT = 0.6        # a state inferred by the model is less certain than a local keyword match


MODEL_STATE_WEIGHT = 0.6


@_serialize_character_transition
def on_model_user_states(states, now=None) -> list[str]:
    """Apply model-provided user-state evidence through Rust without double-counting."""
    timestamp = time.time() if now is None else float(now)
    wanted = [signal for signal in dict.fromkeys(states or ()) if signal in USER_STATES]
    if not wanted:
        return []
    current_state = _rust_authoritative_snapshot(timestamp)
    seen = set(current_state.get("user_states") or [])
    new = [signal for signal in wanted if signal not in seen]
    if new:
        _apply_authoritative_event(
            timestamp, "model_inference",
            {"kind": "model_signals", "signals": new, "weight": MODEL_STATE_WEIGHT},
        )
    return new


@_serialize_character_transition
def on_reply(emotions, intensity=None, now=None, text=""):
    """Submit model-selected reply emotions to Rust exactly once."""
    timestamp = time.time() if now is None else float(now)
    valid = [emotion for emotion in (emotions or []) if emotion in EMOTIONS and emotion != "neutral"][:3]
    level = max(0.0, min(100.0, float(intensity))) if intensity is not None else 35.0
    try:
        repetition.record(_current_character_id(), text)
    except Exception:
        _log.debug("Could not update reply repetition guard", exc_info=True)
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


@_serialize_character_transition
def on_event(name, detail=None):
    """Submit a configured application event to the Rust emotional aggregate."""
    timestamp = time.time()
    from .emotion.library import Library
    from .emotion.rust_policy import build_trigger_effects_json
    effects = json.loads(build_trigger_effects_json(Library.load(), name))
    return _apply_authoritative_event(
        timestamp, "emotion_library",
        {"kind": "library_event", "name": str(name), "detail": str(detail) if detail else None,
         "effects": effects},
    )


@_serialize_character_transition
def on_character_initiative(kind, intensity, now=None):
    """Apply a character initiative through the Rust event boundary."""
    timestamp = time.time() if now is None else float(now)
    return _apply_authoritative_event(
        timestamp, "system",
        {"kind": "initiative", "initiative_kind": str(kind), "intensity": float(intensity)},
    )


@_serialize_character_transition
def mark_initiative_sent(memory_id=None, now=None):
    timestamp = time.time() if now is None else float(now)
    _apply_authoritative_event(
        timestamp, "system",
        {"kind": "initiative", "initiative_kind": "check_in", "intensity": 0.0,
         "detail": str(memory_id)[:64] if memory_id else None},
    )
    return timestamp


@_serialize_character_transition
def reset():
    """Reset the active character's emotional state in Rust."""
    _apply_authoritative_event(time.time(), "system", {"kind": "reset"})


# ---------------- reading the state ----------------
def current(now=None, query=None) -> dict:
    """Read the authoritative Rust character snapshot; Python has no emotion-state fallback."""
    return _rust_authoritative_snapshot(now, query)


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
    """Compatibility name for callers; the returned state is always Rust-owned."""
    return _rust_authoritative_snapshot(now, query)


def avatar_hint(now=None):
    """Return the Rust-selected avatar expression when its evidence is recent and meaningful."""
    state = _rust_authoritative_snapshot(now)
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
    """Format prompt guidance from Rust state; this layer never computes emotion."""
    if mode_name == "strict":
        return ""
    cur = _rust_authoritative_snapshot(now, query)
    states = cur.get("user_states") or []
    lines = []
    if mode_name == "chat":
        emotion = str(cur.get("emotion", "neutral") or "neutral")
        intensity = int(cur.get("intensity", 0) or 0)
        if intensity >= 25:
            lines.append(
                f"Emotional expression guidance: {emotion} ~{intensity}/100 - "
                f"{SHOW.get(emotion, 'measured and natural')}. Keep emotional continuity; avoid abrupt mood flips."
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
        energy_label = str(cur.get("energy_label", "normal"))
        lines.append(
            f"Energy: {energy_label} ({int(cur.get('energy', 76))}/100) - "
            f"{energy_guidance.get(energy_label, energy_guidance['normal'])}."
        )
        active = cur.get("behaviors") or []
        if active:
            disposition = ", ".join(
                f"{name} ({BEHAVIOR_SHOW.get(name, name)})" for name, _value in active[:2]
            )
            lines.append("Behavioral disposition (how to deliver, not a separate mood): " + disposition + ".")
        away_hours = float(cur.get("away_hours", 0.0) or 0.0)
        if away_hours:
            lines.append(
                f"He was away for about {away_hours:.0f} hours. "
                "She may show once, naturally, that she noticed; do not turn it into a speech."
            )
    for name in states:
        if name in USER_STATES and (mode_name == "chat" or name in SERIOUS):
            lines.append("Reading him right now: " + USER_STATES[name][1])
    if mode_name == "task" and lines:
        lines.insert(0, "Delivery note for this practical request (substance and accuracy unchanged):")

    memories = cur.get("emotional_memories") or []
    memory_lines = [
        str(item.get("text") or "").strip()[:280]
        for item in memories[:4]
        if isinstance(item, dict) and str(item.get("text") or "").strip()
    ]
    if memory_lines:
        lines.append("Relevant emotional memory (Rust): " + " | ".join(memory_lines))
    relationship = cur.get("relationship") or {}
    if isinstance(relationship, dict):
        relation = (
            f"trust {int(round(float(relationship.get('trust', 50))))}/100, "
            f"closeness {int(round(float(relationship.get('closeness', 28))))}/100, "
            f"tension {int(round(float(relationship.get('tension', 0))))}/100"
        )
        lines.append("Relationship continuity (Rust): " + relation)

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
    return "\n".join(part for part in ("\n".join(lines), decision_block) if part)
