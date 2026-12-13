# Kira Optimization Baseline — 2026-12-13

**Task:** OPT-001 — Freeze the optimization baseline and acceptance environment  
**Status:** INITIAL STATIC BASELINE; target-machine/runtime measurements pending  
**Branch:** `new-main`  
**Source commit:** `0e929c529d368738cd5741b14cc03f627f3b3aa8`  
**Commit subject:** `fix(core): compact finished request records (audit #9)`  
**Source tree:** `cc09eddc2f3d35471873a3672e1d637eaedb722c`  
**Captured:** 2026-12-13  
**Method:** GitHub source inspection only. No local checkout, Windows process, device, or WebView2 runtime was available to this session. No tests or benchmarks are represented as executed.

## 1. Source and repository baseline

- Repository: `alizesta/Kira`
- Active branch: `new-main`; branch HEAD was read directly from the remote branch ref immediately before this baseline.
- HEAD: `0e929c529d368738cd5741b14cc03f627f3b3aa8`.
- Latest commit at capture: `fix(core): compact finished request records (audit #9)`.
- Recursive source tree: 1,026 entries; GitHub reported the tree as not truncated.
- Main implementation roots: `rust/` (Rust workspace), `ui/` (React/Vite Web Shell and Tauri host), `kira/` (remaining Python adapter/optional components), `docs/`, `assets/`, and `scripts/`.
- The Rust workspace manifest is `rust/Cargo.toml`; it declares 21 workspace members.
- The desktop Tauri project is `ui/src-tauri/`; the Tauri configuration and frontend package are under `ui/`.
- `build_kira.bat` sets `CARGO_TARGET_DIR=rust/target`, runs `npm ci`, invokes `npm run tauri:build -- --no-bundle`, then builds `kira-voice-asr-host` in release mode.
- The repository root has no `Cargo.toml`; Rust commands must run from `rust/`.
- The current recursive tree has no root `tests/` directory. The root README's Python unittest command therefore needs reconciliation with the current source tree before it is treated as a valid gate.

## 2. Declared toolchain and package versions

| Component | Repository declaration | Runtime observation |
|---|---|---|
| Rust | Workspace crates declare MSRV 1.85; no repository rust-toolchain pin found | Actual `rustc` / `cargo` versions not queried |
| Cargo workspace | Rust 2021; 21 members; lockfile format v4 | `cargo metadata` not executed |
| Node.js | `ui/.nvmrc`: 22.15.0; package engine `>=22.12.0 <23` | Actual `node --version` not queried |
| npm | `packageManager: npm@10.9.2`; engine `>=10.9.0 <11` | Actual `npm --version` not queried |
| Tauri CLI | `@tauri-apps/cli 2.13.0` | Not executed |
| Tauri Rust | `tauri = 2.8.0`; `tauri-build = 2.4.0` | Not built |
| React / React DOM | 19.3.0 | Not executed |
| TypeScript | 5.9.3 | Not executed |
| Vite | 8.4.1 | Not executed |
| WebView2 | Required by the Windows desktop host | Installed runtime version not available |
| Python | README describes Python as optional local-voice support, not the main app runtime | Actual Python version/environment not queried |

The versions above are declarations from tracked manifests and lockfiles, not proof that these versions are installed on the target machine.

## 3. Supported target and hardware profile

- Product documentation identifies Windows 11 as the supported desktop target.
- Last user-reported target machine profile (not re-queried during this capture): Windows 11 Pro build 26300.9974; Intel Core i3-12100F; AMD Radeon RX 6600 XT; 32 GB DDR5.
- Exact Windows revision, GPU driver, display resolution/refresh rate, power plan, storage model/free space, audio devices, WebView2 runtime version and background-process load must be captured again on the actual acceptance machine.
- Linux/macOS behavior is not considered Windows acceptance evidence.

## 4. Test inventory (static file inventory, not test results)

The recursive source tree contains:
- 50 Rust integration-test source files (`.rs`) under workspace crate `tests/` directories.
- 6 JavaScript UI test files (`.test.js`).
- 0 Python test files matching `test_*.py` / `*_test.py` in the current tree.
- Inline Rust unit tests and other test-like fixtures are not included in these file counts.
- One JSON fixture exists under Rust integration-test directories; it is not counted as an executable test source.

No test suite was run during this capture. Pass/fail counts are therefore **not measured**.

## 5. Reproducible local verification commands

Run from the repository root on the target Windows machine. Record shell, exact tool versions, exit code, duration and full log for every command.

### Rust workspace

