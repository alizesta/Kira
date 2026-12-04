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
    echo ERROR: Rust extension builds require the selected Kira Python environment to use Python 3.11 or 3.12.
    exit /b 1
)

where cargo >nul 2>nul
if errorlevel 1 (
    echo ERROR: Rust cargo is not installed or is not on PATH.
    echo Install Rust from https://rustup.rs/ and reopen the terminal.
    exit /b 1
)
where rustc >nul 2>nul
if errorlevel 1 (
    echo ERROR: Rust rustc is not installed or is not on PATH.
    echo Install Rust from https://rustup.rs/ and reopen the terminal.
    exit /b 1
)
set "RUSTC_VERSION="
for /f "tokens=2" %%V in ('rustc --version 2^>nul') do set "RUSTC_VERSION=%%V"
if not defined RUSTC_VERSION (
    echo ERROR: Could not determine the installed Rust compiler version.
    exit /b 1
)
"%KIRA_PYTHON%" -c "import sys; v=tuple(int(x) for x in '%RUSTC_VERSION%'.split('-')[0].split('.')[:3]); sys.exit(0 if v >= (1,85,0) else 1)" >nul 2>nul
if errorlevel 1 (
    echo ERROR: Rust 1.85 or newer is required; found %RUSTC_VERSION%.
    echo Update Rust with: rustup update stable
    exit /b 1
)

rem Locate Visual Studio Build Tools and initialize the MSVC environment automatically.
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
set "VSINSTALL="
if not defined VSCMD_VER if exist "%VSWHERE%" (
    for /f "usebackq tokens=*" %%I in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSINSTALL=%%I"
)
if not defined VSCMD_VER if defined VSINSTALL if exist "%VSINSTALL%\Common7\Tools\VsDevCmd.bat" (
    call "%VSINSTALL%\Common7\Tools\VsDevCmd.bat" -arch=amd64 -host_arch=amd64 >nul
)
where cl.exe >nul 2>nul
if errorlevel 1 (
    echo ERROR: MSVC C++ compiler cl.exe is unavailable.
    echo Install Visual Studio Build Tools with "Desktop development with C++" and a Windows 10/11 SDK.
    echo Download: https://visualstudio.microsoft.com/visual-cpp-build-tools/
    exit /b 1
)
where link.exe >nul 2>nul
if errorlevel 1 (
    echo ERROR: MSVC linker link.exe is unavailable. Repair the C++ Build Tools and Windows SDK installation.
    exit /b 1
)

"%KIRA_PYTHON%" -c "import maturin" >nul 2>nul
if errorlevel 1 (
    echo Maturin is missing; installing it into the selected Kira Python environment...
    "%KIRA_PYTHON%" -m pip install "maturin>=1.7,<2"
    if errorlevel 1 (
        echo ERROR: Could not install maturin into the selected Python environment.
        exit /b 1
    )
)

pushd rust\emotional_engine
rem Force the native crate to rebuild so an older incremental PyO3 artifact cannot be reused.
cargo clean -p kira-emotional-engine
if errorlevel 1 (
    popd
    echo ERROR: Could not clean the kira-emotional-engine build artifacts.
    exit /b 1
)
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

rem Build and install the independent long-term memory extension with the same toolchain.
pushd rust\memory_engine
"%KIRA_PYTHON%" -m maturin build --release --features python-extension --interpreter "%KIRA_PYTHON%" --out target/wheels
if errorlevel 1 (
    popd
    echo ERROR: Memory PyO3 wheel build failed.
    exit /b 1
)
if not exist "target\wheels\kira_memory_engine-*.whl" (
    popd
    echo ERROR: Maturin did not produce the expected kira_memory_engine wheel.
    exit /b 1
)
set "KIRA_MEMORY_WHEEL="
for %%F in (target\wheels\kira_memory_engine-*.whl) do set "KIRA_MEMORY_WHEEL=%%F"
if not defined KIRA_MEMORY_WHEEL (
    popd
    echo ERROR: Maturin did not produce the expected kira_memory_engine wheel.
    exit /b 1
)
"%KIRA_PYTHON%" -m pip install --force-reinstall "%KIRA_MEMORY_WHEEL%"
if errorlevel 1 (
    popd
    echo ERROR: Could not install the memory wheel into the selected Python environment.
    exit /b 1
)
popd

