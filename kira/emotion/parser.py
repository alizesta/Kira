"""Reads the emotion metadata the model writes and separates it from the visible reply.

Preferred (structured) format, on its own line before the reply:   [smug:70]   [shy+affectionate:55]
Also accepted: [smug 70] [smug|70] [emotion=smug, intensity=70] [smug] and the old mood tags [happy].
Only if the model wrote no usable tag does a weak keyword fallback look at the text.
"""
import importlib
import json
import re

from .. import body as _body

# [user:down] - the model's reading of the USER's state (optional second line); removed from the visible text everywhere.
_USER_TAG = re.compile(r"\[\s*user\s*[:=]\s*([A-Za-z_+&/, ]{1,60}?)\s*\]", re.I)
_USER_OPEN = re.compile(r"\[\s*u(?:s(?:e(?:r)?)?)?\s*(?:[:=][^\[\]\n]{0,60})?$", re.I)        # "[us" / "[user:do" still being typed


def extract_user_states(raw):
    """Extract candidate names from model metadata; Rust validates vocabulary and applies limits."""
    text = str(raw or "")
    states = []
    for m in _USER_TAG.finditer(text):
        for part in re.split(r"\s*[+&/,]\s*", m.group(1).strip().lower()):
            if part:
                states.append(part)
    text = _USER_TAG.sub("", text)
    tail = _USER_OPEN.search(text)
    if tail:
        text = text[:tail.start()]
    return text, states


class ReplyMeta:
    """Visible text plus the emotion metadata detected for it."""
    __slots__ = ("text", "emotions", "intensity", "source", "body", "user_states")

    def __init__(self, text, emotions=(), intensity=None, source="none", body=(), user_states=()):
        self.text, self.emotions, self.intensity, self.source = text, list(emotions), intensity, source
        self.user_states = list(user_states)                    # states the model read from the user's message ([user:...] tag)
        self.body = list(body)                                 # body commands the model wrote as [body:...] tags (kira/body.py)

    def __repr__(self):
        return f"ReplyMeta({self.emotions}, {self.intensity}, {self.source!r}, text={self.text[:30]!r})"


def parse_reply(reply, library, rules=None, *, keyword_fallback=True):
    """Delegate deterministic tag parsing and vocabulary resolution to native Rust."""
    raw = re.sub(r"<think>.*?(</think>|$)", "", str(reply or ""), flags=re.S)
    raw, user_states = extract_user_states(raw)
    raw, body_cmds = _body.extract(raw)

    extension = importlib.import_module("kira_emotional_engine")
    projection = [
        {
            "id": emotion.id,
            "name": emotion.name,
            "aliases": list(emotion.aliases),
        }
        for emotion in library.emotions.values()
    ]
    parsed = json.loads(extension.parse_reply_tags_json(
        raw,
        json.dumps(projection, ensure_ascii=False, separators=(",", ":")),
    ))
    text = str(parsed.get("text") or "")
    emotions = parsed.get("emotions") or []
    intensity = parsed.get("intensity")
    source = str(parsed.get("source") or "none")

    if source == "tag" and emotions:
        return ReplyMeta(text, emotions, intensity, "tag", body_cmds, user_states)
    if keyword_fallback:
        guess = detect_from_text(text, library, rules)
        if guess:
            return ReplyMeta(text, [guess[0]], guess[1], "keywords", body_cmds, user_states)
    return ReplyMeta(text, [], None, "none", body_cmds, user_states)

def detect_from_text(text, library, rules=None):
    """Delegate the optional weak reply-emotion hint to the authoritative Rust classifier."""
    from ..services.mood_service import MoodStateService
    from .rust_runtime_integration import integration

    cfg = (rules or library.rules).get("keyword_intensity", {})
    return integration().classify_reply_emotion(
        MoodStateService().current_character_id(), str(text or ""), library, cfg,
    )
