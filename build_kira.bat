@echo off
setlocal EnableExtensions
cd /d "%~dp0"
rem Builds the Rust/Tauri application. One shared target dir so the app finds its voice host.
set "CARGO_TARGET_DIR=%~dp0rust\target"
rem Keep release incremental artifacts across updates; never run cargo clean here.
set "CARGO_INCREMENTAL=1"

where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust was not found. Trying automatic installation...
  where winget >nul 2>nul || (echo ERROR: Install Rust from https://rustup.rs and rerun. & exit /b 1)
  winget install --id Rustlang.Rustup --exact --silent --accept-package-agreements --accept-source-agreements
  if exist "%USERPROFILE%\.cargo\bin" set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
  where cargo >nul 2>nul || (echo ERROR: Rust installation did not complete. & exit /b 1)
)

where npm >nul 2>nul
if errorlevel 1 (
  echo Node.js was not found. Trying automatic installation...
  where winget >nul 2>nul || (echo ERROR: Install Node.js LTS from https://nodejs.org and rerun. & exit /b 1)
  winget install --id OpenJS.NodeJS.LTS --exact --silent --accept-package-agreements --accept-source-agreements
  if exist "%ProgramFiles%\nodejs" set "PATH=%ProgramFiles%\nodejs;%PATH%"
  where npm >nul 2>nul || (echo ERROR: Node.js installation did not complete. & exit /b 1)
)

echo [0/3] Checking dependency direction and regression fixtures...
cargo run --release --locked --manifest-path rust\Cargo.toml -p kira-dev-checks --bin check_dependency_direction
if errorlevel 1 (echo ERROR: Dependency-direction gate failed. & exit /b 1)
cargo test --release --locked --manifest-path rust\Cargo.toml -p kira-dev-checks
if errorlevel 1 (echo ERROR: Dependency-direction fixtures failed. & exit /b 1)

echo [1/3] Checking UI dependencies (reuse when lockfile and Node runtime are unchanged)...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\ensure_ui_dependencies.ps1" -UiRoot "%~dp0ui"
if errorlevel 1 (echo ERROR: UI dependency verification failed. & exit /b 1)

echo [2/3] Building the Kira app (Tauri + WebView2 + Rust core)...
rem The canonical Tauri crate and config now live under ui/src-tauri.
pushd ui
call npm run tauri:build -- --no-bundle
if errorlevel 1 (popd & exit /b 1)
popd

echo [3/3] Building the local speech recognition host...
pushd rust
cargo build --release --locked -p kira-voice-asr-host
if errorlevel 1 echo WARNING: speech recognition host was not built; local voice stays unavailable.
popd
exit /b 0
