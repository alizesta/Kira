# AOne Rust workspace

**Active branch:** `new-main`  
**Production path:** React/TypeScript UI → Tauri 2 → Rust Host → Rust Application Runtime → domain crates.

This workspace contains the production Rust application and its domain/adaptor crates. Source presence is not proof that a feature is registered, reachable or accepted on Windows.

## Main crate responsibilities

- `aone-core/`: shared identity, typed contracts, policy/version primitives and boundary abstractions.
- `aone-ipc/`: canonical IPC schema, validation, dispatch metadata and safe envelopes.
- `aone-chat/`: provider-neutral context, route/gateway contracts, queueing, cancellation and tool orchestration.
- `aone-memory-engine/`: AOne-scoped Memory state, retrieval and typed operations.
- `aone_emotional_engine/`: AOne-scoped internal Emotion state and persistence contract.
- `aone_vision/` and `aone_capability/`: consent/frame policy and capability authorization/execution contracts.
- `aone_app/`: use cases, Settings, lifecycle and typed ports.
- `aone_providers/`: provider-specific protocol and streaming adapters, including Gemini Live and Computer Use.
- `aone_voice_runtime/` and `aone_voice_live_bridge/`: audio runtime and Live transport mechanics.
- `aone_desktop/`: desktop backend and shared input lease.
- `aone_host/`: production composition root, concrete adapters, IPC registration and event delivery.

The PyO3 bridge remains an integration edge for the Memory and Emotion crates where used; it is not a character/avatar runtime and does not own desktop lifecycle, provider routing or tool authorization.

## Maintained references

- [Architecture](ARCHITECTURE.md) — ownership and dependency invariants.
- [Python bridge](PYTHON_BRIDGE.md) — lifecycle and native API contracts.
- [Memory architecture](MEMORY_ARCHITECTURE.md) — Memory schema and migration boundaries.
- [Cross-domain contract](CROSS_DOMAIN_CONTRACT.md) — versioned DTO and event rules.
- [Parity matrix](PARITY_MATRIX.md) — authored coverage and owner acceptance gates.
- [Root architecture reference](../docs/ARCHITECTURE_REFERENCE.md).
- [Runtime reference](../docs/RUNTIME_REFERENCE.md).
- [Active tracker](../PROJECT_TRACKER.md) — only active task queue.

## Toolchain and checks

Use the repository-pinned Rust toolchain and lockfile. From the repository root, the workspace checks are:

```powershell
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo check --manifest-path rust/Cargo.toml --workspace --locked
cargo test --manifest-path rust/Cargo.toml --workspace --locked
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --locked -- -D warnings
```

The supported Windows extension build entry point, where PyO3 artifacts are required, is:

```bat
scripts\build_rust_extension.bat
```

These commands were not executed as part of the documentation review. Do not claim a Build, test, benchmark, import or Windows runtime pass without recording its actual command, commit and environment.

## Owner acceptance boundaries

Windows-only Credential Manager, audio device, capture, installer, WebView2, migration and native extension behavior must be checked on supported Windows hardware. Linux tests or CI compilation do not establish Windows acceptance. Use [LOCAL_TESTER.md](../LOCAL_TESTER.md) only for owner-run acceptance and [PROJECT_TRACKER.md](../PROJECT_TRACKER.md) for official task status.
