@echo off
rem Execute from a stable temporary copy so Git can replace this updater safely.
if /I "%KIRA_UPDATER_BOOTSTRAPPED%"=="1" goto :updater_run
set "KIRA_UPDATER_BOOTSTRAPPED=1"
set "KIRA_UPDATER_ORIGINAL_DIR=%~dp0"
set "KIRA_UPDATER_TEMP=%TEMP%\KiraUpdater_%RANDOM%_%RANDOM%.bat"
copy /y "%~f0" "%KIRA_UPDATER_TEMP%" >nul
if errorlevel 1 (
  echo [ERROR] Could not create a stable temporary copy of the updater.
  pause
  exit /b 1
)
call "%KIRA_UPDATER_TEMP%" %*
set "KIRA_UPDATER_EXIT=%ERRORLEVEL%"
del /q "%KIRA_UPDATER_TEMP%" >nul 2>&1
exit /b %KIRA_UPDATER_EXIT%

:updater_run
setlocal EnableExtensions
cd /d "%KIRA_UPDATER_ORIGINAL_DIR%"
title Project Kira - Incremental Updater

set "REPO_URL=https://github.com/alizesta/Kira.git"
set "BRANCH=new-main"
set "KIRA_NO_PAUSE=1"
set "NEEDS_INSTALL=0"
set "NEEDS_RUST=0"
rem Prevent interactive Git pagers from blocking unattended updater commands.
set "GIT_PAGER=cat"
set "GIT_TERMINAL_PROMPT=0"
rem Silence the harmless "new pip release available" notice.
set "PIP_DISABLE_PIP_VERSION_CHECK=1"
set "KIRA_INSTALL_PATH_FILE=%LOCALAPPDATA%\ProjectKira\install_path.txt"
if exist "%KIRA_INSTALL_PATH_FILE%" set /p "KIRA_DATA_DIR="<"%KIRA_INSTALL_PATH_FILE%"
if not defined KIRA_DATA_DIR if exist "A:\Project KIRA\Kira Attachments" set "KIRA_DATA_DIR=A:\Project KIRA\Kira Attachments"
if not defined KIRA_DATA_DIR set "KIRA_DATA_DIR=%LOCALAPPDATA%\Kira"

rem A failed startup rollback blocks reapplying the same untrusted remote revision.
set "KIRA_STARTUP_BLOCK_FILE=%KIRA_DATA_DIR%\startup_guard\BLOCKED.json"
if exist "%KIRA_STARTUP_BLOCK_FILE%" (
  echo.
  echo [BLOCKED] A previous Kira revision failed its startup health gate and was rolled back or could not be recovered.
  echo Review the failure record:
  type "%KIRA_STARTUP_BLOCK_FILE%"
  echo.
  echo Fix or revert the failed GitHub commit first, then remove BLOCKED.json manually.
  pause
  exit /b 1
)

rem Disk-space guard runs before fetch, backup, stash, or checkout.
set "KIRA_REPO_DIR=%CD%"
powershell -NoProfile -Command "$root=[IO.Path]::GetPathRoot($env:KIRA_REPO_DIR); $drive=$root.Substring(0,1); $free=(Get-PSDrive -Name $drive -ErrorAction Stop).Free; if($free -lt 1GB){Write-Host ('[DISK] Only {0:N0} MB free on {1}; at least 1024 MB is required.' -f ($free/1MB),$root); exit 2}; Write-Host ('[DISK] {0:N0} MB free on {1}.' -f ($free/1MB),$root)"
if errorlevel 1 goto :low_disk

where git >nul 2>&1
if errorlevel 1 (
  echo [ERROR] Git is not installed or not in PATH.
  echo Install Git for Windows from https://git-scm.com/download/win
  pause
  exit /b 1
)

echo ============================================
echo   Project Kira - Incremental Update
echo ============================================
echo.

if not exist ".git" (
  echo [1/4] Connecting this folder to GitHub...
  git init
  if errorlevel 1 goto :git_fail
  git remote add origin "%REPO_URL%"
  if errorlevel 1 goto :git_fail
) else (
  git remote get-url origin >nul 2>&1
  if errorlevel 1 git remote add origin "%REPO_URL%"
)

