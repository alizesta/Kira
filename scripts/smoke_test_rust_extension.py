"""Smoke-test the built PyO3 modules' public runtime APIs.

Run after scripts/build_rust_extension.bat with the same Python interpreter.
The memory exercise uses an isolated temporary directory and never touches user data.
"""
import json
import sys
import tempfile
from importlib.machinery import EXTENSION_SUFFIXES
from pathlib import Path

import kira_emotional_engine as emotion_module
import kira_memory_engine as memory_package
import kira_voice_asr_bridge as voice_bridge


# Maturin may expose the native module directly or through a thin package
# shim that re-exports the PyO3 extension.
native_module = emotion_module


def require_native_extension(package, exported_type, package_name):
    """Return the actual loaded PyO3 binary behind a public package export."""
    owner_module = getattr(exported_type, "__module__", None)
    candidates = []
    if owner_module:
        candidate = sys.modules.get(owner_module)
        if candidate is not None:
            candidates.append(candidate)

    prefix = package.__name__ + "."
    candidates.extend(
        module
        for name, module in tuple(sys.modules.items())
        if name.startswith(prefix) and module is not None
    )
    candidates.append(package)

    for candidate in candidates:
        candidate_path = getattr(candidate, "__file__", None)
        if candidate_path and any(
            candidate_path.endswith(suffix) for suffix in EXTENSION_SUFFIXES
        ):
            return candidate_path

    # Some wheel layouts keep the extension in the package directory while
    # exposing its symbols through a generated __init__.py.
    for package_dir in getattr(package, "__path__", ()):
        for suffix in EXTENSION_SUFFIXES:
            for candidate_path in Path(package_dir).glob("*" + suffix):
                return str(candidate_path)

    resolved = getattr(package, "__file__", None)
    raise RuntimeError(
        package_name + " did not load a compiled PyO3 extension; package resolved to "
        + repr(resolved) + ", exported type module is " + repr(owner_module)
    )


# Verify the native VAD facade contract used by Listener. This is an API
# smoke check only; owner-run fixtures are still required for Python parity.
vad = voice_bridge.VadSegmenter(100)
for index in range(12):
    still_calibrating = vad.calibrate([0.0] * 512)
    if still_calibrating != (index < 11):
        raise RuntimeError("Rust VAD calibration completion contract changed")
if vad.block != 512 or vad.captured_samples != 0 or vad.speaking:
    raise RuntimeError("Rust VAD exposed an invalid initial state")
if vad.feed([0.0] * 512, False, 0.0):
    raise RuntimeError("Rust VAD emitted a speech event for a silent block")
vad.reset()

REQUIRED_EXPORTS = ("EmotionalEngine", "CharacterState", "SelfAwarenessRuntime")
REQUIRED_EMOTION_TELEMETRY = ("set_runtime_log_sink", "flush_runtime_log_sink")
REQUIRED_MEMORY_TELEMETRY = ("set_runtime_log_sink", "flush_runtime_log_sink")
missing = [name for name in REQUIRED_EXPORTS if not hasattr(native_module, name)]
if missing:
    raise RuntimeError("kira_emotional_engine is missing exports: " + ", ".join(missing))

REQUIRED_RUNTIME_METHODS = (
    "production_snapshot_and_save",
    "apply_event_and_save",
    "process_user_message_and_save",
    "process_model_signals_and_save",
    "observe_memory_and_save",
    "process_reply_and_save",
)
missing_runtime_methods = [
    name for name in REQUIRED_RUNTIME_METHODS
    if not callable(getattr(native_module.SelfAwarenessRuntime, name, None))
]
if missing_runtime_methods:
    raise RuntimeError(
        "kira_emotional_engine SelfAwarenessRuntime is ABI-incompatible; missing native API(s): "
        + ", ".join(missing_runtime_methods)
    )

if not callable(getattr(memory_package, "MemoryEngine", None)):
    raise RuntimeError("kira_memory_engine extension is missing MemoryEngine")
if not callable(getattr(memory_package.MemoryEngine, "checkpoint_and_backup", None)):
    raise RuntimeError("kira_memory_engine is missing the graceful-shutdown checkpoint API")
missing_emotion_telemetry = [
    name for name in REQUIRED_EMOTION_TELEMETRY
    if not callable(getattr(native_module.SelfAwarenessRuntime, name, None))
]
if missing_emotion_telemetry:
    raise RuntimeError(
        "kira_emotional_engine is missing telemetry APIs: "
        + ", ".join(missing_emotion_telemetry)
    )
missing_memory_telemetry = [
    name for name in REQUIRED_MEMORY_TELEMETRY
    if not callable(getattr(memory_package, name, None))
]
if missing_memory_telemetry:
    raise RuntimeError(
        "kira_memory_engine is missing telemetry APIs: "
        + ", ".join(missing_memory_telemetry)
    )

