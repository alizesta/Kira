"""Loads and validates the external emotion library (JSON only, versioned, no code execution)."""
import json
from pathlib import Path

DEFAULT_LIBRARY_DIR = Path(__file__).resolve().parent.parent.parent / "emotion_library"

class Emotion:
    __slots__ = ("id", "name", "category", "aliases", "meaning", "default_intensity", "priority", "duration",
                 "reaction", "animation", "t_in", "t_out", "fallback", "keywords")

    def __init__(self, d):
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
        """Resolve capability-gated reaction fallbacks in the native Rust library policy."""
        import importlib

        extension = importlib.import_module("kira_emotional_engine")
        emotions = [
            {"id": item.id, "reaction": item.reaction, "fallback": item.fallback}
            for item in self.emotions.values()
        ]
        return json.loads(extension.resolve_emotion_reaction_json(
            emotion.id,
            json.dumps(emotions, ensure_ascii=False, separators=(",", ":")),
            json.dumps(self.reactions, ensure_ascii=False, allow_nan=False, separators=(",", ":")),
            json.dumps(self.profile, ensure_ascii=False, allow_nan=False, separators=(",", ":")),
        ))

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
        required = {
            "version": str,
            "warnings": list,
            "emotions": list,
            "reactions": dict,
            "character_decay_profiles": dict,
            "combinations": list,
            "conflicts": list,
            "events": dict,
            "rules": dict,
            "gestures": dict,
            "pulses": dict,
            "profile": dict,
        }
        if not isinstance(loaded, dict):
            raise ValueError("Rust emotion-library loader returned an invalid payload")
        invalid = [
            key for key, expected in required.items()
            if key not in loaded or not isinstance(loaded[key], expected)
        ]
        if invalid:
            raise ValueError(
                "Rust emotion-library loader returned invalid fields: " + ", ".join(invalid)
            )

        lib = cls()
        lib.version = loaded["version"]
        if any(not isinstance(item, str) for item in loaded["warnings"]):
            raise ValueError("Rust emotion-library warnings must be strings")
        lib.warnings = list(loaded["warnings"])
        lib._add_emotions({"emotions": loaded["emotions"]}, "Rust emotion library")
        lib._add_reactions({
            "reactions": loaded["reactions"],
            "character_decay_profiles": loaded["character_decay_profiles"],
        })
        lib._add_combinations({
            "combinations": loaded["combinations"],
            "conflicts": loaded["conflicts"],
        })
        lib._add_events({"events": loaded["events"]})
        lib.rules = loaded["rules"]
        lib.gestures = loaded["gestures"]
        lib.pulses = loaded["pulses"]
        lib.profile = loaded["profile"]
        lib._finish()
        return lib

    def _add_emotions(self, data, source):
        for raw in (data or {}).get("emotions", []):
            try:
                emotion = Emotion(raw)
            except (KeyError, TypeError, ValueError) as error:
                raise ValueError(f"{source}: Rust returned an invalid normalized emotion DTO") from error
            if emotion.id in self.emotions:
                raise ValueError(f"{source}: Rust returned duplicate emotion ID {emotion.id!r}")
            self.emotions[emotion.id] = emotion

    def _add_reactions(self, data):
        profiles = data.get("character_decay_profiles")
        reactions = data.get("reactions")
        if not isinstance(profiles, dict) or not isinstance(reactions, dict):
            raise ValueError("Rust returned invalid reaction/profile DTOs")
        self.character_decay_profiles.update(profiles)
        for reaction_id, reaction in reactions.items():
            if not isinstance(reaction, dict):
                raise ValueError(f"Rust returned invalid reaction DTO {reaction_id!r}")
            self.reactions[reaction_id] = dict(reaction)

    def _add_combinations(self, data):
        conflicts = data.get("conflicts")
        combinations = data.get("combinations")
        if not isinstance(conflicts, list) or not isinstance(combinations, list):
            raise ValueError("Rust returned invalid emotion combination DTOs")
        for pair in conflicts:
            if not isinstance(pair, list) or len(pair) != 2 or any(not isinstance(item, str) for item in pair):
                raise ValueError("Rust returned an invalid emotion conflict pair")
            self.conflicts.add(frozenset(item.lower() for item in pair))
        for combo in combinations:
            if not isinstance(combo, dict):
                raise ValueError("Rust returned an invalid emotion combination")
            members = combo.get("members")
            if not isinstance(members, list) or len(members) != 2 or any(not isinstance(item, str) for item in members):
                raise ValueError("Rust returned an invalid emotion combination member list")
            normalized = [member.lower() for member in members]
            self.combinations[frozenset(normalized)] = {**combo, "members": normalized}

    def _add_events(self, data):
        events = data.get("events")
        if not isinstance(events, dict):
            raise ValueError("Rust returned an invalid event DTO")
        for name, event in events.items():
            if not isinstance(event, dict):
                raise ValueError(f"Rust returned invalid event rule {name!r}")
            self.events[name] = event

    def _finish(self):
        for emo in self.emotions.values():
            reaction = self.reaction_for(emo)
            gesture = reaction.get("gesture")
            if gesture and gesture != "idle" and gesture not in self.gestures:
                self.warnings.append(f"احساس «{emo.id}»: انیمیشن «{gesture}» در پک انیمیشن نیست؛ فقط حالت چهره اعمال می‌شود.")