echo [1/4] Fetching new commits from origin/%BRANCH%...
git fetch --no-tags origin "+refs/heads/%BRANCH%:refs/remotes/origin/%BRANCH%"
if errorlevel 1 goto :git_fail

echo.
echo [BACKUP] Creating a verified pre-update snapshot...
set "KIRA_BACKUP_HELPER=%TEMP%\KiraBackup_%RANDOM%_%RANDOM%.ps1"
git show "origin/%BRANCH%:scripts/backup_update.ps1" > "%KIRA_BACKUP_HELPER%"
if errorlevel 1 goto :backup_fail
powershell -NoProfile -ExecutionPolicy Bypass -File "%KIRA_BACKUP_HELPER%" -RepoRoot "%CD%" -BackupRoot "%CD%\backup_prev"
set "KIRA_BACKUP_RESULT=%ERRORLEVEL%"
del /q "%KIRA_BACKUP_HELPER%" >nul 2>&1
if not "%KIRA_BACKUP_RESULT%"=="0" goto :backup_fail
set "KIRA_BACKUP_READY=1"

git show-ref --verify --quiet "refs/heads/%BRANCH%"
if errorlevel 1 (
  set "NEEDS_INSTALL=1"
  set "NEEDS_RUST=1"
  echo [FILES] First checkout: downloading the complete project once.
) else (
  echo [FILES] Files changed since your installed revision:
  git --no-pager diff --name-status "%BRANCH%" "origin/%BRANCH%"
  rem Only setup/dependency changes trigger install.bat.
  for /f "delims=" %%F in ('git --no-pager diff --name-only "%BRANCH%" "origin/%BRANCH%"') do (
    echo %%F| findstr /I /R /C:"^requirements.*\.txt$" >nul && set "NEEDS_INSTALL=1"
    echo %%F| findstr /I /R /C:"^constraints.*\.txt$" >nul && set "NEEDS_INSTALL=1"
    if /I "%%F"=="install.bat" set "NEEDS_INSTALL=1"
    if /I "%%F"=="install_deps.py" set "NEEDS_INSTALL=1"
    if /I "%%F"=="scripts/generate_dependency_locks.py" set "NEEDS_INSTALL=1"
    echo %%F| findstr /I /R /C:"^dependency-locks/.*\.txt$" >nul && set "NEEDS_INSTALL=1"
    if /I "%%F"=="scripts/setup_local_voice.py" set "NEEDS_INSTALL=1"
    if /I "%%F"=="pyproject.toml" set "NEEDS_INSTALL=1"
    echo %%F| findstr /I /B /C:"rust/" >nul && set "NEEDS_RUST=1"
    echo %%F| findstr /I /B /C:"scripts/build_rust_extension.bat" >nul && set "NEEDS_RUST=1"
    if /I "%%F"=="kira/services/memory_service.py" set "NEEDS_RUST=1"
    if /I "%%F"=="kira/memory_migration.py" set "NEEDS_RUST=1"
    if /I "%%F"=="kira/evidence_memory_embeddings.py" set "NEEDS_RUST=1"
    if /I "%%F"=="kira/chat/sqlite_repository.py" set "NEEDS_RUST=1"
    if /I "%%F"=="kira/chat/persistence.py" set "NEEDS_RUST=1"
    if /I "%%F"=="kira/memory.py" set "NEEDS_RUST=1"
  )
)

