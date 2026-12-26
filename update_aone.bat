@echo off
setlocal EnableExtensions EnableDelayedExpansion

rem Run from a temporary copy so Git can replace this updater during the update.
if defined AONE_UPDATER_DETACHED goto :main
set "AONE_ROOT=%~dp0"
set "AONE_UPDATER_DETACHED=1"
set "AONE_UPDATER_COPY=%TEMP%\AOneUpdater-%RANDOM%-%RANDOM%.bat"
copy /y "%~f0" "%AONE_UPDATER_COPY%" >nul
if errorlevel 1 (
  echo [ERROR] Could not stage a temporary updater copy.
  echo [INFO] Press any key to close this window.
  pause >nul
  exit /b 1
)
call "%AONE_UPDATER_COPY%"
set "UPDATER_RESULT=%ERRORLEVEL%"
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -Command "Remove-Item -LiteralPath $env:AONE_UPDATER_COPY -Force -ErrorAction SilentlyContinue"
echo.
if "%UPDATER_RESULT%"=="0" (
  echo [RESULT] Updater finished successfully.
) else (
  echo [RESULT] Updater failed with exit code %UPDATER_RESULT%. Read the error above.
)
echo [INFO] Press any key to close this window.
pause >nul
exit /b %UPDATER_RESULT%

:main
cd /d "%AONE_ROOT%"
if errorlevel 1 (
  echo [ERROR] Could not open the AOne installation directory.
  exit /b 1
)
title Project AOne - Safe Update
set "GIT_PAGER=cat"
set "GIT_TERMINAL_PROMPT=0"

rem Do not sync source or start a build while the desktop executable is running.
rem Ask AOne to exit through its owner-local updater marker and normal WM_CLOSE path.
echo [CHECK] Checking whether AOne is running...
tasklist /FI "IMAGENAME eq aone-desktop.exe" /NH 2>nul | find /I "aone-desktop.exe" >nul
if errorlevel 1 goto :aone_closed
set "AONE_WAS_RUNNING=1"
set "AONE_SHUTDOWN_BASE=%LOCALAPPDATA%"
if not defined AONE_SHUTDOWN_BASE set "AONE_SHUTDOWN_BASE=%TEMP%"
set "AONE_SHUTDOWN_MARKER=%AONE_SHUTDOWN_BASE%\ProjectKira\updater-shutdown.request"

echo.
echo [ACTION] Requesting AOne to close gracefully...
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%AONE_ROOT%scripts\request-aone-shutdown.ps1"
if errorlevel 1 (
  echo [ERROR] AOne did not accept the graceful shutdown request.
  echo [ACTION] Quit AOne from its tray menu, then run the updater again.
  exit /b 1
)

set /a AONE_CLOSE_WAIT_SECONDS=0
:wait_for_aone_exit
tasklist /FI "IMAGENAME eq aone-desktop.exe" /NH 2>nul | find /I "aone-desktop.exe" >nul
if errorlevel 1 goto :aone_closed
if !AONE_CLOSE_WAIT_SECONDS! GEQ 15 goto :aone_close_timeout
echo [WAIT] Waiting for AOne to finish shutting down (!AONE_CLOSE_WAIT_SECONDS!/15 seconds)...
timeout /t 1 /nobreak >nul
set /a AONE_CLOSE_WAIT_SECONDS+=1
goto :wait_for_aone_exit

:aone_close_timeout
if exist "%AONE_SHUTDOWN_MARKER%" del /f /q "%AONE_SHUTDOWN_MARKER%" >nul 2>nul
echo.
echo [WARNING] AOne did not exit after the graceful shutdown request.
echo [WARNING] A force-close may discard unsaved work.
choice /C YN /N /M "Force-close AOne and continue updating? [Y/N] "
if errorlevel 2 goto :aone_cancel_force_close
echo [ACTION] Force-closing AOne because you explicitly approved it...
taskkill /IM aone-desktop.exe /T /F >nul 2>nul
set /a AONE_FORCE_WAIT_SECONDS=0

:wait_for_force_closed
tasklist /FI "IMAGENAME eq aone-desktop.exe" /NH 2>nul | find /I "aone-desktop.exe" >nul
if errorlevel 1 goto :aone_closed
if !AONE_FORCE_WAIT_SECONDS! GEQ 5 goto :aone_force_close_failed
timeout /t 1 /nobreak >nul
set /a AONE_FORCE_WAIT_SECONDS+=1
goto :wait_for_force_closed

