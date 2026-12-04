[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)]
    [ValidatePattern('^[0-9a-fA-F]{64}$')]
    [string]$ExpectedCurrentSha256,

    [Parameter(Mandatory=$true)]
    [ValidatePattern('^[0-9a-fA-F]{64}$')]
    [string]$NewRecoveryManifestSha256
)

$ErrorActionPreference = 'Stop'
$ServiceName = 'KiraRecoverySupervisor'
$AuditRoot = Join-Path $env:ProgramData 'KiraKSE\Recovery\Audit'
$TrustAnchor = Join-Path $AuditRoot 'recovery-manifest.sha256'
$SupervisorExe = Join-Path $env:ProgramFiles 'Kira\KSE\Supervisor\kse-supervisor.exe'

function Assert-Administrator {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Run trust-anchor rotation from an elevated PowerShell session.'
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

Assert-Administrator
if (-not (Test-Path -LiteralPath $TrustAnchor -PathType Leaf)) {
    throw "Protected recovery trust anchor is missing: $TrustAnchor"
}
if (-not (Test-Path -LiteralPath $SupervisorExe -PathType Leaf)) {
    throw "KSE supervisor binary is missing: $SupervisorExe"
}
$attributes = [IO.File]::GetAttributes($TrustAnchor)
if (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
    throw 'Trust anchor must be a regular, non-reparse file.'
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-anchor rotation.'
}

$changed = $false
try {
    Stop-Service -Name $ServiceName -Force
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(30)
    )

    Set-TrustAnchorBytes $NewRecoveryManifestSha256.ToLowerInvariant()
    $changed = $true

    Start-Service -Name $ServiceName
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Running,
        [TimeSpan]::FromSeconds(30)
    )

    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'Supervisor health check failed after trust-anchor rotation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if (
        $health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('Reported', 'EMPTY')
    ) {
        throw 'Supervisor did not accept the rotated trust anchor under the expected fail-closed profile.'
    }

    Write-Output 'KSE recovery trust anchor rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($changed) {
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
            Set-TrustAnchorBytes $oldDigest
            Start-Service -Name $ServiceName
            $service = Get-Service -Name $ServiceName
            $service.WaitForStatus(
                [System.ServiceProcess.ServiceControllerStatus]::Running,
                [TimeSpan]::FromSeconds(30)
            )
        } catch {
            throw "Trust-anchor rotation failed and automatic restoration also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
            }
        } catch {
            # Preserve the original rotation error; the service state is reported below.
        }
    }
    throw $rotationError
}
