# Stage 4 — Native Platform Acceptance Runbook

This runbook defines the reproducible acceptance sequence for the Rust emotional engine. It does not mark any gate as passed. Run it only after Stages 2 and 3 are accepted and the owner explicitly lifts the verification waiver.

## Supported Windows environment

Record the exact values before execution:

- Windows edition, version and architecture (the intended native target is x86_64 Windows/MSVC).
- Rust toolchain: Rust 1.85 or newer, with the MSVC target/toolchain installed.
- Python 3.9 or newer; use the same interpreter for wheel build, installation, import and Python tests.
- Maturin 1.7 or newer and below 2.0 in that Python environment.
- MSVC C++ Build Tools / Windows SDK required by the Rust MSVC target; both `cl.exe` and `link.exe` must be available in the shell.
- Install the development test dependencies into the selected interpreter with `& $env:KIRA_PYTHON -m pip install -r requirements-dev.txt`; this includes pytest for the pytest-based observer suite.

From the repository root, select the interpreter explicitly in PowerShell:

```powershell
$env:KIRA_PYTHON = (Resolve-Path ".venv\Scripts\python.exe").Path
& $env:KIRA_PYTHON --version
rustc --version
cargo --version
rustup show active-toolchain
rustup target list --installed
Get-Command cl.exe
Get-Command link.exe
& $env:KIRA_PYTHON -m maturin --version
```

If the project virtual environment is not named `.venv`, set `KIRA_PYTHON` to the intended Python executable. Do not build with one interpreter and test/import with another.

## 1. Windows PyO3 wheel, installation and import

Run from the repository root:

```powershell
.\scripts\build_rust_extension.bat
```

The script first requires `cargo`, `rustc`, the MSVC compiler (`cl.exe`), the MSVC linker (`link.exe`) and Maturin in the selected interpreter. It then builds the release wheel from `rust/emotional_engine`, installs it into `KIRA_PYTHON`, verifies the `kira_emotional_engine` import and required exports (`EmotionalEngine`, `CharacterState`, `SelfAwarenessRuntime`), then runs `scripts/smoke_test_rust_extension.py`. The smoke test verifies that Python loaded a native extension file (not a same-named `.py` module), exercises core transitions/event dispatch and checks snapshot round-trip.

Acceptance evidence:
- The generated wheel filename and architecture tag.
- The interpreter path and imported module path.
- All three required exports present.
- The imported module path has a platform extension suffix (`.pyd` on Windows), not a Python source-file suffix.
- Runtime smoke test succeeds, including snapshot round-trip.

## 2. Rust formatting, compilation, tests and Clippy

Run from the repository root, against the workspace manifest:

```powershell
cargo fmt --manifest-path rust\Cargo.toml --all -- --check
cargo check --manifest-path rust\Cargo.toml --workspace --all-targets
cargo test --manifest-path rust\Cargo.toml --workspace
cargo clippy --manifest-path rust\Cargo.toml --workspace --all-targets -- -D warnings
```

Record each command's exit code and complete failure output. Do not treat a successful wheel build as a substitute for the Rust workspace checks.

## 3. Python integration and parity regression

Use the same interpreter into which the wheel was installed:

```powershell
& $env:KIRA_PYTHON -m unittest discover -s tests -p "test_rust_*.py"
& $env:KIRA_PYTHON -m pytest -q tests/test_rust_self_model_observer.py
```

The unittest discovery includes the real extension parity harness `test_rust_emotion_shadow_integration.py`; it must import the actual extension and must not silently skip when the extension is missing. The pytest command covers the observer contract tests, which use pytest-style test functions.

The real parity suite must report zero mismatches for the covered signal, reply, feedback, library-event, decay, absence, configured-policy, aggregate and persistence/restart scenarios. Preserve exact failing test names and per-field mismatch output; do not weaken assertions to obtain a pass.

## 4. Acceptance record

Append one record per actual execution; never pre-fill a result:

| Gate | Exact command / artifact | Environment | Exit / result | Evidence |
|---|---|---|---|---|
| Windows wheel build + import + smoke | | | NOT RUN | |
| Rust fmt | | | NOT RUN | |
| Rust check | | | NOT RUN | |
| Rust tests | | | NOT RUN | |
| Rust Clippy | | | NOT RUN | |
| Python Rust integration suite | | | NOT RUN | |
| Python self-model observer suite | | | NOT RUN | |

Stage 4 is complete only when all required gates have real recorded results and failures are resolved. A Linux build does not satisfy the Windows/MSVC gate. GitHub Actions are not part of this runbook and must remain unused under the Android quota reservation.
