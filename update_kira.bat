@echo off
setlocal EnableExtensions

rem Run from a temporary copy so Git can replace this updater during the update.
if defined KIRA_UPDATER_DETACHED goto :main
set "KIRA_ROOT=%~dp0"
set "KIRA_UPDATER_DETACHED=1"
set "KIRA_UPDATER_COPY=%TEMP%\KiraUpdater-%RANDOM%-%RANDOM%.bat"
copy /y "%~f0" "%KIRA_UPDATER_COPY%" >nul
if errorlevel 1 (
  echo [ERROR] Could not stage a temporary updater copy.
  exit /b 1
)
call "%KIRA_UPDATER_COPY%"
set "UPDATER_RESULT=%ERRORLEVEL%"
del "%KIRA_UPDATER_COPY%" >nul 2>nul
exit /b %UPDATER_RESULT%

:main
cd /d "%KIRA_ROOT%"
if errorlevel 1 (
  echo [ERROR] Could not open the Kira installation directory.
  exit /b 1
)
title Project Kira - Safe Update
set "GIT_PAGER=cat"
set "GIT_TERMINAL_PROMPT=0"

where git >nul 2>nul
if errorlevel 1 (
  echo [ERROR] Git is not installed or is not available in PATH.
  exit /b 1
)

for /f "delims=" %%b in ('git branch --show-current 2^>nul') do set "CURRENT_BRANCH=%%b"
if not "%CURRENT_BRANCH%"=="new-main" (
  echo [ERROR] Updates require branch new-main. Current branch: %CURRENT_BRANCH%
  exit /b 1
)

rem Never run an update in the middle of another Git operation.
git rev-parse -q --verify MERGE_HEAD >nul 2>nul
if not errorlevel 1 (
  echo [ERROR] A Git merge is already in progress. Resolve it before updating.
  exit /b 1
)
git rev-parse -q --verify CHERRY_PICK_HEAD >nul 2>nul
if not errorlevel 1 (
  echo [ERROR] A Git cherry-pick is in progress. Finish it before updating.
  exit /b 1
)
git rev-parse -q --verify REVERT_HEAD >nul 2>nul
if not errorlevel 1 (
  echo [ERROR] A Git revert is in progress. Finish it before updating.
  exit /b 1
)

for /f %%i in ('git rev-parse HEAD') do set "OLD_REV=%%i"
if not defined OLD_REV (
  echo [ERROR] Could not determine the current commit.
  exit /b 1
)

echo [1/6] Checking GitHub for the latest new-main revision...
rem Use a dedicated remote-tracking ref; do not depend on FETCH_HEAD or a mutable origin URL.
git fetch https://github.com/alizesta/Kira.git +refs/heads/new-main:refs/remotes/origin/new-main +refs/heads/new-main:refs/remotes/kira-updater/new-main
if errorlevel 1 (
  echo [ERROR] Could not fetch the canonical Kira repository.
  exit /b 1
)
for /f %%i in ('git rev-parse refs/remotes/kira-updater/new-main') do set "REMOTE_REV=%%i"
if not defined REMOTE_REV (
  echo [ERROR] Could not determine the fetched GitHub revision.
  exit /b 1
)

if "%OLD_REV%"=="%REMOTE_REV%" (
  echo [OK] Kira is already up to date.
  goto :build
)

rem Only move forward. Never reset, rebase, or overwrite a locally-ahead/diverged branch.
git merge-base --is-ancestor "%OLD_REV%" "%REMOTE_REV%"
if errorlevel 1 (
  git merge-base --is-ancestor "%REMOTE_REV%" "%OLD_REV%"
  if not errorlevel 1 (
    echo [OK] Local new-main is already ahead of GitHub; no update is needed.
    set "REMOTE_REV=%OLD_REV%"
    goto :build
  )
  echo [ERROR] Local new-main and GitHub have diverged.
  echo [ACTION] No branch or working files were changed. Reconcile the history manually.
  exit /b 1
)