echo.
echo [2/4] Preserving local tracked and untracked edits...
rem Always invoke stash: the previous findstr/errorlevel gate skipped modified updater files on some Windows shells.
set "KIRA_PRE_UPDATE_STASH="
for /f "delims=" %%S in ('git rev-parse -q --verify refs/stash 2^>nul') do set "KIRA_PRE_UPDATE_STASH=%%S"
git stash push --include-untracked -m "kira-auto-update-backup"
if errorlevel 1 goto :stash_fail
rem Older commits stored this .bat as CRLF even though .gitattributes requires LF in the index.
rem Temporarily disable text conversion for this one path until the branch reaches its normalized blob.
set "KIRA_GIT_INFO_ATTRIBUTES="
for /f "delims=" %%G in ('git rev-parse --git-path info/attributes 2^>nul') do set "KIRA_GIT_INFO_ATTRIBUTES=%%G"
if not defined KIRA_GIT_INFO_ATTRIBUTES goto :stash_fail
set "KIRA_GIT_INFO_ATTRIBUTES_BACKUP=%TEMP%\KiraGitAttributes_%RANDOM%_%RANDOM%.bak"
set "KIRA_GIT_INFO_ATTRIBUTES_CREATED=0"
if exist "%KIRA_GIT_INFO_ATTRIBUTES%" (
  copy /b /y "%KIRA_GIT_INFO_ATTRIBUTES%" "%KIRA_GIT_INFO_ATTRIBUTES_BACKUP%" >nul
  if errorlevel 1 goto :stash_fail
) else (
  set "KIRA_GIT_INFO_ATTRIBUTES_CREATED=1"
)
set "KIRA_GIT_INFO_ATTRIBUTES_ACTIVE=1"
>>"%KIRA_GIT_INFO_ATTRIBUTES%" echo.
if errorlevel 1 goto :stash_fail
>>"%KIRA_GIT_INFO_ATTRIBUTES%" echo update_kira.bat -text
if errorlevel 1 goto :stash_fail
rem This updater is running from a temporary copy, so restore its tracked checkout after stashing.
rem The user's original updater remains preserved in the stash; this also normalizes Windows line endings.
git restore --source=HEAD --staged --worktree -- update_kira.bat
if errorlevel 1 goto :stash_fail
git diff --quiet HEAD -- update_kira.bat
if errorlevel 1 goto :stash_fail
git diff --cached --quiet HEAD -- update_kira.bat
if errorlevel 1 goto :stash_fail
powershell -NoProfile -Command "$s=@(git -C $env:KIRA_REPO_DIR status --porcelain --untracked-files=normal); if($s.Count -gt 0){Write-Host '[STASH] Working tree is still dirty after stash.'; exit 1}; $backupRoot=Join-Path $env:KIRA_REPO_DIR 'backup_prev'; $stamp=(Get-Content -LiteralPath (Join-Path $backupRoot 'LATEST.txt') -Raw).Trim(); $snapshot=Join-Path $backupRoot $stamp; $stash=(git -C $env:KIRA_REPO_DIR rev-parse -q --verify refs/stash 2>$null); if($LASTEXITCODE -eq 0 -and $stash.Trim() -ne $env:KIRA_PRE_UPDATE_STASH){[IO.File]::WriteAllText((Join-Path $snapshot 'PRE_UPDATE_STASH.txt'),$stash.Trim())}"
if errorlevel 1 goto :stash_fail
echo [3/4] Downloading only changed project files...
git show-ref --verify --quiet "refs/heads/%BRANCH%"
if not errorlevel 1 (
  for /f "tokens=1,2" %%A in ('git rev-list --left-right --count "%BRANCH%...origin/%BRANCH%"') do if not "%%A"=="0" goto :local_ahead
  git checkout "%BRANCH%"
  if errorlevel 1 goto :git_fail
  rem Checkout may refresh Windows line endings; normalize the running updater again immediately before fast-forward.
  git restore --source=HEAD --staged --worktree -- update_kira.bat
  if errorlevel 1 goto :git_fail
  git diff --quiet HEAD -- update_kira.bat
  if errorlevel 1 goto :git_fail
  git diff --cached --quiet HEAD -- update_kira.bat
  if errorlevel 1 goto :git_fail
  git merge --ff-only "origin/%BRANCH%"
  if errorlevel 1 goto :git_fail
) else (
  git checkout -b "%BRANCH%" "origin/%BRANCH%"
  if errorlevel 1 goto :git_fail
)