:aone_force_close_failed
echo [ERROR] AOne is still running after the approved force-close attempt. Update cancelled.
exit /b 1

:aone_cancel_force_close
echo [CANCELLED] You declined force-close. AOne was left running and the update was not started.
exit /b 1

:aone_closed
if defined AONE_SHUTDOWN_MARKER if exist "%AONE_SHUTDOWN_MARKER%" del /f /q "%AONE_SHUTDOWN_MARKER%" >nul 2>nul
echo [OK] AOne is fully closed. Continuing with the update.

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
rem Use canonical URL with both origin and aone-updater tracking refs (compatible with local insteadOf tests).
git fetch https://github.com/alizesta/Kira.git +refs/heads/new-main:refs/remotes/origin/new-main +refs/heads/new-main:refs/remotes/aone-updater/new-main
if errorlevel 1 (
  echo [ERROR] Could not fetch the canonical AOne repository.
  exit /b 1
)
for /f %%i in ('git rev-parse refs/remotes/aone-updater/new-main') do set "REMOTE_REV=%%i"
if not defined REMOTE_REV (
  echo [ERROR] Could not determine the fetched GitHub revision.
  exit /b 1
)

echo [2/6] Safely stashing local tracked and untracked changes, if any...
set "STASH_CREATED="
set "DIRTY_WORKTREE="
for /f "delims=" %%i in ('git status --porcelain --untracked-files^=normal') do set "DIRTY_WORKTREE=1"
if defined DIRTY_WORKTREE (
  git stash push --include-untracked -m "AOne auto-update saved from %OLD_REV:~0,7%"
  set "STASH_EXIT=!ERRORLEVEL!"
  set "DIRTY_AFTER_STASH="
  for /f "delims=" %%i in ('git status --porcelain --untracked-files^=all') do (
    set "DIRTY_AFTER_STASH=1"
    echo [DIAGNOSTIC] Remaining worktree entry: %%i
  )
  if defined DIRTY_AFTER_STASH (
    echo [ERROR] Git did not clean the worktree after stashing. Update cancelled.
    echo [ACTION] Any created stash remains available in git stash list; no remaining files were deleted.
    echo [DIAGNOSTIC] Stash exit code: !STASH_EXIT!
    exit /b 1
  )
  set "STASH_CREATED=1"
  if not "!STASH_EXIT!"=="0" echo [WARNING] Git returned a non-zero status, but the worktree is clean and the recovery stash is retained.
)
if "%OLD_REV%"=="%REMOTE_REV%" (
  echo [OK] AOne is already up to date.
  goto :after_sync
)

git merge-base --is-ancestor "%OLD_REV%" "%REMOTE_REV%"
if not errorlevel 1 goto :do_ff

git merge-base --is-ancestor "%REMOTE_REV%" "%OLD_REV%"
if not errorlevel 1 (
  echo [OK] Local new-main is already ahead of GitHub; no update is needed.
  set "REMOTE_REV=%OLD_REV%"
  goto :after_sync
)

goto :do_reset

:do_ff
echo [3/6] Fast-forwarding new-main to GitHub...
git merge --ff-only "%REMOTE_REV%"
if errorlevel 1 (
  echo [ERROR] Fast-forward failed. No reset or forced update was attempted.
  exit /b 1
)
if not exist backup_prev mkdir backup_prev
>backup_prev\previous_revision.txt echo %OLD_REV%
goto :after_sync

:do_reset
set "BACKUP_BRANCH=backup/pre-update-%OLD_REV:~0,12%"
git branch -f "%BACKUP_BRANCH%" "%OLD_REV%"
if errorlevel 1 (
  echo [ERROR] Could not create backup branch %BACKUP_BRANCH%. Update cancelled.
  exit /b 1
)
echo [INFO] Local new-main diverged from GitHub. Backup branch saved at %BACKUP_BRANCH%.
echo [3/6] Resetting new-main cleanly to the fetched GitHub revision...
git reset --hard "%REMOTE_REV%"
if errorlevel 1 (
  echo [ERROR] Could not reset new-main to %REMOTE_REV%.
  exit /b 1
)
if not exist backup_prev mkdir backup_prev
>backup_prev\previous_revision.txt echo %OLD_REV%
goto :after_sync

