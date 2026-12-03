param([Parameter(Mandatory=$true)][string]$RepoRoot,[Parameter(Mandatory=$true)][string]$BackupRoot)
$ErrorActionPreference='Stop'
$RepoRoot=[IO.Path]::GetFullPath($RepoRoot); $BackupRoot=[IO.Path]::GetFullPath($BackupRoot)
$stamp=Get-Date -Format 'yyyyMMdd_HHmmss_fff'; $destination=Join-Path $BackupRoot $stamp
New-Item -ItemType Directory -Path $destination -Force | Out-Null
try {
  $head=''; $branch=''; $tracked=@(); $hasGitHead=$false
  if (Test-Path (Join-Path $RepoRoot '.git')) {
    $head=(& git -C $RepoRoot rev-parse HEAD 2>$null | Select-Object -First 1)
    if ($LASTEXITCODE -eq 0 -and $head) {
      $hasGitHead=$true
      $branch=(& git -C $RepoRoot branch --show-current 2>$null | Select-Object -First 1)
      $tracked=@(& git -C $RepoRoot ls-files)
      if ($LASTEXITCODE -ne 0) { throw 'Could not enumerate tracked files.' }
    }
  }
  # Without a committed Git baseline, config-only backup is not a rollback.
  # Snapshot the complete source tree so a first-time ZIP checkout is recoverable.
  $snapshotAllFiles = -not $hasGitHead
  if ($snapshotAllFiles -or $tracked.Count -eq 0) {
    $tracked=@(Get-ChildItem -LiteralPath $RepoRoot -File -Recurse -Force |
      Where-Object { $_.FullName -notmatch '[\\/](\.git|\.venv|\.uvboot|backup_prev|data|cache|models|target|dist|build|__pycache__)[\\/]' } |
      ForEach-Object { $_.FullName.Substring($RepoRoot.Length).TrimStart([char[]]@('\','/')) })
    $snapshotAllFiles=$true
  }
  $extensions=@('.exe','.dll','.pyd','.bat','.ps1','.json','.toml','.yaml','.yml','.ini','.cfg','.conf')
  $candidates=@($tracked | ForEach-Object {
    $source=Join-Path $RepoRoot $_
    if ((Test-Path -LiteralPath $source -PathType Leaf) -and ($snapshotAllFiles -or ($extensions -contains [IO.Path]::GetExtension($source).ToLowerInvariant()))) { Get-Item -LiteralPath $source }
  })
  $backupBytes=($candidates | Measure-Object -Property Length -Sum).Sum
  if ($null -eq $backupBytes) { $backupBytes=0 }
  $rootDrive=[IO.Path]::GetPathRoot($BackupRoot).Substring(0,1)
  $free=(Get-PSDrive -Name $rootDrive -ErrorAction Stop).Free
  if ($free -lt ($backupBytes + 512MB)) { throw "Insufficient space for snapshot: backup needs about $([math]::Ceiling($backupBytes/1MB)) MB plus 512 MB safety margin." }
  $saved=0
  $manifestEntries = New-Object System.Collections.Generic.List[object]
  foreach($relative in $tracked) {
    $source=Join-Path $RepoRoot $relative
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { continue }
    if (-not $snapshotAllFiles -and $extensions -notcontains [IO.Path]::GetExtension($source).ToLowerInvariant()) { continue }
    $target=Join-Path $destination $relative; $parent=Split-Path -Parent $target
    if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
    Copy-Item -LiteralPath $source -Destination $target -Force
    $backupInfo = Get-Item -LiteralPath $target -Force
    if ($backupInfo.PSIsContainer -or (($backupInfo.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
      throw "Backup target is not a regular file: $relative"
    }
    $backupHash = (Get-FileHash -LiteralPath $target -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
    $manifestEntries.Add([pscustomobject]@{
      path = ([string]$relative).Replace('\','/')
      length = [long]$backupInfo.Length
      sha256 = $backupHash
    })
    $saved++
  }
  if ($saved -eq 0) { throw 'No files found; refusing empty snapshot.' }
  [IO.File]::WriteAllText((Join-Path $destination 'PREVIOUS_COMMIT.txt'),$head)
  [IO.File]::WriteAllText((Join-Path $destination 'PREVIOUS_BRANCH.txt'),$branch)
  [IO.File]::WriteAllText((Join-Path $destination 'BACKUP_FILE_COUNT.txt'),[string]$saved)
  [IO.File]::WriteAllText((Join-Path $destination 'UPDATED_COMMIT.txt'),'')
  [IO.File]::WriteAllText((Join-Path $destination 'PRE_UPDATE_STASH.txt'),'')
  [IO.File]::WriteAllText((Join-Path $destination 'UPDATED_BRANCH.txt'),'')
  [IO.File]::WriteAllText((Join-Path $destination 'FULL_SOURCE_SNAPSHOT.txt'),$(if($snapshotAllFiles){'1'}else{'0'}))

  $metadataHashes = [ordered]@{}
  foreach($metadataName in @('PREVIOUS_COMMIT.txt','PREVIOUS_BRANCH.txt','BACKUP_FILE_COUNT.txt','FULL_SOURCE_SNAPSHOT.txt')) {
    $metadataPath = Join-Path $destination $metadataName
    $metadataHashes[$metadataName] = (Get-FileHash -LiteralPath $metadataPath -Algorithm SHA256 -ErrorAction Stop).Hash.ToLowerInvariant()
  }
  $sortedEntries = @($manifestEntries.ToArray() | Sort-Object -Property path)
  $manifest = [ordered]@{
    schema_version = 2
    file_count = $saved
    files = $sortedEntries
    metadata_sha256 = $metadataHashes
  }
  $manifestJson = $manifest | ConvertTo-Json -Depth 6
  # Write the format marker first: an interrupted v2 backup must fail closed, not be treated as legacy.
  [IO.File]::WriteAllText((Join-Path $destination 'BACKUP_FORMAT_VERSION.txt'),'2')
  [IO.File]::WriteAllText(
    (Join-Path $destination 'BACKUP_MANIFEST.json'),
    $manifestJson,
    (New-Object System.Text.UTF8Encoding($false))
  )

  if (-not (Test-Path $BackupRoot)) { New-Item -ItemType Directory -Path $BackupRoot -Force | Out-Null }
  $temp=Join-Path $BackupRoot 'LATEST.tmp'; [IO.File]::WriteAllText($temp,$stamp)
  Move-Item -LiteralPath $temp -Destination (Join-Path $BackupRoot 'LATEST.txt') -Force
  Write-Host "[BACKUP] Saved $saved files to $destination"; exit 0
} catch { Write-Error $_; exit 1 }
