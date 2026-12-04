[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)]
    [ValidatePattern('^[0-9a-fA-F]{64}$')]
    [string]$ExpectedCurrentSha256,

    [Parameter(Mandatory=$true)]
    [Alias('NewRecoveryManifestSha256')]
    [ValidatePattern('^[0-9a-fA-F]{64}$')]
    [string]$NewRecoveryTrustPolicySha256,

    [Parameter(Mandatory=$true)]
    [string]$NewRecoveryTrustPolicyPath
)

$ErrorActionPreference = 'Stop'
$ServiceName = 'KiraRecoverySupervisor'
$AuditRoot = Join-Path $env:ProgramData 'KiraKSE\Recovery\Audit'
$TrustAnchor = Join-Path $AuditRoot 'recovery-manifest.sha256'
$TrustPolicy = Join-Path $AuditRoot 'recovery-trust-policy.json'
$SupervisorExe = Join-Path $env:ProgramFiles 'Kira\KSE\Supervisor\kse-supervisor.exe'

function Assert-Administrator {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Run trust-policy rotation from an elevated PowerShell session.'
    }
}

function Assert-TrustPolicy([byte[]]$Bytes) {
    if ($Bytes.Length -le 0 -or $Bytes.Length -gt 65536) {
        throw 'Recovery trust policy must be between 1 and 65536 bytes.'
    }
    $text = [Text.Encoding]::UTF8.GetString($Bytes)
    $policy = $text | ConvertFrom-Json -ErrorAction Stop
    $requiredRoot = @('channel_floors', 'keys', 'minimum_supervisor_version', 'policy_id', 'revoked_key_ids', 'schema_version')
    $actualRoot = @($policy.PSObject.Properties.Name)
    if ($actualRoot.Count -ne $requiredRoot.Count -or
        @($requiredRoot | Where-Object { $_ -notin $actualRoot }).Count -ne 0) {
        throw 'Recovery trust policy root fields are incomplete or unexpected.'
    }
    if ($policy.schema_version -cne '1.0' -or $policy.policy_id -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$') {
        throw 'Recovery trust policy identity or schema version is invalid.'
    }
    if ($policy.minimum_supervisor_version -notmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9]*)
        throw 'Recovery trust policy minimum supervisor version is invalid.'
    }
    $keys = @($policy.keys)
    if ($keys.Count -lt 1 -or $keys.Count -gt 32) {
        throw 'Recovery trust policy must contain 1..32 trusted keys.'
    }
    $keyIds = @()
    foreach ($key in $keys) {
        $requiredKey = @('channels', 'key_id', 'public_key_hex')
        $actualKey = @($key.PSObject.Properties.Name)
        if ($actualKey.Count -ne $requiredKey.Count -or
            @($requiredKey | Where-Object { $_ -notin $actualKey }).Count -ne 0) {
            throw 'Recovery trust key fields are incomplete or unexpected.'
        }
        if ($key.key_id -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$' -or
            $key.public_key_hex -notmatch '^[0-9a-fA-F]{64}$') {
            throw 'Recovery trust key ID or Ed25519 public key is malformed.'
        }
        if ($keyIds -contains $key.key_id.ToLowerInvariant()) {
            throw 'Recovery trust policy contains a duplicate key ID.'
        }
        $keyIds += $key.key_id.ToLowerInvariant()
        $channels = @($key.channels)
        if ($channels.Count -lt 1 -or $channels.Count -gt 3 -or
            @($channels | Where-Object { $_ -notin @('stable', 'preview', 'recovery') }).Count -gt 0 -or
            @($channels | Select-Object -Unique).Count -ne $channels.Count) {
            throw 'Recovery trusted key has an invalid channel allowlist.'
        }
    }
    $floors = @($policy.channel_floors)
    if ($floors.Count -ne 3) { throw 'Trust policy must define stable, preview and recovery sequence floors.' }
    $floorChannels = @()
    foreach ($floor in $floors) {
        $requiredFloor = @('channel', 'minimum_release_version', 'minimum_sequence')
        $actualFloor = @($floor.PSObject.Properties.Name)
        if ($actualFloor.Count -ne $requiredFloor.Count -or
            @($requiredFloor | Where-Object { $_ -notin $actualFloor }).Count -ne 0) {
            throw 'Recovery channel floor fields are incomplete or unexpected.'
        }
        if ($floor.channel -notin @('stable', 'preview', 'recovery') -or
            $floor.minimum_sequence -is [bool] -or
            ($floor.minimum_sequence -isnot [int] -and $floor.minimum_sequence -isnot [long]) -or
            [long]$floor.minimum_sequence -lt 1 -or
            $floor.minimum_release_version -notmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)
            throw 'Recovery channel floor is invalid.'
        }
        $floorChannels += $floor.channel
    }
    $revoked = @($policy.revoked_key_ids)
    if ($revoked.Count -gt 32 -or
        @($revoked | Where-Object { $_ -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}
}

function Set-TrustAnchorBytes([string]$Digest) {
    $stream = [IO.File]::Open(
        $TrustAnchor,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Digest)
        $stream.SetLength(0)
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

function Set-TrustPolicyBytes([byte[]]$Bytes) {
    $stream = [IO.File]::Open(
        $TrustPolicy,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $stream.SetLength(0)
        $stream.Write($Bytes, 0, $Bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

Assert-Administrator
if (-not (Test-Path -LiteralPath $TrustAnchor -PathType Leaf)) {
    throw "Protected recovery trust anchor is missing: $TrustAnchor"
}
if (-not (Test-Path -LiteralPath $TrustPolicy -PathType Leaf)) {
    throw "Protected recovery trust policy is missing: $TrustPolicy"
}
if (-not (Test-Path -LiteralPath $SupervisorExe -PathType Leaf)) {
    throw "KSE supervisor binary is missing: $SupervisorExe"
}

foreach ($path in @($TrustAnchor, $TrustPolicy, $NewRecoveryTrustPolicyPath)) {
    $attributes = [IO.File]::GetAttributes($path)
    if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
        ($attributes -band [IO.FileAttributes]::Directory) -ne 0) {
        throw "Trust-policy files must be regular, non-reparse files: $path"
    }
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$oldPolicyBytes = [IO.File]::ReadAllBytes($TrustPolicy)
$oldPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($oldPolicyHash, $oldDigest, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current protected trust policy does not match its pinned digest; refusing rotation.'
}
Assert-TrustPolicy $oldPolicyBytes

$newPolicyPath = (Resolve-Path -LiteralPath $NewRecoveryTrustPolicyPath).Path
$newPolicyItem = Get-Item -LiteralPath $newPolicyPath -Force
if ($newPolicyItem.Length -le 0 -or $newPolicyItem.Length -gt 65536) {
    throw 'New recovery trust policy must be between 1 and 65536 bytes.'
}
$newPolicyBytes = [IO.File]::ReadAllBytes($newPolicyPath)
Assert-TrustPolicy $newPolicyBytes
$newPolicyHash = (Get-FileHash -LiteralPath $newPolicyPath -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($newPolicyHash, $NewRecoveryTrustPolicySha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'New trust-policy bytes do not match NewRecoveryTrustPolicySha256.'
}

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-policy rotation.'
}

$policyChanged = $false
$anchorChanged = $false
try {
    Stop-Service -Name $ServiceName -Force
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(30)
    )

    Set-TrustPolicyBytes $newPolicyBytes
    $policyChanged = $true
    Set-TrustAnchorBytes $newPolicyHash
    $anchorChanged = $true

    Start-Service -Name $ServiceName
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Running,
        [TimeSpan]::FromSeconds(30)
    )

    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'Supervisor health check failed after trust-policy rotation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if (
        $health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('Reported', 'EMPTY')
    ) {
        throw 'Supervisor did not accept the rotated trust policy under the expected fail-closed profile.'
    }

    Write-Output 'KSE release trust policy rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($policyChanged -or $anchorChanged) {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Stop-Service -Name $ServiceName -Force
                $service = Get-Service -Name $ServiceName
                $service.WaitForStatus(
                    [System.ServiceProcess.ServiceControllerStatus]::Stopped,
                    [TimeSpan]::FromSeconds(30)
                )
            }
            if ($policyChanged) { Set-TrustPolicyBytes $oldPolicyBytes }
            if ($anchorChanged) { Set-TrustAnchorBytes $oldDigest }
            Start-Service -Name $ServiceName
            $service = Get-Service -Name $ServiceName
            $service.WaitForStatus(
                [System.ServiceProcess.ServiceControllerStatus]::Running,
                [TimeSpan]::FromSeconds(30)
            )
        } catch {
            throw "Trust-policy rotation failed and automatic restoration also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
            }
        } catch {
            # Preserve the original rotation error; service state is reported below.
        }
    }
    throw $rotationError
}
 }).Count -gt 0) {
        throw 'Recovery key revocation list is invalid.'
    }
    $revokedIds = @()
    foreach ($keyId in $revoked) {
        $normalized = ([string]$keyId).ToLowerInvariant()
        if ($revokedIds -contains $normalized) {
            throw 'Recovery trust policy contains duplicate revoked key IDs.'
        }
        $revokedIds += $normalized
    }
}

