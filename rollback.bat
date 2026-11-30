@echo off
setlocal EnableExtensions
cd /d "%~dp0"
title Project Kira - Rollback
echo ============================================
echo   Project Kira - Restore Previous Version
echo ============================================
echo.
echo This restores the latest pre-update source revision
echo and its executable/configuration snapshot.
echo.
choice /C YN /N /M "Continue with rollback? [Y/N]: "
if errorlevel 2 exit /b 0
if not exist "scripts\rollback_update.ps1" (
  echo [ERROR] Rollback helper is missing.
  pause
  exit /b 1
)
powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\rollback_update.ps1" -RepoRoot "%~dp0." -BackupRoot "%~dp0backup_prev"
if errorlevel 1 (
  echo.
  echo [ERROR] Rollback did not complete.
  pause
  exit /b 1
)
echo.
echo [OK] Previous Kira version restored.
echo Run start_kira.vbs to launch it.
pause
exit /b 0
