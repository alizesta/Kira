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
  echo [INFO] Press any key to close this window.
  pause >nul
  exit /b 1
)
call "%KIRA_UPDATER_COPY%"
set "UPDATER_RESULT=%ERRORLEVEL%"
del "%KIRA_UPDATER_COPY%" >nul 2>nul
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
cd /d "%KIRA_ROOT%"
if errorlevel 1 (
  echo [ERROR] Could not open the Kira installation directory.
  exit /b 1
)
title Project Kira - Safe Update
set "GIT_PAGER=cat"
set "GIT_TERMINAL_PROMPT=0"

rem Do not sync source or start a build while the desktop executable is running.
rem Ask the user to close Kira; never terminate it automatically.
echo [CHECK] Checking whether Kira is running...
tasklist /FI "IMAGENAME eq kira-desktop.exe" /NH 2>nul | find /I "kira-desktop.exe" >nul
if errorlevel 1 goto :kira_closed
set "KIRA_WAS_RUNNING=1"

echo.
echo [ACTION] Kira is currently running.
echo Close Kira (including its companion window), then press Y to continue.
echo Press N to cancel the update.
choice /C YN /N /M "Has Kira been closed? [Y/N] "
if errorlevel 2 (
  echo [CANCELLED] Update cancelled. Kira was left running.
  exit /b 1
)

:wait_for_kira_exit
tasklist /FI "IMAGENAME eq kira-desktop.exe" /NH 2>nul | find /I "kira-desktop.exe" >nul
if errorlevel 1 goto :kira_closed
echo [WAIT] Kira is still running. Close it to continue...
timeout /t 2 /nobreak >nul
goto :wait_for_kira_exit

:kira_closed
echo [OK] Kira is closed. Continuing with the update.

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
rem Use canonical URL with both origin and kira-updater tracking refs (compatible with local insteadOf tests).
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

echo [2/6] Safely stashing local tracked and untracked changes, if any...
set "STASH_CREATED="
set "DIRTY_WORKTREE="
set "STASH_BEFORE="
set "STASH_AFTER="
set "NODE_MODULES_LINK_BACKUP=%TEMP%\Kira-node_modules-%RANDOM%-%RANDOM%"
set "NODE_MODULES_LINK_MOVED="
set "NODE_MODULES_LINK_TRACKED="
for /f %%i in ('git rev-parse -q --verify refs/stash 2^>nul') do set "STASH_BEFORE=%%i"
for /f "delims=" %%i in ('git status --porcelain --untracked-files^=normal') do set "DIRTY_WORKTREE=1"
if defined DIRTY_WORKTREE (
  rem Move only a reparse point, never its target. If it is tracked, the stash
  rem restores the committed link; the fetched update will remove/replace it.
  powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -Command "$p=Join-Path $env:KIRA_ROOT 'ui\node_modules'; $i=Get-Item -Force -LiteralPath $p -ErrorAction SilentlyContinue; if ($null -ne $i -and (($i.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) { Move-Item -LiteralPath $p -Destination $env:NODE_MODULES_LINK_BACKUP -ErrorAction Stop; exit 10 }; exit 0"
  if errorlevel 10 set "NODE_MODULES_LINK_MOVED=1"
  if errorlevel 1 if not defined NODE_MODULES_LINK_MOVED (
    echo [ERROR] Could not safely inspect the ui\node_modules reparse point. Update cancelled.
    exit /b 1
  )
  git ls-files --error-unmatch ui/node_modules >nul 2>nul
  if not errorlevel 1 set "NODE_MODULES_LINK_TRACKED=1"
  git stash push --include-untracked -m "Kira auto-update saved from %OLD_REV:~0,7%"
  set "STASH_EXIT=%ERRORLEVEL%"
  set "STASH_AFTER="
  for /f %%i in ('git rev-parse -q --verify refs/stash 2^>nul') do set "STASH_AFTER=%%i"
  call if defined STASH_AFTER if not "%%STASH_BEFORE%%"=="%%STASH_AFTER%%" set "STASH_CREATED=1"

  if defined NODE_MODULES_LINK_MOVED (
    if defined STASH_CREATED if defined NODE_MODULES_LINK_TRACKED (
      rem The committed symlink has been captured in the stash/HEAD; discard only
      rem the temporary link object, never follow or delete its external target.
      powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -Command "Remove-Item -LiteralPath $env:NODE_MODULES_LINK_BACKUP -Force -ErrorAction Stop"
      if errorlevel 1 (
        echo [ERROR] Could not remove the temporary tracked node_modules link. It remains at:
        echo %NODE_MODULES_LINK_BACKUP%
        exit /b 1
      )
      set "NODE_MODULES_LINK_MOVED="
    ) else (
      powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -Command "Move-Item -LiteralPath $env:NODE_MODULES_LINK_BACKUP -Destination (Join-Path $env:KIRA_ROOT 'ui\node_modules') -ErrorAction Stop"
      if errorlevel 1 (
        echo [ERROR] Could not restore ui\node_modules. The original link is preserved at:
        echo %NODE_MODULES_LINK_BACKUP%
        exit /b 1
      )
      set "NODE_MODULES_LINK_MOVED="
    )
  )

  if not defined STASH_CREATED (
    call if not "%%STASH_EXIT%%"=="0" (
      echo [ERROR] Git did not create a recovery stash. Update cancelled; no local changes were discarded.
      exit /b 1
    )
  ) else (
    rem A stash ref change proves Git saved a recovery snapshot. Restore tracked files
    rem from HEAD only after that snapshot exists; this recovers partial-stash worktrees.
    git restore --source=HEAD --staged --worktree -- .
    if errorlevel 1 (
      echo [ERROR] A recovery stash exists, but tracked worktree restoration failed. Update cancelled.
      echo [ACTION] Your saved changes remain in git stash list.
      exit /b 1
    )
    call if not "%%STASH_EXIT%%"=="0" echo [WARNING] Git returned a non-zero status after creating a stash; the saved snapshot was verified.
  )

  set "DIRTY_AFTER_STASH="
  for /f "delims=" %%i in ('git status --porcelain --untracked-files^=all') do (
    set "DIRTY_AFTER_STASH=1"
    echo [DIAGNOSTIC] Remaining worktree entry: %%i
  )
  if defined DIRTY_AFTER_STASH (
    echo [ERROR] The worktree is still dirty after the verified stash. Update cancelled.
    echo [ACTION] No remaining changes were discarded. Inspect the entries above and git stash list.
    exit /b 1
  )
)

