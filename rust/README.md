# Kira Rust workspace

This directory is the Rust migration boundary for Kira's deterministic character-state systems.

## Workspace

- `emotional_engine/`: first crate; PyO3 emotion engine and per-character `CharacterState` snapshot bridge plus typed identity, events, emotional memory, relationship continuity and evidence-bounded self-model.
- `ARCHITECTURE.md`: verified Python source inventory, target ownership, invariants, rollout and acceptance gates.
- `PYTHON_BRIDGE.md`: adapter, compatibility, character-scoped sidecar persistence, shadow-mode and rollback contract.
- `PARITY_MATRIX.md`: explicit list of existing Python behaviors and current Rust parity gaps.
- `SELF_AWARENESS_EVALUATION.md`: measurable ten-dimension evaluation rubric.

## Build commands

From the repository root:

```powershell
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo check --manifest-path rust/Cargo.toml --workspace
cargo test --manifest-path rust/Cargo.toml --workspace
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
```

The crate requires Rust 1.85 or newer (PyO3 0.30.1) and Python 3.9 or newer. PyO3 0.30.1 is selected because it includes confirmed Python 3.15 support.

Build and import the Python extension on Windows from the repository root:

```bat
scripts\build_rust_extension.bat
```

The script prefers `.venv\Scripts\python.exe` (or accepts an explicit `KIRA_PYTHON`), requires Rust 1.85+ and Maturin, builds and installs the release wheel into that interpreter, checks the `EmotionalEngine`, `CharacterState` and `SelfAwarenessRuntime` exports, then runs `scripts/smoke_test_rust_extension.py` against the real extension. The smoke test exercises user/model/reply/event transitions, snapshot fields and JSON state round-trip. If Maturin is missing, install it in the selected environment with `python -m pip install maturin`.

For a manual build from the crate directory:

```powershell
cd rust/emotional_engine
python -m pip install maturin
maturin develop --release --features python-extension
```

After the local extension build, run the real Python/Rust parity harness from the repository root:

```powershell
python -m unittest discover -s tests -p "test_rust_emotion_shadow_integration.py"
python -m unittest discover -s tests -p "test_rust_emotion_shadow.py"
```

The integration suite requires the actual PyO3 module and fails explicitly if it is unavailable; it never silently skips.


## Prebuild status

The workspace, module boundaries, per-character isolation contract, typed event vocabulary, memory/relationship/self-model data contracts, bridge contract, parity matrix, and evaluation rubric are present on branch `کیرا-rust`.

Run the KR-09 Python rollout and mood integration suites from the repository root:

```powershell
python -m unittest discover -s tests -p "test_rust_rollout.py"
python -m unittest discover -s tests -p "test_rust_runtime_integration.py"
```

**Not yet accepted:** cargo compilation/tests, Windows PyO3 wheel/import, full Python/Rust parity fixtures and Rust authority migration. The diagnostic shadow path is connected to `kira/mood.py` but defaults off and must remain opt-in. Python remains authoritative; do not promote Rust output to prompts, avatar state or persistence until every acceptance gate passes.

## Modular domain layout

The crate is being organized as a modular domain core rather than a single all-purpose engine:

- `emotional_engine.rs`: stable engine/PyO3 compatibility surface.
- `emotional_engine/config.rs`: validated runtime policy.
- `emotional_engine/signal_effects.rs`: signal vocabulary and deterministic impulses.
- `emotional_engine/state.rs`: serializable state and numeric transition helpers.
- `emotional_engine/tests.rs`: focused engine behavior and parity tests.
- `events.rs`, `identity.rs`, `relationship.rs`, `memory.rs`, `introspection.rs`, `runtime.rs`, `snapshot.rs`: independent domain contracts and per-character state boundary.
- `python_bridge.rs`: narrow PyO3 wrapper; persistence remains an explicit Python adapter and is not production-wired.
- `kira/emotion/rust_policy.py`, `rust_shadow.py`, `rust_persistence.py`: policy projection, in-memory shadow and opt-in per-character sidecar persistence.

The broader `self_awareness` coordinator and dedicated behavior/learning modules are architectural targets, not yet completed implementations. See `ARCHITECTURE.md` for ownership rules and migration boundaries. Do not interpret a planned module or a data contract as a finished capability.


## KR-09 rollout scaffold

`kira/emotion/rust_rollout.py` implements an opt-in per-character dispatch controller with default Python routing, isolated feature toggles, disable-on-Rust-error and Python fallback. `kira/emotion/rust_runtime_integration.py` connects it to the character-scoped mood lifecycle in diagnostic shadow mode; Python remains authoritative. Native/PyO3, Windows packaging and real parity gates remain unverified. Contract tests are in `tests/test_rust_rollout.py` and `tests/test_rust_runtime_integration.py` (not run in this environment).
