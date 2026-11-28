# Kira Rust workspace

This directory is the Rust migration boundary for Kira's deterministic character-state systems.

## Workspace

- `emotional_engine/`: first crate; PyO3 emotion engine plus typed identity, user/reply/feedback events, emotional-memory provenance, relationship continuity, evidence-bounded self-model, and a per-character runtime registry.
- `ARCHITECTURE.md`: verified Python source inventory, target ownership, invariants, rollout and acceptance gates.
- `PYTHON_BRIDGE.md`: adapter, compatibility, shadow-mode and rollback contract.
- `PARITY_MATRIX.md`: explicit list of existing Python behaviors and current Rust parity gaps.
- `SELF_AWARENESS_EVALUATION.md`: measurable ten-dimension evaluation rubric.

## Build commands

From the repository root:

```powershell
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo test --manifest-path rust/Cargo.toml --workspace
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
```

The crate requires Rust 1.85 or newer (PyO3 0.30.1) and Python 3.9 or newer. PyO3 0.30.1 is selected because it includes confirmed Python 3.15 support.\n\nBuild the Python extension from the crate directory with maturin:

```powershell
cd rust/emotional_engine
python -m pip install maturin
maturin develop --features python-extension
```

## Prebuild status

The workspace, module boundaries, per-character isolation contract, typed event vocabulary, memory/relationship/self-model data contracts, bridge contract, parity matrix, and evaluation rubric are present on branch `کیرا-rust`.

**Not yet accepted:** cargo compilation/tests, Windows PyO3 wheel/import, full Python parity fixtures, persistence migration, and production wiring. The Python implementation remains authoritative. Do not enable the Rust path in the application until those gates pass.
