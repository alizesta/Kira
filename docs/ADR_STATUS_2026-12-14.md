# ADR status — 2026-12-14

Companion to `ARCHITECTURE_DECISIONS_2026-12-14.md`. Records what is implemented, what is verified, and what is still open. Nothing here claims a Windows runtime result that was not observed.

| ADR | Decision | Status | Verified on | Remaining work |
|---|---|---|---|---|
| 001 | Data root: no silent fallback | Implemented (commit `0546be5`) | Linux unit tests: 7 selection tests + 2 diagnostics-file tests pass in scratch crate | Windows: run `cargo test` in `ui/src-tauri` (DACL and reparse-point tests are Windows-only and have not run). Settings page does not yet show the active root source. |
| 002 | API keys in Windows Credential Manager | Not implemented | — | Full scope: Credential Manager adapter (Windows-only), migration from `dpapi:` values, error codes, canary tests. Requires Windows toolchain and a test on the owner's real `settings.json`. |
| 003 | `mood.current` typed IPC contract | Not implemented | — | Schema entry, Rust Core producer, regenerate `contracts.ts`, replace guessed fields in `ChatWorkspace.jsx`. Blocked on confirming where the engine's intensity value comes from. |
| 004 | Split `ChatWorkspace.jsx`; buffer streaming | Not implemented | — | Needs a React Profiler capture from the owner's machine before any extraction (decision rule in the ADR). |
| 005 | Research and KSE | Owner decision: KSE is in product scope (Option B). `supervisor.status` wired (commits `db49321`, `3a401c9`, `ef6265c`, `eb0c760`). | Linux: `kira-host` `cargo check` passes; `kse-supervisor` 66 tests pass. | Windows: compile the `cfg(windows)` branch of `supervisor_status.rs`; run the service and confirm `CONNECTED`. `Cargo.lock` not updated in the repo (cargo adds the `kse-supervisor` edge on first build; `--locked` builds fail until committed). Research use case still not registered in Host. |

## Blocking constraints

- No Windows toolchain or Windows runtime is available in the build environment. Any `cfg(windows)` code is unverified until run on the owner's machine.
- `Cargo.lock` (about 80 KB) is not pushed through the GitHub API.

## Next actions

1. Implement ADR-002 on Windows-capable CI or the owner's machine, with the migration tested against a copy of `settings.json`.
2. Implement ADR-003 after the Core confirms the intensity source.
3. Run the ADR-004 Profiler capture before any extraction.
