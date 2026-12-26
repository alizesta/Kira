@echo off
setlocal EnableExtensions
cd /d "%~dp0"

rem Use the exact data folder saved by install.bat.
set "KIRA_INSTALL_PATH_FILE=%LOCALAPPDATA%\ProjectKira\install_path.txt"
if exist "%KIRA_INSTALL_PATH_FILE%" set /p "KIRA_DATA_DIR="<"%KIRA_INSTALL_PATH_FILE%"
if not defined KIRA_DATA_DIR (
  if exist "A:\Project KIRA\Kira Attachments" (
    set "KIRA_DATA_DIR=A:\Project KIRA\Kira Attachments"
  ) else (
    set "KIRA_DATA_DIR=%LOCALAPPDATA%\Kira"
  )
)
if not exist "%KIRA_DATA_DIR%" mkdir "%KIRA_DATA_DIR%"
set "HF_HOME=%KIRA_DATA_DIR%\huggingface"
set "HF_HUB_CACHE=%KIRA_DATA_DIR%\huggingface\hub"
if not exist "%KIRA_DATA_DIR%\logs" mkdir "%KIRA_DATA_DIR%\logs"
set "KIRA_LAUNCH_LOG=%KIRA_DATA_DIR%\logs\launcher.log"
set "KIRA_PROJECT_ROOT=%CD%"

set "KIRA_EXE=%CD%\rust\target\release\kira-desktop.exe"
if not exist "%KIRA_EXE%" (
  >>"%KIRA_LAUNCH_LOG%" echo [%date% %time%] ERROR: AOne is not built. Run install.bat.
  echo [ERROR] AOne is not built. Run install.bat first.
  exit /b 1
)

rem BUG-063: warn instead of silently treating an old binary as matching updated source.
set "KIRA_HEAD="
for /f %%i in ('git rev-parse HEAD 2^>nul') do set "KIRA_HEAD=%%i"
set "KIRA_BUILT="
if exist "rust\target\built_revision.txt" (
  for /f "usebackq tokens=1 delims= " %%i in ("rust\target\built_revision.txt") do if not defined KIRA_BUILT set "KIRA_BUILT=%%i"
)
if defined KIRA_HEAD if /i not "%KIRA_BUILT%"=="%KIRA_HEAD%" (
  echo [WARNING] source updated / build pending. Run update_kira.bat to rebuild the current source.
  >>"%KIRA_LAUNCH_LOG%" echo [%date% %time%] WARNING: source updated / build pending (built=%KIRA_BUILT% head=%KIRA_HEAD%)
)
>>"%KIRA_LAUNCH_LOG%" echo ===== AOne started %date% %time% =====
start "" "%KIRA_EXE%"
exit /b 0
