# Stage 5 — Production Authority Cutover and Release

## Scope and safety contract

Stage 5 is a per-character rollout, not a global switch. Kira, Ren and Mika must be accepted independently. A character that is not explicitly accepted remains on the Python runtime. No character may inherit another character's acceptance record, rollback journal, persistence state or rollout flag.

The owner has provisionally asked that the outstanding tests be treated as acceptable for the purpose of proceeding with Stage 5 planning. This is **not** evidence that tests, Windows/MSVC build, PyO3 import, parity, persistence/restart, concurrency or rollback were executed or passed. Record actual evidence separately; do not convert this provisional instruction into fabricated PASS results.

## Current implementation boundary

- `RustAuthorityGate` requires an exact six-gate acceptance map and is process-local/default-off.
- `RustMoodShadowIntegration.set_authority_enabled` performs live transition, aggregate, memory and learning parity checks and captures a durable pre-cutover rollback point.
- `authoritative_snapshot` fails closed when Rust authority is enabled but the Rust aggregate cannot serve a read; it must not silently fall back to Python.
- `rollback_authoritative_character` restores the full character checkpoint before disabling Rust authority.
- A per-character durable `*.authority.active.json` marker is written after the rollback journal and a matching schema-v4 aggregate sidecar have both been durably captured, before authority activation. Every acknowledged canonical Rust event, typed memory mutation, self-model observation/user confirmation and authoritative semantic read persists the latest aggregate sidecar. `_runtime_for` invokes startup recovery before exposing the character runtime: marker, journal and latest primary sidecar are scope/time validated; the latest aggregate is rehydrated through the native schema-v4 validator (including self-model and learning history); its current emotion, relationship, memory, learned-trait and feedback-evidence projections are written with a file fsync and a directory fsync where the platform supports it, then read back; persisted diagnostic rollout intent is disabled; only then is the marker cleared. Missing, stale or corrupt recovery evidence blocks startup rather than silently continuing.
- Startup recovery deliberately leaves Rust authority disabled (the gate is process-local/default-off), disables persisted diagnostic rollout intent and discards in-memory mirrors. The latest Rust aggregate sidecar is retained so Rust-owned self-model and bounded learning history are not discarded; any later diagnostic shadow must re-establish parity against the recovered Python projection before use.
- **Verification boundary:** the source path now recovers the latest acknowledged Rust aggregate rather than reverting to the pre-cutover checkpoint. This implementation is not yet runtime-verified; keep production authority locked until crash/restart, native aggregate restore, projection parity and full rollback are executed and accepted.
- The integration currently sets `_authority_activation_supported = False`. This deliberate hard block must remain until crash/restart recovery and full rollback are runtime-verified and real Stage 2–4 acceptance evidence is available. Do not bypass it by editing the flag or supplying fabricated acceptance booleans.

## Release sequence

1. Freeze the candidate commit and record its full SHA. Confirm the working branch is `کیرا-rust`; do not release from `main` or `New Main`.
2. For each character independently, confirm the canonical character ID and that no other character's state, sidecar, lock, rollout setting or rollback journal is referenced.
3. Confirm the native extension is importable from the intended Python interpreter and is a native platform extension, not a same-named Python module.
4. Enable diagnostic shadow mode for exactly one character. Verify the Python runtime remains authoritative and that Rust shadow failures disable only that character's shadow.
5. Collect and retain the six real acceptance artifacts: Windows native build, PyO3 import, full behavioral parity, persistence/restart including crash/restart while authority is active and recovery-marker replay, concurrency/isolation, and destructive full-character rollback/reconciliation.
6. Before any authority activation, run the live cutover preflight for that character. It must confirm transition parity, aggregate/emotion parity, memory parity, learning-profile parity and durable rollback checkpoint capture.
7. Obtain explicit owner acceptance for that character and its exact evidence set. Only then may the six-gate acceptance map be supplied to the authority gate.
8. Verify production mood, prompt and avatar semantic reads plus all canonical mutations use the Rust aggregate. A Rust read/mutation error after cutover must be visible and fail closed; no Python semantic fallback is allowed.
9. Exercise the rollback path on the accepted character. Confirm Python and Rust are reconciled to the pre-cutover checkpoint, the durable Python projection is read back successfully, recovery slots are sealed, authority and persisted rollout intent are disabled, only that character's process-local shadows are discarded, and the active marker is cleared last.
10. Repeat from a clean per-character acceptance record for Ren and Mika. Never enable all characters as one batch.
11. Record final owner approval and release evidence. If any required artifact or reconciliation step is absent or fails, leave that character on Python and do not claim release acceptance.

## Acceptance record

| Character | Windows build | PyO3 import | Full parity | Persistence + crash recovery | Isolation | Full rollback | Owner approval | Authority |
|---|---|---|---|---|---|---|---|---|
| Kira | NOT RECORDED | NOT RECORDED | NOT RECORDED | NOT RECORDED | NOT RECORDED | NOT RECORDED | PENDING | DISABLED |
| Ren | NOT RECORDED | NOT RECORDED | NOT RECORDED | NOT RECORDED | NOT RECORDED | NOT RECORDED | PENDING | DISABLED |
| Mika | NOT RECORDED | NOT RECORDED | NOT RECORDED | NOT RECORDED | NOT RECORDED | NOT RECORDED | PENDING | DISABLED |

## Completion criteria

Stage 5 is complete only when each released character has its own real six-gate evidence, explicit owner acceptance, verified production read/mutation behavior, and a successful full rollback/restart recovery record. Until then, Stage 5 may progress as source-level rollout preparation, but production authority remains disabled and Python remains the source of truth.
