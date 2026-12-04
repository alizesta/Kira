param(
  [Parameter(Mandatory=$true)][string]$RepoRoot,
  [Parameter(Mandatory=$true)][string]$DataRoot,
  [Parameter(Mandatory=$true)][string]$Pythonw,
  [Parameter(Mandatory=$true)][string]$LogPath,
  [ValidateRange(15,300)][int]$TimeoutSeconds = 90,
  [ValidateRange(15,600)][int]$CrashWindowSeconds = 120
)
$ErrorActionPreference = 'Stop'

function Write-GuardLog([string]$Message) {
  $line = '[{0}] {1}' -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $Message
  try { Add-Content -LiteralPath $script:LogPath -Value $line -Encoding UTF8 } catch {}
}

function Show-GuardMessage([string]$Message) {
  try {
    Add-Type -AssemblyName System.Windows.Forms -ErrorAction Stop
    [System.Windows.Forms.MessageBox]::Show(
      $Message, 'Project Kira',
      [System.Windows.Forms.MessageBoxButtons]::OK,
      [System.Windows.Forms.MessageBoxIcon]::Warning
    ) | Out-Null
  } catch { Write-GuardLog $Message }
}

function Write-JsonState([string]$Path, [object]$Value) {
  $temporary = $Path + '.tmp'
  $json = $Value | ConvertTo-Json -Depth 6
  [IO.File]::WriteAllText($temporary, $json, (New-Object System.Text.UTF8Encoding($false)))
  Move-Item -LiteralPath $temporary -Destination $Path -Force
}

function Stop-ProcessTree([int]$ProcessId) {
  if ($ProcessId -gt 0) {
    & taskkill.exe /PID $ProcessId /T /F 2>$null | Out-Null
  }
}

