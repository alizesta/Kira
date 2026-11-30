"""Per-character Rust emotion adapter. Python formats prompts and renders avatar assets only."""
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
from .character.traits import BASE_TRAITS
from .character import repetition

_log = logging.getLogger(__name__)

_runtime_migrated = False
_ACTIVE_CHARACTER_ID = "kira"
_ACTIVE_CHARACTER_CONTEXT: ContextVar[str | None] = ContextVar("mood_active_character", default=None)
_RUNTIME_CACHE: dict[str, "LegacyEmotionFileAdapter"] = {}
_CHARACTER_BASELINES: dict[str, dict[str, float]] = {"kira": dict(BASE_TRAITS)}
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
    """Ensure Rust authority before mutation; legacy files are imported natively by Rust."""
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
ENERGY_START = 78.0
STATE_FILE = "kira_emotional_state.json"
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
BEHAVIOR_SHOW = {
    "playful": "mischievous and ready to joke", "teasing": "lightly needles him with affection",
    "tsundere": "acts dismissive while quietly caring", "sarcastic": "uses dry wit when the moment is safe",
    "quiet": "speaks less and gives more space", "affectionate": "warm and close",
    "clingy": "wants attention and closeness", "stubborn": "holds her ground and does not yield immediately",
    "sulking": "goes quiet or mildly pouty after being hurt", "cheerful": "bright and upbeat",
    "reserved": "careful and less expressive", "protective": "supportive and watchful",
    "focused": "direct, practical and attentive", "flirty": "playfully affectionate and coy",
}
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


class LegacyEmotionFileAdapter:
    """Expose legacy file locations to Rust; Python never parses or interprets emotion state."""
    def __init__(self, character_id: str, base_traits: dict[str, float]):
        self.character_id = character_id
        self.path = _runtime_path(character_id)
        self.legacy_path = _path(character_id)
        self._lock = threading.RLock()
        self.base_traits = dict(base_traits)
        from .emotion.library import Library

        self.library = Library.load()


def _normalise_character_traits(values):
    """Fill absent profile dimensions; Rust validates every supplied baseline value."""
    supplied = values if isinstance(values, dict) else {}
    return {key: supplied.get(key, baseline) for key, baseline in BASE_TRAITS.items()}


def _runtime_for(character_id=None) -> LegacyEmotionFileAdapter | None:
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    with _RUNTIME_CACHE_LOCK:
        if owner not in _RUNTIME_RECOVERY_CHECKED:
            from .emotion.rust_runtime_integration import integration

            integration().recover_interrupted_authority(owner)
            _RUNTIME_RECOVERY_CHECKED.add(owner)
        if rust_authority_enabled(owner):
            return None
        source = _RUNTIME_CACHE.get(owner)
        if source is None:
            source = LegacyEmotionFileAdapter(
                owner, _CHARACTER_BASELINES.get(owner, dict(BASE_TRAITS)),
            )
            _RUNTIME_CACHE[owner] = source
        return source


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


def set_rust_rollout_enabled(character_id, enabled):
    """Control the retired diagnostic mirror; enabling it is intentionally rejected."""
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
    """Enable Rust authority; disabling it would reintroduce the retired Python engine."""
    if enabled is not True:
        raise RuntimeError("Rust is the only supported emotion authority; disabling it is prohibited.")
    from .emotion.rust_runtime_integration import integration

    owner = _safe_character_id(character_id)
    with _runtime_transition_lock(owner):
        token = _ACTIVE_CHARACTER_CONTEXT.set(owner)
        try:
            if rust_authority_enabled(owner):
                return
            runtime = _runtime_for(owner) if enabled else None
            if enabled:
                _ensure_runtime_migration(strict=True)
                runtime = _runtime_for(owner)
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
    """Read or update a character profile baseline; Rust owns it after import."""
    owner = _safe_character_id(character_id)
    if rust_authority_enabled(owner):
        from .emotion.rust_runtime_integration import integration

        baseline = integration().baseline_traits(owner)
        if base_traits is not None and _normalise_character_traits(base_traits) != baseline:
            raise RuntimeError("profile baseline traits are immutable after Rust authority activation")
        return baseline
    baseline = _CHARACTER_BASELINES.get(owner, dict(BASE_TRAITS))
    if base_traits is not None:
        baseline = _normalise_character_traits(base_traits)
        _CHARACTER_BASELINES[owner] = baseline
        with _RUNTIME_CACHE_LOCK:
            source = _RUNTIME_CACHE.get(owner)
            if source is not None:
                source.base_traits = dict(baseline)
    return dict(baseline)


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
            source = _runtime_for(owner)
        yield source
    finally:
        _ACTIVE_CHARACTER_CONTEXT.reset(token)


def set_active_character(character_id, base_traits=None):
    """Select a visible profile and ensure its Rust aggregate is ready before use."""
    global _ACTIVE_CHARACTER_ID, _runtime_migrated
    safe_id = _safe_character_id(character_id)
    with _runtime_transition_lock(safe_id):
        _ACTIVE_CHARACTER_ID = safe_id
        if base_traits is not None:
            set_character_traits(safe_id, base_traits)
        _ensure_runtime_migration(strict=True)
        _ensure_rust_authority(safe_id)
        _runtime_migrated = safe_id in _RUNTIME_MIGRATED_IDS
        return _ACTIVE_CHARACTER_ID


