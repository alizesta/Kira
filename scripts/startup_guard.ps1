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


function Read-StartupProgress([string]$Nonce, [string]$Revision, [int]$ProcessId) {
  $path = $script:ProgressFile
  if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return $null }
  try {
    $info = Get-Item -LiteralPath $path -Force -ErrorAction Stop
    if ($info.Length -lt 2 -or $info.Length -gt 4096) { return $null }
    if (($info.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { return $null }
    $value = Get-Content -LiteralPath $path -Raw -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
    if (
      $value.status -ne 'starting' -or
      $value.nonce -ne $Nonce -or
      ([string]$value.revision).ToLowerInvariant() -ne $Revision.ToLowerInvariant() -or
      ([string]$value.phase) -notmatch '^[a-z0-9][a-z0-9_.-]{0,63}$'
    ) { return $null }
    $pidValue = 0
    $parentPidValue = 0
    [void][int]::TryParse([string]$value.pid, [ref]$pidValue)
    [void][int]::TryParse([string]$value.parent_pid, [ref]$parentPidValue)
    if ($pidValue -ne $ProcessId -and $parentPidValue -ne $ProcessId) { return $null }
    $elapsed = 0
    if ($null -ne $value.elapsed_ms) {
      if (-not [long]::TryParse([string]$value.elapsed_ms, [ref]$elapsed)) { return $null }
      if ($elapsed -lt 0 -or $elapsed -gt 86400000) { return $null }
    }
    return [pscustomobject]@{ Phase = [string]$value.phase; ElapsedMs = $elapsed }
  } catch {
    return $null
  }
}

function Test-CleanShutdownNonce([string]$Nonce) {
  $closedFile = Join-Path $script:GuardDir 'CLOSED.txt'
  if (-not (Test-Path -LiteralPath $closedFile -PathType Leaf)) { return $false }
  try {
    $closedNonce = ([string](Get-Content -LiteralPath $closedFile -Raw -ErrorAction Stop)).Trim()
    return [string]::Equals($closedNonce, $Nonce, [StringComparison]::Ordinal)
  } catch {
    return $false
  }
}

# Collects all git output before reading $LASTEXITCODE: piping a native command
# into "Select-Object -First 1" can stop it early and leave the exit code unset.
function Invoke-Git([string[]]$GitArgs) {
  $ErrorActionPreference = 'Continue'
  $all = @(& git -C $script:RepoRoot @GitArgs 2>&1)
  $code = $LASTEXITCODE
  $out = @($all | Where-Object { $_ -isnot [System.Management.Automation.ErrorRecord] })
  $err = @($all | Where-Object { $_ -is [System.Management.Automation.ErrorRecord] })
  return [pscustomobject]@{
    Code = $code
    Text = "$($out | Select-Object -First 1)".Trim()
    Error = (($err | ForEach-Object { $_.ToString() }) -join ' ')
  }
}

function Invoke-StartupRecovery([string]$Reason, [string]$FailedRevision, [string]$CurrentBranch) {
  $backupRoot = Join-Path $script:RepoRoot 'backup_prev'
  $latestFile = Join-Path $backupRoot 'LATEST.txt'
  $restoredRevision = ''
  $rollbackSucceeded = $false
  $gitRollbackAttempted = $false
  $rollbackReason = 'No matching verified pre-update snapshot exists.'
  $kseRollbackAttempted = $false
  $kseRollbackSucceeded = $false
  $kseRestoredBundle = ''
  $kseRollbackReason = if ($script:SupervisorServiceInstalled) { 'No active immutable candidate was selected.' } else { 'KSE Supervisor service is not installed; compatibility worktree recovery is required.' }

  if ($script:SupervisorServiceInstalled) {
    $kseRollbackAttempted = $true
    if ($script:SupervisorExe -and (Test-Path -LiteralPath $script:SupervisorExe -PathType Leaf)) {
      try {
      $rollbackText = (& $script:SupervisorExe client-rollback 2>&1 | Out-String).Trim()
      $rollbackExit = $LASTEXITCODE
      if ($rollbackExit -eq 0) {
        $rollbackResponse = $rollbackText | ConvertFrom-Json -ErrorAction Stop
        if ($rollbackResponse.result.status -eq 'ROLLED_BACK') {
          $kseRollbackSucceeded = $true
          if ($null -ne $rollbackResponse.result.active_version) {
            $kseRestoredBundle = [string]$rollbackResponse.result.active_version.bundle_id
            $kseRollbackReason = 'KSE restored the journaled known-good immutable version.'
          } else {
            $kseRestoredBundle = ''
            $kseRollbackReason = 'KSE cleared the unbootstrapped pointer; compatibility worktree fallback selected.'
          }
        } else {
          $kseRollbackReason = 'The supervisor did not confirm a known-good version switch.'
        }
      } else {
        $kseRollbackReason = 'The supervisor rollback request failed.'
      }
      } catch {
        $kseRollbackReason = 'KSE rollback verification failed: ' + $_.Exception.GetType().Name
      }
    } else {
      $kseRollbackReason = 'The registered KSE service binary is missing; owner repair is required.'
    }
  }

  $rollbackStage = 'snapshot_pointer'
  $rollbackErrorType = ''
  $rollbackErrorLine = 0
  $restoredFromFullSnapshot = $false
  try {
    if (Test-Path -LiteralPath $latestFile -PathType Leaf) {
      $rollbackStage = 'snapshot_pointer_read'
      $stamp = ([string](Get-Content -LiteralPath $latestFile -Raw -ErrorAction Stop)).Trim()
      if ($stamp -notmatch '^\d{8}_\d{6}_\d{3}$') {
        $rollbackReason = 'The latest backup pointer is malformed.'
      } else {
        $snapshot = Join-Path $backupRoot $stamp
        $rollbackStage = 'snapshot_metadata_read'
        $updatedFile = Join-Path $snapshot 'UPDATED_COMMIT.txt'
        $updatedBranchFile = Join-Path $snapshot 'UPDATED_BRANCH.txt'
        $previousFile = Join-Path $snapshot 'PREVIOUS_COMMIT.txt'
        $fullSnapshotFile = Join-Path $snapshot 'FULL_SOURCE_SNAPSHOT.txt'

        foreach ($requiredMetadata in @($updatedFile, $updatedBranchFile, $previousFile)) {
          if (-not (Test-Path -LiteralPath $requiredMetadata -PathType Leaf)) {
            throw "Required rollback metadata is missing: $([IO.Path]::GetFileName($requiredMetadata))"
          }
        }
        $updated = ([string](Get-Content -LiteralPath $updatedFile -Raw -ErrorAction Stop)).Trim().ToLowerInvariant()
        $updatedBranch = ([string](Get-Content -LiteralPath $updatedBranchFile -Raw -ErrorAction Stop)).Trim()
        $previous = ([string](Get-Content -LiteralPath $previousFile -Raw -ErrorAction Stop)).Trim().ToLowerInvariant()
        $fullSnapshot = if (Test-Path -LiteralPath $fullSnapshotFile -PathType Leaf) {
          ([string](Get-Content -LiteralPath $fullSnapshotFile -Raw -ErrorAction Stop)).Trim()
        } else { '0' }
        $isFirstCheckoutSnapshot = ($fullSnapshot -eq '1' -and -not $previous)
        $hasCommittedBaseline = ($previous -match '^[0-9a-f]{40}$')

        if ($updated -ne $FailedRevision -or $updatedBranch -ne $CurrentBranch) {
          $rollbackReason = 'The latest backup does not match the failed revision and branch.'
        } elseif (-not $hasCommittedBaseline -and -not $isFirstCheckoutSnapshot) {
          $rollbackReason = 'The backup has no committed baseline and is not a complete first-checkout snapshot.'
        } else {
          $rollbackStage = 'last_good_check'
          $lastGoodFile = Join-Path $script:GuardDir 'LAST_GOOD.txt'
          $lastGood = if (Test-Path -LiteralPath $lastGoodFile -PathType Leaf) {
            ([string](Get-Content -LiteralPath $lastGoodFile -Raw -ErrorAction Stop)).Trim().ToLowerInvariant()
          } else { '' }

          $baselineMatches = if ($isFirstCheckoutSnapshot) {
            -not $lastGood
          } else {
            -not $lastGood -or $lastGood -eq $previous
          }

          if (-not $baselineMatches) {
            $rollbackReason = 'The backup baseline differs from the last known-good revision.'
          } else {
            $rollbackStage = 'rollback_helper_check'
            $rollbackHelper = Join-Path $script:RepoRoot 'scripts\rollback_update.ps1'
            if (-not (Test-Path -LiteralPath $rollbackHelper -PathType Leaf)) {
              $rollbackReason = 'The protected rollback helper is missing.'
            } else {
              $rollbackStage = 'rollback_helper_execution'
              $gitRollbackAttempted = $true
              & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $rollbackHelper -RepoRoot $script:RepoRoot -BackupRoot $backupRoot
              $rollbackExit = $LASTEXITCODE
              if ($rollbackExit -eq 0) {
                $rollbackStage = 'post_restore_revision_verification'
                $candidate = Invoke-Git @('rev-parse', '--verify', 'HEAD')
                $candidateBranch = Invoke-Git @('branch', '--show-current')
                if ($candidate.Code -eq 0 -and $candidateBranch.Code -eq 0) {
                  if ($isFirstCheckoutSnapshot) {
                    if (
                      $candidate.Text.ToLowerInvariant() -eq $FailedRevision -and
                      $candidateBranch.Text -eq $CurrentBranch
                    ) {
                      $restoredFromFullSnapshot = $true
                      $rollbackSucceeded = $true
                      $rollbackReason = 'The complete pre-update first-checkout source snapshot was restored and the unchanged Git revision/branch were verified.'
                    } else {
                      $rollbackReason = 'The first-checkout source snapshot was copied, but the Git revision or branch changed during recovery.'
                    }
                  } elseif ($candidate.Text.ToLowerInvariant() -eq $previous -and $candidateBranch.Text -eq $CurrentBranch) {
                    $restoredRevision = $previous
                    $rollbackSucceeded = $true
                    $rollbackReason = 'Previous committed revision restored.'
                  } else {
                    $rollbackReason = 'Rollback returned success but the previous HEAD or branch could not be verified.'
                  }
                } else {
                  $rollbackReason = 'Rollback returned success but Git revision/branch verification failed.'
                }
              } else {
                $rollbackReason = "The rollback helper reported failure (exit $rollbackExit)."
              }
            }
          }
        }
      }
    }
  } catch {
    $rollbackErrorType = $_.Exception.GetType().Name
    $rollbackErrorLine = [int]$_.InvocationInfo.ScriptLineNumber
    $rollbackReason = "Recovery verification failed at stage '$rollbackStage' (line $rollbackErrorLine; $rollbackErrorType)."
  }

  $block = [ordered]@{
    failed_revision = $FailedRevision
    restored_revision = $restoredRevision
    branch = $CurrentBranch
    rollback_succeeded = $rollbackSucceeded
    git_rollback_attempted = $gitRollbackAttempted
    active_bundle_id = $script:ActiveBundleId
    kse_rollback_attempted = $kseRollbackAttempted
    kse_rollback_succeeded = $kseRollbackSucceeded
    kse_restored_bundle = $kseRestoredBundle
    kse_recovery = $kseRollbackReason
    reason = $Reason
    recovery = $rollbackReason
    restored_from_full_snapshot = $restoredFromFullSnapshot
    startup_phase = if ($null -ne $script:LastStartupProgress) { $script:LastStartupProgress.Phase } else { '' }
    startup_phase_elapsed_ms = if ($null -ne $script:LastStartupProgress) { $script:LastStartupProgress.ElapsedMs } else { $null }
    rollback_stage = $rollbackStage
    rollback_error_type = $rollbackErrorType
    rollback_error_line = $rollbackErrorLine
    recorded_at = (Get-Date).ToUniversalTime().ToString('o')
  }
  try { Write-JsonState (Join-Path $script:GuardDir 'BLOCKED.json') $block } catch {}
  if ($rollbackSucceeded -and $restoredRevision) {
    [IO.File]::WriteAllText((Join-Path $script:GuardDir 'LAST_GOOD.txt'), $restoredRevision)
  }
  Remove-Item -LiteralPath $script:PendingFile -Force -ErrorAction SilentlyContinue
  Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
  Remove-Item -LiteralPath $script:ProgressFile -Force -ErrorAction SilentlyContinue
  Write-GuardLog "STARTUP FAILURE: $Reason"
  Write-GuardLog "Recovery: $rollbackReason"
  if ($kseRollbackSucceeded -and $kseRestoredBundle -and $gitRollbackAttempted -and -not $rollbackSucceeded) {
    $message = "KSE restored known-good immutable bundle $kseRestoredBundle, but the Git rollback also failed. Startup remains blocked until owner recovery." + [Environment]::NewLine + "Block marker: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } elseif ($kseRollbackSucceeded -and $kseRestoredBundle) {
    $message = "Kira could not start safely. KSE restored known-good immutable bundle $kseRestoredBundle." + [Environment]::NewLine + "Updates remain blocked until the owner reviews the failure and removes: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } elseif ($kseRollbackSucceeded -and $rollbackSucceeded -and $restoredFromFullSnapshot) {
    $message = "Kira could not start safely. KSE cleared the unbootstrapped active pointer and the complete pre-update source snapshot was restored; there was no prior Git commit to return to." + [Environment]::NewLine + "Updates remain blocked until the owner reviews the failure and removes: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } elseif ($kseRollbackSucceeded -and $rollbackSucceeded) {
    $message = "Kira could not start safely. KSE cleared the unbootstrapped active pointer and the previous Git revision was verified; the guarded compatibility worktree will be used." + [Environment]::NewLine + "Updates remain blocked until the owner reviews the failure and removes: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } elseif ($kseRollbackSucceeded) {
    $message = "KSE cleared the unbootstrapped active pointer, but the compatibility worktree could not be verified. Startup remains blocked until owner recovery." + [Environment]::NewLine + "Block marker: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } elseif ($rollbackSucceeded -and $restoredFromFullSnapshot) {
    $message = "Kira could not start safely. The complete pre-update first-checkout source snapshot was restored; the Git revision itself has no prior commit to return to." + [Environment]::NewLine + "Updates remain blocked until the owner reviews the failure and removes: " + (Join-Path $script:GuardDir 'BLOCKED.json')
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
  $script:SupervisorServiceInstalled = $false
  $script:PendingFile = Join-Path $script:GuardDir 'PENDING.json'
  $script:HealthFile = Join-Path $script:GuardDir 'HEALTHY.json'
  $script:ProgressFile = Join-Path $script:GuardDir 'PROGRESS.json'
  $script:LastStartupProgress = $null
  New-Item -ItemType Directory -Path $script:GuardDir -Force | Out-Null
  $logDirectory = Split-Path -Parent $script:LogPath
  if (-not (Test-Path -LiteralPath $logDirectory)) { New-Item -ItemType Directory -Path $logDirectory -Force | Out-Null }

  $headResult = Invoke-Git @('rev-parse', '--verify', 'HEAD')
  if ($headResult.Code -ne 0 -or $headResult.Text -notmatch '^[0-9a-fA-F]{40}$') {
    throw "A valid committed Git HEAD is required for guarded startup. Folder: $($script:RepoRoot) (git exit $($headResult.Code)) $($headResult.Error)"
  }
  $head = $headResult.Text.ToLowerInvariant()
  $branchResult = Invoke-Git @('branch', '--show-current')
  $branch = $branchResult.Text
  if ($branchResult.Code -ne 0 -or $branch -ne 'new-main') {
    throw "Guarded startup is restricted to the new-main worktree (current: '$branch')."
  }

  $blockFile = Join-Path $script:GuardDir 'BLOCKED.json'
  if (Test-Path -LiteralPath $blockFile) {
    $block = Get-Content -LiteralPath $blockFile -Raw | ConvertFrom-Json
    $recoveryOkay = [bool]$block.rollback_succeeded
    if ($block.restored_from_full_snapshot) {
      # A first checkout has no previous Git commit; the helper restores all source
      # files while HEAD intentionally remains the failed update revision.
      $recoveryOkay = [bool]$block.rollback_succeeded -and
        $head -eq ([string]$block.failed_revision).ToLowerInvariant()
    }
    if ($block.kse_rollback_attempted) {
      $recoveryOkay = [bool]$block.kse_rollback_succeeded
      if ($block.kse_rollback_succeeded -and -not $block.kse_restored_bundle) {
        # Clearing an unbootstrapped KSE pointer falls back to the Git worktree,
        # so the worktree must also have been restored and verified.
        $recoveryOkay = [bool]$block.rollback_succeeded
      } elseif ($block.kse_rollback_succeeded -and $block.kse_restored_bundle -and
          $block.git_rollback_attempted -and -not $block.rollback_succeeded) {
        $recoveryOkay = $false
      }
    }
    if (-not $recoveryOkay -or
        ($block.restored_revision -and $head -ne $block.restored_revision) -or
        ($block.restored_from_full_snapshot -and $head -ne ([string]$block.failed_revision).ToLowerInvariant())) {
      Write-GuardLog "START BLOCKED: failed revision $($block.failed_revision) requires owner recovery."
      Show-GuardMessage ("Kira startup is blocked because the failed revision has not been safely restored or cleared." + [Environment]::NewLine + "Fix/revert GitHub, then remove: " + $blockFile)
      exit 1
    }
    Write-GuardLog "Starting restored known-good state; GitHub updates remain blocked by BLOCKED.json."
  }

  $launchRoot = $script:RepoRoot
  $launchRevision = $head
  $activeBundleId = ''

  # Select an immutable version only from the authenticated supervisor health
  # response. Legacy installs without the service retain the KSE-04A worktree.
  $supervisorServiceName = 'KiraRecoverySupervisor'
  $supervisorExe = Join-Path $env:ProgramFiles 'Kira\KSE\Supervisor\kse-supervisor.exe'
  $script:SupervisorExe = $supervisorExe
  $serviceQuery = & sc.exe query $supervisorServiceName 2>&1
  $serviceQueryExit = $LASTEXITCODE
  if ($serviceQueryExit -eq 0) {
    $script:SupervisorServiceInstalled = $true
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
      $supervisorHealth.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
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
        $activeBundleId -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$' -or
        $activeSourceCommit -notmatch '^[0-9a-f]{40}$'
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
  Remove-Item -LiteralPath $script:ProgressFile -Force -ErrorAction SilentlyContinue
  $script:LastStartupProgress = $null
  Write-JsonState $script:PendingFile ([ordered]@{
    revision = $head
    launch_revision = $launchRevision
    active_bundle_id = $activeBundleId
    branch = $branch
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
    # Windows PowerShell leaves ExitCode empty unless the handle is cached while the process runs.
    $null = $process.Handle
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
    $progress = Read-StartupProgress $nonce $launchRevision $process.Id
    if ($null -ne $progress) {
      if ($null -eq $script:LastStartupProgress -or $script:LastStartupProgress.Phase -ne $progress.Phase) {
        Write-GuardLog "STARTUP PHASE: $($progress.Phase) at $($progress.ElapsedMs) ms."
      }
      $script:LastStartupProgress = $progress
    }
    if ($process.HasExited) {
      # The owner may close Kira before Qt's first event-loop tick. bootstrap.py
      # records a nonce-bound clean-shutdown marker in that case; do not turn an
      # intentional close into a failed startup or create BLOCKED.json.
      if ($process.ExitCode -eq 0 -and (Test-CleanShutdownNonce $nonce)) {
        Write-GuardLog "STARTUP CANCELLED: Kira closed cleanly before its first Qt health signal (process $($process.Id))."
        Remove-Item -LiteralPath $script:PendingFile -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $script:ProgressFile -Force -ErrorAction SilentlyContinue
        exit 0
      }
      $failureReason = "Kira exited with code $($process.ExitCode) before its startup health signal."
      if ($null -ne $script:LastStartupProgress) {
        $failureReason += " Last startup phase: $($script:LastStartupProgress.Phase) at $($script:LastStartupProgress.ElapsedMs) ms."
      }
      break
    }
    if ((Test-Path -LiteralPath $script:HealthFile) -and (Get-Item -LiteralPath $script:HealthFile).Length -lt 4096) {
      try {
        $health = Get-Content -LiteralPath $script:HealthFile -Raw | ConvertFrom-Json
        if (
          $health.status -eq 'healthy' -and $health.nonce -eq $nonce -and
          $health.revision -eq $launchRevision -and ([int]$health.pid -eq $process.Id -or [int]$health.parent_pid -eq $process.Id)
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
    if ($null -ne $script:LastStartupProgress) {
      $failureReason += " Last startup phase: $($script:LastStartupProgress.Phase) at $($script:LastStartupProgress.ElapsedMs) ms."
    }
  }

  if ($healthy) {
    Write-GuardLog "STARTUP HEALTH SIGNAL: launch revision $launchRevision (worktree $head); process $($process.Id)."
    # Do not mark the KSE candidate HEALTHY until it survives the full crash
    # window. A failure before this point must still roll back to the previous
    # journaled known-good version.
    $exitedInWindow = $process.WaitForExit($CrashWindowSeconds * 1000)
    $process.Refresh()
    # A crash during native teardown after the owner closed Kira is not a startup failure.
    $closedFile = Join-Path $script:GuardDir 'CLOSED.txt'
    $closedByUser = (Test-Path -LiteralPath $closedFile) -and (([string](Get-Content -LiteralPath $closedFile -Raw)).Trim() -eq $nonce)
    if ($exitedInWindow -and $process.ExitCode -ne 0 -and -not $closedByUser) {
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
        Remove-Item -LiteralPath $script:ProgressFile -Force -ErrorAction SilentlyContinue
        exit 0
      }
    }
  }

  # Never taskkill an exited PID: Windows may already have reused it.
  if (-not $process.HasExited) { Stop-ProcessTree $process.Id }
  Invoke-StartupRecovery $failureReason $head $branch
  exit 1
} catch {
  $guardError = $_.Exception.Message + ' [startup_guard.ps1 line ' + $_.InvocationInfo.ScriptLineNumber + ']'
  Write-GuardLog ("GUARD ERROR: " + $_.Exception.GetType().Name + ': ' + $guardError)
  if (
    $head -and $branch -and $script:PendingFile -and
    (
      (Test-Path -LiteralPath $script:PendingFile) -or
      $script:ActiveBundleId -or
      ($script:SupervisorExe -and (Test-Path -LiteralPath $script:SupervisorExe -PathType Leaf))
    )
  ) {
    try {
      if ($process -and -not $process.HasExited) { Stop-ProcessTree $process.Id }
      Invoke-StartupRecovery ("Guard launch/monitor failure: " + $guardError) $head $branch
    } catch {
      Show-GuardMessage ("Startup guard failed and recovery could not complete: " + $_.Exception.Message)
    }
  } else {
    Show-GuardMessage ("Kira's startup guard could not verify a safe launch: " + $guardError + [Environment]::NewLine + "No unverified update will be attempted.")
  }
  exit 1
}

    ) { return $null }

    $pidValue = 0
    $parentPidValue = 0
    [void][int]::TryParse([string]$value.pid, [ref]$pidValue)
    [void][int]::TryParse([string]$value.parent_pid, [ref]$parentPidValue)
    if ($pidValue -ne $ProcessId -and $parentPidValue -ne $ProcessId) { return $null }

    $elapsed = 0
    if ($null -ne $value.elapsed_ms) {
      if (-not [long]::TryParse([string]$value.elapsed_ms, [ref]$elapsed)) { return $null }
      if ($elapsed -lt 0 -or $elapsed -gt 86400000) { return $null }
    }
    return [pscustomobject]@{
      Phase = [string]$value.phase
      ElapsedMs = $elapsed
    }
  } catch {
    return $null
  }
}

function Test-CleanShutdownNonce([string]$Nonce) {
  $closedFile = Join-Path $script:GuardDir 'CLOSED.txt'
  if (-not (Test-Path -LiteralPath $closedFile -PathType Leaf)) { return $false }
  try {
    $closedNonce = ([string](Get-Content -LiteralPath $closedFile -Raw -ErrorAction Stop)).Trim()
    return [string]::Equals($closedNonce, $Nonce, [StringComparison]::Ordinal)
  } catch {
    return $false
  }
}

# Collects all git output before reading $LASTEXITCODE: piping a native command
# into "Select-Object -First 1" can stop it early and leave the exit code unset.
function Invoke-Git([string[]]$GitArgs) {
  $ErrorActionPreference = 'Continue'
  $all = @(& git -C $script:RepoRoot @GitArgs 2>&1)
  $code = $LASTEXITCODE
  $out = @($all | Where-Object { $_ -isnot [System.Management.Automation.ErrorRecord] })
  $err = @($all | Where-Object { $_ -is [System.Management.Automation.ErrorRecord] })
  return [pscustomobject]@{
    Code = $code
    Text = "$($out | Select-Object -First 1)".Trim()
    Error = (($err | ForEach-Object { $_.ToString() }) -join ' ')
  }
}

function Invoke-StartupRecovery([string]$Reason, [string]$FailedRevision, [string]$CurrentBranch) {
  $backupRoot = Join-Path $script:RepoRoot 'backup_prev'
  $latestFile = Join-Path $backupRoot 'LATEST.txt'
  $restoredRevision = ''
  $rollbackSucceeded = $false
  $gitRollbackAttempted = $false
  $rollbackReason = 'No matching verified pre-update snapshot exists.'
  $kseRollbackAttempted = $false
  $kseRollbackSucceeded = $false
  $kseRestoredBundle = ''
  $kseRollbackReason = 'No active immutable candidate was selected.'

  if ($script:SupervisorServiceInstalled) {
    $kseRollbackAttempted = $true
    if ($script:SupervisorExe -and (Test-Path -LiteralPath $script:SupervisorExe -PathType Leaf)) {
      try {
      $rollbackText = (& $script:SupervisorExe client-rollback 2>&1 | Out-String).Trim()
      $rollbackExit = $LASTEXITCODE
      if ($rollbackExit -eq 0) {
        $rollbackResponse = $rollbackText | ConvertFrom-Json -ErrorAction Stop
        if ($rollbackResponse.result.status -eq 'ROLLED_BACK') {
          $kseRollbackSucceeded = $true
          if ($null -ne $rollbackResponse.result.active_version) {
            $kseRestoredBundle = [string]$rollbackResponse.result.active_version.bundle_id
            $kseRollbackReason = 'KSE restored the journaled known-good immutable version.'
          } else {
            $kseRestoredBundle = ''
            $kseRollbackReason = 'KSE cleared the unbootstrapped pointer; compatibility worktree fallback selected.'
          }
        } else {
          $kseRollbackReason = 'The supervisor did not confirm a known-good version switch.'
        }
      } else {
        $kseRollbackReason = 'The supervisor rollback request failed.'
      }
      } catch {
        $kseRollbackReason = 'KSE rollback verification failed: ' + $_.Exception.GetType().Name
      }
    } else {
      $kseRollbackReason = 'The registered KSE service binary is missing; owner repair is required.'
    }
  }

  try {
    if (Test-Path -LiteralPath $latestFile) {
      $stamp = ([string](Get-Content -LiteralPath $latestFile -Raw)).Trim()
      if ($stamp -match '^\d{8}_\d{6}_\d{3}$') {
        $snapshot = Join-Path $backupRoot $stamp
        $updatedFile = Join-Path $snapshot 'UPDATED_COMMIT.txt'
        $updatedBranchFile = Join-Path $snapshot 'UPDATED_BRANCH.txt'
        $previousFile = Join-Path $snapshot 'PREVIOUS_COMMIT.txt'
        $fullSnapshotFile = Join-Path $snapshot 'FULL_SOURCE_SNAPSHOT.txt'
        $updated = if (Test-Path -LiteralPath $updatedFile) { ([string](Get-Content -LiteralPath $updatedFile -Raw)).Trim().ToLowerInvariant() } else { '' }
        $updatedBranch = if (Test-Path -LiteralPath $updatedBranchFile) { ([string](Get-Content -LiteralPath $updatedBranchFile -Raw)).Trim() } else { '' }
        $previous = if (Test-Path -LiteralPath $previousFile) { ([string](Get-Content -LiteralPath $previousFile -Raw)).Trim().ToLowerInvariant() } else { '' }
        $fullSnapshot = if (Test-Path -LiteralPath $fullSnapshotFile) { ([string](Get-Content -LiteralPath $fullSnapshotFile -Raw)).Trim() } else { '0' }

        if ($updated -eq $FailedRevision -and $updatedBranch -eq $CurrentBranch -and $previous -match '^[0-9a-f]{40}$') {
          $gitRollbackAttempted = $true
          $lastGoodFile = Join-Path $script:GuardDir 'LAST_GOOD.txt'
          $lastGood = if (Test-Path -LiteralPath $lastGoodFile) { ([string](Get-Content -LiteralPath $lastGoodFile -Raw)).Trim().ToLowerInvariant() } else { '' }
          if (-not $lastGood -or $lastGood -eq $previous) {
            $rollbackHelper = Join-Path $script:RepoRoot 'scripts\rollback_update.ps1'
            if (Test-Path -LiteralPath $rollbackHelper) {
              & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $rollbackHelper -RepoRoot $script:RepoRoot -BackupRoot $backupRoot
              if ($LASTEXITCODE -eq 0) {
                $candidate = Invoke-Git @('rev-parse', '--verify', 'HEAD')
                if ($candidate.Code -eq 0 -and $candidate.Text.ToLowerInvariant() -eq $previous) {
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
    git_rollback_attempted = $gitRollbackAttempted
    active_bundle_id = $script:ActiveBundleId
    kse_rollback_attempted = $kseRollbackAttempted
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
  if ($kseRollbackSucceeded -and $kseRestoredBundle -and $gitRollbackAttempted -and -not $rollbackSucceeded) {
    $message = "KSE restored known-good immutable bundle $kseRestoredBundle, but the Git rollback also failed. Startup remains blocked until owner recovery." + [Environment]::NewLine + "Block marker: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } elseif ($kseRollbackSucceeded -and $kseRestoredBundle) {
    $message = "Kira could not start safely. KSE restored known-good immutable bundle $kseRestoredBundle." + [Environment]::NewLine + "Updates remain blocked until the owner reviews the failure and removes: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } elseif ($kseRollbackSucceeded -and $rollbackSucceeded) {
    $message = "Kira could not start safely. KSE cleared the unbootstrapped active pointer and the previous Git revision was verified; the guarded compatibility worktree will be used." + [Environment]::NewLine + "Updates remain blocked until the owner reviews the failure and removes: " + (Join-Path $script:GuardDir 'BLOCKED.json')
  } elseif ($kseRollbackSucceeded) {
    $message = "KSE cleared the unbootstrapped active pointer, but the compatibility worktree could not be verified. Startup remains blocked until owner recovery." + [Environment]::NewLine + "Block marker: " + (Join-Path $script:GuardDir 'BLOCKED.json')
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
  $script:SupervisorServiceInstalled = $false
  $script:PendingFile = Join-Path $script:GuardDir 'PENDING.json'
  $script:HealthFile = Join-Path $script:GuardDir 'HEALTHY.json'
  New-Item -ItemType Directory -Path $script:GuardDir -Force | Out-Null
  $logDirectory = Split-Path -Parent $script:LogPath
  if (-not (Test-Path -LiteralPath $logDirectory)) { New-Item -ItemType Directory -Path $logDirectory -Force | Out-Null }

  $headResult = Invoke-Git @('rev-parse', '--verify', 'HEAD')
  if ($headResult.Code -ne 0 -or $headResult.Text -notmatch '^[0-9a-fA-F]{40}$') {
    throw "A valid committed Git HEAD is required for guarded startup. Folder: $($script:RepoRoot) (git exit $($headResult.Code)) $($headResult.Error)"
  }
  $head = $headResult.Text.ToLowerInvariant()
  $branchResult = Invoke-Git @('branch', '--show-current')
  $branch = $branchResult.Text
  if ($branchResult.Code -ne 0 -or $branch -ne 'new-main') {
    throw "Guarded startup is restricted to the new-main worktree (current: '$branch')."
  }

  $blockFile = Join-Path $script:GuardDir 'BLOCKED.json'
  if (Test-Path -LiteralPath $blockFile) {
    $block = Get-Content -LiteralPath $blockFile -Raw | ConvertFrom-Json
    $recoveryOkay = [bool]$block.rollback_succeeded
    if ($block.kse_rollback_attempted) {
      $recoveryOkay = [bool]$block.kse_rollback_succeeded
      if ($block.kse_rollback_succeeded -and -not $block.kse_restored_bundle) {
        # Clearing an unbootstrapped KSE pointer falls back to the Git worktree,
        # so the worktree must also have been restored and verified.
        $recoveryOkay = [bool]$block.rollback_succeeded
      } elseif ($block.kse_rollback_succeeded -and $block.kse_restored_bundle -and
          $block.git_rollback_attempted -and -not $block.rollback_succeeded) {
        $recoveryOkay = $false
      }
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

  # Select an immutable version only from the authenticated supervisor health
  # response. Legacy installs without the service retain the KSE-04A worktree.
  $supervisorServiceName = 'KiraRecoverySupervisor'
  $supervisorExe = Join-Path $env:ProgramFiles 'Kira\KSE\Supervisor\kse-supervisor.exe'
  $script:SupervisorExe = $supervisorExe
  $serviceQuery = & sc.exe query $supervisorServiceName 2>&1
  $serviceQueryExit = $LASTEXITCODE
  if ($serviceQueryExit -eq 0) {
    $script:SupervisorServiceInstalled = $true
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
      $supervisorHealth.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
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
        $activeBundleId -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$' -or
        $activeSourceCommit -notmatch '^[0-9a-f]{40}$'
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
    launch_revision = $launchRevision
    active_bundle_id = $activeBundleId
    branch = $branch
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
    # Windows PowerShell leaves ExitCode empty unless the handle is cached while the process runs.
    $null = $process.Handle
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
      # The owner may close Kira before Qt's first event-loop tick. bootstrap.py
      # records a nonce-bound clean-shutdown marker in that case; do not turn an
      # intentional close into a failed startup or create BLOCKED.json.
      if ($process.ExitCode -eq 0 -and (Test-CleanShutdownNonce $nonce)) {
        Write-GuardLog "STARTUP CANCELLED: Kira closed cleanly before its first Qt health signal (process $($process.Id))."
        Remove-Item -LiteralPath $script:PendingFile -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $script:HealthFile -Force -ErrorAction SilentlyContinue
        exit 0
      }
      $failureReason = "Kira exited with code $($process.ExitCode) before its startup health signal."
      break
    }
    if ((Test-Path -LiteralPath $script:HealthFile) -and (Get-Item -LiteralPath $script:HealthFile).Length -lt 4096) {
      try {
        $health = Get-Content -LiteralPath $script:HealthFile -Raw | ConvertFrom-Json
        if (
          $health.status -eq 'healthy' -and $health.nonce -eq $nonce -and
          $health.revision -eq $launchRevision -and ([int]$health.pid -eq $process.Id -or [int]$health.parent_pid -eq $process.Id)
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
    # A crash during native teardown after the owner closed Kira is not a startup failure.
    $closedFile = Join-Path $script:GuardDir 'CLOSED.txt'
    $closedByUser = (Test-Path -LiteralPath $closedFile) -and (([string](Get-Content -LiteralPath $closedFile -Raw)).Trim() -eq $nonce)
    if ($exitedInWindow -and $process.ExitCode -ne 0 -and -not $closedByUser) {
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
  Invoke-StartupRecovery $failureReason $head $branch
  exit 1
} catch {
  $guardError = $_.Exception.Message + ' [startup_guard.ps1 line ' + $_.InvocationInfo.ScriptLineNumber + ']'
  Write-GuardLog ("GUARD ERROR: " + $_.Exception.GetType().Name + ': ' + $guardError)
  if (
    $head -and $branch -and $script:PendingFile -and
    (
      (Test-Path -LiteralPath $script:PendingFile) -or
      $script:ActiveBundleId -or
      ($script:SupervisorExe -and (Test-Path -LiteralPath $script:SupervisorExe -PathType Leaf))
    )
  ) {
    try {
      if ($process -and -not $process.HasExited) { Stop-ProcessTree $process.Id }
      Invoke-StartupRecovery ("Guard launch/monitor failure: " + $guardError) $head $branch
    } catch {
      Show-GuardMessage ("Startup guard failed and recovery could not complete: " + $_.Exception.Message)
    }
  } else {
    Show-GuardMessage ("Kira's startup guard could not verify a safe launch: " + $guardError + [Environment]::NewLine + "No unverified update will be attempted.")
  }
  exit 1
}
