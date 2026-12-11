@echo off
setlocal EnableExtensions
cd /d "%~dp0"
title Project Kira - Update
set "GIT_PAGER=cat"
set "GIT_TERMINAL_PROMPT=0"
set "KIRA_NO_PAUSE=1"
for /f %%i in ('git rev-parse HEAD') do set "OLD_REV=%%i"
if not exist backup_prev mkdir backup_prev
>backup_prev\previous_revision.txt echo %OLD_REV%
git fetch origin new-main
if errorlevel 1 (echo [ERROR] Could not reach GitHub. & pause & exit /b 1)
git merge --ff-only origin/new-main
if errorlevel 1 (echo [ERROR] Local changes block a clean update. & pause & exit /b 1)
call build_kira.bat
if errorlevel 1 (
  echo [ERROR] Build failed. Run rollback.bat to restore the previous version.
  pause
  exit /b 1
)
echo [OK] Kira updated. Start it with start_kira.vbs.
pause
exit /b 0