rem Restore the user's original per-repository attributes after the old commit has been replaced.
call :restore_git_info_attributes
if errorlevel 1 goto :git_fail
rem The new updater blob is LF-normalized, so the normal Windows checkout rule is safe again.
git restore --source=HEAD --worktree -- update_kira.bat
if errorlevel 1 goto :git_fail
git diff --quiet HEAD -- update_kira.bat
if errorlevel 1 goto :git_fail
git diff --cached --quiet HEAD -- update_kira.bat
if errorlevel 1 goto :git_fail

rem Record the exact updated revision so rollback cannot discard later user commits.
powershell -NoProfile -Command "$backupRoot=Join-Path $env:KIRA_REPO_DIR 'backup_prev'; $stamp=(Get-Content -LiteralPath (Join-Path $backupRoot 'LATEST.txt') -Raw).Trim(); $snapshot=Join-Path $backupRoot $stamp; $head=(& git -C $env:KIRA_REPO_DIR rev-parse HEAD); if($LASTEXITCODE -ne 0){exit 1}; $branch=(& git -C $env:KIRA_REPO_DIR branch --show-current); if($LASTEXITCODE -ne 0){exit 1}; [IO.File]::WriteAllText((Join-Path $snapshot 'UPDATED_COMMIT.txt'),$head.Trim()); [IO.File]::WriteAllText((Join-Path $snapshot 'UPDATED_BRANCH.txt'),$branch.Trim())"
if errorlevel 1 goto :sync_fail

echo.
echo [VERIFY] Checking that every fetched project change was applied...
git diff --quiet HEAD "origin/%BRANCH%"
if errorlevel 1 goto :sync_fail
echo [FILES] All changed project files are now applied and verified.

rem Remove files that are not part of the repository (leftovers from old versions).
rem Git-ignored paths (.venv, data, logs, backup_prev, dependency-locks, ...) are never touched
rem because git clean runs without -x; the extra -e rules protect build output and staging.
echo.
echo [CLEAN] Removing extra files that are not part of Kira...
git clean -fd -e target -e .venv -e .uvboot -e backup_prev -e dependency-locks -e kira_fixes -e data -e logs
if errorlevel 1 echo [WARNING] Extra-file cleanup reported an error; the update itself remains complete.

echo.
echo [LATEST] Installed revision:
git log -1 --format="  %%h  %%cs  %%s"

if "%NEEDS_INSTALL%"=="1" (
  echo.
  echo [4/4] Setup files changed. Running dependency/model setup...
  if "%NEEDS_RUST%"=="1" set "KIRA_SKIP_RUST=1"
  call install.bat
  if errorlevel 1 goto :install_fail
) else (
  echo.
  echo [4/4] No dependency, setup, or model files changed.
  echo [SKIP] Skipping install.bat, package scans, model checks, downloads, compileall, and full test suite.
)

if "%NEEDS_RUST%"=="1" (
  echo.
  echo [RUST] Rust engine sources changed. Rebuilding and installing the Rust extension...
  call scripts\build_rust_extension.bat
  if errorlevel 1 goto :rust_fail
  echo [RUST] Emotion and memory extensions installed and import-checked.
)

echo.
echo [OK] Incremental update completed successfully.
echo [DONE] Project files are synchronized with origin/%BRANCH%.
echo Only changed files were applied; unchanged dependencies and models were left untouched.
echo.
echo [CLEANUP] Removing disposable Python caches and bytecode automatically...
echo This never targets .venv, models, databases, settings, attachments, or unknown files.
if not exist "scripts\safe_cleanup.ps1" (
  echo [CLEANUP] Cleanup script is not present in this revision; skipping.
  goto :cleanup_skipped
)
powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\safe_cleanup.ps1" -Apply
if errorlevel 1 echo [WARNING] Cleanup reported an error; the update itself remains complete.
:cleanup_skipped
echo.
pause
exit /b 0