```powershell
cd rust
rustc --version
cargo --version
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

### Web Shell

```powershell
cd ui
node --version
npm --version
npm ci --no-audit --no-fund
npm run contracts:check
npm run typecheck
npm test
npm run build
```

### Windows desktop build

```powershell
cd ui
npm run tauri:build -- --no-bundle
```

The repository's `build_kira.bat` is the higher-level Windows build path and additionally builds the local ASR host. Its warning/exit behavior for the optional ASR stage must be recorded separately from the desktop build result.

### Python compatibility / optional components

Do not treat the root README's `python -m unittest discover -s tests -t .` as a current passing gate until the missing root `tests/` directory discrepancy is resolved. Python-only optional voice checks must be identified from the actual adapter/test ownership and run separately.

## 6. Known risks carried into this baseline

The new tracker explicitly carries forward findings from the previous source audit. These are **revalidation targets**, not claims that every issue still reproduces at this HEAD:

- Provider identity/routing and route-configuration propagation.
- Attachment envelope, content visibility, payload limits and edit/regenerate attachment continuity.
- IPC response-shape mismatches, including delete-result handling.
- Request cleanup/finalization and worker-panic paths.
- SQLite error propagation and recovery behavior.
- History pagination and Voice event polling.
- Keyboard shortcuts while editing.
- JS/JSX static checking coverage.
- MCP/tool approval and remaining real-handler/placeholder behavior.

The most recent HEAD commit adds bounded reaping for finished request records in `rust/kira_app/src/cancel.rs`; its runtime effect and regression suite still require local execution.

The current task handoff history repeatedly records that local repository tests could not be run in prior remote sessions because a checkout was unavailable. This is a known verification gap, not a failing test result.

## 7. Performance baseline — pending target-machine capture

No valid startup, CPU, memory, UI, Chat, Voice or long-session measurements were available to this remote source-inspection session. Do not substitute estimates or values from a different machine.

Capture the following on the same target machine, power profile and build. Preserve raw CSV/JSON/ETW logs and the exact commit hash.

| Metric | Measurement protocol | Result |
|---|---|---|
| Cold startup | 10 launches after reboot/controlled cold state; process start to Core-ready and first interactive frame, record each sample | NOT MEASURED |
| Warm startup | 10 launches after one successful start; same endpoints | NOT MEASURED |
| Idle CPU/RAM | Wait 2 minutes after readiness, sample process + child processes for 5 minutes at 1-second intervals | NOT MEASURED |
| Peak CPU/RAM | Capture during a fixed Chat + UI + Voice workload; record process tree and system-wide load | NOT MEASURED |
| UI responsiveness | 30 repeatable interactions; record input-to-visible-response latency and dropped/stalled interactions | NOT MEASURED |
| Chat TTFT / stream | At least 20 requests per configured route using fixed prompts; record request-to-first-token and completion latency, provider/model and failures | NOT MEASURED |
| Voice end-to-end | At least 10 fixed utterances; record capture start, ASR result, TTS start and first audible output; separate local/cloud route | NOT MEASURED |
| Memory growth | 30-minute idle and 30-minute mixed workload; record working set/private bytes and handle/thread counts at 1-second intervals | NOT MEASURED |
| Long session | 60-minute scripted multi-character chat/stream workload; record memory slope, failures, latency and resource counts | NOT MEASURED |

No provisional numeric budgets are set here. OPT-001 requires owner agreement on workload, measurement endpoints and budgets before these become pass/fail thresholds; targets must not be retrofitted after observing results.

## 8. Environment and verification limitations

- This capture used remote GitHub source APIs; it did not have a mounted working tree or access to the user's Windows desktop.
- Actual Rust, Node, npm, WebView2 and GPU-driver versions remain unverified.
- Cargo metadata, Rust format/test/clippy, npm install/test/typecheck/build and Tauri packaging were not executed.
- No GitHub Actions workflow was started.
- No startup/idle/peak/latency/long-session benchmark was run.
- Windows audio, capture, GPU, DPI, tray/companion, updater and shutdown behavior remain unverified by this capture.

## 9. OPT-001 exit checklist

- [x] Exact remote branch and source commit recorded.
- [x] Workspace/package layout and declared toolchain constraints inventoried.
- [x] Static test-file inventory recorded.
- [x] Reproducible local verification/build commands documented.
- [x] Known inherited audit risks and verification limitations documented.
- [ ] Actual target-machine tool versions and WebView2 version captured.
- [ ] Rust/UI tests and Windows desktop build executed with exact results.
- [ ] Startup, idle/peak resource, UI, Chat, Voice and long-session raw measurements captured.
- [ ] Owner-approved provisional budgets and measurement workload recorded.

**Disposition:** OPT-001 remains **IN PROGRESS**. The static baseline is recorded, but acceptance is not met until the target-Windows measurements and execution evidence above are attached. No 10/10 or test-pass claim is made.
