@echo off
setlocal EnableExtensions
cd /d "%~dp0"
title Project Kira - Update
set "GIT_PAGER=cat"
set "GIT_TERMINAL_PROMPT=0"
set "KIRA_NO_PAUSE=1"

rem Updates are only supported from a clean new-main checkout. Never fast-forward
rem another branch or silently mix an owner's uncommitted/parallel-agent changes.
for /f %%b in ('git branch --show-current') do set "CURRENT_BRANCH=%%b"
if not "%CURRENT_BRANCH%"=="new-main" (
  echo [ERROR] Updates require branch new-main. Current branch: %CURRENT_BRANCH%
  exit /b 1
)
set "DIRTY_WORKTREE="
for /f "delims=" %%i in ('git status --porcelain') do set "DIRTY_WORKTREE=1"
if defined DIRTY_WORKTREE (
  echo [ERROR] Worktree is not clean. Commit or safely stash local changes before updating.
  exit /b 1
)
for /f %%i in ('git rev-parse HEAD') do set "OLD_REV=%%i"
if not exist backup_prev mkdir backup_prev
>backup_prev\previous_revision.txt echo %OLD_REV%
rem Pin the fetch source to the canonical public repository; do not trust a mutable local origin URL.
git fetch https://github.com/alizesta/Kira.git new-main
if errorlevel 1 (echo [ERROR] Could not reach the canonical Kira repository on GitHub. & pause & exit /b 1)
git merge --ff-only FETCH_HEAD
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
