@echo off
setlocal EnableExtensions
cd /d "%~dp0"
rem Builds the Rust/Tauri application. One shared target dir so the app finds its voice host.
set "CARGO_TARGET_DIR=%~dp0rust\target"
rem Reuse the shared Cargo target directory across updates; never run cargo clean here.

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

if "%KIRA_SKIP_DEP_CHECK%"=="1" (
  echo [0/3] Skipping dependency direction and fixtures: no relevant files changed.
  goto :step1_ui_deps
)
echo [0/3] Checking dependency direction and regression fixtures...
cargo run --release --locked --manifest-path rust\Cargo.toml -p kira-dev-checks --bin check_dependency_direction
if errorlevel 1 (echo ERROR: Dependency-direction gate failed. & exit /b 1)
cargo test --release --locked --manifest-path rust\Cargo.toml -p kira-dev-checks
if errorlevel 1 (echo ERROR: Dependency-direction fixtures failed. & exit /b 1)

:step1_ui_deps
if "%KIRA_SKIP_UI_DEPS%"=="1" if exist "ui\node_modules" (
  echo [1/3] Skipping UI dependency check: lockfile, runtime, and node_modules unchanged.
  goto :step2_asr
)
echo [1/3] Checking UI dependencies: reuse when lockfile and Node runtime are unchanged...
node scripts\ensure-ui-dependencies.mjs
if errorlevel 1 (echo ERROR: UI dependency verification failed. & exit /b 1)

:step2_asr
if "%KIRA_SKIP_ASR_BUILD%"=="1" if exist "rust\target\release\kira_voice_asr_host.exe" (
  echo [2/3] Skipping local speech recognition host build: no rust or build script changes.
  goto :step3_app
)
echo [2/3] Building the local speech recognition host...
rem BUG-064: build the ASR sidecar first; the Tauri bundle resources reference this exact path.
rem A failed ASR build fails the whole build instead of leaving Local Voice silently unavailable.
cargo build --release --locked --manifest-path rust\Cargo.toml -p kira-voice-asr-host
if errorlevel 1 (echo ERROR: Speech recognition host build failed. & exit /b 1)
if not exist "rust\target\release\kira_voice_asr_host.exe" (
  echo ERROR: Speech recognition host binary is missing after the build.
  exit /b 1
)

:step3_app
echo [3/3] Building the AOne app: Tauri + WebView2 + Rust core...
rem The canonical Tauri crate and config now live under ui/src-tauri.
pushd ui
call npm run tauri:build -- --no-bundle
if errorlevel 1 (popd & exit /b 1)
popd
if not exist "rust\target\release\kira-desktop.exe" (
  echo ERROR: AOne desktop binary is missing after the build.
  exit /b 1
)
exit /b 0
