@echo off
setlocal EnableExtensions
cd /d "%~dp0"
title Project AOne - Rollback

if not exist backup_prev\previous_revision.txt (
  echo [ERROR] No previous revision recorded.
  pause
  exit /b 1
)
set /p PREV=<backup_prev\previous_revision.txt

rem Rollback must preserve the user's branch and must never discard local changes.
for /f %%b in ('git branch --show-current') do set "CURRENT_BRANCH=%%b"
if not "%CURRENT_BRANCH%"=="new-main" (
  echo [ERROR] Rollback requires branch new-main. Current branch: %CURRENT_BRANCH%
  pause
  exit /b 1
)
set "DIRTY_WORKTREE="
for /f "delims=" %%i in ('git status --porcelain') do set "DIRTY_WORKTREE=1"
if defined DIRTY_WORKTREE (
  echo [ERROR] Worktree is not clean. Commit or safely stash local changes before rollback.
  pause
  exit /b 1
)

git rev-parse --verify "%PREV%^{commit}" >nul 2>nul
if errorlevel 1 (
  echo [ERROR] Recorded previous revision is not a valid commit: %PREV%
  pause
  exit /b 1
)
git merge-base --is-ancestor "%PREV%" HEAD
if errorlevel 1 (
  echo [ERROR] Previous revision is not an ancestor of HEAD; refusing a destructive rollback.
  pause
  exit /b 1
)

choice /C YN /N /M "Create a revert commit restoring code from %PREV% while keeping branch new-main? [Y/N]: "
if errorlevel 2 exit /b 0

git diff --quiet "%PREV%" HEAD
if errorlevel 1 (
  git revert --no-commit "%PREV%..HEAD"
  if errorlevel 1 (
    git revert --abort >nul 2>nul
    echo [ERROR] Revert conflicted. Revert was aborted; no branch reset was performed.
    pause
    exit /b 1
  )
  git commit -m "revert: restore AOne to %PREV%"
  if errorlevel 1 (
    git revert --abort >nul 2>nul
    echo [ERROR] Could not commit the rollback. Inspect Git status before retrying.
    pause
    exit /b 1
  )
)

rem Record the resulting HEAD so a second invocation cannot undo the rollback.
for /f %%i in ('git rev-parse HEAD') do set "ROLLBACK_REV=%%i"
>backup_prev\previous_revision.txt echo %ROLLBACK_REV%

call build_aone.bat
if errorlevel 1 (
  echo [ERROR] Rebuild failed. The rollback commit remains on new-main; inspect build output.
  pause
  exit /b 1
)
echo [OK] Previous AOne code restored by a revert commit; branch new-main was preserved.
echo Run start_aone.vbs after reviewing the build.
pause
exit /b 0
