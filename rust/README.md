# Kira Rust workspace

This directory is the Rust migration boundary for Kira's deterministic character-state systems.

- `emotional_engine/`: first crate; currently contains the initial PyO3 emotion engine plus typed identity, event, memory, reflection and character-registry contracts.
- `ARCHITECTURE.md`: verified Python source inventory, target ownership, invariants, rollout and acceptance gates.

From the repository root:

```powershell
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo test --manifest-path rust/Cargo.toml --workspace
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
```

The Python implementation remains authoritative. No Rust state is wired into the production chat path until parity fixtures and the Windows PyO3 build pass.
