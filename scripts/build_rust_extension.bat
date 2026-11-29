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

python -c "import maturin" >nul 2>nul
if errorlevel 1 (
    echo ERROR: Maturin is missing from the active Python environment.
    echo Install it with: python -m pip install maturin
    exit /b 1
)

pushd rust\emotional_engine
python -m maturin develop --release --features python-extension
if errorlevel 1 (
    popd
    echo ERROR: PyO3 extension build failed.
    exit /b 1
)
popd

python -c "import kira_emotional_engine as m; required=('EmotionalEngine','CharacterState','SelfAwarenessRuntime'); missing=[name for name in required if not hasattr(m,name)]; assert not missing, 'Missing extension exports: '+', '.join(missing); print('PyO3 extension import OK:', ', '.join(required))"
if errorlevel 1 (
    echo ERROR: Built extension could not be imported or is missing required exports.
    exit /b 1
)

echo Rust extension build and import completed.
exit /b 0
