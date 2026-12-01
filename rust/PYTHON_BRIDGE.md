# Python ↔ Rust Bridge Contract

**Production branch:** `new-main`  
**Verification:** source review only; native build/import and application acceptance are owner-run and remain pending.

## Production ownership

Python is the application adapter. The Rust emotion engine is the sole owner of deterministic emotional state, relationship transitions, emotional memories, learning, self-model policy, persistence and recovery.

The production adapter is `kira/emotion/rust_runtime_integration.py` and its `RustEmotionRuntime` facade. The native entry point is PyO3 `PySelfAwarenessRuntime`, which delegates to `SelfAwarenessRuntime` and its per-character `CharacterRegistry`.

Python retains UI/Qt and avatar presentation, LLM/provider calls, audio/TTS, chat-database access, external tool execution and application lifecycle wiring. It does not keep a parallel emotion state machine or fallback emotion implementation.

## Character lifecycle and concurrency

- Python opens a character through the native lifecycle API with its profile, explicit time and legacy source locations.
- Rust restores the newest valid per-character SQLite checkpoint. If no Rust generation exists, the native importer performs the legacy import.
- Python passes each operation's character ID and timestamp. Rust validates scope and time before changing state.
- The PyO3 adapter resolves one runtime handle per character, releases the registry lock, then acquires only that character's mutex. Native calls release the GIL.
- Closing a character flushes its current complete aggregate to the journaled SQLite store.
- Production reads that require immediate durability use `production_snapshot_and_save`: Rust builds the production projection, captures the matching aggregate, and writes that exact checkpoint while holding the same per-character runtime mutex. Keep this as one native operation; separate projection and save calls can interleave with another state mutation and persist a different generation from the one returned to the caller.
- Shutdown errors and native operation failures must remain visible; Python must not silently switch to a retired emotion implementation.

## Serialization contract

The complete aggregate API (`snapshot_json` / `restore_snapshot_json`) uses canonical **schema v5**. The top-level document contains `schema_version`, `character_id`, `captured_at`, `profile`, `emotional_state`, `runtime_config`, `self_model`, `emotional_memories` and `learning`.

Domain members are JSON objects/arrays, not JSON-encoded strings. The learning member contains its revision/profile/history fields without a second schema-version or character wrapper. There is no nested snapshot envelope. The SQLite checkpoint and journal store the same complete schema-v5 document.

The decoder currently retains bounded compatibility readers for bare schema v3 and aggregate schema v4. The sidecar reader retains schema-1/2 wrappers and the native importer retains the former Python runtime format. These are migration-only paths; they must not be removed until the owner verifies migration against copied real Kira/Ren/Mika data. Current writes emit schema v5 only. Opening a pre-v5 SQLite checkpoint upgrades it to v5; a changed library runtime configuration is also persisted so a restart does not silently revert the configured decay profile.

High-frequency application calls use typed PyO3 arguments/results where defined. JSON remains at explicit document boundaries such as aggregate snapshots, library documents and collection payloads.

## Error and compatibility rules

- Native validation errors are returned as Python exceptions and are not converted into successful defaults.
- Character scope mismatch, stale timestamps, invalid evidence and invalid persisted state fail closed.
- Existing Python class names and method names are retained where they are part of the application adapter contract.
- A schema migration must preserve character identity, timestamps, profile, relationship, emotional memories, self-model, learning evidence/history and policy version.
- Legacy source files are read-only migration inputs and are never deleted automatically.

## Owner verification checklist

- Build the supported Windows PyO3 extension and import it in Kira's target Python environment.
- Verify every production adapter method against the installed extension.
- Exercise open/restore/save/close/restart for Kira, Ren and Mika, including corrupt-primary preservation and verified-backup recovery.
- Run Rust and Python regression/parity suites and interleaved-character concurrency checks.
- Verify schema-v3/v4 and legacy sidecar migration against copies of real data; compare identities/counts and confirm source-file hashes remain unchanged.
- Run behavioral-naturalness scenarios and approve the character profile table.

No test, import, real-data migration or runtime pass is claimed by this document.
