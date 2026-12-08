# Regression Baseline — 2026-12-08

## Status

**EXECUTED BASELINE CAPTURED — regressions and an interrupted suite are recorded.** KRP-005 is complete as a baseline-capture task. This status does not mean every regression gate passed.

- Repository: `alizesta/Kira`
- Branch: `new-main`
- Tested source commit: `2caec8ca01fa1822b814dd46a101569c36f4e608`
- Workflow commit/test harness: `2caec8ca01fa1822b814dd46a101569c36f4e608`
- Workflow run: [KRP-005 Windows Regression Baseline — run 4](https://github.com/alizesta/Kira/actions/runs/48087037809)
- Runner: GitHub Actions `windows-latest`, MSVC target `x86_64-pc-windows-msvc`
- Artifact: `krp005-windows-baseline-48087037809`, artifact ID `16178064848`; complete logs retained by GitHub Actions until 2027-01-07.
- Test commands were actually invoked. The Python process terminated with Windows status `0xC0000409` before unittest emitted its final summary; Rust compilation failed with three source errors. These failures are part of the baseline and must not be interpreted as green checks.
- No production source, schema, runtime behavior or dependency manifest was changed for this baseline. Changes for KRP-005 are limited to the workflow and this evidence/tracker.

## Exact runner environment

Recorded by the Windows runner before tests:

| Tool | Version / target |
|---|---|
| Python | 3.12.10 |
| pip | 26.3 |
| Node.js | v22.23.5 |
| npm | 10.9.9 |
| rustc | 1.100.1 (20ddd0171, 2026-11-25) |
| Cargo | 1.100.1 (3acc79c0c, 2026-11-05) |
| Rust host/target | `x86_64-pc-windows-msvc` |
| LLVM | 23.1.5 |
| Rust toolchain | `stable-x86_64-pc-windows-msvc` |

Python runtime and development requirements installation succeeded on the runner.

## Commands executed and results

All commands were run from the checked-out `new-main` source revision above.

| Area | Command | Result |
|---|---|---|
| Python full suite | `python -m unittest discover -s tests -t . -v` with `QT_QPA_PLATFORM=offscreen` | **INTERRUPTED / FAIL** — process exit `-1073740791` (`0xC0000409`); no final `Ran N tests` summary |
| Python ↔ UI bridge | `python -m pytest -q --disable-warnings --no-header tests/test_ui_bridge_dispatcher.py tests/test_ui_bridge_events.py tests/test_ui_bridge_protocol.py tests/test_ui_bridge_vision_adapter.py` | **PASS** — 34 passed in 0.43s |
| Bridge generated contracts | `python -m kira.ui_bridge.codegen --check` | **PASS** — exit code 0 |
| Rust workspace | `cargo test --workspace --locked` from `rust/` | **FAIL** — compilation stopped in `kse-supervisor` with three E0425 errors |
| ONNX dependency diagnostic | `cargo tree --locked -i ort-sys` | **PASS** — confirms `ort-sys → ort → kira-voice-ezafe-host` dependency path |
| Canonical UI dependencies | `npm ci` from `ui/` | **PASS** — 31 packages added, 0 vulnerabilities |
| Canonical UI typecheck | `npm run typecheck` from `ui/` | **PASS** — exit code 0 |
| Canonical UI build | `npm run build` from `ui/` | **PASS** — Vite 8.4.1 production build completed |
| UI spike dependencies | `npm ci` from `ui-spike/` | **PASS** — 24 packages added, 0 vulnerabilities |
| UI spike build | `npm run build` from `ui-spike/` | **PASS** — Vite production build completed |

### Python full-suite failure detail

The unittest process terminated while running `tests.test_motion_manager.MotionManagerTests.test_parallel_group_animates_multiple_properties`. The process exit code was `-1073740791` (`0xC0000409`), and the runner did not produce the normal final unittest summary. The captured output before termination contains:

- 1,416 tests reported `ok`
- 107 tests reported `FAIL`
- 138 tests reported `ERROR`
- 2 tests reported `skipped`

These are **partial-output counts only**, not the final suite totals. The entire log is preserved in the workflow artifact. The crash point and Windows status are recorded so a future rerun can determine whether the fatal exit reproduces.

### Rust workspace failure detail

`cargo test --workspace --locked` failed compiling `kse-supervisor`. The compiler reported three E0425 unresolved-name errors in `rust/kse-supervisor/src/deployment.rs`:

| Source line | Unresolved name |
|---|---|
| 853 | `ACTIVE_POINTER_MAGIC` |
| 887 | `ACTIVE_POINTER_MAGIC` |
| 903 | `ACTIVE_POINTER_MAGIC` |

The file declares `ACTIVE_VERSION_POINTER_MAGIC` near line 25, but these three uses refer to `ACTIVE_POINTER_MAGIC`. This is a source compile failure, not a missing Windows SDK or runner prerequisite. Seven additional compiler warnings were emitted. No production code was changed as part of this baseline task.

## Interpretation and handoff

KRP-005's deliverable is an executable, source-pinned regression baseline with exact environment details, real command outcomes and retained logs. That deliverable is now captured, so the task is complete even though the Python and Rust regression gates are red.

The outstanding defects are not silently waived:

1. Investigate the Windows fatal exit in the Python full suite and obtain a complete test summary on rerun.
2. Correct and test the three unresolved constant references in `kse-supervisor` in the owning Rust implementation task.
3. Keep the 34 focused Bridge tests, codegen check and both UI build/typecheck results as the passing comparison baseline.

The full regression failures must remain visible for later regression/fault-triage work. KRP-005 does not repair application defects and does not constitute target-machine visual, audio, GPU, WebView2 or hardware acceptance.

## Historical source-only inspection

The earlier source inventory and command matrix were prepared before a Windows runner was available. They are superseded by the executable evidence above. The initial isolated agent runner still had no local Kira checkout or Rust toolchain; that limitation did not prevent the GitHub-hosted Windows run from executing the baseline.