function Set-TrustAnchorBytes([string]$Digest) {
    $stream = [IO.File]::Open(
        $TrustAnchor,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Digest)
        $stream.SetLength(0)
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

function Set-TrustPolicyBytes([byte[]]$Bytes) {
    $stream = [IO.File]::Open(
        $TrustPolicy,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $stream.SetLength(0)
        $stream.Write($Bytes, 0, $Bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

Assert-Administrator
if (-not (Test-Path -LiteralPath $TrustAnchor -PathType Leaf)) {
    throw "Protected recovery trust anchor is missing: $TrustAnchor"
}
if (-not (Test-Path -LiteralPath $TrustPolicy -PathType Leaf)) {
    throw "Protected recovery trust policy is missing: $TrustPolicy"
}
if (-not (Test-Path -LiteralPath $SupervisorExe -PathType Leaf)) {
    throw "KSE supervisor binary is missing: $SupervisorExe"
}

foreach ($path in @($TrustAnchor, $TrustPolicy, $NewRecoveryTrustPolicyPath)) {
    $attributes = [IO.File]::GetAttributes($path)
    if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
        ($attributes -band [IO.FileAttributes]::Directory) -ne 0) {
        throw "Trust-policy files must be regular, non-reparse files: $path"
    }
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$oldPolicyBytes = [IO.File]::ReadAllBytes($TrustPolicy)
$oldPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($oldPolicyHash, $oldDigest, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current protected trust policy does not match its pinned digest; refusing rotation.'
}
Assert-TrustPolicy $oldPolicyBytes

$newPolicyPath = (Resolve-Path -LiteralPath $NewRecoveryTrustPolicyPath).Path
$newPolicyItem = Get-Item -LiteralPath $newPolicyPath -Force
if ($newPolicyItem.Length -le 0 -or $newPolicyItem.Length -gt 65536) {
    throw 'New recovery trust policy must be between 1 and 65536 bytes.'
}
$newPolicyBytes = [IO.File]::ReadAllBytes($newPolicyPath)
Assert-TrustPolicy $newPolicyBytes
$newPolicyHash = (Get-FileHash -LiteralPath $newPolicyPath -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($newPolicyHash, $NewRecoveryTrustPolicySha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'New trust-policy bytes do not match NewRecoveryTrustPolicySha256.'
}

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-policy rotation.'
}

$policyChanged = $false
$anchorChanged = $false
try {
    Stop-Service -Name $ServiceName -Force
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(30)
    )

    Set-TrustPolicyBytes $newPolicyBytes
    $policyChanged = $true
    Set-TrustAnchorBytes $newPolicyHash
    $anchorChanged = $true

    Start-Service -Name $ServiceName
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Running,
        [TimeSpan]::FromSeconds(30)
    )

    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'Supervisor health check failed after trust-policy rotation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if (
        $health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('Reported', 'EMPTY')
    ) {
        throw 'Supervisor did not accept the rotated trust policy under the expected fail-closed profile.'
    }

    Write-Output 'KSE release trust policy rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($policyChanged -or $anchorChanged) {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Stop-Service -Name $ServiceName -Force
                $service = Get-Service -Name $ServiceName
                $service.WaitForStatus(
                    [System.ServiceProcess.ServiceControllerStatus]::Stopped,
                    [TimeSpan]::FromSeconds(30)
                )
            }
            if ($policyChanged) { Set-TrustPolicyBytes $oldPolicyBytes }
            if ($anchorChanged) { Set-TrustAnchorBytes $oldDigest }
            Start-Service -Name $ServiceName
            $service = Get-Service -Name $ServiceName
            $service.WaitForStatus(
                [System.ServiceProcess.ServiceControllerStatus]::Running,
                [TimeSpan]::FromSeconds(30)
            )
        } catch {
            throw "Trust-policy rotation failed and automatic restoration also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
            }
        } catch {
            # Preserve the original rotation error; service state is reported below.
        }
    }
    throw $rotationError
}
 -or
            $floorChannels -contains $floor.channel) {
            throw 'Recovery channel floor is invalid.'
        }
        $floorChannels += $floor.channel
    }
    $revoked = @($policy.revoked_key_ids)
    if ($revoked.Count -gt 32 -or
        @($revoked | Where-Object { $_ -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}
}

function Set-TrustAnchorBytes([string]$Digest) {
    $stream = [IO.File]::Open(
        $TrustAnchor,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Digest)
        $stream.SetLength(0)
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

function Set-TrustPolicyBytes([byte[]]$Bytes) {
    $stream = [IO.File]::Open(
        $TrustPolicy,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $stream.SetLength(0)
        $stream.Write($Bytes, 0, $Bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

Assert-Administrator
if (-not (Test-Path -LiteralPath $TrustAnchor -PathType Leaf)) {
    throw "Protected recovery trust anchor is missing: $TrustAnchor"
}
if (-not (Test-Path -LiteralPath $TrustPolicy -PathType Leaf)) {
    throw "Protected recovery trust policy is missing: $TrustPolicy"
}
if (-not (Test-Path -LiteralPath $SupervisorExe -PathType Leaf)) {
    throw "KSE supervisor binary is missing: $SupervisorExe"
}

foreach ($path in @($TrustAnchor, $TrustPolicy, $NewRecoveryTrustPolicyPath)) {
    $attributes = [IO.File]::GetAttributes($path)
    if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
        ($attributes -band [IO.FileAttributes]::Directory) -ne 0) {
        throw "Trust-policy files must be regular, non-reparse files: $path"
    }
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$oldPolicyBytes = [IO.File]::ReadAllBytes($TrustPolicy)
$oldPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($oldPolicyHash, $oldDigest, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current protected trust policy does not match its pinned digest; refusing rotation.'
}
Assert-TrustPolicy $oldPolicyBytes

$newPolicyPath = (Resolve-Path -LiteralPath $NewRecoveryTrustPolicyPath).Path
$newPolicyItem = Get-Item -LiteralPath $newPolicyPath -Force
if ($newPolicyItem.Length -le 0 -or $newPolicyItem.Length -gt 65536) {
    throw 'New recovery trust policy must be between 1 and 65536 bytes.'
}
$newPolicyBytes = [IO.File]::ReadAllBytes($newPolicyPath)
Assert-TrustPolicy $newPolicyBytes
$newPolicyHash = (Get-FileHash -LiteralPath $newPolicyPath -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($newPolicyHash, $NewRecoveryTrustPolicySha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'New trust-policy bytes do not match NewRecoveryTrustPolicySha256.'
}

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-policy rotation.'
}

$policyChanged = $false
$anchorChanged = $false
try {
    Stop-Service -Name $ServiceName -Force
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(30)
    )

    Set-TrustPolicyBytes $newPolicyBytes
    $policyChanged = $true
    Set-TrustAnchorBytes $newPolicyHash
    $anchorChanged = $true

    Start-Service -Name $ServiceName
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Running,
        [TimeSpan]::FromSeconds(30)
    )

    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'Supervisor health check failed after trust-policy rotation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if (
        $health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('Reported', 'EMPTY')
    ) {
        throw 'Supervisor did not accept the rotated trust policy under the expected fail-closed profile.'
    }

    Write-Output 'KSE release trust policy rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($policyChanged -or $anchorChanged) {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Stop-Service -Name $ServiceName -Force
                $service = Get-Service -Name $ServiceName
                $service.WaitForStatus(
                    [System.ServiceProcess.ServiceControllerStatus]::Stopped,
                    [TimeSpan]::FromSeconds(30)
                )
            }
            if ($policyChanged) { Set-TrustPolicyBytes $oldPolicyBytes }
            if ($anchorChanged) { Set-TrustAnchorBytes $oldDigest }
            Start-Service -Name $ServiceName
            $service = Get-Service -Name $ServiceName
            $service.WaitForStatus(
                [System.ServiceProcess.ServiceControllerStatus]::Running,
                [TimeSpan]::FromSeconds(30)
            )
        } catch {
            throw "Trust-policy rotation failed and automatic restoration also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
            }
        } catch {
            # Preserve the original rotation error; service state is reported below.
        }
    }
    throw $rotationError
}
 }).Count -gt 0) {
        throw 'Recovery key revocation list is invalid.'
    }
    $revokedIds = @()
    foreach ($keyId in $revoked) {
        $normalized = ([string]$keyId).ToLowerInvariant()
        if ($revokedIds -contains $normalized) {
            throw 'Recovery trust policy contains duplicate revoked key IDs.'
        }
        $revokedIds += $normalized
    }
}

