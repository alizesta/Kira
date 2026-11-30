@echo off
setlocal
cd /d "%~dp0.."

where cargo >nul 2>nul
if errorlevel 1 (
    echo ERROR: Rust cargo is not installed or is not on PATH.
    exit /b 1
)
where rustc >nul 2>nul
if errorlevel 1 (
    echo ERROR: Rust rustc is not installed or is not on PATH.
    exit /b 1
)
where cl.exe >nul 2>nul
if errorlevel 1 (
    echo ERROR: MSVC C++ compiler cl.exe is missing. Run from an initialized Visual Studio Build Tools environment.
    exit /b 1
)
where link.exe >nul 2>nul
if errorlevel 1 (
    echo ERROR: MSVC linker link.exe is missing. Install the MSVC C++ Build Tools and Windows SDK.
    exit /b 1
)

if not defined KIRA_PYTHON (
    if exist ".venv\Scripts\python.exe" (
        set "KIRA_PYTHON=%CD%\.venv\Scripts\python.exe"
    ) else (
        set "KIRA_PYTHON=python"
    )
)
if exist "%KIRA_PYTHON%" for %%I in ("%KIRA_PYTHON%") do set "KIRA_PYTHON=%%~fI"

"%KIRA_PYTHON%" -c "import maturin" >nul 2>nul
if errorlevel 1 (
    echo ERROR: Maturin is missing from the selected Python environment.
    echo Install it with: "%KIRA_PYTHON%" -m pip install maturin
    exit /b 1
)

pushd rust\emotional_engine
"%KIRA_PYTHON%" -m maturin build --release --features python-extension --interpreter "%KIRA_PYTHON%" --out target/wheels
if errorlevel 1 (
    popd
    echo ERROR: PyO3 wheel build failed.
    exit /b 1
)

if not exist "target\wheels\kira_emotional_engine-*.whl" (
    popd
    echo ERROR: Maturin did not produce the expected kira_emotional_engine wheel.
    exit /b 1
)
set "KIRA_WHEEL="
for %%F in (target\wheels\kira_emotional_engine-*.whl) do set "KIRA_WHEEL=%%F"
if not defined KIRA_WHEEL (
    popd
    echo ERROR: Maturin did not produce the expected kira_emotional_engine wheel.
    exit /b 1
)

"%KIRA_PYTHON%" -m pip install --force-reinstall "%KIRA_WHEEL%"
if errorlevel 1 (
    popd
    echo ERROR: Could not install the built PyO3 wheel into the selected Python environment.
    exit /b 1
)
popd

"%KIRA_PYTHON%" -c "import kira_emotional_engine as m; required=('EmotionalEngine','CharacterState','SelfAwarenessRuntime'); missing=[name for name in required if not hasattr(m,name)]; assert not missing, 'Missing extension exports: '+', '.join(missing); print('PyO3 extension import OK:', ', '.join(required), 'from', m.__file__)"
if errorlevel 1 (
    echo ERROR: Built extension could not be imported or is missing required exports.
    exit /b 1
)

"%KIRA_PYTHON%" scripts\smoke_test_rust_extension.py
if errorlevel 1 (
    echo ERROR: PyO3 runtime API smoke test failed.
    exit /b 1
)

echo Rust extension wheel build, install, import and runtime smoke test completed.
exit /b 0