def _ensure_runtime_migration(*, strict=False):
    """Prepare raw legacy files for the native importer; never instantiate Python emotion logic."""
    global _runtime_migrated
    owner = _current_character_id()
    with _RUNTIME_CACHE_LOCK:
        if owner in _RUNTIME_MIGRATED_IDS:
            _runtime_migrated = owner == _ACTIVE_CHARACTER_ID
            return
        try:
            source = _runtime_for(owner)
            if source is None and not rust_authority_enabled(owner):
                raise RuntimeError(f"no native or legacy state source is available for {owner}")
        except Exception:
            if owner not in _RUNTIME_INIT_FAILURES:
                _log.exception("Could not prepare native emotion import for character %s", owner)
                _RUNTIME_INIT_FAILURES.add(owner)
            _runtime_migrated = False if owner == _ACTIVE_CHARACTER_ID else _runtime_migrated
            if strict:
                raise
            return
        _RUNTIME_INIT_FAILURES.discard(owner)
        _RUNTIME_MIGRATED_IDS.add(owner)
        _runtime_migrated = owner == _ACTIVE_CHARACTER_ID


def _ensure_rust_authority(character_id=None):
    """Import legacy files natively and activate Rust without a Python emotion runtime."""
    owner = _safe_character_id(character_id) if character_id is not None else _current_character_id()
    if rust_authority_enabled(owner):
        with _RUNTIME_CACHE_LOCK:
            _RUNTIME_CACHE.pop(owner, None)
            _RUNTIME_MIGRATED_IDS.add(owner)
        return True
    from .emotion.rust_runtime_integration import integration

    manager = integration()
    if manager.is_authority_rollback_disabled(owner):
        raise RuntimeError(
            f"Rust authority is explicitly disabled for character {owner}; refusing Python emotion fallback"
        )
    token = _ACTIVE_CHARACTER_CONTEXT.set(owner)
    try:
        _ensure_runtime_migration(strict=True)
        source = _runtime_for(owner)
        if source is None:
            raise RuntimeError(f"legacy import source is unavailable for character {owner}")
        manager.set_authority_enabled(
            owner,
            True,
            runtime=source,
            owner_approved_unverified=True,
        )
    finally:
        _ACTIVE_CHARACTER_CONTEXT.reset(token)
    if not rust_authority_enabled(owner):
        raise RuntimeError(f"Rust emotion authority did not activate for character {owner}")
    with _RUNTIME_CACHE_LOCK:
        _RUNTIME_CACHE.pop(owner, None)
        _RUNTIME_MIGRATED_IDS.add(owner)
    return True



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


@_serialize_character_transition
def on_model_user_states(states, now=None) -> list[str]:
    """Apply model-provided user-state evidence through Rust without double-counting."""
    timestamp = time.time() if now is None else float(now)
    from .emotion.rust_runtime_integration import integration
    manager = integration()
    new = manager.unseen_model_signals(_current_character_id(), list(states or ()))
    if new:
        weight = manager.default_model_signal_weight(_current_character_id())
        _apply_authoritative_event(
            timestamp, "model_inference",
            {"kind": "model_signals", "signals": new, "weight": weight},
        )
    return new


@_serialize_character_transition
def on_reply(emotions, intensity=None, now=None, text=""):
    """Submit model-selected reply emotions to Rust exactly once."""
    timestamp = time.time() if now is None else float(now)
    from .emotion.rust_runtime_integration import integration
    valid, level = integration().normalize_reply_emotions(
        _current_character_id(), list(emotions or []),
        float(intensity) if intensity is not None else 35.0,
    )
    try:
        repetition.record(_current_character_id(), text)
    except Exception:
        _log.debug("Could not update reply repetition guard", exc_info=True)
    result = _apply_authoritative_event(
        timestamp, "character_runtime",
        {"kind": "reply", "emotions": valid, "intensity": level},
    )
    from .emotion.rust_runtime_integration import integration
    manager = integration()
    impact = manager.reply_memory_impact(_current_character_id(), valid, level, str(text or ""))
    if impact is not None:
        manager.observe_authoritative_memory(
            _current_character_id(), "kira_emotion", str(text), impact,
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


def _project_profile_traits(current_traits, rust_baseline, profile_traits):
    """Apply profile identity traits while preserving learned offsets from Rust's baseline."""
    current_traits = current_traits if isinstance(current_traits, dict) else {}
    rust_baseline = rust_baseline if isinstance(rust_baseline, dict) else {}
    profile_traits = profile_traits if isinstance(profile_traits, dict) else {}
    projected = {}
    for key, fallback in BASE_TRAITS.items():
        def value(source, default):
            try:
                number = float(source.get(key, default))
            except (TypeError, ValueError):
                return float(default)
            return number if number == number and abs(number) != float("inf") else float(default)

        rust_value = value(rust_baseline, fallback)
        current_value = value(current_traits, rust_value)
        profile_value = value(profile_traits, rust_value)
        projected[key] = max(0.0, min(1.0, profile_value + current_value - rust_value))
    return projected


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

    from .character.decision import DecisionEngine
    owner = _current_character_id()
    current_traits = cur.get("personality_traits") or {}
    decision_traits = current_traits or BASE_TRAITS
    # The persona prompt already uses per-character profiles. Feed the same stable
    # identity traits into Rust delivery scoring, while retaining learned Rust offsets.
    from .personas import CHARACTERS
    profile = CHARACTERS.get(owner)
    profile_traits = profile.get("traits") if isinstance(profile, dict) else None
    if isinstance(profile_traits, dict):
        from .emotion.rust_runtime_integration import integration
        rust_baseline = integration().baseline_traits(owner)
        decision_traits = _project_profile_traits(current_traits, rust_baseline, profile_traits)
    decision_engine = DecisionEngine(decision_traits)
    decision = decision_engine.decide(query or "", cur, mode_name)
    decision_block = decision_engine.build_prompt(decision)
    return "\n".join(part for part in ("\n".join(lines), decision_block) if part)
