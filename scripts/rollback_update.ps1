param([Parameter(Mandatory=$true)][string]$RepoRoot,[Parameter(Mandatory=$true)][string]$BackupRoot)
$ErrorActionPreference='Stop'
try {
  $RepoRoot=[IO.Path]::GetFullPath($RepoRoot); $BackupRoot=[IO.Path]::GetFullPath($BackupRoot)
  $latestFile=Join-Path $BackupRoot 'LATEST.txt'
  if (-not (Test-Path -LiteralPath $latestFile)) { throw 'No rollback snapshot found.' }
  $stamp=(Get-Content -LiteralPath $latestFile -Raw).Trim()
  if ($stamp -notmatch '^\d{8}_\d{6}_\d{3}$') { throw 'Latest backup pointer is invalid.' }
  $snapshot=Join-Path $BackupRoot $stamp; $countFile=Join-Path $snapshot 'BACKUP_FILE_COUNT.txt'
  if (-not (Test-Path -LiteralPath $countFile)) { throw 'Latest backup is incomplete.' }
  $expected=[int](Get-Content -LiteralPath $countFile -Raw)
  $files=@(Get-ChildItem -LiteralPath $snapshot -File -Recurse | Where-Object { $_.Name -notin @('PREVIOUS_COMMIT.txt','PREVIOUS_BRANCH.txt','BACKUP_FILE_COUNT.txt','UPDATED_COMMIT.txt','UPDATED_BRANCH.txt','FULL_SOURCE_SNAPSHOT.txt','PRE_UPDATE_STASH.txt') })
  if ($files.Count -ne $expected) { throw "Backup integrity failed: expected $expected files, found $($files.Count)." }
  $previousHead=(Get-Content -LiteralPath (Join-Path $snapshot 'PREVIOUS_COMMIT.txt') -Raw).Trim()
  $previousBranch=(Get-Content -LiteralPath (Join-Path $snapshot 'PREVIOUS_BRANCH.txt') -Raw).Trim()
  $updatedCommitFile=Join-Path $snapshot 'UPDATED_COMMIT.txt'
  $expectedCurrentHead=if (Test-Path -LiteralPath $updatedCommitFile) { (Get-Content -LiteralPath $updatedCommitFile -Raw).Trim() } else { '' }
  $updatedBranchFile=Join-Path $snapshot 'UPDATED_BRANCH.txt'
  $expectedCurrentBranch=if (Test-Path -LiteralPath $updatedBranchFile) { (Get-Content -LiteralPath $updatedBranchFile -Raw).Trim() } else { '' }
  $fullSourceSnapshot=if (Test-Path -LiteralPath (Join-Path $snapshot 'FULL_SOURCE_SNAPSHOT.txt')) { (Get-Content -LiteralPath (Join-Path $snapshot 'FULL_SOURCE_SNAPSHOT.txt') -Raw).Trim() } else { '0' }
  $stashFile=Join-Path $snapshot 'PRE_UPDATE_STASH.txt'
  $preservedStash=if (Test-Path -LiteralPath $stashFile) { (Get-Content -LiteralPath $stashFile -Raw).Trim() } else { '' }
  if ($previousHead) {
    $currentBranch=(& git -C $RepoRoot branch --show-current 2>$null | Select-Object -First 1)
    if ($LASTEXITCODE -ne 0) { throw 'Git unavailable; source revision cannot be restored safely.' }
    if ($expectedCurrentBranch) {
      if ($currentBranch -ne $expectedCurrentBranch) { throw "Current branch '$currentBranch' differs from the recorded update branch '$expectedCurrentBranch'." }
    } elseif ($currentBranch -ne $previousBranch) {
      throw "Current branch '$currentBranch' differs from backed-up '$previousBranch' and no update branch was recorded."
    }
    $currentHead=(& git -C $RepoRoot rev-parse HEAD 2>$null | Select-Object -First 1)
    if ($LASTEXITCODE -ne 0) { throw 'Could not read current Git revision.' }
    if ($expectedCurrentHead) {
      if ($currentHead -ne $expectedCurrentHead) { throw "Current HEAD '$currentHead' is not the update revision '$expectedCurrentHead'; refusing to discard later commits." }
    } elseif ($currentHead -ne $previousHead) {
      throw 'The update revision was not recorded and HEAD has moved; refusing an unsafe rollback.'
    }
    & git -C $RepoRoot diff --quiet
    if ($LASTEXITCODE -ne 0) { throw 'Working tree has uncommitted changes; rollback stopped.' }
    & git -C $RepoRoot diff --cached --quiet
    if ($LASTEXITCODE -ne 0) { throw 'Index has staged changes; rollback stopped.' }
    & git -C $RepoRoot reset --hard $previousHead
    if ($LASTEXITCODE -ne 0) { throw 'Could not restore previous Git revision.' }
  } else {
    if ($fullSourceSnapshot -ne '1') { throw 'No previous Git commit exists and the backup is not a complete source snapshot; refusing a partial rollback.' }
    if (-not $expectedCurrentHead -or -not $expectedCurrentBranch) { throw 'First-checkout rollback metadata is incomplete; refusing an unsafe restore.' }
    $currentBranch=(& git -C $RepoRoot branch --show-current 2>$null | Select-Object -First 1)
    if ($LASTEXITCODE -ne 0 -or $currentBranch -ne $expectedCurrentBranch) { throw 'Current branch differs from the recorded first-checkout update branch.' }
    $currentHead=(& git -C $RepoRoot rev-parse HEAD 2>$null | Select-Object -First 1)
    if ($LASTEXITCODE -ne 0 -or $currentHead -ne $expectedCurrentHead) { throw 'Current HEAD differs from the recorded first-checkout update; refusing to remove later commits.' }
    & git -C $RepoRoot diff --quiet
    if ($LASTEXITCODE -ne 0) { throw 'Working tree has uncommitted changes; rollback stopped.' }
    & git -C $RepoRoot diff --cached --quiet
    if ($LASTEXITCODE -ne 0) { throw 'Index has staged changes; rollback stopped.' }

    # There is no prior Git tree to reset to. Remove only files tracked by the
    # new checkout that were not present in the complete pre-update snapshot.
    $savedPaths=@{}
    foreach($file in $files) {
      $relative=$file.FullName.Substring($snapshot.Length).TrimStart([char[]]@('\','/')).Replace('\','/')
      $savedPaths[$relative]=$true
    }
    $trackedAfter=@(& git -C $RepoRoot ls-files)
    if ($LASTEXITCODE -ne 0) { throw 'Could not enumerate first-checkout tracked files.' }
    foreach($relative in $trackedAfter) {
      $relativePath=$relative.Replace('\','/')
      if (-not $savedPaths.ContainsKey($relativePath)) {
        $target=Join-Path $RepoRoot $relative
        if (Test-Path -LiteralPath $target -PathType Leaf) { Remove-Item -LiteralPath $target -Force }
      }
    }
  }
  foreach($file in $files) {
    $relative=$file.FullName.Substring($snapshot.Length).TrimStart([char[]]@('\','/'))
    $target=Join-Path $RepoRoot $relative; $parent=Split-Path -Parent $target
    if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    Copy-Item -LiteralPath $file.FullName -Destination $target -Force
  }
  if ($previousHead) { Write-Host "[ROLLBACK] Restored revision and $expected files from $stamp." } else { Write-Host "[ROLLBACK] Restored complete pre-Git source snapshot and $expected files from $stamp; current branch remains $expectedCurrentBranch." }
  if ($preservedStash) {
    Write-Host "[STASH] Your pre-update changes remain safely stashed at $preservedStash."
    Write-Host "[STASH] Review them before restoring with: git stash apply $preservedStash"
  }
  exit 0
} catch { Write-Error $_; exit 1 }
