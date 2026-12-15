param(
    [string]$UiRoot = (Join-Path (Split-Path -Parent $PSScriptRoot) "ui")
)

$ErrorActionPreference = "Stop"
$UiRoot = [System.IO.Path]::GetFullPath($UiRoot)
$manifestFiles = @("package-lock.json", ".npmrc", ".nvmrc")

Push-Location $UiRoot
try {
    foreach ($file in $manifestFiles) {
        if (-not (Test-Path -LiteralPath (Join-Path $UiRoot $file) -PathType Leaf)) {
            throw "Required npm dependency input is missing: $file"
        }
    }

    $nodeVersion = (& node --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $nodeVersion) {
        throw "Node.js is unavailable. Install the version pinned in ui/.nvmrc."
    }

    $npmVersion = (& npm --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $npmVersion) {
        throw "npm is unavailable."
    }

    $package = Get-Content -Raw -LiteralPath (Join-Path $UiRoot "package.json") | ConvertFrom-Json
    $dependencyContract = [ordered]@{
        packageManager = $package.packageManager
        engines = $package.engines
        workspaces = $package.workspaces
        dependencies = $package.dependencies
        devDependencies = $package.devDependencies
        optionalDependencies = $package.optionalDependencies
        peerDependencies = $package.peerDependencies
        overrides = $package.overrides
    }
    $contractJson = ConvertTo-Json -InputObject $dependencyContract -Depth 100 -Compress
    $contractSha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $contractDigest = [BitConverter]::ToString(
            $contractSha.ComputeHash([System.Text.Encoding]::UTF8.GetBytes($contractJson))
        ).Replace("-", "").ToLowerInvariant()
    }
    finally {
        $contractSha.Dispose()
    }

    $parts = foreach ($file in $manifestFiles) {
        $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $UiRoot $file)).Hash
        "$file=$digest"
    }
    $newline = [Environment]::NewLine
    $material = (($parts -join $newline) + $newline + "dependency-contract=$contractDigest" + $newline + "node=$nodeVersion" + $newline + "npm=$npmVersion" + $newline + "arch=$env:PROCESSOR_ARCHITECTURE")
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $expected = [BitConverter]::ToString(
            $sha.ComputeHash([System.Text.Encoding]::UTF8.GetBytes($material))
        ).Replace("-", "").ToLowerInvariant()
    }
    finally {
        $sha.Dispose()
    }

    $nodeModules = Join-Path $UiRoot "node_modules"
    $stamp = Join-Path $nodeModules ".kira-install-state"
    $required = @(
        (Join-Path $nodeModules ".bin\vite.cmd"),
        (Join-Path $nodeModules ".bin\tauri.cmd")
    )

    $stateMatches = $false
    if ((Test-Path -LiteralPath $stamp -PathType Leaf) -and
        (Test-Path -LiteralPath $nodeModules -PathType Container)) {
        $actual = [System.IO.File]::ReadAllText($stamp).Trim()
        $stateMatches = ($actual -eq $expected)
        foreach ($item in $required) {
            if (-not (Test-Path -LiteralPath $item -PathType Leaf)) {
                $stateMatches = $false
                break
            }
        }
    }

    if ($stateMatches) {
        Write-Host "[UI] Dependency lock/runtime unchanged; reusing node_modules."
        exit 0
    }

    Write-Host "[UI] Dependency inputs changed or install is incomplete; running npm ci once."
    & npm ci --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) {
        throw "npm ci failed with exit code $LASTEXITCODE."
    }

    foreach ($item in $required) {
        if (-not (Test-Path -LiteralPath $item -PathType Leaf)) {
            throw "npm ci completed but a required tool is missing: $item"
        }
    }

    $stampTemp = "$stamp.tmp"
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($stampTemp, $expected, $utf8)
    Move-Item -LiteralPath $stampTemp -Destination $stamp -Force
    Write-Host "[UI] Dependency installation verified and fingerprint saved."
}
catch {
    Write-Error $_
    exit 1
}
finally {
    Pop-Location
}