if "%OLD_REV%"=="%REMOTE_REV%" (
  echo [OK] Kira is already up to date.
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
if errorlevel 1 (
  echo [WARNING] Old debug-file cleanup was incomplete; update will continue safely.
)
echo [4.5/6] Resetting legacy custom provider routes and credentials once...
if exist "%KIRA_ROOT%scripts\reset-routes-once.ps1" (
  powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%KIRA_ROOT%scripts\reset-routes-once.ps1"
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
  git stash push --include-untracked -m "Kira auto-update post-sync saved from %FINAL_REV:~0,7%"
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
if not exist "rust\target\release\kira-desktop.exe" set "OUTPUTS_EXIST="
if not exist "rust\target\release\kira_voice_asr_host.exe" set "OUTPUTS_EXIST="
if not exist "ui\dist\index.html" set "OUTPUTS_EXIST="

set "ENV_FILE_PRESENT="
if exist "ui\.env" set "ENV_FILE_PRESENT=1"
for %%f in (ui\.env.*) do if exist "%%~f" set "ENV_FILE_PRESENT=1"

set "LOCAL_CHANGES="
for /f "delims=" %%f in ('git status --porcelain --untracked-files^=normal') do set "LOCAL_CHANGES=1"

rem Reset targeted skip flags for this invocation.
set "KIRA_SKIP_DEP_CHECK="
set "KIRA_SKIP_UI_DEPS="
set "KIRA_SKIP_ASR_BUILD="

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

if not exist "rust\target\release\kira-desktop.exe" (
  set "BUILD_REQUIRED=1"
  set "BUILD_REASON=desktop binary is missing"
)
if not exist "rust\target\release\kira_voice_asr_host.exe" (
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
  for /f "delims=" %%f in ('git diff --name-only "%OLD_REV%" "%REMOTE_REV%" -- rust build_kira.bat scripts/dependency_rules.json ui/src ui/packages ui/catalogue ui/src-tauri ui/package.json') do set "DEP_CHECK_CHANGED=1"
  if not defined DEP_CHECK_CHANGED set "KIRA_SKIP_DEP_CHECK=1"

  set "UI_DEPS_CHANGED="
  for /f "delims=" %%f in ('git diff --name-only "%OLD_REV%" "%REMOTE_REV%" -- build_kira.bat scripts/ensure-ui-dependencies.mjs ui/package.json ui/package-lock.json ui/.npmrc ui/.nvmrc') do set "UI_DEPS_CHANGED=1"
  if not defined UI_DEPS_CHANGED if exist "ui\node_modules" set "KIRA_SKIP_UI_DEPS=1"

  set "ASR_CHANGED="
  for /f "delims=" %%f in ('git diff --name-only "%OLD_REV%" "%REMOTE_REV%" -- rust build_kira.bat') do set "ASR_CHANGED=1"
  if not defined ASR_CHANGED if exist "rust\target\release\kira_voice_asr_host.exe" set "KIRA_SKIP_ASR_BUILD=1"
)

echo [6/6] Building Kira (%BUILD_REASON%; Cargo and Vite reuse unchanged artifacts)...
call build_kira.bat
if errorlevel 1 goto  
:cleanup_old_debug
echo [CLEANUP] Removing stale Kira debug logs and crash dumps older than 14 days...
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -Command "$cutoff=(Get-Date).AddDays(-14); $roots=New-Object System.Collections.Generic.List[string]; if ($env:KIRA_DATA_DIR) { $roots.Add($env:KIRA_DATA_DIR) }; if ($env:LOCALAPPDATA) { $pointer=Join-Path $env:LOCALAPPDATA 'ProjectKira\install_path.txt'; if (Test-Path -LiteralPath $pointer -PathType Leaf) { $raw=Get-Content -LiteralPath $pointer -ErrorAction SilentlyContinue | Select-Object -First 1; $value=''; if ($raw) { $value=$raw.Trim() }; if ($value) { $roots.Add($value) } }; $roots.Add((Join-Path $env:LOCALAPPDATA 'Kira')); $roots.Add((Join-Path $env:LOCALAPPDATA 'ProjectKira')) }; $roots.Add('A:\Project KIRA\Kira Attachments'); $freed=[int64]0; $removed=0; foreach($root in ($roots | Select-Object -Unique)) { $diag=Join-Path $root 'diagnostics'; if (Test-Path -LiteralPath $diag -PathType Container) { $files=Get-ChildItem -LiteralPath $diag -File -Force -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -lt $cutoff -and ($_.Name -match '\.(log|dmp|mdmp|etl|trace|tmp|old|bak)if not exist "rust\target\release\kira-desktop.exe" (
  echo [ERROR] Build finished without producing rust\target\release\kira-desktop.exe.
  goto :build_failed
)
if not exist "rust\target\release\kira_voice_asr_host.exe" (
  echo [ERROR] Build finished without producing rust\target\release\kira_voice_asr_host.exe.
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
echo [SUCCESS] Kira is updated at revision %FINAL_REV%. Existing build artifacts were reused where inputs were unchanged.
if not defined KIRA_WAS_RUNNING exit /b 0
if not exist "%KIRA_ROOT%start_kira.vbs" (
  echo [WARNING] Update succeeded, but start_kira.vbs was not found; start Kira manually.
  exit /b 0
)
echo [RESTART] Starting Kira with the newly built application...
start "" "%SystemRoot%\System32\wscript.exe" "%KIRA_ROOT%start_kira.vbs"
if errorlevel 1 echo [WARNING] Automatic restart could not be launched; start Kira manually.
exit /b 0

:build_failed
rem BUG-063: never update built_revision.txt on failure; the old binary is stale and must be reported as pending.
echo [ERROR] Build failed. The source update remains applied.
echo [WARNING] source updated / build pending. The existing compiled application was NOT rebuilt for revision %FINAL_REV%.
echo [ACTION] Review the build output and run update_kira.bat again to retry the build. rollback.bat can create a safe revert commit if needed.
exit /b 1
 -or $_.Name -match '\.(log|jsonl)\.\d+if not exist "rust\target\release\kira-desktop.exe" (
  echo [ERROR] Build finished without producing rust\target\release\kira-desktop.exe.
  goto :build_failed
)
if not exist "rust\target\release\kira_voice_asr_host.exe" (
  echo [ERROR] Build finished without producing rust\target\release\kira_voice_asr_host.exe.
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
echo [SUCCESS] Kira is updated at revision %FINAL_REV%. Existing build artifacts were reused where inputs were unchanged.
if not defined KIRA_WAS_RUNNING exit /b 0
if not exist "%KIRA_ROOT%start_kira.vbs" (
  echo [WARNING] Update succeeded, but start_kira.vbs was not found; start Kira manually.
  exit /b 0
)
echo [RESTART] Starting Kira with the newly built application...
start "" "%SystemRoot%\System32\wscript.exe" "%KIRA_ROOT%start_kira.vbs"
if errorlevel 1 echo [WARNING] Automatic restart could not be launched; start Kira manually.
exit /b 0

:build_failed
rem BUG-063: never update built_revision.txt on failure; the old binary is stale and must be reported as pending.
echo [ERROR] Build failed. The source update remains applied.
echo [WARNING] source updated / build pending. The existing compiled application was NOT rebuilt for revision %FINAL_REV%.
echo [ACTION] Review the build output and run update_kira.bat again to retry the build. rollback.bat can create a safe revert commit if needed.
exit /b 1
) }; foreach($f in $files) { try { $len=$f.Length; Remove-Item -LiteralPath $f.FullName -Force -ErrorAction Stop; $freed+=$len; $removed++ } catch { Write-Host ('[CLEANUP-WARN] Could not remove ' + $f.FullName) } } } }; if ($env:LOCALAPPDATA) { $crash=Join-Path $env:LOCALAPPDATA 'CrashDumps'; if (Test-Path -LiteralPath $crash -PathType Container) { $files=Get-ChildItem -LiteralPath $crash -File -Filter 'kira*.dmp' -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -lt $cutoff }; foreach($f in $files) { try { $len=$f.Length; Remove-Item -LiteralPath $f.FullName -Force -ErrorAction Stop; $freed+=$len; $removed++ } catch { Write-Host ('[CLEANUP-WARN] Could not remove ' + $f.FullName) } } } }; if ($env:TEMP -and (Test-Path -LiteralPath $env:TEMP -PathType Container)) { $files=Get-ChildItem -LiteralPath $env:TEMP -File -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^kira-[^\\]+\.(log|jsonl|dmp|mdmp|trace)if not exist "rust\target\release\kira-desktop.exe" (
  echo [ERROR] Build finished without producing rust\target\release\kira-desktop.exe.
  goto :build_failed
)
if not exist "rust\target\release\kira_voice_asr_host.exe" (
  echo [ERROR] Build finished without producing rust\target\release\kira_voice_asr_host.exe.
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
echo [SUCCESS] Kira is updated at revision %FINAL_REV%. Existing build artifacts were reused where inputs were unchanged.
if not defined KIRA_WAS_RUNNING exit /b 0
if not exist "%KIRA_ROOT%start_kira.vbs" (
  echo [WARNING] Update succeeded, but start_kira.vbs was not found; start Kira manually.
  exit /b 0
)
echo [RESTART] Starting Kira with the newly built application...
start "" "%SystemRoot%\System32\wscript.exe" "%KIRA_ROOT%start_kira.vbs"
if errorlevel 1 echo [WARNING] Automatic restart could not be launched; start Kira manually.
exit /b 0

:build_failed
rem BUG-063: never update built_revision.txt on failure; the old binary is stale and must be reported as pending.
echo [ERROR] Build failed. The source update remains applied.
echo [WARNING] source updated / build pending. The existing compiled application was NOT rebuilt for revision %FINAL_REV%.
echo [ACTION] Review the build output and run update_kira.bat again to retry the build. rollback.bat can create a safe revert commit if needed.
exit /b 1
 -and $_.LastWriteTime -lt $cutoff }; foreach($f in $files) { try { $len=$f.Length; Remove-Item -LiteralPath $f.FullName -Force -ErrorAction Stop; $freed+=$len; $removed++ } catch { Write-Host ('[CLEANUP-WARN] Could not remove ' + $f.FullName) } } }; Write-Host ('[CLEANUP] Removed ' + $removed + ' stale files; reclaimed ' + [math]::Round($freed/1MB,2) + ' MB. Active telemetry.jsonl and crash-evidence.jsonl were preserved.')"
