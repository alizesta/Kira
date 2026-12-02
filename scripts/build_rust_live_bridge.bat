@echo off
setlocal EnableExtensions
cd /d "%~dp0.."

if not defined KIRA_PYTHON (
    if exist ".venv\Scripts\python.exe" (
        set "KIRA_PYTHON=%CD%\.venv\Scripts\python.exe"
    ) else (
        set "KIRA_PYTHON=python"
    )
)
if exist "%KIRA_PYTHON%" for %%I in ("%KIRA_PYTHON%") do set "KIRA_PYTHON=%%~fI"

"%KIRA_PYTHON%" -c "import sys; sys.exit(0 if (3,11)<=sys.version_info[:2]<=(3,12) else 1)" >nul 2>nul
if errorlevel 1 (
    echo ERROR: Rust bridge builds require Python 3.11 or 3.12.
    exit /b 1
)
where cargo >nul 2>nul
if errorlevel 1 (
    echo ERROR: Rust cargo is not installed or is not on PATH.
    exit /b 1
)
where cl.exe >nul 2>nul
if errorlevel 1 (
    echo ERROR: MSVC C++ Build Tools are required.
    exit /b 1
)
"%KIRA_PYTHON%" -c "import maturin" >nul 2>nul
if errorlevel 1 (
    echo ERROR: maturin is missing; install it with: python -m pip install maturin
    exit /b 1
)

pushd rust\kira_voice_live_bridge
"%KIRA_PYTHON%" -m maturin build --release --features python-extension --interpreter "%KIRA_PYTHON%" --out target/wheels
if errorlevel 1 (
    popd
    echo ERROR: Gemini Live PyO3 bridge wheel build failed.
    exit /b 1
)
set "KIRA_LIVE_WHEEL="
for %%F in (target\wheels\kira_voice_live_bridge-*.whl) do if exist "%%F" set "KIRA_LIVE_WHEEL=%%F"
if not defined KIRA_LIVE_WHEEL (
    popd
    echo ERROR: Maturin did not produce kira_voice_live_bridge wheel.
    exit /b 1
)
"%KIRA_PYTHON%" -m pip install --force-reinstall "%KIRA_LIVE_WHEEL%"
if errorlevel 1 (
    popd
    echo ERROR: Could not install the Gemini Live bridge wheel.
    exit /b 1
)
popd

"%KIRA_PYTHON%" -c "from kira_voice_live_bridge import GeminiLiveTransport, LiveAudioRuntime; assert callable(LiveAudioRuntime) and callable(GeminiLiveTransport); print('Gemini Live Rust audio and transport bridges import OK')"
if errorlevel 1 (
    echo ERROR: Gemini Live Rust bridge could not be imported.
    exit /b 1
)

echo Gemini Live Rust bridge build, install and import check completed.
exit /b 0
