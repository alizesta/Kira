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
  if ($expected -lt 1 -or $expected -gt 100000) { throw 'Backup file count is outside the safe range.' }
  $formatFile=Join-Path $snapshot 'BACKUP_FORMAT_VERSION.txt'
  $formatVersion=1
  if (Test-Path -LiteralPath $formatFile) {
    $formatText=(Get-Content -LiteralPath $formatFile -Raw).Trim()
    if ($formatText -ne '2') { throw 'Unsupported or invalid backup format version.' }
    $formatVersion=2
  }
  $excludedMetadata=@(
    'PREVIOUS_COMMIT.txt','PREVIOUS_BRANCH.txt','BACKUP_FILE_COUNT.txt',
    'UPDATED_COMMIT.txt','UPDATED_BRANCH.txt','FULL_SOURCE_SNAPSHOT.txt',
    'PRE_UPDATE_STASH.txt','BACKUP_FORMAT_VERSION.txt','BACKUP_MANIFEST.json'
  )
  $files=@(Get-ChildItem -LiteralPath $snapshot -File -Recurse -Force | Where-Object { $_.Name -notin $excludedMetadata })
  if ($files.Count -ne $expected) { throw "Backup integrity failed: expected $expected files, found $($files.Count)." }

  if ($formatVersion -eq 2) {
    $snapshotAttributes=[IO.File]::GetAttributes($snapshot)
    if (($snapshotAttributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Backup snapshot root is a reparse point.' }
    $manifestPath=Join-Path $snapshot 'BACKUP_MANIFEST.json'
    if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) { throw 'Version 2 backup manifest is missing.' }
    $manifestAttributes=[IO.File]::GetAttributes($manifestPath)
    if (($manifestAttributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Backup manifest is a reparse point.' }
    try { $manifest=Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json } catch { throw 'Backup manifest is malformed.' }
    if ([int]$manifest.schema_version -ne 2 -or [int]$manifest.file_count -ne $expected) {
      throw 'Backup manifest version or file count does not match the snapshot.'
    }
    $manifestEntries=@($manifest.files)
    if ($manifestEntries.Count -ne $expected) { throw 'Backup manifest entry count is invalid.' }
    $expectedHashes=@{}
    foreach($entry in $manifestEntries) {
      $relative=[string]$entry.path
      $normalized=$relative.Replace('\','/')
      $segments=@($normalized -split '/')
      if (
        [string]::IsNullOrWhiteSpace($normalized) -or
        [IO.Path]::IsPathRooted($normalized) -or
        $normalized -match '^[A-Za-z]:' -or
        ($segments | Where-Object { [string]::IsNullOrWhiteSpace($_) -or $_ -eq '.' -or $_ -eq '..' }).Count -gt 0
      ) { throw 'Backup manifest contains an unsafe relative path.' }
      if ([string]$entry.sha256 -notmatch '^[0-9a-fA-F]{64}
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
 -or $null -eq $entry.length -or [long]$entry.length -lt 0) {
        throw 'Backup manifest contains invalid file metadata.'
      }
      if ($expectedHashes.ContainsKey($normalized)) { throw 'Backup manifest contains a duplicate path.' }
      $backupPath=Join-Path $snapshot ($normalized.Replace('/','\'))
      $backupFull=[IO.Path]::GetFullPath($backupPath)
      $snapshotPrefix=$snapshot.TrimEnd([char[]]@('\','/')) + [IO.Path]::DirectorySeparatorChar
      if (-not $backupFull.StartsWith($snapshotPrefix,[StringComparison]::OrdinalIgnoreCase)) {
        throw 'Backup manifest path escapes the snapshot root.'
      }
      $cursor=$snapshot.TrimEnd([char[]]@('\','/'))
      foreach($segment in $segments) {
        $cursor=Join-Path $cursor $segment
        if (-not (Test-Path -LiteralPath $cursor)) { throw "Backup file is missing: $relative" }
        $attributes=[IO.File]::GetAttributes($cursor)
        if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
          throw "Backup path contains a symbolic link or junction: $relative"
        }
      }
      $backupInfo=Get-Item -LiteralPath $backupFull -Force
      if ($backupInfo.PSIsContainer -or [long]$backupInfo.Length -ne [long]$entry.length) {
        throw "Backup file length does not match its manifest: $relative"
      }
      $actualHash=(Get-FileHash -LiteralPath $backupFull -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
      if ($actualHash -ne ([string]$entry.sha256).ToLowerInvariant()) {
        throw "Backup file hash does not match its manifest: $relative"
      }
      $expectedHashes[$normalized]=$true
    }
    foreach($file in $files) {
      $relative=$file.FullName.Substring($snapshot.Length).TrimStart([char[]]@('\','/')).Replace('\','/')
      if (-not $expectedHashes.ContainsKey($relative)) { throw "Unexpected file in backup snapshot: $relative" }
    }
    if ($expectedHashes.Count -ne $files.Count) { throw 'Backup manifest does not describe the complete snapshot.' }

    foreach($metadataName in @('PREVIOUS_COMMIT.txt','PREVIOUS_BRANCH.txt','BACKUP_FILE_COUNT.txt','FULL_SOURCE_SNAPSHOT.txt')) {
      $metadataPath=Join-Path $snapshot $metadataName
      if (-not (Test-Path -LiteralPath $metadataPath -PathType Leaf)) { throw "Backup metadata is missing: $metadataName" }
      $metadataAttributes=[IO.File]::GetAttributes($metadataPath)
      if (($metadataAttributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw "Backup metadata is a reparse point: $metadataName" }
      $expectedMetadataProperty=$manifest.metadata_sha256.PSObject.Properties[$metadataName]
      if ($null -eq $expectedMetadataProperty -or [string]$expectedMetadataProperty.Value -notmatch '^[0-9a-fA-F]{64}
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
) {
        throw "Backup metadata hash is missing: $metadataName"
      }
      $actualMetadataHash=(Get-FileHash -LiteralPath $metadataPath -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
      if ($actualMetadataHash -ne ([string]$expectedMetadataProperty.Value).ToLowerInvariant()) {
        throw "Backup metadata hash does not match: $metadataName"
      }
    }
  }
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
