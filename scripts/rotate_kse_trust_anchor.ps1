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

$TrustPolicyHelper = Join-Path $PSScriptRoot 'kse_trust_policy.ps1'
if (-not (Test-Path -LiteralPath $TrustPolicyHelper -PathType Leaf)) {
    throw "KSE trust-policy validator is missing: $TrustPolicyHelper"
}
. $TrustPolicyHelper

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

function Get-SupervisorVersion {
    $versionOutput = (& $SupervisorExe --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or
        $versionOutput -notmatch '^kse-supervisor\s+([0-9]+\.[0-9]+\.[0-9]+)(?:\s|$)') {
        throw 'Installed file did not report a supported KSE supervisor version.'
    }
    return $Matches[1]
}

function Get-SupervisorHealth {
    $healthText = (& $SupervisorExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'KSE supervisor health request failed.'
    }
    try {
        $document = $healthText | ConvertFrom-Json -ErrorAction Stop
    } catch {
        throw "KSE supervisor health response is not valid JSON: $($_.Exception.Message)"
    }
    if ($null -eq $document.result) {
        throw 'KSE supervisor health response is missing its result object.'
    }
    return $document.result
}

function Assert-SupervisorRotationSafe {
    param([Parameter(Mandatory=$true)][object]$Health)
    if ($Health.status -ne 'READY' -or
        $Health.process_execution -ne 'DISABLED' -or
        $Health.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $Health.deployment_phase -notin @('Reported', 'EMPTY')) {
        throw 'Trust-policy rotation is blocked unless the supervisor is healthy and deployment is in a terminal phase.'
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

function Wait-ForServiceStatus {
    param([System.ServiceProcess.ServiceControllerStatus]$Status)
    $service = Get-Service -Name $ServiceName -ErrorAction Stop
    $service.WaitForStatus($Status, [TimeSpan]::FromSeconds(30))
}

Assert-Administrator

foreach ($path in @($TrustAnchor, $TrustPolicy, $SupervisorExe)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Required protected KSE file is missing: $path"
    }
}
$anchorAttributes = [IO.File]::GetAttributes($TrustAnchor)
if (($anchorAttributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
    ($anchorAttributes -band [IO.FileAttributes]::Directory) -ne 0) {
    throw 'Protected recovery trust anchor must be a regular, non-reparse file.'
}

$oldDigest = [IO.File]::ReadAllText($TrustAnchor)
if ($oldDigest -notmatch '^[0-9a-fA-F]{64}$') {
    throw 'Current trust anchor is malformed; refusing rotation.'
}
if (-not [string]::Equals($oldDigest, $ExpectedCurrentSha256, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Current trust anchor does not match ExpectedCurrentSha256; refusing stale or unintended rotation.'
}

$currentPolicy = Assert-KseRecoveryTrustPolicy -Path $TrustPolicy -ExpectedSha256 $oldDigest
$newPolicy = Assert-KseRecoveryTrustPolicy -Path $NewRecoveryTrustPolicyPath -ExpectedSha256 $NewRecoveryTrustPolicySha256
if ([string]::Equals(
    [IO.Path]::GetFullPath($currentPolicy.Path),
    [IO.Path]::GetFullPath($newPolicy.Path),
    [StringComparison]::OrdinalIgnoreCase
)) {
    throw 'New trust-policy input must be a separate owner-reviewed file.'
}

$supervisorVersion = Get-SupervisorVersion
Assert-KsePolicySupervisorCompatibility -Policy $currentPolicy.Policy -SupervisorVersion $supervisorVersion
Assert-KsePolicySupervisorCompatibility -Policy $newPolicy.Policy -SupervisorVersion $supervisorVersion
Assert-KseTrustPolicyRotationIsMonotonic -CurrentPolicy $currentPolicy.Policy -NextPolicy $newPolicy.Policy

$service = Get-Service -Name $ServiceName -ErrorAction Stop
if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Running) {
    throw 'KSE recovery service must be running before trust-policy rotation.'
}

# Do not replace a trust anchor while a deployment or rollback can still be active.
$healthBefore = Get-SupervisorHealth
Assert-SupervisorRotationSafe -Health $healthBefore

$rotationStarted = $false
try {
    Stop-Service -Name $ServiceName -Force
    Wait-ForServiceStatus -Status ([System.ServiceProcess.ServiceControllerStatus]::Stopped)
    $rotationStarted = $true

    # The service is stopped while the policy and the digest pin are replaced.
    # Both writes are flushed; any interruption leaves verification fail-closed.
    Set-TrustPolicyBytes $newPolicy.Bytes
    Set-TrustAnchorBytes $newPolicy.Sha256

    Start-Service -Name $ServiceName
    Wait-ForServiceStatus -Status ([System.ServiceProcess.ServiceControllerStatus]::Running)
    $healthAfter = Get-SupervisorHealth
    Assert-SupervisorRotationSafe -Health $healthAfter

    Write-Output 'KSE release trust policy rotated and supervisor health verified.'
} catch {
    $rotationError = $_
    if ($rotationStarted) {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction Stop
            if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Stop-Service -Name $ServiceName -Force
                Wait-ForServiceStatus -Status ([System.ServiceProcess.ServiceControllerStatus]::Stopped)
            }

            # Restore both original files even when either forward write was partial.
            Set-TrustPolicyBytes $currentPolicy.Bytes
            Set-TrustAnchorBytes $oldDigest

            Start-Service -Name $ServiceName
            Wait-ForServiceStatus -Status ([System.ServiceProcess.ServiceControllerStatus]::Running)
            $restoredHealth = Get-SupervisorHealth
            Assert-SupervisorRotationSafe -Health $restoredHealth
        } catch {
            throw "Trust-policy rotation failed and automatic restoration/health verification also failed. Original error: $($rotationError.Exception.Message). Restore error: $($_.Exception.Message)"
        }
    } else {
        try {
            $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
            if ($null -ne $service -and
                $service.Status -eq [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
                Start-Service -Name $ServiceName
                Wait-ForServiceStatus -Status ([System.ServiceProcess.ServiceControllerStatus]::Running)
            }
        } catch {
            throw "Trust-policy rotation failed before mutation and the service could not be restarted. Original error: $($rotationError.Exception.Message). Restart error: $($_.Exception.Message)"
        }
    }
    throw $rotationError
}