:restore_git_info_attributes
if not "%KIRA_GIT_INFO_ATTRIBUTES_ACTIVE%"=="1" exit /b 0
rem Restore the exact pre-update bytes; PowerShell handles relative Git paths and verifies the result.
powershell -NoProfile -Command "$p=$env:KIRA_GIT_INFO_ATTRIBUTES; if(-not [IO.Path]::IsPathRooted($p)){$p=Join-Path $env:KIRA_REPO_DIR $p}; $b=$env:KIRA_GIT_INFO_ATTRIBUTES_BACKUP; if($env:KIRA_GIT_INFO_ATTRIBUTES_CREATED -eq '1'){if(Test-Path -LiteralPath $p){Remove-Item -LiteralPath $p -Force}; if(Test-Path -LiteralPath $p){Write-Host '[ATTRIBUTES] Could not remove the temporary attributes file.'; exit 1}} else {if(-not (Test-Path -LiteralPath $b -PathType Leaf)){Write-Host '[ATTRIBUTES] Original attributes backup is missing.'; exit 1}; $expected=(Get-FileHash -LiteralPath $b -Algorithm SHA256).Hash; Copy-Item -LiteralPath $b -Destination $p -Force; if(-not (Test-Path -LiteralPath $p -PathType Leaf) -or (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash -ne $expected){Write-Host '[ATTRIBUTES] Original attributes restore verification failed.'; exit 1}}; if($b -and (Test-Path -LiteralPath $b)){Remove-Item -LiteralPath $b -Force}; exit 0"
if errorlevel 1 exit /b 1
set "KIRA_GIT_INFO_ATTRIBUTES="
set "KIRA_GIT_INFO_ATTRIBUTES_BACKUP="
set "KIRA_GIT_INFO_ATTRIBUTES_CREATED="
set "KIRA_GIT_INFO_ATTRIBUTES_ACTIVE="
echo [ATTRIBUTES] Original Git attributes restored and verified.
exit /b 0
:sync_fail
call :restore_git_info_attributes
echo.
echo [ERROR] Git checkout completed, but local files do not match origin/%BRANCH%.
echo The updater did not report success. Check the Git status and retry.
if "%KIRA_BACKUP_READY%"=="1" echo [RECOVERY] Run rollback.bat to restore the pre-update revision.
pause
exit /b 1

:stash_fail
call :restore_git_info_attributes
echo.
echo [ERROR] Local changes could not be safely stashed. No update was applied.
echo Your working files and the pre-update backup have been left in place.
if "%KIRA_BACKUP_READY%"=="1" echo [RECOVERY] Review backup_prev before retrying.
pause
exit /b 1

:local_ahead
call :restore_git_info_attributes
echo.
echo [ERROR] Local branch %BRANCH% contains commits not present on GitHub.
echo No local commits were overwritten. Back up or push those commits, then retry.
pause
exit /b 1

:rust_fail
call :restore_git_info_attributes
echo.
echo [ERROR] Native Rust extensions could not be built or installed.
echo The updater will not report success or silently fall back to Python memory.
echo Install Rust 1.85+ and Visual Studio C++ Build Tools with a Windows SDK, then retry.
if "%KIRA_BACKUP_READY%"=="1" echo [RECOVERY] Run rollback.bat to restore the pre-update revision.
pause
exit /b 1

:install_fail
call :restore_git_info_attributes
echo.
echo [ERROR] Kira files were updated, but dependency/model setup failed.
if "%KIRA_BACKUP_READY%"=="1" echo [RECOVERY] Run rollback.bat to restore the pre-update revision.
pause
exit /b 1

:git_fail
call :restore_git_info_attributes
echo.
echo [ERROR] Update failed. Check internet connection and GitHub access.
if "%KIRA_BACKUP_READY%"=="1" echo [RECOVERY] If files were changed, run rollback.bat to restore the pre-update revision.
pause
exit /b 1

:low_disk
call :restore_git_info_attributes
echo.
echo [ABORTED] Update stopped before modifying project files because disk space is low.
echo Free at least 1 GB on the drive containing Kira, then retry.
pause
exit /b 1

:backup_fail
call :restore_git_info_attributes
echo.
echo [ABORTED] A verified pre-update backup could not be created.
echo No project checkout or update was applied. Check disk space and permissions.
pause
exit /b 1