function Set-TrustAnchorBytes([string]$Digest) {
    $stream = [IO.File]::Open(
        $TrustAnchor,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Digest)
        $stream.SetLength(0)
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

function Set-TrustPolicyBytes([byte[]]$Bytes) {
    $stream = [IO.File]::Open(
        $TrustPolicy,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $stream.SetLength(0)
        $stream.Write($Bytes, 0, $Bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

Assert-Administrator
if (-not (Test-Path -LiteralPath $TrustAnchor -PathType Leaf)) {
    throw "Protected recovery trust anchor is missing: $TrustAnchor"
}
if (-not (Test-Path -LiteralPath $TrustPolicy -PathType Leaf)) {
    throw "Protected recovery trust policy is missing: $TrustPolicy"
}
if (-not (Test-Path -LiteralPath $SupervisorExe -PathType Leaf)) {
    throw "KSE supervisor binary is missing: $SupervisorExe"
}

foreach ($path in @($TrustAnchor, $TrustPolicy, $NewRecoveryTrustPolicyPath)) {
    $attributes = [IO.File]::GetAttributes($path)
    if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
        ($attributes -band [IO.FileAttributes]::Directory) -ne 0) {
        throw "Trust-policy files must be regular, non-reparse files: $path"
    }
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$oldPolicyBytes = [IO.File]::ReadAllBytes($TrustPolicy)
$oldPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($oldPolicyHash, $oldDigest, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current protected trust policy does not match its pinned digest; refusing rotation.'
}
Assert-TrustPolicy $oldPolicyBytes

$newPolicyPath = (Resolve-Path -LiteralPath $NewRecoveryTrustPolicyPath).Path
$newPolicyItem = Get-Item -LiteralPath $newPolicyPath -Force
if ($newPolicyItem.Length -le 0 -or $newPolicyItem.Length -gt 65536) {
    throw 'New recovery trust policy must be between 1 and 65536 bytes.'
}
$newPolicyBytes = [IO.File]::ReadAllBytes($newPolicyPath)
Assert-TrustPolicy $newPolicyBytes
$newPolicyHash = (Get-FileHash -LiteralPath $newPolicyPath -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($newPolicyHash, $NewRecoveryTrustPolicySha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'New trust-policy bytes do not match NewRecoveryTrustPolicySha256.'
}

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-policy rotation.'
}

$policyChanged = $false
$anchorChanged = $false
try {
    Stop-Service -Name $ServiceName -Force
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(30)
    )

    Set-TrustPolicyBytes $newPolicyBytes
    $policyChanged = $true
    Set-TrustAnchorBytes $newPolicyHash
    $anchorChanged = $true

    Start-Service -Name $ServiceName
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Running,
        [TimeSpan]::FromSeconds(30)
    )

    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'Supervisor health check failed after trust-policy rotation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if (
        $health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('Reported', 'EMPTY')
    ) {
        throw 'Supervisor did not accept the rotated trust policy under the expected fail-closed profile.'
    }

    Write-Output 'KSE release trust policy rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($policyChanged -or $anchorChanged) {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Stop-Service -Name $ServiceName -Force
                $service = Get-Service -Name $ServiceName
                $service.WaitForStatus(
                    [System.ServiceProcess.ServiceControllerStatus]::Stopped,
                    [TimeSpan]::FromSeconds(30)
                )
            }
            if ($policyChanged) { Set-TrustPolicyBytes $oldPolicyBytes }
            if ($anchorChanged) { Set-TrustAnchorBytes $oldDigest }
            Start-Service -Name $ServiceName
            $service = Get-Service -Name $ServiceName
            $service.WaitForStatus(
                [System.ServiceProcess.ServiceControllerStatus]::Running,
                [TimeSpan]::FromSeconds(30)
            )
        } catch {
            throw "Trust-policy rotation failed and automatic restoration also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
            }
        } catch {
            # Preserve the original rotation error; service state is reported below.
        }
    }
    throw $rotationError
}
) {
        throw 'Recovery trust policy minimum supervisor version is invalid.'
    }
    $keys = @($policy.keys)
    if ($keys.Count -lt 1 -or $keys.Count -gt 32) {
        throw 'Recovery trust policy must contain 1..32 trusted keys.'
    }
    $keyIds = @()
    foreach ($key in $keys) {
        $requiredKey = @('channels', 'key_id', 'public_key_hex')
        $actualKey = @($key.PSObject.Properties.Name)
        if ($actualKey.Count -ne $requiredKey.Count -or
            @($requiredKey | Where-Object { $_ -notin $actualKey }).Count -ne 0) {
            throw 'Recovery trust key fields are incomplete or unexpected.'
        }
        if ($key.key_id -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$' -or
            $key.public_key_hex -notmatch '^[0-9a-fA-F]{64}$') {
            throw 'Recovery trust key ID or Ed25519 public key is malformed.'
        }
        if ($keyIds -contains $key.key_id.ToLowerInvariant()) {
            throw 'Recovery trust policy contains a duplicate key ID.'
        }
        $keyIds += $key.key_id.ToLowerInvariant()
        $channels = @($key.channels)
        if ($channels.Count -lt 1 -or $channels.Count -gt 3 -or
            @($channels | Where-Object { $_ -notin @('stable', 'preview', 'recovery') }).Count -gt 0 -or
            @($channels | Select-Object -Unique).Count -ne $channels.Count) {
            throw 'Recovery trusted key has an invalid channel allowlist.'
        }
    }
    $floors = @($policy.channel_floors)
    if ($floors.Count -ne 3) { throw 'Trust policy must define stable, preview and recovery sequence floors.' }
    $floorChannels = @()
    foreach ($floor in $floors) {
        $requiredFloor = @('channel', 'minimum_release_version', 'minimum_sequence')
        $actualFloor = @($floor.PSObject.Properties.Name)
        if ($actualFloor.Count -ne $requiredFloor.Count -or
            @($requiredFloor | Where-Object { $_ -notin $actualFloor }).Count -ne 0) {
            throw 'Recovery channel floor fields are incomplete or unexpected.'
        }
        if ($floor.channel -notin @('stable', 'preview', 'recovery') -or
            $floor.minimum_sequence -is [bool] -or
            ($floor.minimum_sequence -isnot [int] -and $floor.minimum_sequence -isnot [long]) -or
            [long]$floor.minimum_sequence -lt 1 -or
            $floor.minimum_release_version -notmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)
            throw 'Recovery channel floor is invalid.'
        }
        $floorChannels += $floor.channel
    }
    $revoked = @($policy.revoked_key_ids)
    if ($revoked.Count -gt 32 -or
        @($revoked | Where-Object { $_ -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}
}

function Set-TrustAnchorBytes([string]$Digest) {
    $stream = [IO.File]::Open(
        $TrustAnchor,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Digest)
        $stream.SetLength(0)
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

function Set-TrustPolicyBytes([byte[]]$Bytes) {
    $stream = [IO.File]::Open(
        $TrustPolicy,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $stream.SetLength(0)
        $stream.Write($Bytes, 0, $Bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

Assert-Administrator
if (-not (Test-Path -LiteralPath $TrustAnchor -PathType Leaf)) {
    throw "Protected recovery trust anchor is missing: $TrustAnchor"
}
if (-not (Test-Path -LiteralPath $TrustPolicy -PathType Leaf)) {
    throw "Protected recovery trust policy is missing: $TrustPolicy"
}
if (-not (Test-Path -LiteralPath $SupervisorExe -PathType Leaf)) {
    throw "KSE supervisor binary is missing: $SupervisorExe"
}

foreach ($path in @($TrustAnchor, $TrustPolicy, $NewRecoveryTrustPolicyPath)) {
    $attributes = [IO.File]::GetAttributes($path)
    if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
        ($attributes -band [IO.FileAttributes]::Directory) -ne 0) {
        throw "Trust-policy files must be regular, non-reparse files: $path"
    }
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$oldPolicyBytes = [IO.File]::ReadAllBytes($TrustPolicy)
$oldPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($oldPolicyHash, $oldDigest, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current protected trust policy does not match its pinned digest; refusing rotation.'
}
Assert-TrustPolicy $oldPolicyBytes

$newPolicyPath = (Resolve-Path -LiteralPath $NewRecoveryTrustPolicyPath).Path
$newPolicyItem = Get-Item -LiteralPath $newPolicyPath -Force
if ($newPolicyItem.Length -le 0 -or $newPolicyItem.Length -gt 65536) {
    throw 'New recovery trust policy must be between 1 and 65536 bytes.'
}
$newPolicyBytes = [IO.File]::ReadAllBytes($newPolicyPath)
Assert-TrustPolicy $newPolicyBytes
$newPolicyHash = (Get-FileHash -LiteralPath $newPolicyPath -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($newPolicyHash, $NewRecoveryTrustPolicySha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'New trust-policy bytes do not match NewRecoveryTrustPolicySha256.'
}

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-policy rotation.'
}

$policyChanged = $false
$anchorChanged = $false
try {
    Stop-Service -Name $ServiceName -Force
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(30)
    )

    Set-TrustPolicyBytes $newPolicyBytes
    $policyChanged = $true
    Set-TrustAnchorBytes $newPolicyHash
    $anchorChanged = $true

    Start-Service -Name $ServiceName
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Running,
        [TimeSpan]::FromSeconds(30)
    )

    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'Supervisor health check failed after trust-policy rotation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if (
        $health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('Reported', 'EMPTY')
    ) {
        throw 'Supervisor did not accept the rotated trust policy under the expected fail-closed profile.'
    }

    Write-Output 'KSE release trust policy rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($policyChanged -or $anchorChanged) {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Stop-Service -Name $ServiceName -Force
                $service = Get-Service -Name $ServiceName
                $service.WaitForStatus(
                    [System.ServiceProcess.ServiceControllerStatus]::Stopped,
                    [TimeSpan]::FromSeconds(30)
                )
            }
            if ($policyChanged) { Set-TrustPolicyBytes $oldPolicyBytes }
            if ($anchorChanged) { Set-TrustAnchorBytes $oldDigest }
            Start-Service -Name $ServiceName
            $service = Get-Service -Name $ServiceName
            $service.WaitForStatus(
                [System.ServiceProcess.ServiceControllerStatus]::Running,
                [TimeSpan]::FromSeconds(30)
            )
        } catch {
            throw "Trust-policy rotation failed and automatic restoration also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
            }
        } catch {
            # Preserve the original rotation error; service state is reported below.
        }
    }
    throw $rotationError
}
 }).Count -gt 0) {
        throw 'Recovery key revocation list is invalid.'
    }
    $revokedIds = @()
    foreach ($keyId in $revoked) {
        $normalized = ([string]$keyId).ToLowerInvariant()
        if ($revokedIds -contains $normalized) {
            throw 'Recovery trust policy contains duplicate revoked key IDs.'
        }
        $revokedIds += $normalized
    }
}

