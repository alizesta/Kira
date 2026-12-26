@echo off
setlocal EnableExtensions
cd /d "%~dp0"

rem Use the exact data folder saved by install.bat.
set "AONE_INSTALL_PATH_FILE=%LOCALAPPDATA%\ProjectKira\install_path.txt"
if exist "%AONE_INSTALL_PATH_FILE%" set /p "KIRA_DATA_DIR="<"%AONE_INSTALL_PATH_FILE%"
if not defined KIRA_DATA_DIR (
  if exist "A:\Project KIRA\Kira Attachments" (
    set "KIRA_DATA_DIR=A:\Project KIRA\Kira Attachments"
  ) else (
    set "KIRA_DATA_DIR=%LOCALAPPDATA%\AOne"
  )
)
if not exist "%KIRA_DATA_DIR%" mkdir "%KIRA_DATA_DIR%"
set "HF_HOME=%KIRA_DATA_DIR%\huggingface"
set "HF_HUB_CACHE=%KIRA_DATA_DIR%\huggingface\hub"
if not exist "%KIRA_DATA_DIR%\logs" mkdir "%KIRA_DATA_DIR%\logs"
set "AONE_LAUNCH_LOG=%KIRA_DATA_DIR%\logs\launcher.log"
set "AONE_PROJECT_ROOT=%CD%"

set "AONE_EXE=%CD%\rust\target\release\aone-desktop.exe"
if not exist "%AONE_EXE%" (
  >>"%AONE_LAUNCH_LOG%" echo [%date% %time%] ERROR: AOne is not built. Run install.bat.
  echo [ERROR] AOne is not built. Run install.bat first.
  exit /b 1
)

rem BUG-063: warn instead of silently treating an old binary as matching updated source.
set "AONE_HEAD="
for /f %%i in ('git rev-parse HEAD 2^>nul') do set "AONE_HEAD=%%i"
set "AONE_BUILT="
if exist "rust\target\built_revision.txt" (
  for /f "usebackq tokens=1 delims= " %%i in ("rust\target\built_revision.txt") do if not defined AONE_BUILT set "AONE_BUILT=%%i"
)
if defined AONE_HEAD if /i not "%AONE_BUILT%"=="%AONE_HEAD%" (
  echo [WARNING] source updated / build pending. Run update_aone.bat to rebuild the current source.
  >>"%AONE_LAUNCH_LOG%" echo [%date% %time%] WARNING: source updated / build pending (built=%AONE_BUILT% head=%AONE_HEAD%)
)
>>"%AONE_LAUNCH_LOG%" echo ===== AOne started %date% %time% =====
start "" "%AONE_EXE%"
exit /b 0