function Invoke-StartupRecovery([string]$Reason, [string]$FailedRevision, [string]$CurrentBranch) {
  $backupRoot = Join-Path $script:RepoRoot 'backup_prev'
  $latestFile = Join-Path $backupRoot 'LATEST.txt'
  $restoredRevision = ''
  $rollbackSucceeded = $false
  $rollbackReason = 'No matching verified pre-update snapshot exists.'
  $kseRollbackSucceeded = $false
  $kseRestoredBundle = ''
  $kseRollbackReason = 'No active immutable candidate was selected.'

  if ($script:ActiveBundleId -and $script:SupervisorExe -and (Test-Path -LiteralPath $script:SupervisorExe -PathType Leaf)) {
    try {
      $rollbackText = (& $script:SupervisorExe client-rollback 2>&1 | Out-String).Trim()
      $rollbackExit = $LASTEXITCODE
      if ($rollbackExit -eq 0) {
        $rollbackResponse = $rollbackText | ConvertFrom-Json -ErrorAction Stop
        if ($rollbackResponse.result.status -eq 'ROLLED_BACK') {
          $kseRollbackSucceeded = $true
          $kseRestoredBundle = [string]$rollbackResponse.result.active_version.bundle_id
          $kseRollbackReason = 'KSE restored the journaled known-good immutable version.'
        } else {
          $kseRollbackReason = 'The supervisor did not confirm a known-good version switch.'
        }
      } else {
        $kseRollbackReason = 'The supervisor rollback request failed.'
      }
    } catch {
      $kseRollbackReason = 'KSE rollback verification failed: ' + $_.Exception.GetType().Name
    }
  }

  try {
    if (Test-Path -LiteralPath $latestFile) {
      $stamp = (Get-Content -LiteralPath $latestFile -Raw).Trim()
      if ($stamp -match '^\d{8}_\d{6}_\d{3}$') {
        $snapshot = Join-Path $backupRoot $stamp
        $updatedFile = Join-Path $snapshot 'UPDATED_COMMIT.txt'
        $updatedBranchFile = Join-Path $snapshot 'UPDATED_BRANCH.txt'
        $previousFile = Join-Path $snapshot 'PREVIOUS_COMMIT.txt'
        $fullSnapshotFile = Join-Path $snapshot 'FULL_SOURCE_SNAPSHOT.txt'
        $updated = if (Test-Path -LiteralPath $updatedFile) { (Get-Content -LiteralPath $updatedFile -Raw).Trim().ToLowerInvariant() } else { '' }
        $updatedBranch = if (Test-Path -LiteralPath $updatedBranchFile) { (Get-Content -LiteralPath $updatedBranchFile -Raw).Trim() } else { '' }
        $previous = if (Test-Path -LiteralPath $previousFile) { (Get-Content -LiteralPath $previousFile -Raw).Trim().ToLowerInvariant() } else { '' }
        $fullSnapshot = if (Test-Path -LiteralPath $fullSnapshotFile) { (Get-Content -LiteralPath $fullSnapshotFile -Raw).Trim() } else { '0' }

        if ($updated -eq $FailedRevision -and $updatedBranch -eq $CurrentBranch -and $previous -match '^[0-9a-f]{40}$') {
          $lastGoodFile = Join-Path $script:GuardDir 'LAST_GOOD.txt'
          $lastGood = if (Test-Path -LiteralPath $lastGoodFile) { (Get-Content -LiteralPath $lastGoodFile -Raw).Trim().ToLowerInvariant() } else { '' }
          if (-not $lastGood -or $lastGood -eq $previous) {
            $rollbackHelper = Join-Path $script:RepoRoot 'scripts\rollback_update.ps1'
            if (Test-Path -LiteralPath $rollbackHelper) {
              & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $rollbackHelper -RepoRoot $script:RepoRoot -BackupRoot $backupRoot
              if ($LASTEXITCODE -eq 0) {
                $candidate = (& git -C $script:RepoRoot rev-parse --verify HEAD 2>$null | Select-Object -First 1)
                if ($LASTEXITCODE -eq 0 -and $candidate.Trim().ToLowerInvariant() -eq $previous) {
                  $restoredRevision = $previous
                  $rollbackSucceeded = $true
                  $rollbackReason = 'Previous committed revision restored.'
                } else {
                  $rollbackReason = 'Rollback returned success but the previous HEAD could not be verified.'
                }
              } else {
                $rollbackReason = 'The rollback helper reported failure.'
              }
            } else {
              $rollbackReason = 'The protected rollback helper is missing.'
            }
          } else {
            $rollbackReason = 'The backup revision differs from the last known-good revision.'
          }
        } elseif ($fullSnapshot -eq '1' -and -not $previous) {
          $rollbackReason = 'This is a first checkout without a committed known-good revision; automatic Git rollback is unavailable.'
        } else {
          $rollbackReason = 'The latest backup does not match the failed revision and branch.'
        }
      }
    }
  } catch {
    $rollbackReason = 'Recovery verification failed: ' + $_.Exception.GetType().Name
  }

  $block = [ordered]@{
    failed_revision = $FailedRevision
    restored_revision = $restoredRevision
    branch = $CurrentBranch
    rollback_succeeded = $rollbackSucceeded
    active_bundle_id = $script:ActiveBundleId
    kse_rollback_succeeded = $kseRollbackSucceeded
    kse_restored_bundle = $kseRestoredBundle
    kse_recovery = $kseRollbackReason
    reason = $Reason
    recovery = $rollbackReason
    recorded_at = (Get-Date).ToUniversalTime().ToString('o')
  }
  try { Write-JsonState (Join-Path $script:GuardDir 'BLOCKED.json') $block } catch {}
  if ($rollbackSucceeded) {
    [IO.File]::WriteAllText((Join-Path $script:GuardDir 'LAST_GOOD.txt'), $restoredRevision)
  }
  Remove-Item -LiteralPath $script:PendingFile -Force -ErrorAction SilentlyContinue
  Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
  Write-GuardLog "STARTUP FAILURE: $Reason"
  Write-GuardLog "Recovery: $rollbackReason"
  if ($kseRollbackSucceeded) {
    $message = "Kira could not start safely. KSE restored known-good immutable bundle $kseRestoredBundle." + [Environment]::NewLine + "Updates remain blocked until the owner reviews the failure and removes: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } elseif ($rollbackSucceeded) {
    $message = "Kira could not start safely. Previous known-good Git revision $restoredRevision was restored automatically." + [Environment]::NewLine + "Updates are blocked until the owner fixes/reverts GitHub and removes: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } else {
    $message = "Kira could not start safely and automatic rollback was not possible. No further update will be attempted." + [Environment]::NewLine + "KSE recovery: $kseRollbackReason" + [Environment]::NewLine + "Git recovery: $rollbackReason" + [Environment]::NewLine + "Owner action is required. Block marker: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  }
  Show-GuardMessage $message
}

try {
  $script:RepoRoot = [IO.Path]::GetFullPath($RepoRoot)
  $script:DataRoot = [IO.Path]::GetFullPath($DataRoot)
  $script:GuardDir = Join-Path $script:DataRoot 'startup_guard'
  $script:LogPath = [IO.Path]::GetFullPath($LogPath)
  $script:ActiveBundleId = ''
  $script:SupervisorExe = ''
  $script:PendingFile = Join-Path $script:GuardDir 'PENDING.json'
  $script:HealthFile = Join-Path $script:GuardDir 'HEALTHY.json'
  New-Item -ItemType Directory -Path $script:GuardDir -Force | Out-Null
  $logDirectory = Split-Path -Parent $script:LogPath
  if (-not (Test-Path -LiteralPath $logDirectory)) { New-Item -ItemType Directory -Path $logDirectory -Force | Out-Null }

  $head = (& git -C $script:RepoRoot rev-parse --verify HEAD 2>$null | Select-Object -First 1)
  if ($LASTEXITCODE -ne 0 -or -not $head -or $head.Trim() -notmatch '^[0-9a-fA-F]{40}$') {
    throw 'A valid committed Git HEAD is required for guarded startup.'
  }
  $head = $head.Trim().ToLowerInvariant()
  $branch = (& git -C $script:RepoRoot branch --show-current 2>$null | Select-Object -First 1)
  if ($LASTEXITCODE -ne 0 -or $branch.Trim() -ne 'new-main') {
    throw 'Guarded startup is restricted to the new-main worktree.'
  }

  $blockFile = Join-Path $script:GuardDir 'BLOCKED.json'
  if (Test-Path -LiteralPath $blockFile) {
    $block = Get-Content -LiteralPath $blockFile -Raw | ConvertFrom-Json
    $recoveryOkay = $false
    if ($block.active_bundle_id) {
      $recoveryOkay = [bool]$block.kse_rollback_succeeded
    } else {
      $recoveryOkay = [bool]$block.rollback_succeeded
    }
    if (-not $recoveryOkay -or ($block.restored_revision -and $head -ne $block.restored_revision)) {
      Write-GuardLog "START BLOCKED: failed revision $($block.failed_revision) requires owner recovery."
      Show-GuardMessage ("Kira startup is blocked because the failed revision has not been safely restored or cleared." + [Environment]::NewLine + "Fix/revert GitHub, then remove: " + $blockFile)
      exit 1
    }
    Write-GuardLog "Starting restored known-good state; GitHub updates remain blocked by BLOCKED.json."
  }

  $launchRoot = $script:RepoRoot
  $launchRevision = $head
  $activeBundleId = ''

  # If the independent KSE supervisor is installed, require its authenticated
  # health endpoint before starting Kira. An active version is selected only
  # from supervisor-signed health metadata and the deterministic Versions path.
  $supervisorServiceName = 'KiraRecoverySupervisor'
  $supervisorExe = Join-Path $env:ProgramFiles 'Kira\KSE\Supervisor\kse-supervisor.exe'
  $script:SupervisorExe = $supervisorExe
  $serviceQuery = & sc.exe query $supervisorServiceName 2>&1
  $serviceQueryExit = $LASTEXITCODE
  if ($serviceQueryExit -eq 0) {
    if (-not (Test-Path -LiteralPath $supervisorExe -PathType Leaf)) {
      throw 'The KSE recovery service is registered but its protected supervisor binary is missing.'
    }
    $supervisorHealthText = (& $supervisorExe client-health 2>&1 | Out-String).Trim()
    $supervisorHealthExit = $LASTEXITCODE
    if ($supervisorHealthExit -ne 0) {
      throw "The independent KSE recovery supervisor did not pass authenticated health (exit $supervisorHealthExit)."
    }
    try { $supervisorHealth = $supervisorHealthText | ConvertFrom-Json -ErrorAction Stop }
    catch { throw 'The KSE recovery supervisor returned malformed health JSON.' }
    if (
      $supervisorHealth.result.status -ne 'READY' -or
      $supervisorHealth.result.process_execution -ne 'DISABLED' -or
      $supervisorHealth.result.deployment_activation -ne 'DISABLED' -or
      $supervisorHealth.audit_event.outcome -ne 'ALLOWED'
    ) {
      throw 'The KSE recovery supervisor health response did not match its required fail-closed profile.'
    }
    $activeVersion = $supervisorHealth.result.active_version
    if ($null -ne $activeVersion) {
      $activeBundleId = [string]$activeVersion.bundle_id
      $script:ActiveBundleId = $activeBundleId
      $activeSourceCommit = ([string]$activeVersion.source_commit).ToLowerInvariant()
      if (
        $activeBundleId -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}
    Write-GuardLog 'Independent recovery supervisor is not installed; retaining the KSE-04A startup guard path.'
  } else {
    throw "Could not query the KSE recovery service through SCM (exit $serviceQueryExit)."
  }

  $nonce = [guid]::NewGuid().ToString('N')
  Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
  Write-JsonState $script:PendingFile ([ordered]@{
    revision = $head
    launch_revision = $launchRevision
    active_bundle_id = $activeBundleId
    branch = $branch.Trim()
    nonce = $nonce
    started_at = (Get-Date).ToUniversalTime().ToString('o')
  })

  foreach ($path in @(
    (Join-Path $script:DataRoot 'logs\startup.stdout.log'),
    (Join-Path $script:DataRoot 'logs\startup.stderr.log')
  )) {
    if ((Test-Path -LiteralPath $path) -and (Get-Item -LiteralPath $path).Length -gt 5242880) {
      Move-Item -LiteralPath $path -Destination ($path + '.1') -Force
    }
  }

  $oldHealth = $env:KIRA_STARTUP_HEALTH_FILE
  $oldGuard = $env:KIRA_STARTUP_GUARD_DIR
  $oldNonce = $env:KIRA_STARTUP_NONCE
  $oldRevision = $env:KIRA_STARTUP_REVISION
  try {
    $env:KIRA_STARTUP_HEALTH_FILE = $script:HealthFile
    $env:KIRA_STARTUP_GUARD_DIR = $script:GuardDir
    $env:KIRA_STARTUP_NONCE = $nonce
    $env:KIRA_STARTUP_REVISION = $launchRevision
    $process = Start-Process -FilePath $Pythonw -ArgumentList @('-m', 'kira.main') -WorkingDirectory $launchRoot -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $script:DataRoot 'logs\startup.stdout.log') -RedirectStandardError (Join-Path $script:DataRoot 'logs\startup.stderr.log')
  } finally {
    $env:KIRA_STARTUP_HEALTH_FILE = $oldHealth
    $env:KIRA_STARTUP_GUARD_DIR = $oldGuard
    $env:KIRA_STARTUP_NONCE = $oldNonce
    $env:KIRA_STARTUP_REVISION = $oldRevision
  }

  $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
  $healthy = $false
  $failureReason = ''
  while ((Get-Date) -lt $deadline) {
    $process.Refresh()
    if ($process.HasExited) {
      $failureReason = "Kira exited with code $($process.ExitCode) before its startup health signal."
      break
    }
    if ((Test-Path -LiteralPath $script:HealthFile) -and (Get-Item -LiteralPath $script:HealthFile).Length -lt 4096) {
      try {
        $health = Get-Content -LiteralPath $script:HealthFile -Raw | ConvertFrom-Json
        if (
          $health.status -eq 'healthy' -and $health.nonce -eq $nonce -and
          $health.revision -eq $launchRevision -and [int]$health.pid -eq $process.Id
        ) {
          $healthy = $true
          break
        }
      } catch {}
    }
    Start-Sleep -Milliseconds 250
  }

  if (-not $healthy -and -not $failureReason) {
    $failureReason = "No valid Qt first-event-loop health signal arrived within $TimeoutSeconds seconds."
  }

  if ($healthy) {
    Write-GuardLog "STARTUP HEALTH SIGNAL: launch revision $launchRevision (worktree $head); process $($process.Id)."
    # Do not mark the KSE candidate HEALTHY until it survives the full crash
    # window. A failure before this point must still roll back to the previous
    # journaled known-good version.
    $exitedInWindow = $process.WaitForExit($CrashWindowSeconds * 1000)
    $process.Refresh()
    if ($exitedInWindow -and $process.ExitCode -ne 0) {
      $failureReason = "Kira exited with code $($process.ExitCode) within the $CrashWindowSeconds-second startup crash window."
    } else {
      if ($activeBundleId) {
        $healthReportText = (& $script:SupervisorExe client-report-healthy $activeBundleId $launchRevision 2>&1 | Out-String).Trim()
        $healthReportExit = $LASTEXITCODE
        if ($healthReportExit -ne 0) {
          $failureReason = 'The supervisor rejected the active candidate health report.'
        } else {
          try {
            $healthReport = $healthReportText | ConvertFrom-Json -ErrorAction Stop
            if ($healthReport.result.status -ne 'HEALTHY') {
              $failureReason = 'The supervisor did not confirm the candidate HEALTHY transition.'
            }
          } catch {
            $failureReason = 'The supervisor returned malformed candidate health confirmation.'
          }
        }
      }
      if (-not $failureReason) {
        [IO.File]::WriteAllText((Join-Path $script:GuardDir 'LAST_GOOD.txt'), $head)
        if (-not $exitedInWindow) {
          Write-GuardLog "KSE candidate $activeBundleId passed the $CrashWindowSeconds-second crash window and was marked HEALTHY."
          $process.WaitForExit()
          $process.Refresh()
          if ($process.ExitCode -ne 0) {
            Write-GuardLog "Application exited with code $($process.ExitCode) after the startup crash window; no automatic rollback."
          } else {
            Write-GuardLog "Application closed normally."
          }
        } else {
          Write-GuardLog "Kira closed normally within the startup crash window and candidate health was confirmed."
        }
        Remove-Item -LiteralPath $script:PendingFile -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
        exit 0
      }
    }
  }

  # Never taskkill an exited PID: Windows may already have reused it.
  if (-not $process.HasExited) { Stop-ProcessTree $process.Id }
  Invoke-StartupRecovery $failureReason $head $branch.Trim()
  exit 1
} catch {
  $guardError = $_.Exception.Message
  Write-GuardLog ("GUARD ERROR: " + $_.Exception.GetType().Name)
  if (
    $head -and $branch -and $script:PendingFile -and
    ((Test-Path -LiteralPath $script:PendingFile) -or $script:ActiveBundleId)
  ) {
    try {
      if ($process -and -not $process.HasExited) { Stop-ProcessTree $process.Id }
      Invoke-StartupRecovery ("Guard launch/monitor failure: " + $guardError) $head $branch.Trim()
    } catch {
      Show-GuardMessage ("Startup guard failed and recovery could not complete: " + $_.Exception.Message)
    }
  } else {
    Show-GuardMessage ("Kira's startup guard could not verify a safe launch: " + $guardError + [Environment]::NewLine + "No unverified update will be attempted.")
  }
  exit 1
}
 -or
        $activeSourceCommit -notmatch '^[0-9a-f]{40}
    Write-GuardLog 'Independent recovery supervisor is not installed; retaining the KSE-04A startup guard path.'
  } else {
    throw "Could not query the KSE recovery service through SCM (exit $serviceQueryExit)."
  }

  $nonce = [guid]::NewGuid().ToString('N')
  Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
  Write-JsonState $script:PendingFile ([ordered]@{
    revision = $head
    branch = $branch.Trim()
    nonce = $nonce
    started_at = (Get-Date).ToUniversalTime().ToString('o')
  })

  foreach ($path in @(
    (Join-Path $script:DataRoot 'logs\startup.stdout.log'),
    (Join-Path $script:DataRoot 'logs\startup.stderr.log')
  )) {
    if ((Test-Path -LiteralPath $path) -and (Get-Item -LiteralPath $path).Length -gt 5242880) {
      Move-Item -LiteralPath $path -Destination ($path + '.1') -Force
    }
  }

  $oldHealth = $env:KIRA_STARTUP_HEALTH_FILE
  $oldGuard = $env:KIRA_STARTUP_GUARD_DIR
  $oldNonce = $env:KIRA_STARTUP_NONCE
  $oldRevision = $env:KIRA_STARTUP_REVISION
  try {
    $env:KIRA_STARTUP_HEALTH_FILE = $script:HealthFile
    $env:KIRA_STARTUP_GUARD_DIR = $script:GuardDir
    $env:KIRA_STARTUP_NONCE = $nonce
    $env:KIRA_STARTUP_REVISION = $head
    $process = Start-Process -FilePath $Pythonw -ArgumentList @('-m', 'kira.main') -WorkingDirectory $script:RepoRoot -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $script:DataRoot 'logs\startup.stdout.log') -RedirectStandardError (Join-Path $script:DataRoot 'logs\startup.stderr.log')
  } finally {
    $env:KIRA_STARTUP_HEALTH_FILE = $oldHealth
    $env:KIRA_STARTUP_GUARD_DIR = $oldGuard
    $env:KIRA_STARTUP_NONCE = $oldNonce
    $env:KIRA_STARTUP_REVISION = $oldRevision
  }

  $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
  $healthy = $false
  $failureReason = ''
  while ((Get-Date) -lt $deadline) {
    $process.Refresh()
    if ($process.HasExited) {
      $failureReason = "Kira exited with code $($process.ExitCode) before its startup health signal."
      break
    }
    if ((Test-Path -LiteralPath $script:HealthFile) -and (Get-Item -LiteralPath $script:HealthFile).Length -lt 4096) {
      try {
        $health = Get-Content -LiteralPath $script:HealthFile -Raw | ConvertFrom-Json
        if (
          $health.status -eq 'healthy' -and $health.nonce -eq $nonce -and
          $health.revision -eq $head -and [int]$health.pid -eq $process.Id
        ) {
          $healthy = $true
          break
        }
      } catch {}
    }
    Start-Sleep -Milliseconds 250
  }

  if (-not $healthy -and -not $failureReason) {
    $failureReason = "No valid Qt first-event-loop health signal arrived within $TimeoutSeconds seconds."
  }

  if ($healthy) {
    Remove-Item -LiteralPath $script:PendingFile -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
    Write-GuardLog "STARTUP HEALTHY: revision $head; process $($process.Id)."
    # LAST_GOOD is recorded only after the crash window: recording it earlier
    # makes recovery see the crashing revision as known-good and refuse rollback.
    $exitedInWindow = $process.WaitForExit($CrashWindowSeconds * 1000)
    if (-not $exitedInWindow) {
      [IO.File]::WriteAllText((Join-Path $script:GuardDir 'LAST_GOOD.txt'), $head)
      $process.WaitForExit()
    }
    $process.Refresh()
    if ($exitedInWindow -and $process.ExitCode -ne 0) {
      $failureReason = "Kira exited with code $($process.ExitCode) within the $CrashWindowSeconds-second startup crash window."
    } else {
      if ($exitedInWindow) {
        [IO.File]::WriteAllText((Join-Path $script:GuardDir 'LAST_GOOD.txt'), $head)
      }
      if ($process.ExitCode -ne 0) {
        Write-GuardLog "Application exited with code $($process.ExitCode) after the startup crash window; no automatic rollback."
      } else {
        Write-GuardLog "Application closed normally."
      }
      exit 0
    }
  }

  # Never taskkill an exited PID: Windows may already have reused it.
  if (-not $process.HasExited) { Stop-ProcessTree $process.Id }
  Invoke-StartupRecovery $failureReason $head $branch.Trim()
  exit 1
} catch {
  $guardError = $_.Exception.Message
  Write-GuardLog ("GUARD ERROR: " + $_.Exception.GetType().Name)
  if ($head -and $branch -and $script:PendingFile -and (Test-Path -LiteralPath $script:PendingFile)) {
    try {
      if ($process -and -not $process.HasExited) { Stop-ProcessTree $process.Id }
      Invoke-StartupRecovery ("Guard launch/monitor failure: " + $guardError) $head $branch.Trim()
    } catch {
      Show-GuardMessage ("Startup guard failed and recovery could not complete: " + $_.Exception.Message)
    }
  } else {
    Show-GuardMessage ("Kira's startup guard could not verify a safe launch: " + $guardError + [Environment]::NewLine + "No unverified update will be attempted.")
  }
  exit 1
}

      ) {
        throw 'The supervisor returned invalid active-version identity metadata.'
      }
      $sha = [Security.Cryptography.SHA256]::Create()
      try {
        $bundleBytes = [Text.Encoding]::UTF8.GetBytes($activeBundleId)
        $bundleHash = [BitConverter]::ToString($sha.ComputeHash($bundleBytes)).Replace('-', '').ToLowerInvariant()
      } finally {
        $sha.Dispose()
      }
      $versionsRoot = Join-Path $env:ProgramData 'KiraKSE\Versions'
      $expectedVersionRoot = [IO.Path]::GetFullPath((Join-Path $versionsRoot ('bundle-' + $bundleHash)))
      $reportedVersionRoot = [IO.Path]::GetFullPath([string]$activeVersion.path)
      if (-not [string]::Equals($reportedVersionRoot, $expectedVersionRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'The supervisor active-version path does not match its bundle identity.'
      }
      if (-not (Test-Path -LiteralPath $reportedVersionRoot -PathType Container)) {
        throw 'The supervisor active immutable version directory is missing.'
      }
      $versionAttributes = [IO.File]::GetAttributes($reportedVersionRoot)
      if (($versionAttributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw 'The active immutable version directory is a reparse point.'
      }
      $versionMain = Join-Path $reportedVersionRoot 'kira\main.py'
      if (-not (Test-Path -LiteralPath $versionMain -PathType Leaf)) {
        throw 'The active immutable version does not contain kira\main.py.'
      }
      if (([IO.File]::GetAttributes($versionMain) -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw 'The active Kira entry point is a reparse point.'
      }
      $launchRoot = $reportedVersionRoot
      $launchRevision = $activeSourceCommit
      Write-GuardLog "Supervisor selected immutable bundle $activeBundleId ($launchRevision)."
    } else {
      Write-GuardLog 'Supervisor reports no active immutable version; using the guarded compatibility worktree.'
    }
    Write-GuardLog "Independent recovery supervisor authenticated and READY (service $supervisorServiceName)."
  } elseif ($serviceQueryExit -eq 1060) {
    Write-GuardLog 'Independent recovery supervisor is not installed; retaining the KSE-04A startup guard path.'
  } else {
    throw "Could not query the KSE recovery service through SCM (exit $serviceQueryExit)."
  }

  if (-not (Test-Path -LiteralPath $Pythonw -PathType Leaf)) {
    throw 'The configured pythonw.exe does not exist.'
  }

  $nonce = [guid]::NewGuid().ToString('N')
  Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
  Write-JsonState $script:PendingFile ([ordered]@{
    revision = $head
    branch = $branch.Trim()
    nonce = $nonce
    started_at = (Get-Date).ToUniversalTime().ToString('o')
  })

  foreach ($path in @(
    (Join-Path $script:DataRoot 'logs\startup.stdout.log'),
    (Join-Path $script:DataRoot 'logs\startup.stderr.log')
  )) {
    if ((Test-Path -LiteralPath $path) -and (Get-Item -LiteralPath $path).Length -gt 5242880) {
      Move-Item -LiteralPath $path -Destination ($path + '.1') -Force
    }
  }

  $oldHealth = $env:KIRA_STARTUP_HEALTH_FILE
  $oldGuard = $env:KIRA_STARTUP_GUARD_DIR
  $oldNonce = $env:KIRA_STARTUP_NONCE
  $oldRevision = $env:KIRA_STARTUP_REVISION
  try {
    $env:KIRA_STARTUP_HEALTH_FILE = $script:HealthFile
    $env:KIRA_STARTUP_GUARD_DIR = $script:GuardDir
    $env:KIRA_STARTUP_NONCE = $nonce
    $env:KIRA_STARTUP_REVISION = $head
    $process = Start-Process -FilePath $Pythonw -ArgumentList @('-m', 'kira.main') -WorkingDirectory $script:RepoRoot -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $script:DataRoot 'logs\startup.stdout.log') -RedirectStandardError (Join-Path $script:DataRoot 'logs\startup.stderr.log')
  } finally {
    $env:KIRA_STARTUP_HEALTH_FILE = $oldHealth
    $env:KIRA_STARTUP_GUARD_DIR = $oldGuard
    $env:KIRA_STARTUP_NONCE = $oldNonce
    $env:KIRA_STARTUP_REVISION = $oldRevision
  }

  $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
  $healthy = $false
  $failureReason = ''
  while ((Get-Date) -lt $deadline) {
    $process.Refresh()
    if ($process.HasExited) {
      $failureReason = "Kira exited with code $($process.ExitCode) before its startup health signal."
      break
    }
    if ((Test-Path -LiteralPath $script:HealthFile) -and (Get-Item -LiteralPath $script:HealthFile).Length -lt 4096) {
      try {
        $health = Get-Content -LiteralPath $script:HealthFile -Raw | ConvertFrom-Json
        if (
          $health.status -eq 'healthy' -and $health.nonce -eq $nonce -and
          $health.revision -eq $head -and [int]$health.pid -eq $process.Id
        ) {
          $healthy = $true
          break
        }
      } catch {}
    }
    Start-Sleep -Milliseconds 250
  }

  if (-not $healthy -and -not $failureReason) {
    $failureReason = "No valid Qt first-event-loop health signal arrived within $TimeoutSeconds seconds."
  }

  if ($healthy) {
    Remove-Item -LiteralPath $script:PendingFile -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
    Write-GuardLog "STARTUP HEALTHY: revision $head; process $($process.Id)."
    # LAST_GOOD is recorded only after the crash window: recording it earlier
    # makes recovery see the crashing revision as known-good and refuse rollback.
    $exitedInWindow = $process.WaitForExit($CrashWindowSeconds * 1000)
    if (-not $exitedInWindow) {
      [IO.File]::WriteAllText((Join-Path $script:GuardDir 'LAST_GOOD.txt'), $head)
      $process.WaitForExit()
    }
    $process.Refresh()
    if ($exitedInWindow -and $process.ExitCode -ne 0) {
      $failureReason = "Kira exited with code $($process.ExitCode) within the $CrashWindowSeconds-second startup crash window."
    } else {
      if ($exitedInWindow) {
        [IO.File]::WriteAllText((Join-Path $script:GuardDir 'LAST_GOOD.txt'), $head)
      }
      if ($process.ExitCode -ne 0) {
        Write-GuardLog "Application exited with code $($process.ExitCode) after the startup crash window; no automatic rollback."
      } else {
        Write-GuardLog "Application closed normally."
      }
      exit 0
    }
  }

  # Never taskkill an exited PID: Windows may already have reused it.
  if (-not $process.HasExited) { Stop-ProcessTree $process.Id }
  Invoke-StartupRecovery $failureReason $head $branch.Trim()
  exit 1
} catch {
  $guardError = $_.Exception.Message
  Write-GuardLog ("GUARD ERROR: " + $_.Exception.GetType().Name)
  if ($head -and $branch -and $script:PendingFile -and (Test-Path -LiteralPath $script:PendingFile)) {
    try {
      if ($process -and -not $process.HasExited) { Stop-ProcessTree $process.Id }
      Invoke-StartupRecovery ("Guard launch/monitor failure: " + $guardError) $head $branch.Trim()
    } catch {
      Show-GuardMessage ("Startup guard failed and recovery could not complete: " + $_.Exception.Message)
    }
  } else {
    Show-GuardMessage ("Kira's startup guard could not verify a safe launch: " + $guardError + [Environment]::NewLine + "No unverified update will be attempted.")
  }
  exit 1
}
