@echo off
setlocal EnableExtensions
cd /d "%~dp0"
title Project AOne - One Click Setup
echo ============================================================
echo                 PROJECT KIRA - ONE CLICK SETUP
echo ============================================================
echo.

rem The install-state file survives application updates and ZIP replacement.
set "KIRA_INSTALL_STATE=%LOCALAPPDATA%\ProjectKira"
set "KIRA_INSTALL_PATH_FILE=%KIRA_INSTALL_STATE%\install_path.txt"
if not exist "%KIRA_INSTALL_STATE%" mkdir "%KIRA_INSTALL_STATE%"
if exist "%KIRA_INSTALL_PATH_FILE%" set /p "KIRA_DATA_DIR="<"%KIRA_INSTALL_PATH_FILE%"

rem Recover the data location used by older releases before asking anything.
if not defined KIRA_DATA_DIR if exist "A:\Project KIRA\Kira Attachments\settings.json" set "KIRA_DATA_DIR=A:\Project KIRA\Kira Attachments"
if not defined KIRA_DATA_DIR if exist "A:\Project KIRA\Kira Attachments\huggingface" set "KIRA_DATA_DIR=A:\Project KIRA\Kira Attachments"
if not defined KIRA_DATA_DIR if exist "%LOCALAPPDATA%\AOne\settings.json" set "KIRA_DATA_DIR=%LOCALAPPDATA%\AOne"
if not defined KIRA_DATA_DIR if exist "%LOCALAPPDATA%\AOne\huggingface" set "KIRA_DATA_DIR=%LOCALAPPDATA%\AOne"
if not defined KIRA_DATA_DIR if exist "%~dp0data\settings.json" set "KIRA_DATA_DIR=%~dp0data"

if defined KIRA_DATA_DIR goto save_data_path
if exist "A:\" (
  set "KIRA_DEFAULT_DATA_DIR=A:\Project KIRA\Kira Attachments"
) else (
  set "KIRA_DEFAULT_DATA_DIR=%LOCALAPPDATA%\ProjectKira\Data"
)
echo First installation. Choose the permanent data folder:
echo   [1] Default: %KIRA_DEFAULT_DATA_DIR%
echo   [2] Choose a custom folder
choice /C 12 /N /M "Select [1/2]: "
if errorlevel 2 goto choose_custom
set "KIRA_DATA_DIR=%KIRA_DEFAULT_DATA_DIR%"
goto save_data_path

:choose_custom
echo.
set /p "KIRA_DATA_DIR=Enter the full folder path: "
if not defined KIRA_DATA_DIR goto fail

:save_data_path
if not exist "%KIRA_DATA_DIR%" mkdir "%KIRA_DATA_DIR%"
if errorlevel 1 goto fail
powershell -NoProfile -Command "[IO.File]::WriteAllText($env:KIRA_INSTALL_PATH_FILE, $env:KIRA_DATA_DIR)"
if errorlevel 1 goto fail

set "HF_HOME=%KIRA_DATA_DIR%\huggingface"
set "HUGGINGFACE_HUB_CACHE=%KIRA_DATA_DIR%\huggingface\hub"
set "HF_HUB_CACHE=%KIRA_DATA_DIR%\huggingface\hub"
set "TORCH_HOME=%KIRA_DATA_DIR%\cache\torch"
set "XDG_CACHE_HOME=%KIRA_DATA_DIR%\cache"
if not exist "%HF_HOME%" mkdir "%HF_HOME%"
if not exist "%KIRA_DATA_DIR%\cache" mkdir "%KIRA_DATA_DIR%\cache"
echo.
echo AOne data, settings, chats and model downloads:
echo   %KIRA_DATA_DIR%
echo This location is remembered for future updates.
echo.

echo [1/2] Building AOne (Rust core + Web UI)...
call build_aone.bat
if errorlevel 1 goto fail

echo.
echo [2/2] Optional local voice (Piper, no Python)...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\install_local_voice.ps1" -DataDir "%KIRA_DATA_DIR%"
if errorlevel 1 set "VOICE_SETUP_FAILED=1"

echo.
echo ============================================================
echo                    KIRA SETUP FINISHED
echo ============================================================
echo Data folder: %KIRA_DATA_DIR%
echo Future updates will reuse this folder automatically.
if defined VOICE_SETUP_FAILED echo WARNING: Local voice setup needs attention.
echo Start AOne with start_aone.vbs (no CMD window).
if not defined KIRA_NO_PAUSE pause
exit /b 0

:fail
echo.
echo SETUP DID NOT COMPLETE. Copy the error text above for troubleshooting.
if not defined KIRA_NO_PAUSE pause
exit /b 1