:after_sync
call :cleanup_old_debug
if errorlevel 1 echo [WARNING] Old debug-file cleanup was incomplete; update will continue safely.
echo [4.5/6] Resetting legacy custom provider routes and credentials once...
if exist "%AONE_ROOT%scripts\reset-routes-once.ps1" (
  powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%AONE_ROOT%scripts\reset-routes-once.ps1"
  if errorlevel 1 (
    echo [ERROR] The one-shot provider/route reset failed. Build and startup cancelled.
    exit /b 1
  )
) else (
  echo [ERROR] scripts\reset-routes-once.ps1 is missing; refusing to skip the requested provider reset.
  exit /b 1
)
if defined STASH_CREATED (
  echo [4/6] Local edits were saved in git stash and NOT re-applied. Run "git stash list" to inspect or restore them.
) else (
  echo [4/6] Working tree is clean and synced to new-main.
)

:build
echo [5/6] Verifying the updated branch...
for /f %%i in ('git rev-parse HEAD') do set "FINAL_REV=%%i"
if not defined FINAL_REV (
  echo [ERROR] Could not determine HEAD after the update. Build cancelled.
  exit /b 1
)
if not "%FINAL_REV%"=="%REMOTE_REV%" if not "%OLD_REV%"=="%REMOTE_REV%" (
  echo [ERROR] HEAD does not match the fetched GitHub revision. Build cancelled.
  exit /b 1
)
git status --short

rem A fast-forward can leave residual tracked deletions/modifications in a damaged
rem Windows worktree. Preserve any such changes before building so the dependency
rem gate always sees the complete committed source tree.
set "POST_SYNC_DIRTY="
for /f "delims=" %%i in ('git status --porcelain --untracked-files^=normal') do set "POST_SYNC_DIRTY=1"
if defined POST_SYNC_DIRTY (
  echo [WARNING] Residual local changes remain after sync; preserving them before build...
  git stash push --include-untracked -m "AOne auto-update post-sync saved from %FINAL_REV:~0,7%"
  if errorlevel 1 (
    echo [ERROR] Could not safely preserve post-sync changes. Build cancelled.
    exit /b 1
  )
  set "POST_SYNC_DIRTY="
  for /f "delims=" %%i in ('git status --porcelain --untracked-files^=normal') do set "POST_SYNC_DIRTY=1"
  if defined POST_SYNC_DIRTY (
    echo [ERROR] The worktree remains dirty after the post-sync stash. Build cancelled.
    echo [ACTION] No source was overwritten. Inspect git status and git stash list.
    exit /b 1
  )
  echo [INFO] Post-sync changes were saved in git stash and NOT re-applied.
)

rem Never run a source build or record a revision against an incomplete checkout.
git diff --quiet
if errorlevel 1 (
  echo [ERROR] Updated tracked files differ from HEAD. Build cancelled.
  exit /b 1
)
git diff --cached --quiet
if errorlevel 1 (
  echo [ERROR] The Git index differs from HEAD. Build cancelled.
  exit /b 1
)

rem BUG-063: the build manifest records the last fully successful build revision.
rem It lives under the ignored target directory so checking it never dirties the worktree.
set "BUILT_REVISION_FILE=rust\target\built_revision.txt"
set "BUILT_REVISION_TMP=rust\target\built_revision.txt.tmp"
set "BUILT_REV="
if exist "%BUILT_REVISION_FILE%" (
  for /f "usebackq tokens=1 delims= " %%i in ("%BUILT_REVISION_FILE%") do if not defined BUILT_REV set "BUILT_REV=%%i"
)

set "OUTPUTS_EXIST=1"
if not exist "rust\target\release\aone-desktop.exe" set "OUTPUTS_EXIST="
if not exist "rust\target\release\aone_voice_asr_host.exe" set "OUTPUTS_EXIST="
if not exist "ui\dist\index.html" set "OUTPUTS_EXIST="

set "ENV_FILE_PRESENT="
if exist "ui\.env" set "ENV_FILE_PRESENT=1"
for %%f in (ui\.env.*) do if exist "%%~f" set "ENV_FILE_PRESENT=1"

set "LOCAL_CHANGES="
for /f "delims=" %%f in ('git status --porcelain --untracked-files^=normal') do set "LOCAL_CHANGES=1"

rem Reset targeted skip flags for this invocation.
set "AONE_SKIP_DEP_CHECK="
set "AONE_SKIP_UI_DEPS="
set "AONE_SKIP_ASR_BUILD="

set "BUILD_REQUIRED="
set "BUILD_REASON="

