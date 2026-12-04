[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)]
    [string]$SupervisorExePath,

    [string]$InteractiveUserSid = "",

    [Parameter(Mandatory=$true)]
    [Alias('RecoveryManifestSha256')]
    [ValidatePattern('^[0-9a-fA-F]{64}$')]
    [string]$RecoveryTrustPolicySha256,

    [Parameter(Mandatory=$true)]
    [string]$RecoveryTrustPolicyPath
)

$ErrorActionPreference = 'Stop'

$TrustPolicyHelper = Join-Path $PSScriptRoot 'kse_trust_policy.ps1'
if (-not (Test-Path -LiteralPath $TrustPolicyHelper -PathType Leaf)) {
    throw "KSE trust-policy validator is missing: $TrustPolicyHelper"
}
. $TrustPolicyHelper

$ServiceName = 'KiraRecoverySupervisor'
$ServiceAccount = "NT SERVICE\$ServiceName"
$InstallRoot = Join-Path $env:ProgramFiles 'Kira\KSE\Supervisor'
$InstalledExe = Join-Path $InstallRoot 'kse-supervisor.exe'
$StateRoot = Join-Path $env:ProgramData 'KiraKSE'
$RecoveryRoot = Join-Path $StateRoot 'Recovery'
$AuditRoot = Join-Path $RecoveryRoot 'Audit'
$WorkerRoot = Join-Path $StateRoot 'Workers'
$VersionsRoot = Join-Path $StateRoot 'Versions'
$StagingRoot = Join-Path $RecoveryRoot 'Staging'
$TrustAnchor = Join-Path $AuditRoot 'recovery-manifest.sha256'
$TrustPolicy = Join-Path $AuditRoot 'recovery-trust-policy.json'
$AuditJournal = Join-Path $AuditRoot 'supervisor-audit.ksej'
$DeploymentJournal = Join-Path $AuditRoot 'deployment-journal.ksej'
$ActiveVersionPointer = Join-Path $AuditRoot 'active-version.txt'
$CreatedService = $false

function Assert-Administrator {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Run this installer from an elevated PowerShell session.'
    }
}

function Assert-ScSuccess([string[]]$Arguments, [string]$Operation) {
    & sc.exe @Arguments | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "SCM operation failed: $Operation (exit $LASTEXITCODE)."
    }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm(
        $Sddl,
        [Security.AccessControl.AccessControlSections]::Access
    )
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm(
        $Sddl,
        [Security.AccessControl.AccessControlSections]::Access
    )
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Write-NewFileDurably([string]$Path, [byte[]]$Bytes) {
    $stream = [IO.File]::Open(
        $Path,
        [IO.FileMode]::CreateNew,
        [IO.FileAccess]::Write,
        [IO.FileShare]::None
    )
    try {
        $stream.Write($Bytes, 0, $Bytes.Length)
        $stream.Flush($true)
    } finally {
        $stream.Dispose()
    }
}

try {
    Assert-Administrator

    $normalizedDigest = $RecoveryTrustPolicySha256.ToLowerInvariant()
    $trustPolicy = Assert-KseRecoveryTrustPolicy -Path $RecoveryTrustPolicyPath -ExpectedSha256 $normalizedDigest
    $trustPolicyBytes = $trustPolicy.Bytes

    $source = (Resolve-Path -LiteralPath $SupervisorExePath -ErrorAction Stop).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    $sourceAttributes = [IO.File]::GetAttributes($source)
    if ($sourceItem.PSIsContainer -or
        (($sourceAttributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }

    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or
        $versionOutput -notmatch '^kse-supervisor\s+([0-9]+\.[0-9]+\.[0-9]+)(?:\s|$)') {
        throw 'The supplied file did not report a supported KSE supervisor version.'
    }
    $supervisorVersion = $Matches[1]
    Assert-KsePolicySupervisorCompatibility -Policy $trustPolicy.Policy -SupervisorVersion $supervisorVersion

    if ([string]::IsNullOrWhiteSpace($InteractiveUserSid)) {
        $InteractiveUserSid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    }
    if ($InteractiveUserSid -notmatch '^S-1-5-21-(\d+-){2,3}\d+$') {
        throw 'InteractiveUserSid must be a normal local/domain user SID (S-1-5-21-...).'
    }

    $existing = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
    if ($null -ne $existing) {
        throw "Service $ServiceName already exists. This installer never overwrites an existing service."
    }
    if (Test-Path -LiteralPath $InstallRoot) {
        throw "Install directory already exists: $InstallRoot. Inspect it before reinstalling."
    }
    if (Test-Path -LiteralPath $StateRoot) {
        throw "KSE state directory already exists: $StateRoot. Inspect/migrate it explicitly before installing; this script will not replace existing ACLs."
    }

    New-Item -ItemType Directory -Path $InstallRoot -Force | Out-Null
    Copy-Item -LiteralPath $source -Destination $InstalledExe
    New-Item -ItemType Directory -Path $AuditRoot -Force | Out-Null
    New-Item -ItemType Directory -Path $WorkerRoot -Force | Out-Null
    New-Item -ItemType Directory -Path $VersionsRoot -Force | Out-Null
    New-Item -ItemType Directory -Path $StagingRoot -Force | Out-Null

    # Create the service first so Windows can resolve its unique service SID.
    # It is not started until protected storage and the real SID are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate(
        [Security.Principal.SecurityIdentifier]
    ).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is untrusted: the interactive user may submit files; the service
    # may read but cannot modify them. Verified payloads are copied to Versions.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list immutable versions but cannot create or modify them.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The installer owner-provisions the trust policy. Administrators retain
    # explicit rotation access; the service receives read-only access only.
    Write-NewFileDurably $TrustPolicy $trustPolicyBytes
    Write-NewFileDurably $TrustAnchor ([Text.Encoding]::ASCII.GetBytes($normalizedDigest))
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustPolicy $trustSddl
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create fixed journals before restricting their parent directory.
    Write-NewFileDurably $AuditJournal ([byte[]]@())
    Write-NewFileDurably $DeploymentJournal ([byte[]]@())
    Write-NewFileDurably $ActiveVersionPointer ([byte[]]@())

    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # The service cannot create or replace files in the audit directory.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    Set-FileDacl $InstalledExe $installSddl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))

    $healthText = (& $InstalledExe client-health 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw 'KSE supervisor health check failed after installation.'
    }
    $health = $healthText | ConvertFrom-Json -ErrorAction Stop
    if ($health.result.status -ne 'READY' -or
        $health.result.process_execution -ne 'DISABLED' -or
        $health.result.deployment_activation -ne 'OWNER_ADMIN_ONLY' -or
        $health.result.deployment_phase -notin @('EMPTY', 'Reported')) {
        throw 'KSE supervisor did not start with the expected fail-closed health profile.'
    }

    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host "[KSE] Trust policy SHA-256: $normalizedDigest"
    Write-Host '[KSE] Process execution and deployment activation remain owner/admin gated.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