rem Build and install the opt-in Persian voice-text/PCM extension.
pushd rust\kira_voice_text
cargo clean -p kira-voice-text
if errorlevel 1 (
    popd
    echo ERROR: Could not clean the kira-voice-text build artifacts.
    exit /b 1
)
"%KIRA_PYTHON%" -m maturin build --release --features python-extension --interpreter "%KIRA_PYTHON%" --out target/wheels
if errorlevel 1 (
    popd
    echo ERROR: Voice-text PyO3 wheel build failed.
    exit /b 1
)
if not exist "target\wheels\kira_voice_text-*.whl" (
    popd
    echo ERROR: Maturin did not produce the expected kira_voice_text wheel.
    exit /b 1
)
set "KIRA_VOICE_TEXT_WHEEL="
for %%F in (target\wheels\kira_voice_text-*.whl) do set "KIRA_VOICE_TEXT_WHEEL=%%F"
if not defined KIRA_VOICE_TEXT_WHEEL (
    popd
    echo ERROR: Maturin did not produce the expected kira_voice_text wheel.
    exit /b 1
)
"%KIRA_PYTHON%" -m pip install --force-reinstall "%KIRA_VOICE_TEXT_WHEEL%"
if errorlevel 1 (
    popd
    echo ERROR: Could not install the voice-text wheel into the selected Python environment.
    exit /b 1
)
popd

rem Build and install the typed-event PyO3 bridge to the native Rust ASR runtime.
pushd rust\kira_voice_asr_bridge
cargo clean -p kira-voice-asr-bridge
if errorlevel 1 (
    popd
    echo ERROR: Could not clean the kira-voice-asr-bridge build artifacts.
    exit /b 1
)
"%KIRA_PYTHON%" -m maturin build --release --features python-extension --interpreter "%KIRA_PYTHON%" --out target/wheels
if errorlevel 1 (
    popd
    echo ERROR: Native ASR PyO3 bridge wheel build failed.
    exit /b 1
)
if not exist "target\wheels\kira_voice_asr_bridge-*.whl" (
    popd
    echo ERROR: Maturin did not produce the expected kira_voice_asr_bridge wheel.
    exit /b 1
)
set "KIRA_ASR_BRIDGE_WHEEL="
for %%F in (target\wheels\kira_voice_asr_bridge-*.whl) do set "KIRA_ASR_BRIDGE_WHEEL=%%F"
if not defined KIRA_ASR_BRIDGE_WHEEL (
    popd
    echo ERROR: Maturin did not produce the expected kira_voice_asr_bridge wheel.
    exit /b 1
)
"%KIRA_PYTHON%" -m pip install --force-reinstall "%KIRA_ASR_BRIDGE_WHEEL%"
if errorlevel 1 (
    popd
    echo ERROR: Could not install the native ASR bridge wheel.
    exit /b 1
)
popd

rem Build and install the native Rust TTS scheduler / CPAL playback bridge.
pushd rust\kira_voice_tts_bridge
cargo clean -p kira-voice-tts-bridge
if errorlevel 1 (
    popd
    echo ERROR: Could not clean the kira-voice-tts-bridge build artifacts.
    exit /b 1
)
"%KIRA_PYTHON%" -m maturin build --release --features python-extension --interpreter "%KIRA_PYTHON%" --out target/wheels
if errorlevel 1 (
    popd
    echo ERROR: Native TTS PyO3 bridge wheel build failed.
    exit /b 1
)
set "KIRA_TTS_BRIDGE_WHEEL="
for %%F in (target\wheels\kira_voice_tts_bridge-*.whl) do set "KIRA_TTS_BRIDGE_WHEEL=%%F"
if not defined KIRA_TTS_BRIDGE_WHEEL (
    popd
    echo ERROR: Maturin did not produce the expected kira_voice_tts_bridge wheel.
    exit /b 1
)
"%KIRA_PYTHON%" -m pip install --force-reinstall "%KIRA_TTS_BRIDGE_WHEEL%"
if errorlevel 1 (
    popd
    echo ERROR: Could not install the native TTS bridge wheel.
    exit /b 1
)
popd

rem Build and install the native Harness core.
pushd rust\kira_harness_core
"%KIRA_PYTHON%" -m maturin build --release --features python-extension --interpreter "%KIRA_PYTHON%" --out target/wheels
if errorlevel 1 (
    popd
    echo ERROR: Harness core wheel build failed.
    exit /b 1
)
set "KIRA_HARNESS_WHEEL="
for %%F in (target\wheels\kira_harness_core-*.whl) do set "KIRA_HARNESS_WHEEL=%%F"
"%KIRA_PYTHON%" -m pip install --force-reinstall "%KIRA_HARNESS_WHEEL%"
if errorlevel 1 (
    popd
    echo ERROR: Could not install the Harness core wheel.
    exit /b 1
)
popd

