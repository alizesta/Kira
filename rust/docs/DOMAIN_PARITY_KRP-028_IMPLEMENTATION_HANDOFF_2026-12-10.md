# KRP-028 Domain Parity — Implementation Handoff

**Date:** 2026-12-10  
**Branch:** `new-main`  
**Status:** IN PROGRESS — focused Research/Skills contract tests authored; no test execution or acceptance claim.  
**Source commit:** `e71c2408588dd9726eb6d28ca675679065e5b2eb`

## Scope delivered

Added `rust/kira_app/tests/domain_parity.rs` with three behavior-level integration tests (36 assertions in source):

1. `research_success_failure_and_character_session_isolation_cover_kira_ren_mika`
   - Creates separate durable Research sessions for Kira, Ren and Mika using the same session identifier, plus a second Kira session.
   - Records independent source evidence and verifies each scope can open only its own source URLs.
   - Supplies a `file://` result and verifies the invalid provider result is rejected before the Ren session is mutated.
   - Checks topic/status and persisted search evidence per scope.

2. `shared_skills_keep_character_enablement_and_prompt_content_isolated`
   - Installs three instruction-only Skills into one shared library.
   - Applies global enablement, per-character additions and a per-character exclusion.
   - Verifies the resulting Kira/Ren/Mika enablement sets and the actual prompt text, not merely settings metadata.
   - Confirms all three Skills remain in one shared install library.

3. `timeout_cancellation_and_restart_recovery_preserve_research_outcomes`
   - Forces the bounded monotonic-time budget to expire without sleeping and verifies the session pauses with `time_budget`.
   - Cancels a Ren session and verifies the `cancelled` pause state.
   - Drops/reopens the SQLite repository and verifies those states survive; a previously Running Mika session is recovered as Paused because the process-local monotonic instant is not persisted.
   - Resumes and completes the cancelled session, then verifies a late cancellation/begin operation cannot reopen a terminal Done session.

The file reuses the existing public Research SQLite repository/store and Skills service APIs. No production code, Python caller, Tauri/Host wiring or other agent's files were changed for KRP-028.

## Verification actually performed

- GitHub branch/file read confirmed the new file exists at the source commit and contains three integration tests with 36 assertion macro invocations.
- Existing Skills unit tests already cover per-character enablement precedence; this new file adds end-to-end shared-library/prompt checks alongside durable Research scopes and lifecycle.
- **No Cargo test, formatter, Clippy or workspace build was run.** This environment has no local Kira checkout or `cargo`/`rustc`. GitHub Actions were not dispatched. The tests are authored, not passed.

Required verification in a Rust environment:
```sh
cargo fmt --all --check
cargo test --locked -p kira-app --test domain_parity
cargo test --locked -p kira-app
cargo clippy --locked -p kira-app --all-targets -- -D warnings
```

## Remaining KRP-028 scope

- Extend behavior contracts across the remaining domains (Chat/Session/Memory/Emotion/Settings/Voice/Vision/Diagnostics/Capabilities/MCP/Host IPC), using each domain owner's existing ports rather than adding duplicate services.
- Add failure/timeout/cancellation/recovery contracts for providers, Chat streams, Runtime shutdown and native worker faults where the real adapters are available.
- Prove cross-session and cross-character isolation through the actual Host/IPC composition, including user data persistence and migration. Current Research/Skills tests are library-level integrations, not full desktop acceptance.
- Run deterministic property/fault tests and the supported workspace suite; include Windows-specific path, SQLite and lifecycle acceptance.
- Coordinate remaining domain slices with their current owners. Do not modify another agent's in-progress implementation or claim parity based only on the three new tests.

## Rollback

Reverting `e71c2408588dd9726eb6d28ca675679065e5b2eb` removes this isolated integration test file. No user data, application state, production routing or legacy implementation was changed.