function Set-TrustAnchorBytes([string]$Digest) {
    $stream = [IO.File]::Open(
        $TrustAnchor,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Digest)
        $stream.SetLength(0)
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

function Set-TrustPolicyBytes([byte[]]$Bytes) {
    $stream = [IO.File]::Open(
        $TrustPolicy,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $stream.SetLength(0)
        $stream.Write($Bytes, 0, $Bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

Assert-Administrator
if (-not (Test-Path -LiteralPath $TrustAnchor -PathType Leaf)) {
    throw "Protected recovery trust anchor is missing: $TrustAnchor"
}
if (-not (Test-Path -LiteralPath $TrustPolicy -PathType Leaf)) {
    throw "Protected recovery trust policy is missing: $TrustPolicy"
}
if (-not (Test-Path -LiteralPath $SupervisorExe -PathType Leaf)) {
    throw "KSE supervisor binary is missing: $SupervisorExe"
}

foreach ($path in @($TrustAnchor, $TrustPolicy, $NewRecoveryTrustPolicyPath)) {
    $attributes = [IO.File]::GetAttributes($path)
    if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
        ($attributes -band [IO.FileAttributes]::Directory) -ne 0) {
        throw "Trust-policy files must be regular, non-reparse files: $path"
    }
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$oldPolicyBytes = [IO.File]::ReadAllBytes($TrustPolicy)
$oldPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($oldPolicyHash, $oldDigest, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current protected trust policy does not match its pinned digest; refusing rotation.'
}
Assert-TrustPolicy $oldPolicyBytes

$newPolicyPath = (Resolve-Path -LiteralPath $NewRecoveryTrustPolicyPath).Path
$newPolicyItem = Get-Item -LiteralPath $newPolicyPath -Force
if ($newPolicyItem.Length -le 0 -or $newPolicyItem.Length -gt 65536) {
    throw 'New recovery trust policy must be between 1 and 65536 bytes.'
}
$newPolicyBytes = [IO.File]::ReadAllBytes($newPolicyPath)
Assert-TrustPolicy $newPolicyBytes
$newPolicyHash = (Get-FileHash -LiteralPath $newPolicyPath -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($newPolicyHash, $NewRecoveryTrustPolicySha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'New trust-policy bytes do not match NewRecoveryTrustPolicySha256.'
}

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-policy rotation.'
}

$policyChanged = $false
$anchorChanged = $false
try {
    Stop-Service -Name $ServiceName -Force
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(30)
    )

    Set-TrustPolicyBytes $newPolicyBytes
    $policyChanged = $true
    Set-TrustAnchorBytes $newPolicyHash
    $anchorChanged = $true

    Start-Service -Name $ServiceName
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Running,
        [TimeSpan]::FromSeconds(30)
    )

    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'Supervisor health check failed after trust-policy rotation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if (
        $health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('Reported', 'EMPTY')
    ) {
        throw 'Supervisor did not accept the rotated trust policy under the expected fail-closed profile.'
    }

    Write-Output 'KSE release trust policy rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($policyChanged -or $anchorChanged) {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Stop-Service -Name $ServiceName -Force
                $service = Get-Service -Name $ServiceName
                $service.WaitForStatus(
                    [System.ServiceProcess.ServiceControllerStatus]::Stopped,
                    [TimeSpan]::FromSeconds(30)
                )
            }
            if ($policyChanged) { Set-TrustPolicyBytes $oldPolicyBytes }
            if ($anchorChanged) { Set-TrustAnchorBytes $oldDigest }
            Start-Service -Name $ServiceName
            $service = Get-Service -Name $ServiceName
            $service.WaitForStatus(
                [System.ServiceProcess.ServiceControllerStatus]::Running,
                [TimeSpan]::FromSeconds(30)
            )
        } catch {
            throw "Trust-policy rotation failed and automatic restoration also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
            }
        } catch {
            # Preserve the original rotation error; service state is reported below.
        }
    }
    throw $rotationError
}
 -or
            $floorChannels -contains $floor.channel) {
            throw 'Recovery channel floor is invalid.'
        }
        $floorChannels += $floor.channel
    }
    $revoked = @($policy.revoked_key_ids)
    if ($revoked.Count -gt 32 -or
        @($revoked | Where-Object { $_ -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}
}

function Set-TrustAnchorBytes([string]$Digest) {
    $stream = [IO.File]::Open(
        $TrustAnchor,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Digest)
        $stream.SetLength(0)
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

function Set-TrustPolicyBytes([byte[]]$Bytes) {
    $stream = [IO.File]::Open(
        $TrustPolicy,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $stream.SetLength(0)
        $stream.Write($Bytes, 0, $Bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

Assert-Administrator
if (-not (Test-Path -LiteralPath $TrustAnchor -PathType Leaf)) {
    throw "Protected recovery trust anchor is missing: $TrustAnchor"
}
if (-not (Test-Path -LiteralPath $TrustPolicy -PathType Leaf)) {
    throw "Protected recovery trust policy is missing: $TrustPolicy"
}
if (-not (Test-Path -LiteralPath $SupervisorExe -PathType Leaf)) {
    throw "KSE supervisor binary is missing: $SupervisorExe"
}

foreach ($path in @($TrustAnchor, $TrustPolicy, $NewRecoveryTrustPolicyPath)) {
    $attributes = [IO.File]::GetAttributes($path)
    if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
        ($attributes -band [IO.FileAttributes]::Directory) -ne 0) {
        throw "Trust-policy files must be regular, non-reparse files: $path"
    }
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$oldPolicyBytes = [IO.File]::ReadAllBytes($TrustPolicy)
$oldPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($oldPolicyHash, $oldDigest, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current protected trust policy does not match its pinned digest; refusing rotation.'
}
Assert-TrustPolicy $oldPolicyBytes

$newPolicyPath = (Resolve-Path -LiteralPath $NewRecoveryTrustPolicyPath).Path
$newPolicyItem = Get-Item -LiteralPath $newPolicyPath -Force
if ($newPolicyItem.Length -le 0 -or $newPolicyItem.Length -gt 65536) {
    throw 'New recovery trust policy must be between 1 and 65536 bytes.'
}
$newPolicyBytes = [IO.File]::ReadAllBytes($newPolicyPath)
Assert-TrustPolicy $newPolicyBytes
$newPolicyHash = (Get-FileHash -LiteralPath $newPolicyPath -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($newPolicyHash, $NewRecoveryTrustPolicySha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'New trust-policy bytes do not match NewRecoveryTrustPolicySha256.'
}

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-policy rotation.'
}

$policyChanged = $false
$anchorChanged = $false
try {
    Stop-Service -Name $ServiceName -Force
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(30)
    )

    Set-TrustPolicyBytes $newPolicyBytes
    $policyChanged = $true
    Set-TrustAnchorBytes $newPolicyHash
    $anchorChanged = $true

    Start-Service -Name $ServiceName
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Running,
        [TimeSpan]::FromSeconds(30)
    )

    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'Supervisor health check failed after trust-policy rotation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if (
        $health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('Reported', 'EMPTY')
    ) {
        throw 'Supervisor did not accept the rotated trust policy under the expected fail-closed profile.'
    }

    Write-Output 'KSE release trust policy rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($policyChanged -or $anchorChanged) {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Stop-Service -Name $ServiceName -Force
                $service = Get-Service -Name $ServiceName
                $service.WaitForStatus(
                    [System.ServiceProcess.ServiceControllerStatus]::Stopped,
                    [TimeSpan]::FromSeconds(30)
                )
            }
            if ($policyChanged) { Set-TrustPolicyBytes $oldPolicyBytes }
            if ($anchorChanged) { Set-TrustAnchorBytes $oldDigest }
            Start-Service -Name $ServiceName
            $service = Get-Service -Name $ServiceName
            $service.WaitForStatus(
                [System.ServiceProcess.ServiceControllerStatus]::Running,
                [TimeSpan]::FromSeconds(30)
            )
        } catch {
            throw "Trust-policy rotation failed and automatic restoration also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
            }
        } catch {
            # Preserve the original rotation error; service state is reported below.
        }
    }
    throw $rotationError
}
 }).Count -gt 0) {
        throw 'Recovery key revocation list is invalid.'
    }
    $revokedIds = @()
    foreach ($keyId in $revoked) {
        $normalized = ([string]$keyId).ToLowerInvariant()
        if ($revokedIds -contains $normalized) {
            throw 'Recovery trust policy contains duplicate revoked key IDs.'
        }
        $revokedIds += $normalized
    }
}