rem Build the process-isolated Persian ezafe worker (pinned ORT 1.22 + fast-tokenizer offsets).
pushd rust\kira_voice_ezafe_host
cargo clean -p kira-voice-ezafe-host
if errorlevel 1 (
    popd
    echo ERROR: Could not clean the kira-voice-ezafe-host build artifacts.
    exit /b 1
)
rem Newer Cargo nests OUT_DIR one level deeper, so ort-sys 2.0.0-rc.10 copies its
rem DLLs under target\release\build and needs these folders to exist already.
if not exist "..\target\release\build\examples" mkdir "..\target\release\build\examples"
if not exist "..\target\release\build\deps" mkdir "..\target\release\build\deps"
cargo build --release -p kira-voice-ezafe-host
if errorlevel 1 (
    popd
    echo ERROR: Native Persian ezafe worker build failed.
    exit /b 1
)
popd
if exist "rust\target\release\build\DirectML.dll" copy /y "rust\target\release\build\DirectML.dll" "rust\target\release\" >nul
if not exist "rust\target\release\kira_voice_ezafe_host.exe" (
    echo ERROR: Cargo did not produce rust\target\release\kira_voice_ezafe_host.exe.
    exit /b 1
)

rem Build the process-isolated native Shenava CTC ASR worker.
pushd rust\kira_voice_asr_host
cargo clean -p kira-voice-asr-host
if errorlevel 1 (
    popd
    echo ERROR: Could not clean the kira-voice-asr-host build artifacts.
    exit /b 1
)
cargo build --release -p kira-voice-asr-host
if errorlevel 1 (
    popd
    echo ERROR: Native Shenava ASR worker build failed.
    exit /b 1
)
popd
if not exist "rust\target\release\kira_voice_asr_host.exe" (
    echo ERROR: Cargo did not produce rust\target\release\kira_voice_asr_host.exe.
    exit /b 1
)

"%KIRA_PYTHON%" -c "import kira_voice_tts_bridge as t; assert hasattr(t, 'TtsRuntime'); print('Native TTS bridge import OK')"
if errorlevel 1 (
    echo ERROR: Native TTS bridge could not be imported.
    exit /b 1
)

"%KIRA_PYTHON%" -c "import kira_voice_asr_bridge as a; required=('SherpaAsrEngine','VadSegmenter','TurnHoldBuffer'); missing=[name for name in required if not hasattr(a,name)]; assert not missing, 'Missing native ASR/VAD exports: '+', '.join(missing); print('Native ASR/VAD bridge import OK')"
if errorlevel 1 (
    echo ERROR: Native ASR bridge could not be imported.
    exit /b 1
)

"%KIRA_PYTHON%" -c "import kira_voice_text as v; required=('normalize_fa','normalize_persian_tts_text','expand_persian_numbers','clean_for_speech','split_sentences','strip_think','resolve_prosody','join_wav_with_pauses','prepend_wav_silence','apply_pcm_effects_i16','apply_audio_effects_wav','envelope_i16','StreamSplitter'); missing=[name for name in required if not hasattr(v,name)]; assert not missing, 'Missing voice-text exports: '+', '.join(missing); print('Voice-text PyO3 extension imports OK')"
if errorlevel 1 (
    echo ERROR: Built voice-text extension could not be imported or is missing required exports.
    exit /b 1
)

"%KIRA_PYTHON%" -c "import kira_emotional_engine as e; required=('EmotionalEngine','CharacterState','SelfAwarenessRuntime'); missing=[name for name in required if not hasattr(e,name)]; assert not missing, 'Missing emotion exports: '+', '.join(missing); native=('production_snapshot_and_save','apply_event_and_save','process_user_message_and_save','process_model_signals_and_save','observe_memory_and_save','process_reply_and_save'); missing_native=[name for name in native if not callable(getattr(e.SelfAwarenessRuntime,name,None))]; assert not missing_native, 'Missing atomic emotion APIs: '+', '.join(missing_native); import kira_memory_engine as m; memory_required=('MemoryEngine','query_from_context','normalize_text'); missing_memory=[name for name in memory_required if not hasattr(m,name)]; assert not missing_memory, 'Missing memory exports: '+', '.join(missing_memory); assert hasattr(m.MemoryEngine, 'checkpoint_and_backup'), 'Missing memory shutdown checkpoint API'; print('PyO3 extension imports OK:', ', '.join(required), '+ atomic transaction APIs + '+', '.join(memory_required))"
if errorlevel 1 (
    echo ERROR: Built extension could not be imported or is missing required exports.
    exit /b 1
)

"%KIRA_PYTHON%" scripts\smoke_test_rust_extension.py
if errorlevel 1 (
    echo ERROR: PyO3 runtime API smoke test failed.
    exit /b 1
)
"%KIRA_PYTHON%" scripts\smoke_test_voice_text.py
if errorlevel 1 (
    echo ERROR: Voice-text PyO3 smoke test failed.
    exit /b 1
)

echo Rust extension wheel build, install, import and runtime smoke test completed.
exit /b 0
