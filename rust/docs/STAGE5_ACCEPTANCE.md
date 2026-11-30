# Stage 5 — Production Authority Cutover and Release

## Scope and owner authorization

Stage 5 is a per-character rollout for Kira, Ren and Mika. Each character has an independent Rust aggregate, active marker, rollback journal and explicit rollback-disable marker.

On 2026-11-30 the owner explicitly authorized an **unverified production cutover** and directed that remaining failures be handled during live execution. The application therefore performs the source cutover automatically on the first mood access for each character. This authorization overrides the normal pre-cutover verification requirement for initial deployment only. It does not mean that tests, Windows/MSVC build, PyO3 import, parity, persistence/restart, concurrency or rollback have been executed or passed.

Tests, builds, formatting, Clippy, PyO3 checks and GitHub Actions remain prohibited until separately authorized. Never invent or record acceptance evidence.

## Current implementation boundary

- The verified RustAuthorityGate path still requires the exact six-gate acceptance map. A separate owner_approved_unverified override exists solely for the owner's explicit deployment instruction; it does not fabricate or satisfy those gates.
- On first access, mood.py migrates the character's legacy emotion/relationship state, emotional memories, learned traits and feedback evidence into the scoped Rust aggregate, captures a durable pre-cutover checkpoint and activates Rust authority.
- All normal production mood mutations and semantic reads route through the Rust aggregate. Rust read/mutation errors propagate; there is no silent Python semantic fallback after cutover.
- EmotionalRuntime is no longer a production emotion engine. Rust owns raw-text user-state classification, explicit-feedback classification, all transitions and semantic snapshots. Python remains the application shell, one-time legacy-state importer/recovery projection, prompt wording and avatar rendering adapter. Production reads/writes fail closed without Rust.
- Avatar semantic expression is taken from the Rust aggregate. The active RustEmotionDirector reads that snapshot and projects it to configured face/pose assets; Python only renders the result. The legacy Python EmotionDirector and EmotionEngine have been removed.
- A per-character authority.active marker is written after the rollback journal and matching schema-v4 aggregate sidecar are durably captured. Every acknowledged canonical Rust event, memory mutation, self-model observation/user confirmation and authoritative semantic read persists the latest aggregate.
- On restart, the recovery path validates the marker and latest primary/backup sidecar; restores the newest aggregate through the native schema-v4 validator (including self-model and learning history); does not read the rollback journal or construct a Python runtime projection; disables stale diagnostic rollout intent; and resumes owner-approved Rust authority while retaining the active marker.
- Application-level rollback to Python emotion authority is disabled. A Rust failure after cutover is fail-closed; the retained journal is recovery evidence, not permission to resume Python emotion logic.
- Missing, stale or corrupt native recovery evidence fails closed rather than silently continuing on Python.
- _authority_activation_supported = False remains in place for the verified six-gate path. The owner-approved override is separate and explicit.

## Runtime acceptance still pending

The source cutover is implemented, but actual native activation and all runtime properties remain unverified. In particular, the following have not been run in this session:

- Windows/MSVC native build and PyO3 import.
- Rust/Python parity and learning migration checks.
- Crash/restart recovery and native aggregate restoration.
- Kira/Ren/Mika concurrency and private-state isolation.
- Destructive full-character rollback and restart after explicit rollback.
- End-to-end prompt/avatar behavior using the native extension.

## Release sequence

1. The current integration target is New Main. Do not redirect these changes to main.
2. On first mood access, each character independently migrates and activates Rust using the owner-approved unverified path. The app must not invent six-gate acceptance booleans.
3. Confirm the target environment has the actual native extension. If it is missing or invalid, Rust activation fails visibly; do not silently use Python as production authority.
4. During authorized live operation, collect actual native build/import, parity, restart, isolation, rollback and end-to-end evidence for each character.
5. If Rust fails, keep the character fail-closed and repair the native Rust path. Do not switch emotional authority back to Python.
6. Record real results independently for Kira, Ren and Mika. A source-level cutover is not a verified release.

## Acceptance record

| Character | Windows build | PyO3 import | Full parity | Persistence + crash recovery | Isolation | Full rollback | Owner authorization | Source cutover |
|---|---|---|---|---|---|---|---|---|
| Kira | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | APPROVED — UNVERIFIED | CONFIGURED — NOT RUNTIME CONFIRMED |
| Ren | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | APPROVED — UNVERIFIED | CONFIGURED — NOT RUNTIME CONFIRMED |
| Mika | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | APPROVED — UNVERIFIED | CONFIGURED — NOT RUNTIME CONFIRMED |

## Completion criteria

**Source migration:** in progress — Rust owns active state, transitions, input classification, avatar semantics and restart recovery; the first-time legacy importer and dormant Python rollback-projection code still need final removal. No Python production emotion authority remains.

**Runtime/release acceptance:** pending. Do not mark the six verification gates as passed until real evidence is collected under a later owner authorization.