function Set-TrustAnchorBytes([string]$Digest) {
    $stream = [IO.File]::Open(
        $TrustAnchor,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Digest)
        $stream.SetLength(0)
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

function Set-TrustPolicyBytes([byte[]]$Bytes) {
    $stream = [IO.File]::Open(
        $TrustPolicy,
        [IO.FileMode]::Open,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $stream.SetLength(0)
        $stream.Write($Bytes, 0, $Bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

Assert-Administrator
if (-not (Test-Path -LiteralPath $TrustAnchor -PathType Leaf)) {
    throw "Protected recovery trust anchor is missing: $TrustAnchor"
}
if (-not (Test-Path -LiteralPath $TrustPolicy -PathType Leaf)) {
    throw "Protected recovery trust policy is missing: $TrustPolicy"
}
if (-not (Test-Path -LiteralPath $SupervisorExe -PathType Leaf)) {
    throw "KSE supervisor binary is missing: $SupervisorExe"
}

foreach ($path in @($TrustAnchor, $TrustPolicy, $NewRecoveryTrustPolicyPath)) {
    $attributes = [IO.File]::GetAttributes($path)
    if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
        ($attributes -band [IO.FileAttributes]::Directory) -ne 0) {
        throw "Trust-policy files must be regular, non-reparse files: $path"
    }
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$oldPolicyBytes = [IO.File]::ReadAllBytes($TrustPolicy)
$oldPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($oldPolicyHash, $oldDigest, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current protected trust policy does not match its pinned digest; refusing rotation.'
}
Assert-TrustPolicy $oldPolicyBytes

$newPolicyPath = (Resolve-Path -LiteralPath $NewRecoveryTrustPolicyPath).Path
$newPolicyItem = Get-Item -LiteralPath $newPolicyPath -Force
if ($newPolicyItem.Length -le 0 -or $newPolicyItem.Length -gt 65536) {
    throw 'New recovery trust policy must be between 1 and 65536 bytes.'
}
$newPolicyBytes = [IO.File]::ReadAllBytes($newPolicyPath)
Assert-TrustPolicy $newPolicyBytes
$newPolicyHash = (Get-FileHash -LiteralPath $newPolicyPath -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not [string]::Equals($newPolicyHash, $NewRecoveryTrustPolicySha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'New trust-policy bytes do not match NewRecoveryTrustPolicySha256.'
}

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-policy rotation.'
}

$policyChanged = $false
$anchorChanged = $false
try {
    Stop-Service -Name $ServiceName -Force
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(30)
    )

    Set-TrustPolicyBytes $newPolicyBytes
    $policyChanged = $true
    Set-TrustAnchorBytes $newPolicyHash
    $anchorChanged = $true

    Start-Service -Name $ServiceName
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Running,
        [TimeSpan]::FromSeconds(30)
    )

    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'Supervisor health check failed after trust-policy rotation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if (
        $health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('Reported', 'EMPTY')
    ) {
        throw 'Supervisor did not accept the rotated trust policy under the expected fail-closed profile.'
    }

    Write-Output 'KSE release trust policy rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($policyChanged -or $anchorChanged) {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Stop-Service -Name $ServiceName -Force
                $service = Get-Service -Name $ServiceName
                $service.WaitForStatus(
                    [System.ServiceProcess.ServiceControllerStatus]::Stopped,
                    [TimeSpan]::FromSeconds(30)
                )
            }
            if ($policyChanged) { Set-TrustPolicyBytes $oldPolicyBytes }
            if ($anchorChanged) { Set-TrustAnchorBytes $oldDigest }
            Start-Service -Name $ServiceName
            $service = Get-Service -Name $ServiceName
            $service.WaitForStatus(
                [System.ServiceProcess.ServiceControllerStatus]::Running,
                [TimeSpan]::FromSeconds(30)
            )
        } catch {
            throw "Trust-policy rotation failed and automatic restoration also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
            }
        } catch {
            # Preserve the original rotation error; service state is reported below.
        }
    }
    throw $rotationError
}
