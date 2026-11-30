"""Smoke-test the built PyO3 module's public runtime API.

Run after scripts/build_rust_extension.bat with the same Python interpreter.
"""
import json
from importlib.machinery import EXTENSION_SUFFIXES

import kira_emotional_engine as engine_module


REQUIRED_EXPORTS = ("EmotionalEngine", "CharacterState", "SelfAwarenessRuntime")
missing = [name for name in REQUIRED_EXPORTS if not hasattr(engine_module, name)]
if missing:
    raise RuntimeError("Missing extension exports: " + ", ".join(missing))

module_path = getattr(engine_module, "__file__", None)
if not module_path or not any(module_path.endswith(suffix) for suffix in EXTENSION_SUFFIXES):
    raise RuntimeError(
        "kira_emotional_engine resolved to a non-native module instead of a compiled extension: "
        + repr(module_path)
    )

engine = engine_module.EmotionalEngine.with_config(now=100.0)
engine.observe_user_message(["down"], 100.0)
engine.on_model_signals(["praise"], 101.0, 0.6)
engine.observe_reply(["happy"], 35.0, 102.0)
engine.trigger_event(
    "extension_smoke_test",
    103.0,
    json.dumps({"runtime_emotions": {"curious": 2.0}, "runtime_behaviors": {}}),
    "wheel import smoke test",
)

snapshot = engine.snapshot(103.0)
required_fields = {
    "emotions",
    "behaviors",
    "energy",
    "relationship",
    "last_interaction",
    "user_states",
    "recent_events",
}
missing_fields = required_fields.difference(snapshot)
if missing_fields:
    raise RuntimeError("Rust snapshot is missing fields: " + ", ".join(sorted(missing_fields)))
if snapshot["energy"] >= 76.0:
    raise RuntimeError("User/reply transitions did not update energy")
if "happy" not in snapshot["emotions"]:
    raise RuntimeError("Reply transition did not update the emotion state")
if not any(event["name"] == "extension_smoke_test" for event in snapshot["recent_events"]):
    raise RuntimeError("Event transition was not recorded")

restored = engine_module.EmotionalEngine.from_json_with_config(engine.to_json())
restored_snapshot = restored.snapshot(103.0)
if restored_snapshot["emotions"] != snapshot["emotions"]:
    raise RuntimeError("State round-trip changed the emotion projection")

print(
    "PyO3 runtime smoke test passed:",
    ", ".join(REQUIRED_EXPORTS),
    "from",
    module_path,
)
