# Stage 5 — Production Authority Cutover and Release

## Scope and owner authorization

Stage 5 is a per-character rollout for Kira, Ren and Mika. Each character has an independent Rust aggregate, active marker, rollback journal and explicit rollback-disable marker.

On 2026-11-30 the owner explicitly authorized an **unverified production cutover** and directed that remaining failures be handled during live execution. The application therefore performs the source cutover automatically on the first mood access for each character. This authorization overrides the normal pre-cutover verification requirement for initial deployment only. It does not mean that tests, Windows/MSVC build, PyO3 import, parity, persistence/restart, concurrency or rollback have been executed or passed.

Tests, builds, formatting, Clippy, PyO3 checks and GitHub Actions remain prohibited until separately authorized. Never invent or record acceptance evidence.

## Current implementation boundary

- The verified RustAuthorityGate path still requires the exact six-gate acceptance map. A separate owner_approved_unverified override exists solely for the owner's explicit deployment instruction; it does not fabricate or satisfy those gates.
- On first access, mood.py migrates the character's legacy emotion/relationship state, emotional memories, learned traits and feedback evidence into the scoped Rust aggregate, captures a durable pre-cutover checkpoint and activates Rust authority.
- All normal production mood mutations and semantic reads route through the Rust aggregate. Rust read/mutation errors propagate; there is no silent Python semantic fallback after cutover.
- EmotionalRuntime mutation and snapshot methods fail fast for a character whose Rust authority is active. Python remains the application shell, typed-input classifier, prompt wording/presentation adapter and explicit rollback projection.
- Avatar semantic expression is taken from Rust's dominant emotion. Python applies only the freshness threshold and renders the selected expression.
- A per-character authority.active marker is written after the rollback journal and matching schema-v4 aggregate sidecar are durably captured. Every acknowledged canonical Rust event, memory mutation, self-model observation/user confirmation and authoritative semantic read persists the latest aggregate.
- On restart, _runtime_for validates the marker, journal and latest primary sidecar; restores the newest aggregate through the native schema-v4 validator (including self-model and learning history); projects Python-compatible state with durable file write/read-back; disables stale diagnostic rollout intent; and resumes owner-approved Rust authority while retaining the active marker.
- Explicit full-character rollback restores the pre-cutover aggregate and Python projection, writes a durable authority.disabled marker, disables authority/diagnostic rollout, discards process-local shadows and clears the active marker last. The disabled marker prevents automatic reactivation after restart. Manual re-enable must explicitly clear it.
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

1. Keep the candidate on کیرا-rust; do not release from main or New Main.
2. On first mood access, each character independently migrates and activates Rust using the owner-approved unverified path. The app must not invent six-gate acceptance booleans.
3. Confirm the target environment has the actual native extension. If it is missing or invalid, Rust activation fails visibly; do not silently use Python as production authority.
4. During authorized live operation, collect actual native build/import, parity, restart, isolation, rollback and end-to-end evidence for each character.
5. If a character must be reverted, use its full rollback path. The durable disabled marker keeps that character on the explicit Python rollback path across restart; do not remove it except during a deliberate manual re-enable.
6. Record real results independently for Kira, Ren and Mika. A source-level cutover is not a verified release.

## Acceptance record

| Character | Windows build | PyO3 import | Full parity | Persistence + crash recovery | Isolation | Full rollback | Owner authorization | Source cutover |
|---|---|---|---|---|---|---|---|---|
| Kira | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | APPROVED — UNVERIFIED | CONFIGURED — NOT RUNTIME CONFIRMED |
| Ren | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | APPROVED — UNVERIFIED | CONFIGURED — NOT RUNTIME CONFIRMED |
| Mika | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | NOT RUN | APPROVED — UNVERIFIED | CONFIGURED — NOT RUNTIME CONFIRMED |

## Completion criteria

**Source migration:** implemented — first-access per-character cutover, Rust-owned mutations/semantic reads, legacy data migration, durable restart resume, Python fail-fast guards and explicit rollback opt-out.

**Runtime/release acceptance:** pending. Do not mark the six verification gates as passed until real evidence is collected under a later owner authorization.