native_path = require_native_extension(
    native_module, native_module.EmotionalEngine, "kira_emotional_engine"
)
memory_path = require_native_extension(
    memory_package, memory_package.MemoryEngine, "kira_memory_engine"
)

emotion_events = []
emotion_runtime = native_module.SelfAwarenessRuntime()
if not emotion_runtime.set_runtime_log_sink(
    lambda component, operation, status, duration_ms, trace_id, details:
        emotion_events.append((component, operation, status, duration_ms, trace_id, details))
):
    raise RuntimeError("Emotion Rust telemetry sink could not be installed")
emotion_runtime.register_json(
    json.dumps({
        "id": "kira",
        "display_name": "Kira",
        "identity_version": 1,
        "baseline_traits": {},
    }),
    100.0,
)
emotion_runtime.observe_user_turn("kira", ["down"], [], 0.0, 101.0)
if not emotion_runtime.flush_runtime_log_sink(3000):
    raise RuntimeError("Emotion Rust telemetry queue did not drain")
if not any(
    component == "emotion_engine" and operation == "observe_user_turn"
    for component, operation, *_ in emotion_events
):
    raise RuntimeError("Emotion Rust telemetry did not report observe_user_turn")

# Exercise the production API used by the live avatar. This catches stale PyO3
# wheels that expose SelfAwarenessRuntime but omit the atomic snapshot/checkpoint method.
with tempfile.TemporaryDirectory(prefix="kira-emotion-smoke-") as emotion_data_dir:
    production_snapshot = emotion_runtime.production_snapshot_and_save(
        "kira", emotion_data_dir, 103.0, None
    )
    if not isinstance(production_snapshot, dict) or not isinstance(
        production_snapshot.get("emotion"), str
    ):
        raise RuntimeError(
            "Rust production_snapshot_and_save returned an invalid emotion projection"
        )
    emotion_checkpoint = Path(emotion_data_dir) / "kira.emotion.sqlite3"
    if not emotion_checkpoint.is_file():
        raise RuntimeError(
            "Rust production_snapshot_and_save did not persist its SQLite checkpoint"
        )

    user_turn = json.loads(emotion_runtime.process_user_message_and_save(
        "kira",
        "I feel stressed",
        "smoke-user-turn-1",
        emotion_data_dir,
        104.0,
    ))
    if not isinstance(user_turn, dict) or "stressed" not in user_turn.get("signals", []):
        raise RuntimeError("Atomic user-message transition did not return the expected signal")

    model_turn = json.loads(emotion_runtime.process_model_signals_and_save(
        "kira",
        ["stressed", "praise"],
        "smoke-model-turn-1",
        emotion_data_dir,
        104.5,
    ))
    if (
        not isinstance(model_turn, dict)
        or model_turn.get("signals") != ["praise"]
        or model_turn.get("applied") is not True
    ):
        raise RuntimeError("Atomic model-signal filtering did not reject duplicate user evidence")

    memory_turn = json.loads(emotion_runtime.observe_memory_and_save(
        "kira",
        "interaction",
        "Atomic memory smoke marker: violet lantern.",
        8.0,
        None,
        "smoke-memory-1",
        emotion_data_dir,
        104.75,
    ))
    if (
        not isinstance(memory_turn, dict)
        or memory_turn.get("applied") is not True
        or not isinstance(memory_turn.get("snapshot"), dict)
    ):
        raise RuntimeError("Atomic standalone memory transition returned an invalid response")

    reply_turn = json.loads(emotion_runtime.process_reply_and_save(
        "kira",
        ["sad"],
        70.0,
        "I felt sad during this smoke test.",
        "smoke-reply-1",
        emotion_data_dir,
        105.0,
    ))
    if (
        not isinstance(reply_turn, dict)
        or reply_turn.get("emotions") != ["sad"]
        or not isinstance(reply_turn.get("snapshot"), dict)
    ):
        raise RuntimeError("Atomic reply transition returned an invalid response")

    event_turn = json.loads(emotion_runtime.apply_event_and_save(
        json.dumps({
            "event_id": "smoke-event-1",
            "character_id": "kira",
            "occurred_at": 106.0,
            "confidence": 1.0,
            "provenance": "system",
            "payload": {
                "kind": "initiative",
                "initiative_kind": "check_in",
                "intensity": 5.0,
            },
        }),
        emotion_data_dir,
        106.0,
    ))
    if (
        not isinstance(event_turn, dict)
        or event_turn.get("applied") is not True
        or not isinstance(event_turn.get("snapshot"), dict)
    ):
        raise RuntimeError("Atomic canonical event transition returned an invalid response")
