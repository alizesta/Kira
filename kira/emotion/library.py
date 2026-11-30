"""Loads and validates the external emotion library (JSON only, versioned, no code execution)."""
import json
from pathlib import Path

SUPPORTED_SCHEMA = 1
FACE_KEYS = ("lid", "raise", "open", "blush", "smile")
NEUTRAL_FACE = {"lid": 0.0, "raise": 0.0, "open": 0.0, "blush": 0.0, "smile": 0.35}
BASE_MOODS = ("neutral", "happy", "excited", "sad", "bored", "angry", "shy", "surprised", "thinking")
DEFAULT_LIBRARY_DIR = Path(__file__).resolve().parent.parent.parent / "emotion_library"

# Legacy mood names used elsewhere in the application (face.EXPRESSIONS / reactions.json).
LEGACY_ALIASES = {"excited": "excited", "bored": "bored", "thinking": "thinking", "shy": "shy",
                  "surprised": "surprised", "neutral": "neutral", "happy": "happy", "sad": "sad", "angry": "angry"}


class Emotion:
    __slots__ = ("id", "name", "category", "aliases", "meaning", "default_intensity", "priority", "duration",
                 "reaction", "animation", "t_in", "t_out", "fallback", "keywords", "_raw")

    def __init__(self, d):
        self._raw = d
        self.id = str(d["id"])
        self.name = str(d["name"])
        self.category = str(d["category"])
        self.aliases = list(d["aliases"])
        self.meaning = str(d["meaning"])
        self.default_intensity = int(d["default_intensity"])
        self.priority = int(d["priority"])
        self.duration = None if d["duration"] is None else float(d["duration"])
        self.reaction = str(d["reaction"])
        self.animation = dict(d["animation"])
        transition = d["transition"]
        self.t_in = float(transition["in"])
        self.t_out = float(transition["out"])
        self.fallback = str(d["fallback"])
        self.keywords = list(d.get("keywords_flat") or [])



