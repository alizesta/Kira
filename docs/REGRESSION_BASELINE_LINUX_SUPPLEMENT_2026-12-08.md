# Regression Baseline — Linux supplement (non-authoritative)

Supplements `REGRESSION_BASELINE_2026-12-08.md` (Windows run 4, authoritative). Run on an Ubuntu 24.04 agent runner, 2026-12-08, against `new-main` at about `9aeb204`. Rust 1.91.1, Python 3.12.3, PySide6 6.12.1 (offscreen), Node 22.23.5.

## Why it matters

The Windows Rust gate stopped at the `kse-supervisor` compile error, so no Rust test counts exist there. This run tested the other buildable crates:

`cargo test --locked --no-fail-fast -p kira-core -p kira-app -p kira-harness-core -p kira-emotional-engine -p kira-memory-engine` → **375 passed, 11 failed, 5 ignored.**

The 11 failures are all in `kira-emotional-engine` integration tests, where a backward-time input is accepted but the test expects an error (not clock-dependent):
- `aggregate_snapshot.rs`: 3
- `contracts.rs`: 4
- `self_awareness.rs`: 4

They are pre-existing, untouched, and must be triaged with the emotional-engine owner task.

## Other results (agree with the Windows run)

- Bridge: 34 passed; `codegen --check` exit 0.
- `ui/` and `ui-spike/`: `npm ci` and build pass; `ui/` typecheck passes.
- `kse-supervisor` fails with the same 3 E0425 errors.
- Python full suite (pytest, parallel): 3100 passed, 728 failed, 22 skipped, 23 collection errors. Most failures are missing native modules (`kira_emotional_engine` 173, `kira_harness_core` 76), not logic defects. The process did not crash on Linux.
- Not run: voice crates (`ort-sys` download blocked), fmt, clippy.
