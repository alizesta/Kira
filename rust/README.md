# Kira Rust workspace

**Active branch:** `new-main`  
**Status:** source implementation is present; Windows builds, PyO3 imports, runtime behavior and owner-managed tests remain unverified.

## Workspace crates

- `kira-core/`: shared character identity, versioned cross-domain contracts, policy versioning, time and SQLite primitives.
- `emotional_engine/`: per-character emotional state, transitions, relationship, emotional memories, learning, self-model, behavior policy, persistence and PyO3 bridge.
- `memory_engine/`: per-character long-term facts, evidence, summaries, habits, voice samples, extraction, ingestion, retrieval, prompt construction, lifecycle and PyO3 bridge.

Python is the application boundary: it supplies UI/avatar presentation, LLM/provider and embedding calls, chat-history access, audio/TTS, and application lifecycle. It does not provide a fallback implementation for Rust-owned emotion or long-term-memory state.

See:
- [Architecture](ARCHITECTURE.md) for ownership and invariants.
- [Python bridge](PYTHON_BRIDGE.md) for lifecycle and native API contracts.
- [Memory architecture](MEMORY_ARCHITECTURE.md) for the fresh schema-v3 memory store and intentional non-import of legacy memory files.
- [Cross-domain contract](CROSS_DOMAIN_CONTRACT.md) for versioned DTO and event rules.
- [Parity matrix](PARITY_MATRIX.md) for authored parity coverage and owner acceptance gates.
- [Unified Harness architecture](../docs/ARCHITECTURE_REFERENCE.md) for the single run/runtime ownership design.
- [Active project tracker](../PROJECT_TRACKER.md) for the Kira Optimization program (40 evidence-gated architecture, reliability, security and performance tasks).

## Consolidated migration records

- [KRP-010–016: Core and runtime foundations](docs/MIGRATION_KRP_010_016.md)
- [KRP-017–024: Character, memory, voice, vision and research](docs/MIGRATION_KRP_017_024.md)
- [KRP-025–029: Execution, diagnostics and acceptance](docs/MIGRATION_KRP_025_029.md)
- [Voice architecture and migration evidence](VOICE_ARCHITECTURE_REFERENCE.md)
- [Current task specification](docs/TASKS_SPEC.md)
- [Stage acceptance records](docs/STAGE4_ACCEPTANCE.md) · [Stage 5](docs/STAGE5_ACCEPTANCE.md)

## Toolchain

- Rust 1.85 or newer.
- Python 3.11 or newer for the memory extension; the emotion crate declares Python 3.9+.
- Maturin 1.7 or newer.

## Workspace verification

Run from the repository root in the Windows development environment:

```powershell
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo check --manifest-path rust/Cargo.toml --workspace --locked
cargo test --manifest-path rust/Cargo.toml --workspace --locked
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --locked -- -D warnings
```

These commands are owner-run acceptance checks. They have **not** been executed as part of this source-only review.

## Build and install both Python extensions

From the repository root:

```bat
scripts\build_rust_extension.bat
```

The script is the supported Windows build entry point. It builds and installs both the emotional and memory PyO3 wheels into the selected Python environment and runs the extension smoke test. Use `.venv\Scripts\python.exe` by default, or set `KIRA_PYTHON` to the target interpreter.

For a single crate, run from its directory:

```powershell
python -m pip install maturin
maturin develop --release --features python-extension
```

## Owner acceptance still required

1. Run the locked workspace format/check/test/Clippy commands.
2. Build and import both native extensions using the supported Windows interpreter.
3. Run Python/Rust boundary, persistence, lifecycle and parity suites.
4. Verify interleaved Kira/Ren/Mika operations, restart/restore, corrupt-store preservation and backup recovery.
5. Run the memory retrieval benchmark at 1k/10k/100k facts and record measured results.
6. Verify emotion legacy migration against copied real character data before retiring its compatibility readers. Existing long-term-memory files are intentionally not imported; each new character memory store starts empty.

No build, test, benchmark or Windows runtime pass is claimed by this document.