rem Never infer binary validity from a source diff. Any revision mismatch
rem requires a real build; only an exact built_revision == HEAD may reuse outputs.
if not defined BUILT_REV (
  set "BUILD_REQUIRED=1"
  set "BUILD_REASON=no successful build recorded for this source revision"
) else if /i not "%BUILT_REV%"=="%FINAL_REV%" (
  set "BUILD_REQUIRED=1"
  set "BUILD_REASON=built revision %BUILT_REV% does not match HEAD %FINAL_REV%"
)

if not exist "rust\target\release\aone-desktop.exe" (
  set "BUILD_REQUIRED=1"
  set "BUILD_REASON=desktop binary is missing"
)
if not exist "rust\target\release\aone_voice_asr_host.exe" (
  set "BUILD_REQUIRED=1"
  set "BUILD_REASON=speech recognition host binary is missing"
)
if not exist "ui\dist\index.html" (
  set "BUILD_REQUIRED=1"
  set "BUILD_REASON=frontend output is missing"
)
if defined ENV_FILE_PRESENT (
  set "BUILD_REQUIRED=1"
  set "BUILD_REASON=local environment file present"
)
if defined LOCAL_CHANGES (
  set "BUILD_REQUIRED=1"
  set "BUILD_REASON=worktree has local changes"
)

rem When updating cleanly from a previously built commit, compute targeted skip flags.
if defined CAN_SKIP_BY_DIFF (
  set "DEP_CHECK_CHANGED="
  for /f "delims=" %%f in ('git diff --name-only "%OLD_REV%" "%REMOTE_REV%" -- rust build_aone.bat scripts/dependency_rules.json ui/src ui/packages ui/catalogue ui/src-tauri ui/package.json') do set "DEP_CHECK_CHANGED=1"
  if not defined DEP_CHECK_CHANGED set "AONE_SKIP_DEP_CHECK=1"

  set "UI_DEPS_CHANGED="
  for /f "delims=" %%f in ('git diff --name-only "%OLD_REV%" "%REMOTE_REV%" -- build_aone.bat scripts/ensure-ui-dependencies.mjs ui/package.json ui/package-lock.json ui/.npmrc ui/.nvmrc') do set "UI_DEPS_CHANGED=1"
  if not defined UI_DEPS_CHANGED if exist "ui\node_modules" set "AONE_SKIP_UI_DEPS=1"

  set "ASR_CHANGED="
  for /f "delims=" %%f in ('git diff --name-only "%OLD_REV%" "%REMOTE_REV%" -- rust build_aone.bat') do set "ASR_CHANGED=1"
  if not defined ASR_CHANGED if exist "rust\target\release\aone_voice_asr_host.exe" set "AONE_SKIP_ASR_BUILD=1"
)

echo [6/6] Building AOne (%BUILD_REASON%; Cargo and Vite reuse unchanged artifacts)...
call build_aone.bat
if errorlevel 1 goto :build_failed
if not exist "rust\target\release\aone-desktop.exe" (
  echo [ERROR] Build finished without producing rust\target\release\aone-desktop.exe.
  goto :build_failed
)
if not exist "rust\target\release\aone_voice_asr_host.exe" (
  echo [ERROR] Build finished without producing rust\target\release\aone_voice_asr_host.exe.
  goto :build_failed
)
if not exist "ui\dist\index.html" (
  echo [ERROR] Build finished without producing ui\dist\index.html.
  goto :build_failed
)

rem Record the revision only after the complete build and its outputs succeeded.
if not exist "rust\target" mkdir "rust\target"
> "%BUILT_REVISION_TMP%" echo %FINAL_REV%
if errorlevel 1 goto :build_failed
move /y "%BUILT_REVISION_TMP%" "%BUILT_REVISION_FILE%" >nul
if errorlevel 1 goto :build_failed
set "BUILT_REV=%FINAL_REV%"

:success
if not defined BUILT_REV if defined FINAL_REV set "BUILT_REV=%FINAL_REV%"
echo [SUCCESS] AOne is updated at revision %FINAL_REV%. Existing build artifacts were reused where inputs were unchanged.
if not defined AONE_WAS_RUNNING exit /b 0
if not exist "%AONE_ROOT%start_aone.vbs" (
  echo [WARNING] Update succeeded, but start_aone.vbs was not found; start AOne manually.
  exit /b 0
)
echo [RESTART] Starting AOne with the newly built application...
start "" "%SystemRoot%\System32\wscript.exe" "%AONE_ROOT%start_aone.vbs"
if errorlevel 1 echo [WARNING] Automatic restart could not be launched; start AOne manually.
exit /b 0