class Library:
    def __init__(self):
        self.version = "builtin"
        self.warnings = []
        self.emotions = {}
        self.reactions = {}
        self.gestures = {}
        self.pulses = {}
        self.combinations = {}          # frozenset(member ids) -> combination dict
        self.conflicts = set()          # frozenset({a, b})
        self.events = {}
        self.character_decay_profiles = {}
        self.rules = {}
        self.profile = {"technology": "png_softbody", "capabilities": {}}
        self._names = {}

    # ---------- lookup ----------
    def resolve_name(self, text):
        """Resolve IDs, display names and aliases through the native Rust vocabulary."""
        import importlib

        extension = importlib.import_module("kira_emotional_engine")
        projection = [
            {"id": emotion.id, "name": emotion.name, "aliases": list(emotion.aliases)}
            for emotion in self.emotions.values()
        ]
        return extension.resolve_emotion_name_json(
            str(text or ""),
            json.dumps(projection, ensure_ascii=False, separators=(",", ":")),
        )

    def get(self, emotion_id):
        return self.emotions.get(emotion_id)

    def capability(self, name):
        return bool((self.profile.get("capabilities") or {}).get(name))

    def reaction_for(self, emotion):
        """Reaction dict for an emotion, following capability gating and fallbacks. Never fails."""
        seen = set()
        e = emotion
        while e is not None and e.id not in seen:
            seen.add(e.id)
            r = self._usable_reaction(e.reaction)
            if r is not None:
                return r
            e = self.emotions.get(e.fallback)
        return self.reactions.get("neutral") or {"face": dict(NEUTRAL_FACE), "gesture": "idle", "base_mood": "neutral"}

    def _usable_reaction(self, reaction_id):
        seen = set()
        while reaction_id and reaction_id not in seen:
            seen.add(reaction_id)
            r = self.reactions.get(reaction_id)
            if r is None:
                return None
            if all(self.capability(c) for c in r.get("requires", [])):
                return r
            reaction_id = r.get("fallback")
        return None

    def gesture(self, name):
        return self.gestures.get(name) or {}

    def combination(self, a, b):
        return self.combinations.get(frozenset((a, b)))

    def in_conflict(self, a, b):
        return frozenset((a, b)) in self.conflicts

    # ---------- loading ----------
    @classmethod
    def load(cls, directory=None):
        """Load, merge and validate emotion-library assets in the native Rust runtime."""
        import importlib

        base = Path(directory or DEFAULT_LIBRARY_DIR)
        extension = importlib.import_module("kira_emotional_engine")
        loaded = json.loads(extension.load_emotion_library_json(str(base)))
        if not isinstance(loaded, dict):
            raise ValueError("Rust emotion-library loader returned an invalid payload")

        lib = cls()
        lib.version = str(loaded.get("version") or "builtin")
        lib.warnings = [
            str(item) for item in loaded.get("warnings", [])
            if isinstance(item, str)
        ]
        lib._add_emotions({"emotions": loaded.get("emotions") or []}, "Rust emotion library")
        lib._add_reactions({
            "reactions": loaded.get("reactions") or {},
            "character_decay_profiles": loaded.get("character_decay_profiles") or {},
        }, "Rust emotion library")
        lib._add_combinations({
            "combinations": loaded.get("combinations") or [],
            "conflicts": loaded.get("conflicts") or [],
        })
        lib._add_events({"events": loaded.get("events") or {}})
        lib.rules = loaded.get("rules") if isinstance(loaded.get("rules"), dict) else {}
        lib.gestures = loaded.get("gestures") if isinstance(loaded.get("gestures"), dict) else {}
        lib.pulses = loaded.get("pulses") if isinstance(loaded.get("pulses"), dict) else {}
        lib.profile = loaded.get("profile") if isinstance(loaded.get("profile"), dict) else {
            "technology": "png_softbody", "capabilities": {}
        }
        lib._finish()
        return lib

    def _read(self, path, kind):
        try:
            data = json.loads(Path(path).read_text(encoding="utf-8"))
        except FileNotFoundError:
            self.warnings.append(f"فایل {Path(path).name} پیدا نشد.")
            return None
        except Exception as exc:
            self.warnings.append(f"فایل {Path(path).name} قابل خواندن نبود ({exc}).")
            return None
        if not isinstance(data, dict):
            self.warnings.append(f"ساختار {Path(path).name} معتبر نیست.")
            return None
        try:
            import importlib

            extension = importlib.import_module("kira_emotional_engine")
            validated = extension.validate_emotion_library_document_json(
                json.dumps(data, ensure_ascii=False, allow_nan=False),
                kind,
            )
            return json.loads(validated)
        except Exception as exc:
            self.warnings.append(f"{Path(path).name}: سند کتابخانه‌ی احساسات معتبر نیست ({exc}).")
            return None

    def _add_emotions(self, data, source, allow_override=False):
        for raw in (data or {}).get("emotions", []):
            try:
                emo = Emotion(raw)
            except Exception as exc:
                self.warnings.append(f"{source}: یک احساس نامعتبر نادیده گرفته شد ({exc}).")
                continue
            if emo.id in self.emotions and not (allow_override and raw.get("override")):
                self.warnings.append(f"{source}: شناسه‌ی تکراری «{emo.id}» نادیده گرفته شد.")
                continue
            self.emotions[emo.id] = emo

    def _add_reactions(self, data, source, allow_override=False):
        profiles = data.get("character_decay_profiles") or {}
        if isinstance(profiles, dict):
            self.character_decay_profiles.update(profiles)
        for rid, reaction in (data.get("reactions") or {}).items():
            if isinstance(reaction, dict):
                self.reactions[rid] = dict(reaction)

    def _add_combinations(self, data):
        for pair in (data or {}).get("conflicts", []):
            if isinstance(pair, list) and len(pair) == 2:
                self.conflicts.add(frozenset(str(p).lower() for p in pair))
        for combo in (data or {}).get("combinations", []):
            members = [str(m).lower() for m in combo.get("members", [])]
            if len(members) == 2:
                self.combinations[frozenset(members)] = {**combo, "members": members}

    def _add_events(self, data):
        for name, ev in ((data or {}).get("events") or {}).items():
            if isinstance(ev, dict):
                self.events[name] = ev

    def _load_pack(self, path):
        try:
            data = json.loads(Path(path).read_text(encoding="utf-8"))
        except Exception as exc:
            self.warnings.append(f"پک {path.name} خوانده نشد ({exc}).")
            return
        if not isinstance(data, dict) or data.get("schema_version", SUPPORTED_SCHEMA) != SUPPORTED_SCHEMA:
            self.warnings.append(f"پک {path.name} نسخه یا ساختار پشتیبانی‌شده ندارد.")
            return
        self._add_emotions(data, path.name, True)
        self._add_reactions(data, path.name, True)
        self._add_combinations(data)
        self._add_events(data)
        pack = data.get("animation") or {}
        self.gestures.update(pack.get("gestures") or {})
        self.pulses.update(pack.get("pulses") or {})

    def _finish(self):
        if "neutral" not in self.emotions:
            self.emotions["neutral"] = Emotion({"id": "neutral", "name": "Neutral", "category": "basic",
                                                "default_intensity": 0, "priority": 0, "reaction": "neutral"})
        if "neutral" not in self.reactions:
            self.reactions["neutral"] = {"face": dict(NEUTRAL_FACE), "gesture": "idle", "base_mood": "neutral"}
        self._names = {}
        for emo in self.emotions.values():
            for n in [emo.name.lower().replace(" ", "_")] + emo.aliases:
                self._names.setdefault(n.replace(" ", "_"), emo.id)
        for emo in self.emotions.values():
            if self._usable_reaction(emo.reaction) is None:
                self.warnings.append(f"احساس «{emo.id}»: واکنش «{emo.reaction}» پیدا نشد؛ از fallback استفاده می‌شود.")
            for g in [self.reaction_for(emo).get("gesture")]:
                if g and g != "idle" and g not in self.gestures:
                    self.warnings.append(f"احساس «{emo.id}»: انیمیشن «{g}» در پک انیمیشن نیست؛ فقط حالت چهره اعمال می‌شود.")

