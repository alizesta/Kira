[CmdletBinding()]
param(
    [switch]$Apply
)

$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$repoPrefix = $repoRoot.TrimEnd([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
$protectedDirectoryNames = @(
    '.git', '.venv', '.uvboot', 'venv', 'data', 'cache', 'models',
    'backup_prev', 'node_modules', 'attachments', 'Kira Attachments'
)
$cacheDirectoryNames = @(
    '__pycache__', '.pytest_cache', '.mypy_cache', '.ruff_cache', '.tox'
)
$targets = New-Object System.Collections.Generic.List[System.IO.FileSystemInfo]
$pending = New-Object System.Collections.Generic.Stack[string]
$pending.Push($repoRoot)

while ($pending.Count -gt 0) {
    $directory = $pending.Pop()
    foreach ($entry in [IO.Directory]::EnumerateFileSystemEntries($directory)) {
        $item = Get-Item -LiteralPath $entry -Force
        $fullPath = [IO.Path]::GetFullPath($item.FullName)
        if (-not $fullPath.StartsWith($repoPrefix, [StringComparison]::OrdinalIgnoreCase)) {
            throw "Refusing to process a path outside the repository: $fullPath"
        }
        if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            continue
        }
        if ($item.PSIsContainer) {
            if ($protectedDirectoryNames -contains $item.Name) {
                continue
            }
            if ($cacheDirectoryNames -contains $item.Name) {
                $targets.Add($item)
                continue
            }
            $pending.Push($fullPath)
            continue
        }
        if ($item.Extension -in @('.pyc', '.pyo')) {
            $targets.Add($item)
        }
    }
}

$orderedTargets = @($targets | Sort-Object { $_.FullName.Length } -Descending)
if ($orderedTargets.Count -eq 0) {
    Write-Host '[CLEANUP] No disposable Python cache artifacts found.'
    exit 0
}

$files = @($orderedTargets | Where-Object { -not $_.PSIsContainer })
$directories = @($orderedTargets | Where-Object { $_.PSIsContainer })
$bytes = ($files | Measure-Object -Property Length -Sum).Sum
if ($null -eq $bytes) { $bytes = 0 }
Write-Host ("[CLEANUP] Found {0} cache directories and {1} bytecode files ({2:N2} MB)." -f $directories.Count, $files.Count, ($bytes / 1MB))
foreach ($target in $orderedTargets) {
    $relative = $target.FullName.Substring($repoPrefix.Length)
    if ($Apply) {
        if ($target.PSIsContainer) {
            Remove-Item -LiteralPath $target.FullName -Recurse -Force
        } else {
            Remove-Item -LiteralPath $target.FullName -Force
        }
        Write-Host "[REMOVED] $relative"
    } else {
        Write-Host "[PREVIEW] $relative"
    }
}

if (-not $Apply) {
    Write-Host '[DRY RUN] Nothing was deleted. Re-run with -Apply after reviewing the list.'
} else {
    Write-Host '[OK] Safe cache cleanup completed.'
}
