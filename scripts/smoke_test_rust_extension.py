"""Smoke-test the built PyO3 module's public runtime API.

Run after scripts/build_rust_extension.bat with the same Python interpreter.
Maturin may install a Python package wrapper whose __init__.py re-exports the
native extension from a same-named submodule. Validate the native submodule,
not the wrapper package's __file__.
"""
import importlib
import json
from importlib.machinery import EXTENSION_SUFFIXES

import kira_emotional_engine as engine_package
import kira_memory_engine as memory_package


NATIVE_MODULE_NAME = f"{engine_package.__name__}.kira_emotional_engine"
native_module = importlib.import_module(NATIVE_MODULE_NAME)

REQUIRED_EXPORTS = ("EmotionalEngine", "CharacterState", "SelfAwarenessRuntime")
for module_label, module in (
    ("package", engine_package),
    ("native extension", native_module),
):
    missing = [name for name in REQUIRED_EXPORTS if not hasattr(module, name)]
    if missing:
        raise RuntimeError(
            f"{module_label} is missing extension exports: " + ", ".join(missing)
        )

if not hasattr(memory_package, "MemoryEngine"):
    raise RuntimeError("kira_memory_engine package is missing MemoryEngine")
if not callable(getattr(memory_package.MemoryEngine, "checkpoint_and_backup", None)):
    raise RuntimeError("kira_memory_engine is missing the graceful-shutdown checkpoint API")

native_path = getattr(native_module, "__file__", None)
if not native_path or not any(native_path.endswith(suffix) for suffix in EXTENSION_SUFFIXES):
    raise RuntimeError(
        "kira_emotional_engine native submodule did not resolve to a compiled extension: "
        + repr(native_path)
    )

engine = native_module.EmotionalEngine.with_config(now=100.0)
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

restored = native_module.EmotionalEngine.from_json_with_config(engine.to_json())
restored_snapshot = restored.snapshot(103.0)
if restored_snapshot["emotions"] != snapshot["emotions"]:
    raise RuntimeError("State round-trip changed the emotion projection")

print(
    "PyO3 runtime smoke test passed:",
    ", ".join(REQUIRED_EXPORTS),
    "+ MemoryEngine.checkpoint_and_backup",
    "from",
    native_path,
    "(package wrapper:",
    engine_package.__file__ + ")",
)