if errorlevel 1 exit /b 1
exit /b 0

:build_failed
if not exist "rust\target\release\kira-desktop.exe" (
  echo [ERROR] Build finished without producing rust\target\release\kira-desktop.exe.
  goto :build_failed
)
if not exist "rust\target\release\kira_voice_asr_host.exe" (
  echo [ERROR] Build finished without producing rust\target\release\kira_voice_asr_host.exe.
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
echo [SUCCESS] Kira is updated at revision %FINAL_REV%. Existing build artifacts were reused where inputs were unchanged.
if not defined KIRA_WAS_RUNNING exit /b 0
if not exist "%KIRA_ROOT%start_kira.vbs" (
  echo [WARNING] Update succeeded, but start_kira.vbs was not found; start Kira manually.
  exit /b 0
)
echo [RESTART] Starting Kira with the newly built application...
start "" "%SystemRoot%\System32\wscript.exe" "%KIRA_ROOT%start_kira.vbs"
if errorlevel 1 echo [WARNING] Automatic restart could not be launched; start Kira manually.
exit /b 0

:build_failed
rem BUG-063: never update built_revision.txt on failure; the old binary is stale and must be reported as pending.
echo [ERROR] Build failed. The source update remains applied.
echo [WARNING] source updated / build pending. The existing compiled application was NOT rebuilt for revision %FINAL_REV%.
echo [ACTION] Review the build output and run update_kira.bat again to retry the build. rollback.bat can create a safe revert commit if needed.
exit /b 1
