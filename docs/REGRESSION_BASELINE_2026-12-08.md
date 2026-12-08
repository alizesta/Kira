# Regression Baseline — 2026-12-08

## Status

**BLOCKED — executable baseline not yet captured.** This report records the source inventory and reproducible commands only. No test result, pass count, failure count, or runtime environment is inferred from source files.

- Branch: `new-main`
- Clean source snapshot after temporary IPC-artifact cleanup: `653b2b4b2fff7e5fa14cd8c22307abdaa2d01099`
- Repository: `alizesta/Kira`
- Execution host: unavailable in this session; the local Windows worktree, virtual environment, Rust toolchain, Node installation, and installed native dependencies could not be inspected.
- GitHub Actions: **not run**, per project execution rules.
- Test execution totals: **0 commands run; 0 tests executed; pass/fail counts unknown**.

The inspected `6b7c6e0` snapshot briefly contained duplicate IPC v1 artifacts introduced during overlapping work; those artifacts and their module/config references were removed in cleanup commits through `653b2b4`. They are absent from the clean source snapshot above. The branch has since advanced through documentation/tracker commits; re-check HEAD before executing the commands below.

## Source inventory

| Area | Source evidence | Baseline scope |
|---|---|---|
| Python | `run_tests.bat`, `requirements-dev.txt`, `tests/` | The checked-in Windows test launcher uses `unittest discover`. The top level of `tests/` contains 383 `test_*.py` files, plus `fixtures/`, `golden/`, `harness_eval/` and `kse/`. This is a file count, not a test-case count. |
| Rust | `rust/Cargo.toml`, `rust/Cargo.lock` | Cargo workspace with 13 members; lockfile is checked in. |
| Python ↔ UI bridge | `kira/ui_bridge/codegen.py`, canonical `ui-bridge-v1.schema.json`, generated Python/TypeScript contracts, bridge tests under `tests/` | Generator supports `--check`; four focused bridge test modules are present. |
| Canonical UI workspace | `ui/package.json`, `ui/package-lock.json`, `ui/tsconfig.json` | Scripts: `typecheck` and `build`. The build script targets `@kira/component-catalogue`; no test script is declared. |
| UI spike | `ui-spike/package.json` | Scripts include `build`; no test script is declared. This remains a separate workspace at this snapshot. |

Root-level Python test launcher:

```bat
.venv\Scripts\python.exe -m unittest discover -s tests -t . -v
```

Development requirements declare `pytest`, `ruff`, and `maturin`, but the checked-in `run_tests.bat` explicitly uses `unittest`. No root `pyproject.toml`, `pytest.ini`, `tox.ini`, or `setup.cfg` was found in the repository root during this inspection.

## Commands to capture the executable baseline

Run from a clean checkout of the recorded commit, using the project's supported Windows development environment. Record the exact tool versions and complete stdout/stderr for every command.

### 1. Python full suite

From repository root:

```powershell
.\.venv\Scripts\python.exe -m unittest discover -s tests -t . -v
```

The checked-in `run_tests.bat` invokes this same unittest discovery command and then pauses. Record discovered, passed, failed, errored, and skipped test counts from the actual output.

### 2. Focused bridge regression

From repository root:

```powershell
.\.venv\Scripts\python.exe -m unittest tests.test_ui_bridge_dispatcher tests.test_ui_bridge_events tests.test_ui_bridge_protocol tests.test_ui_bridge_vision_adapter -v
.\.venv\Scripts\python.exe -m kira.ui_bridge.codegen --check
```

Record the test counts and whether generated Python/TypeScript contracts are current. Do not run code generation without `--check` during baseline capture.

### 3. Rust workspace

From `rust/`:

```powershell
cargo test --workspace --locked
```

Record `rustc -Vv`, `cargo -V`, target triple, workspace package/test counts, failures, ignored tests, and any native system prerequisites. This is separate from Windows-specific acceptance.

### 4. Canonical UI workspace

From `ui/`:

```powershell
npm ci
npm run typecheck
npm run build
```

Record `node --version`, `npm --version`, dependency installation result, TypeScript diagnostics, build result, and generated artifact location.

### 5. UI spike build

From `ui-spike/`, after confirming its checked-in lockfile and package-manager contract:

```powershell
npm ci
npm run build
```

If no compatible lockfile is present, do not silently substitute an unpinned install; record the blocker and resolve package-manager reproducibility separately.

## Baseline result ledger

| Gate | Command | Result | Counts / evidence |
|---|---|---|---|
| Python full suite | unittest discovery | NOT RUN — host unavailable | No runtime counts |
| Bridge focused tests | four unittest modules | NOT RUN — host unavailable | No runtime counts |
| Bridge codegen consistency | `python -m kira.ui_bridge.codegen --check` | NOT RUN — host unavailable | No result |
| Rust workspace | `cargo test --workspace --locked` | NOT RUN — host unavailable | No runtime counts |
| Canonical UI typecheck | `npm run typecheck` | NOT RUN — host unavailable | No result |
| Canonical UI build | `npm run build` | NOT RUN — host unavailable | No result |
| UI spike build | `npm run build` | NOT RUN — host unavailable | Lockfile/toolchain not verified |

## Acceptance and handoff

KRP-005 must remain blocked until the above supported local commands have been executed against a recorded commit and their actual environment, counts, failures, and logs have been added to this ledger. Source inventory alone is not an executable regression baseline.

No source code, schemas, generated contracts, dependencies, or runtime behavior were changed by this baseline report. No data migration or rollback action is applicable. Windows owner acceptance remains pending.


## Agent-runner capability check — 2026-12-08

A direct environment check was performed after the initial source-only inspection:

| Capability | Observed result |
|---|---|
| Git | `git 2.47.3` available |
| Python | `Python 3.13.5` available |
| Node.js | `v22.16.0` available |
| npm | `10.9.2` available |
| Cargo / rustc / rustfmt / clippy-driver | Not installed |
| Kira repository checkout in this runner | Not present |
| GitHub network access from shell | `git ls-remote https://github.com/alizesta/Kira.git refs/heads/new-main` failed because DNS resolution for `github.com` was unavailable |

This check describes only the isolated agent runner. It does **not** describe the owner's Windows machine. No project test, import, build, typecheck, codegen or lint command was run. The available Python and Node executables cannot exercise this repository without a checkout and its dependencies. The Rust workspace cannot be verified here without a Rust toolchain. GitHub Actions remain intentionally unused.


## Existing Windows workflow coverage — source inspection

The repository currently contains `.github/workflows/rust-native-windows.yml`, a manually dispatched `windows-latest` workflow. Its only job checks out the source, installs Python 3.12 and the stable Rust MSVC target, then runs `scripts/build_rust_extension.bat` to build/install/smoke-test the two PyO3 extensions.

This workflow does **not** execute the KRP-005 baseline matrix: it does not run the full Python unittest suite, focused bridge tests, bridge codegen check, complete Rust workspace tests, canonical UI typecheck/build, or UI-spike build. Its existence therefore does not unblock KRP-005 and it must not be reported as a passing regression baseline. No workflow was dispatched or modified during this inspection.