if not emotion_runtime.flush_runtime_log_sink(3000):
    raise RuntimeError("Emotion Rust telemetry queue did not drain after atomic snapshot")
if not any(
    component == "emotion_engine" and operation == "production_snapshot_and_save"
    for component, operation, *_ in emotion_events
):
    raise RuntimeError(
        "Emotion Rust telemetry did not report production_snapshot_and_save"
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

def exercise_memory_runtime(data_dir):
    memory_marker = "Smoke-test memory marker: violet lantern."
    memory_events = []
    if not memory_package.set_runtime_log_sink(
        lambda component, operation, status, duration_ms, trace_id, details:
            memory_events.append((component, operation, status, duration_ms, trace_id, details))
    ):
        raise RuntimeError("Memory Rust telemetry sink could not be installed")
    memory = memory_package.MemoryEngine(data_dir, "kira", timeout_ms=2_000)
    other_characters = {}
    try:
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
        
        # The same data root must still produce physically and logically isolated stores.
        for character_id in ("ren", "mika"):
            other = memory_package.MemoryEngine(data_dir, character_id, timeout_ms=2_000)
            other_marker = f"{character_id} private smoke marker."
            other.add_note(other_marker, 1_800_000_001)
            other_characters[character_id] = (other, other_marker)
        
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
        
        for character_id, (other, other_marker) in other_characters.items():
            own_results = json.loads(other.retrieve(
                f"{character_id} private smoke marker",
                None,
                None,
                1,
                6,
                1_800_000_002,
            ))
            if not any(other_marker in str(item.get("text", "")) for item in own_results):
                raise RuntimeError(f"{character_id} memory store did not return its own note")
            if any(other_marker in str(item.get("text", "")) for item in retrieved):
                raise RuntimeError(f"{character_id} memory leaked into Kira's retrieval")
        
        block = memory.build_block(
            "[]",
            False,
            1_800_000_002,
            "violet lantern",
            2_000,
        )
        if not isinstance(block, str) or memory_marker not in block:
            raise RuntimeError("Memory build_block did not include the retrieved smoke-test note")
        
        # Drain the asynchronous observation worker before the shutdown checkpoint.
        memory.stop_observation_worker()
        backup_path = Path(memory.checkpoint_and_backup())
        if not backup_path.is_file():
            raise RuntimeError("Memory checkpoint did not produce a backup file")
        
        memory.forget_all("1800000005")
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
        if json.loads(memory.stats_json()).get("history_watermark") != "1800000005":
            raise RuntimeError("Memory forget_all did not persist the history watermark")
        for character_id, (other, other_marker) in other_characters.items():
            remaining_other = json.loads(other.retrieve(
                f"{character_id} private smoke marker",
                None,
                None,
                1,
                6,
                1_800_000_004,
            ))
            if not any(other_marker in str(item.get("text", "")) for item in remaining_other):
                raise RuntimeError(f"Kira forget_all unexpectedly affected {character_id}'s memory")
            other.checkpoint_and_backup()
        memory.checkpoint_and_backup()
        if not memory_package.flush_runtime_log_sink(3000):
            raise RuntimeError("Memory Rust telemetry queue did not drain")
        required_memory_operations = {"open_store", "observe_message", "retrieve", "checkpoint_and_backup"}
        recorded_memory_operations = {
            operation for component, operation, *_ in memory_events
            if component == "memory_engine"
        }
        missing_memory_operations = required_memory_operations - recorded_memory_operations
        if missing_memory_operations:
            raise RuntimeError(
                "Memory Rust telemetry did not report: "
                + ", ".join(sorted(missing_memory_operations))
            )
        
    finally:
        # Tracebacks retain this frame on failure. Release native engines here
        # so TemporaryDirectory can remove SQLite files even after an assertion.
        engines = [memory]
        engines.extend(engine for engine, _ in other_characters.values())
        for engine in engines:
            try:
                engine.stop_observation_worker()
            except Exception:
                pass
        engines.clear()
        engine = None
        other_characters.clear()
        memory = None
        other = None

with tempfile.TemporaryDirectory(prefix="kira-memory-smoke-") as data_dir:
    exercise_memory_runtime(data_dir)

print(
    "PyO3 runtime smoke test passed:",
    ", ".join(REQUIRED_EXPORTS),
    "+ emotion/memory Rust telemetry",
    "+ atomic emotion snapshot/checkpoint",
    "+ MemoryEngine observe/retrieve/build_block/checkpoint_and_backup/forget_all",
    "(emotion extension:",
    native_path,
    "| memory extension:",
    memory_path + ")",
)
