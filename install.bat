@echo off
setlocal EnableExtensions
cd /d "%~dp0"
title Project Kira - One Click Setup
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
if not defined KIRA_DATA_DIR if exist "%LOCALAPPDATA%\Kira\settings.json" set "KIRA_DATA_DIR=%LOCALAPPDATA%\Kira"
if not defined KIRA_DATA_DIR if exist "%LOCALAPPDATA%\Kira\huggingface" set "KIRA_DATA_DIR=%LOCALAPPDATA%\Kira"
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
set "PIP_CACHE_DIR=%KIRA_DATA_DIR%\cache\pip"
rem Silence the harmless "new pip release available" notice in every pip call below.
set "PIP_DISABLE_PIP_VERSION_CHECK=1"
if not exist "%HF_HOME%" mkdir "%HF_HOME%"
if not exist "%KIRA_DATA_DIR%\cache" mkdir "%KIRA_DATA_DIR%\cache"
echo.
echo Kira data, settings, chats and model downloads:
echo   %KIRA_DATA_DIR%
echo This location is remembered for future updates.
echo.

echo [1/2] Building Kira (Rust core + Web UI)...
call build_kira.bat
if errorlevel 1 goto fail

echo.
echo [2/2] Optional local voice (Python is used only for the Piper speech host)...
set "PY="
py -3.12 -c "import sys" >nul 2>nul && set "PY=py -3.12"
if not defined PY py -3.11 -c "import sys" >nul 2>nul && set "PY=py -3.11"
if defined PY (
  if not exist .venv\Scripts\python.exe %PY% -m venv .venv
  if exist .venv\Scripts\python.exe (
    .venv\Scripts\python.exe scripts\setup_local_voice.py --install --prepare-models
    if errorlevel 1 set "VOICE_SETUP_FAILED=1"
  )
) else (
  echo Python 3.11/3.12 not found; local voice stays unavailable. Kira itself does not need Python.
)

echo.
echo ============================================================
echo                    KIRA SETUP FINISHED
echo ============================================================
echo Data folder: %KIRA_DATA_DIR%
echo Future updates will reuse this folder automatically.
if defined VOICE_SETUP_FAILED echo WARNING: Local voice setup needs attention.
echo Start Kira with start_kira.vbs (no CMD window).
if not defined KIRA_NO_PAUSE pause
exit /b 0

:fail
echo.
echo SETUP DID NOT COMPLETE. Copy the error text above for troubleshooting.
if not defined KIRA_NO_PAUSE pause
exit /b 1
