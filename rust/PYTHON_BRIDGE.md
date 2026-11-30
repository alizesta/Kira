# Python ↔ Rust bridge contract

## Production ownership

The production emotion path uses one native Rust aggregate per character. After first-access migration, Rust is authoritative for deterministic emotional decisions and state. The Python layer is an application adapter; it must not calculate emotion state, maintain a second authoritative state, or silently fall back after a Rust error.

| Responsibility | Owner |
|---|---|
| Classification, validation, emotion/behavior transitions, decay, energy, relationship and initiative policy | Rust |
| Emotional memory, learning, self-model evidence acceptance and reflection limits | Rust |
| Emotion tag parsing/normalization, library/config schema validation and resolution | Rust |
| Emotional prompt-state composition and behavior decision | Rust |
| Aggregate schema, snapshots, persistence, recovery, rollback and per-character storage | Rust |
| Model/provider/audio calls, raw tool-result collection, application lifecycle and OS integration | Python |
| Model transport cleanup, user/body metadata extraction, typed DTO handoff and timestamp supply | Python |
| Prompt prose outside the emotional-state block, avatar asset selection/rendering and Qt/UI | Python |

The Python compatibility facade may format Rust projections for existing callers. Such formatting is not a second decision engine. Model-emitted tags and tool results are untrusted proposals; Rust validates scope, provenance, vocabulary, confidence and bounds before accepting state.

## Native boundary and runtime lifecycle

- The PyO3 module is kira_emotional_engine; python_bridge.rs owns the wrappers while domain modules remain PyO3-independent.
- SelfAwarenessRuntime is the character-scoped aggregate facade. Every character-owned call is supplied with a validated character_id.
- Python's kira/mood.py binds the active character context and sends canonical, timestamped events through kira/emotion/rust_runtime_integration.py.
- On first access, the adapter checks for an interrupted authority marker and asks the native facade to recover the newest valid acknowledged aggregate before exposing the character.
- A Rust error after authority activation propagates to the caller. There is no Python emotional-engine fallback.
- Kira, Ren and Mika have independent aggregate instances, sidecars, recovery markers and rollback state. Shared code/configuration does not imply shared mutable state.

## Persistence, recovery and rollback

Rust owns the emotional snapshot envelope, schema/version validation, candidate selection, recovery and rollback decisions, and the sidecar file operations in rust/emotional_engine/src/persistence.rs through the PyO3 facade. Python supplies the application data directory and validated character identifier; it does not deserialize or edit emotional state.

The bridge exposes native operations for:
- Saving the current aggregate as a versioned per-character generation.
- Restoring the newest valid primary/recovery generation without partially applying a rejected candidate.
- Recovering an interrupted authority transition from its marker and acknowledged generation.
- Capturing and restoring a durable pre-transition rollback point.
- Reading/writing/clearing authority and rollback markers, and sealing a recovery generation.

State-changing canonical events, emotional-memory writes and Self-Model evidence mutations (tool observations and user-confirmed capability evidence) are persisted at their mutation boundary. Semantic snapshots also persist time-driven expiry/progression before returning. Therefore shutdown does not own the only save point: a graceful-shutdown checkpoint is not required for durability, although normal application shutdown must still release its resources. Startup recovery is mandatory and fail-closed.

## Failure and compatibility rules

- Invalid character IDs, cross-character payloads, malformed snapshots, unsupported schemas, impossible timestamps and invalid numeric values fail explicitly.
- Restore validates the candidate before replacing the active aggregate. A failed candidate leaves the current in-memory state unchanged; recovery can try the next validated generation.
- Legacy Python emotion files are migration inputs only. The native importer reads and converts them; the Python adapter supplies paths and immutable profile/config inputs.
- A Rust persistence, classification, decision or projection failure must be surfaced. It must not be hidden by a neutral/default Python result.
- Snapshot schema compatibility and migration behavior are defined in the Rust persistence and aggregate modules; do not infer acceptance from the existence of compatibility code.

## Runtime verification status

Source-level integration and ownership are implemented. The repository owner is responsible for local tests and Windows runtime acceptance. No test, Cargo build, PyO3 import, parity run, crash-injection test or Windows restart test is claimed by this document.

Owner acceptance checklist:
1. Build the native extension with the supported Windows toolchain and import it in Kira's target virtual environment.
2. Run the Rust workspace checks and the relevant Python/native integration suites.
3. Verify first-access migration and restart recovery for Kira, Ren and Mika.
4. Verify simultaneous operations and strict storage/state isolation across all three characters.
5. Exercise invalid/corrupt primary snapshots, recovery-generation fallback and interrupted authority markers.
6. Exercise per-character rollback and confirm another character is unchanged.
7. Launch Kira, send/receive messages, observe emotional prompt/avatar projections, close normally, relaunch and confirm the recovered state.

The source cutover is not equivalent to a runtime PASS. Record actual owner-run results separately from source implementation status.
