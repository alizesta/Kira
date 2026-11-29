# Kira Emotional Engine (Rust)

This crate is the first Rust implementation slice for the shared emotional runtime.

## Responsibilities

- Deterministic emotion and behavior state transitions
- Time-based decay and energy recovery
- Explicit, validated user-signal application
- Reply-emotion carry-over
- JSON state serialization for persistence adapters
- Python extension boundary through PyO3

The engine is intentionally character-agnostic. Kira, Ren, and Mika each receive a separate engine instance and separate persisted state. No global mutable emotional state is shared between characters.

## Build and test

```bash
cargo test --manifest-path rust/emotional_engine/Cargo.toml
```

The Python extension is built as a PyO3 extension module named `kira_emotional_engine`. Python integration and migration of the existing runtime are subsequent tasks; the current Python implementation remains authoritative until parity tests pass.

## Design constraints

- The caller supplies timestamps so tests are deterministic.
- The single-signal compatibility method rejects unknown signal names with `ValueError`. The batched `observe_user_message` path mirrors Python classification: unsupported tags are ignored for effects but retained in the de-duplicated message record/event; energy and familiarity are still charged once for the message.
- The LLM does not directly write numerical state.
- The engine has no Qt, provider, network, or UI dependency.