:build_failed
rem BUG-063: never update built_revision.txt on failure; the old binary is stale and must be reported as pending.
echo [ERROR] Build failed. The source update remains applied.
echo [WARNING] source updated / build pending. The existing compiled application was NOT rebuilt for revision %FINAL_REV%.
echo [ACTION] Review the build output and run update_aone.bat again to retry the build. rollback.bat can create a safe revert commit if needed.
exit /b 1

:cleanup_old_debug
echo [CLEANUP] Removing stale AOne debug logs and crash dumps older than 2 days...
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -Command "$cutoff=(Get-Date).AddDays(-2); $roots=New-Object System.Collections.Generic.List[string]; if ($env:KIRA_DATA_DIR) { $roots.Add($env:KIRA_DATA_DIR) }; if ($env:LOCALAPPDATA) { $pointer=Join-Path $env:LOCALAPPDATA 'ProjectKira\install_path.txt'; if (Test-Path -LiteralPath $pointer -PathType Leaf) { $raw=Get-Content -LiteralPath $pointer -ErrorAction SilentlyContinue | Select-Object -First 1; $value=''; if ($raw) { $value=$raw.Trim() }; if ($value) { $roots.Add($value) } }; $roots.Add((Join-Path $env:LOCALAPPDATA 'Kira')); $roots.Add((Join-Path $env:LOCALAPPDATA 'ProjectKira')) }; $roots.Add('A:\Project KIRA\Kira Attachments'); $freed=[int64]0; $removed=0; foreach($root in ($roots | Select-Object -Unique)) { $diag=Join-Path $root 'diagnostics'; if (Test-Path -LiteralPath $diag -PathType Container) { $files=Get-ChildItem -LiteralPath $diag -File -Force -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -lt $cutoff -and ($_.Name -match '\.(log|dmp|mdmp|etl|trace|tmp|old|bak)$' -or $_.Name -match '\.(log|jsonl)\.\d+$') }; foreach($f in $files) { try { $len=$f.Length; Remove-Item -LiteralPath $f.FullName -Force -ErrorAction Stop; $freed+=$len; $removed++ } catch { Write-Host ('[CLEANUP-WARN] Could not remove ' + $f.FullName) } } } }; if ($env:LOCALAPPDATA) { $crash=Join-Path $env:LOCALAPPDATA 'CrashDumps'; if (Test-Path -LiteralPath $crash -PathType Container) { $files=Get-ChildItem -LiteralPath $crash -File -Filter 'kira*.dmp' -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -lt $cutoff }; foreach($f in $files) { try { $len=$f.Length; Remove-Item -LiteralPath $f.FullName -Force -ErrorAction Stop; $freed+=$len; $removed++ } catch { Write-Host ('[CLEANUP-WARN] Could not remove ' + $f.FullName) } } } }; if ($env:TEMP -and (Test-Path -LiteralPath $env:TEMP -PathType Container)) { $files=Get-ChildItem -LiteralPath $env:TEMP -File -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^aone-[^\\]+\.(log|jsonl|dmp|mdmp|trace)$' -and $_.LastWriteTime -lt $cutoff }; foreach($f in $files) { try { $len=$f.Length; Remove-Item -LiteralPath $f.FullName -Force -ErrorAction Stop; $freed+=$len; $removed++ } catch { Write-Host ('[CLEANUP-WARN] Could not remove ' + $f.FullName) } } }; $busy=Get-Process -Name cargo,rustc -ErrorAction SilentlyContinue; $debugBuild=Join-Path $env:AONE_ROOT 'rust\target\debug'; if (-not $busy -and (Test-Path -LiteralPath $debugBuild -PathType Container)) { $bytes=(Get-ChildItem -LiteralPath $debugBuild -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object -Property Length -Sum).Sum; if ($bytes) { $freed+=[int64]$bytes }; try { Remove-Item -LiteralPath $debugBuild -Recurse -Force -ErrorAction Stop; $removed++; Write-Host '[CLEANUP] Removed regenerable rust\target\debug build artifacts; rust\target\release was preserved.' } catch { Write-Host '[CLEANUP-WARN] Could not remove rust\target\debug.' } } elseif ($busy) { Write-Host '[CLEANUP] Rust debug build cache retained because cargo/rustc is active.' }; Write-Host ('[CLEANUP] Removed ' + $removed + ' stale files/directories; reclaimed ' + [math]::Round($freed/1MB,2) + ' MB. Active telemetry.jsonl, crash-evidence.jsonl and rust\target\release were preserved.')"
if errorlevel 1 exit /b 1
exit /b 0
