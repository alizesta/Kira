"""Smoke-test the built PyO3 modules' public runtime APIs.

Run after scripts/build_rust_extension.bat with the same Python interpreter.
The memory exercise uses an isolated temporary directory and never touches user data.
"""
import importlib
import json
import tempfile
from importlib.machinery import EXTENSION_SUFFIXES
from pathlib import Path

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

if not callable(getattr(memory_package, "MemoryEngine", None)):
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

memory_marker = "Smoke-test memory marker: violet lantern."
with tempfile.TemporaryDirectory(prefix="kira-memory-smoke-") as data_dir:
    memory = memory_package.MemoryEngine(data_dir, "kira", timeout_ms=2_000)
    if memory.character_id != "kira":
        raise RuntimeError("MemoryEngine opened with the wrong character scope")

    # Exercise the normal observation path; extraction may legitimately reject
    # a message, so a deterministic note is added to make retrieval assertions stable.
    memory.observe_message(
        "memory-smoke-message-1",
        "user",
        "I prefer concise answers and clear explanations.",
        1_800_000_000,
        "2027-01-15",
        12,
        True,
    )
    memory.add_note(memory_marker, 1_800_000_001)

    retrieved = json.loads(memory.retrieve(
        "violet lantern",
        None,
        None,
        1,
        6,
        1_800_000_002,
    ))
    if not isinstance(retrieved, list) or not any(
        memory_marker in str(item.get("text", "")) for item in retrieved
    ):
        raise RuntimeError("Memory retrieval did not return the inserted smoke-test note")

    block = memory.build_block(
        "[]",
        False,
        1_800_000_002,
        "violet lantern",
        2_000,
    )
    if not isinstance(block, str) or memory_marker not in block:
        raise RuntimeError("Memory build_block did not include the retrieved smoke-test note")

    backup_path = Path(memory.checkpoint_and_backup())
    if not backup_path.is_file():
        raise RuntimeError("Memory checkpoint did not produce a backup file")

    memory.forget_all("memory-smoke-watermark")
    remaining = json.loads(memory.retrieve(
        "violet lantern",
        None,
        None,
        1,
        6,
        1_800_000_003,
    ))
    if remaining:
        raise RuntimeError("Memory forget_all left retrievable facts behind")
    if json.loads(memory.stats_json()).get("history_watermark") != "memory-smoke-watermark":
        raise RuntimeError("Memory forget_all did not persist the history watermark")
    memory.checkpoint_and_backup()

print(
    "PyO3 runtime smoke test passed:",
    ", ".join(REQUIRED_EXPORTS),
    "+ MemoryEngine observe/retrieve/build_block/checkpoint_and_backup/forget_all",
    "from",
    native_path,
    "(package wrapper:",
    engine_package.__file__ + ")",
)