echo [2/6] Safely stashing local tracked and untracked changes, if any...
set "DIRTY_WORKTREE="
for /f "delims=" %%i in ('git status --porcelain --untracked-files^=normal') do set "DIRTY_WORKTREE=1"
if defined DIRTY_WORKTREE (
  git stash push --include-untracked -m "Kira auto-update"
  if errorlevel 1 (
    echo [ERROR] Git could not safely stash local changes. Update cancelled.
    exit /b 1
  )
  set "STASH_CREATED=1"
  set "DIRTY_AFTER_STASH="
  for /f "delims=" %%i in ('git status --porcelain --untracked-files^=normal') do set "DIRTY_AFTER_STASH=1"
  if defined DIRTY_AFTER_STASH (
    echo [ERROR] The worktree is still dirty after stashing. Update cancelled.
    echo [ACTION] Your changes were not discarded. Inspect git status and git stash list.
    exit /b 1
  )
)

echo [3/6] Fast-forwarding new-main to GitHub...
git merge --ff-only "%REMOTE_REV%"
if errorlevel 1 (
  echo [ERROR] Fast-forward failed. No reset or forced update was attempted.
  if defined STASH_CREATED (
    echo [INFO] Restoring your local changes...
    git stash pop --index
    if errorlevel 1 echo [WARNING] Restore had conflicts. Your stash is retained; inspect git status and git stash list.
  )
  exit /b 1
)

if not exist backup_prev mkdir backup_prev
>backup_prev\previous_revision.txt echo %OLD_REV%

if defined STASH_CREATED (
  echo [4/6] Restoring your local changes on top of the updated code...
  git stash pop --index
  if errorlevel 1 (
    echo [ERROR] The update succeeded, but local changes conflict with the new version.
    echo [ACTION] Your original changes remain in the Git stash. Resolve the worktree, then run git stash drop only after verifying the restored files.
    echo [INFO] Updated commit:
    git log -1 --oneline
    exit /b 2
  )
) else (
  echo [4/6] No local changes needed restoration.
)

:build
echo [5/6] Verifying the updated branch...
for /f %%i in ('git rev-parse HEAD') do set "FINAL_REV=%%i"
if not "%FINAL_REV%"=="%REMOTE_REV%" if not "%OLD_REV%"=="%REMOTE_REV%" (
  echo [ERROR] HEAD does not match the fetched GitHub revision. Build cancelled.
  exit /b 1
)
git status --short

rem Do not invoke the full build pipeline for documentation-only updates or an already-current install.
rem Cargo and Vite still perform their own fine-grained checks whenever a build is required.
set "BUILD_REQUIRED="
if not exist "rust\target\release\kira-desktop.exe" set "BUILD_REQUIRED=1"
if not exist "rust\target\release\kira_voice_asr_host.exe" set "BUILD_REQUIRED=1"
if not exist "ui\dist\index.html" set "BUILD_REQUIRED=1"
if not "%OLD_REV%"=="%REMOTE_REV%" (
  for /f "delims=" %%f in ('git diff --name-only "%OLD_REV%" "%REMOTE_REV%" -- rust kira assets build_kira.bat scripts/dependency_rules.json scripts/ensure-ui-dependencies.mjs ui/src ui/packages ui/catalogue ui/public ui/src-tauri ui/scripts ui/index.html ui/package.json ui/package-lock.json ui/.npmrc ui/.nvmrc ui/vite.config.js ui/tsconfig.json ui/tsconfig.js.json') do set "BUILD_REQUIRED=1"
)
rem Local Vite env files are ignored by Git; conservatively rebuild when present.
if exist "ui\.env" set "BUILD_REQUIRED=1"
for %%f in (ui\.env.*) do if exist "%%~f" set "BUILD_REQUIRED=1"
rem Restored local edits are conservatively treated as build inputs.
set "LOCAL_CHANGES="
for /f "delims=" %%f in ('git status --porcelain --untracked-files^=normal') do set "LOCAL_CHANGES=1"
if defined LOCAL_CHANGES set "BUILD_REQUIRED=1"

if not defined BUILD_REQUIRED (
  echo [OK] No build inputs changed and the existing desktop, ASR and frontend outputs are present.
  echo [OK] Reusing the existing compiled application. No compiler was started.
  goto :success
)

echo [6/6] Building Kira (Cargo and Vite reuse unchanged artifacts)...
call build_kira.bat
if errorlevel 1 (
  echo [ERROR] Build failed. The source update remains applied.
  echo [ACTION] Review the build output. rollback.bat can create a safe revert commit if needed.
  exit /b 1
)

:success
echo [SUCCESS] Kira is updated. Existing build artifacts were reused where inputs were unchanged.
echo Start Kira with start_kira.vbs.
pause
exit /b 0
