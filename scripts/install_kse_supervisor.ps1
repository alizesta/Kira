[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)]
    [string]$SupervisorExePath,

    [string]$InteractiveUserSid = "",

    [Parameter(Mandatory=$true)]
    [Alias('RecoveryManifestSha256')]
    [ValidatePattern('^[0-9a-fA-F]{64}

$ErrorActionPreference = 'Stop'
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

function Assert-TrustPolicy([string]$Path, [string]$ExpectedSha256) {
    $resolved = (Resolve-Path -LiteralPath $Path).Path
    $item = Get-Item -LiteralPath $resolved -Force
    if ($item.PSIsContainer -or (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Recovery trust policy must be a regular, non-reparse file.'
    }
    if ($item.Length -le 0 -or $item.Length -gt 65536) {
        throw 'Recovery trust policy must be between 1 and 65536 bytes.'
    }
    $actualHash = (Get-FileHash -LiteralPath $resolved -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -cne $ExpectedSha256.ToLowerInvariant()) {
        throw 'Recovery trust-policy bytes do not match RecoveryTrustPolicySha256.'
    }

    $policy = [IO.File]::ReadAllText($resolved, [Text.Encoding]::UTF8) | ConvertFrom-Json -ErrorAction Stop
    $rootProperties = @($policy.PSObject.Properties.Name | Sort-Object)
    $expectedProperties = @('channel_floors', 'keys', 'minimum_supervisor_version', 'policy_id', 'revoked_key_ids', 'schema_version') | Sort-Object
    if (Compare-Object -ReferenceObject $expectedProperties -DifferenceObject $rootProperties) {
        throw 'Recovery trust policy contains missing or unknown root fields.'
    }
    if ($policy.schema_version -cne '1.0' -or $policy.policy_id -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}
    & sc.exe @Arguments | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $normalizedDigest = $RecoveryTrustPolicySha256.ToLowerInvariant()
    $trustPolicySource = Assert-TrustPolicy $RecoveryTrustPolicyPath $normalizedDigest
    $trustPolicyBytes = [IO.File]::ReadAllBytes($trustPolicySource)
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # Provision the exact owner-approved trust-policy bytes first. The existing
    # fixed digest file now pins this policy (not one candidate manifest).
    if (Test-Path -LiteralPath $TrustPolicy) {
        $existingPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($existingPolicyHash -cne $normalizedDigest) {
            throw 'A different recovery trust policy already exists. Refusing implicit policy rotation.'
        }
    } else {
        $policyStream = [IO.File]::Open(
            $TrustPolicy, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None
        )
        try {
            $policyStream.Write($trustPolicyBytes, 0, $trustPolicyBytes.Length)
            $policyStream.Flush($true)
        } finally {
            $policyStream.Dispose()
        }
    }
    $storedPolicyHash = (Get-FileHash -LiteralPath $TrustPolicy -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($storedPolicyHash -cne $normalizedDigest) {
        throw 'Provisioned recovery trust policy does not match the supplied digest.'
    }
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustPolicy $trustSddl
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host "[KSE] Trust policy SHA-256: $normalizedDigest"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
)]
    [string]$RecoveryTrustPolicySha256,

    [Parameter(Mandatory=$true)]
    [string]$RecoveryTrustPolicyPath
)

$ErrorActionPreference = 'Stop'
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
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
) {
        throw 'Recovery trust policy identity or schema version is invalid.'
    }
    if ($policy.minimum_supervisor_version -notmatch '^\d+\.\d+\.\d+
    & sc.exe @Arguments | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
)]
    [string]$RecoveryTrustPolicySha256,

    [Parameter(Mandatory=$true)]
    [string]$RecoveryTrustPolicyPath
)

$ErrorActionPreference = 'Stop'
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
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
) {
        throw 'Recovery trust policy minimum supervisor version is invalid.'
    }
    if (@($policy.keys).Count -lt 1 -or @($policy.keys).Count -gt 32) {
        throw 'Recovery trust policy must contain 1..32 trusted release keys.'
    }
    $keyIds = @()
    foreach ($key in @($policy.keys)) {
        $properties = @($key.PSObject.Properties.Name | Sort-Object)
        $expected = @('channels', 'key_id', 'public_key_hex') | Sort-Object
        if (Compare-Object -ReferenceObject $expected -DifferenceObject $properties) {
            throw 'Recovery trust key contains missing or unknown fields.'
        }
        if ($key.key_id -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}
    & sc.exe @Arguments | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
)]
    [string]$RecoveryTrustPolicySha256,

    [Parameter(Mandatory=$true)]
    [string]$RecoveryTrustPolicyPath
)

$ErrorActionPreference = 'Stop'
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
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
 -or $key.public_key_hex -notmatch '^[0-9a-fA-F]{64}
    & sc.exe @Arguments | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
)]
    [string]$RecoveryTrustPolicySha256,

    [Parameter(Mandatory=$true)]
    [string]$RecoveryTrustPolicyPath
)

$ErrorActionPreference = 'Stop'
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
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
) {
            throw 'Recovery trust key ID or Ed25519 public key is invalid.'
        }
        if ($keyIds -contains $key.key_id.ToLowerInvariant()) {
            throw 'Recovery trust policy contains duplicate key IDs.'
        }
        $keyIds += $key.key_id.ToLowerInvariant()
        $channels = @($key.channels)
        if ($channels.Count -lt 1 -or $channels.Count -gt 3 -or
            @($channels | Where-Object { $_ -notin @('stable', 'preview', 'recovery') }).Count -gt 0 -or
            @($channels | Select-Object -Unique).Count -ne $channels.Count) {
            throw 'Recovery trust key has an invalid channel allowlist.'
        }
    }
    $floors = @($policy.channel_floors)
    if ($floors.Count -ne 3) { throw 'Recovery trust policy must set all three channel sequence floors.' }
    $floorChannels = @()
    foreach ($floor in $floors) {
        $properties = @($floor.PSObject.Properties.Name | Sort-Object)
        $expected = @('channel', 'minimum_sequence') | Sort-Object
        if (Compare-Object -ReferenceObject $expected -DifferenceObject $properties) {
            throw 'Recovery channel floor contains missing or unknown fields.'
        }
        if ($floor.channel -notin @('stable', 'preview', 'recovery') -or
            $floor.minimum_sequence -is [bool] -or
            ($floor.minimum_sequence -isnot [int] -and $floor.minimum_sequence -isnot [long]) -or
            [long]$floor.minimum_sequence -lt 1 -or
            $floorChannels -contains $floor.channel) {
            throw 'Recovery channel sequence floor is invalid.'
        }
        $floorChannels += $floor.channel
    }
    if (@($policy.revoked_key_ids).Count -gt 32) {
        throw 'Recovery trust policy revocation list exceeds its bound.'
    }
    $revokedIds = @()
    foreach ($keyId in @($policy.revoked_key_ids)) {
        if ($revokedIds -contains ([string]$keyId).ToLowerInvariant()) {
            throw 'Recovery trust policy contains duplicate revoked key IDs.'
        }
        $revokedIds += ([string]$keyId).ToLowerInvariant()
    }
    foreach ($keyId in @($policy.revoked_key_ids)) {
        if ($keyId -notmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}
    & sc.exe @Arguments | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
)]
    [string]$RecoveryTrustPolicySha256,

    [Parameter(Mandatory=$true)]
    [string]$RecoveryTrustPolicyPath
)

$ErrorActionPreference = 'Stop'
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
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
) {
            throw 'Recovery trust policy contains an invalid revoked key ID.'
        }
    }
    return $resolved
}

function Assert-ScSuccess([string[]]$Arguments, [string]$Operation) {
    & sc.exe @Arguments | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
)]
    [string]$RecoveryTrustPolicySha256,

    [Parameter(Mandatory=$true)]
    [string]$RecoveryTrustPolicyPath
)

$ErrorActionPreference = 'Stop'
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
    if ($LASTEXITCODE -ne 0) { throw "SCM operation failed: $Operation (exit $LASTEXITCODE)." }
}

function Set-DirectoryDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

function Set-FileDacl([string]$Path, [string]$Sddl) {
    $acl = Get-Acl -LiteralPath $Path
    $acl.SetSecurityDescriptorSddlForm($Sddl, [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $Path -AclObject $acl
}

try {
    Assert-Administrator
    $source = (Resolve-Path -LiteralPath $SupervisorExePath).Path
    $sourceItem = Get-Item -LiteralPath $source -Force
    if ($sourceItem.PSIsContainer -or (($sourceItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Supervisor executable must be a regular, non-reparse file.'
    }
    $versionOutput = (& $source --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -notmatch '^kse-supervisor\s') {
        throw 'The supplied file did not identify itself as the KSE supervisor binary.'
    }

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
    # It is not started until the real SID and protected storage are configured.
    $placeholderSid = 'S-1-5-80-0-0-0-0-0'
    $placeholderImage = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $placeholderSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('create', $ServiceName, "binPath= $placeholderImage", 'start= demand', "obj= $ServiceAccount") 'create service'
    $CreatedService = $true
    Assert-ScSuccess @('sidtype', $ServiceName, 'unrestricted') 'enable service SID'

    $serviceSid = ([Security.Principal.NTAccount]::new($ServiceAccount)).Translate([Security.Principal.SecurityIdentifier]).Value
    if ($serviceSid -notmatch '^S-1-5-80-(\d+-){4}\d+$') {
        throw 'Windows did not resolve the virtual service account to a service SID.'
    }

    # Protect every KSE-owned ancestor. The service may traverse these parents,
    # but cannot list, create, delete, rename, take ownership or edit their ACLs.
    # AppContainers receive traverse-only access through these ancestors;
    # each task directory later grants its unique package SID its own DACL.
    # This does not grant listing, file reads, creation or writes at parent level.
    $parentSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A0;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)(A;;0x00100020;;;$InteractiveUserSid)"
    Set-DirectoryDacl $StateRoot $parentSddl
    Set-DirectoryDacl $RecoveryRoot $parentSddl

    # Staging is explicitly untrusted. The interactive user may submit files;
    # the service can read them but cannot modify them. Only verified manifest
    # content is copied into the immutable Versions store.
    $stagingRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;OICI;0x001200A9;;;$serviceSid)(A;OICI;0x001301FF;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $StagingRoot $stagingRootSddl

    # Only the service can create/remove task directories. All AppContainers
    # may traverse this root but cannot list or create entries there.
    $workerRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $WorkerRoot $workerRootSddl

    # Kira may read/list active immutable versions but cannot create or modify
    # version directories. The service can create/remove version directories.
    $versionsRootSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200E4;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)(A;;0x00100020;;;S-1-15-2-1)"
    Set-DirectoryDacl $VersionsRoot $versionsRootSddl

    # The digest is owner supplied and immutable to the service. Refuse to
    # silently rotate an existing trust anchor during an ordinary installation.
    $normalizedDigest = $RecoveryManifestSha256.ToLowerInvariant()
    if (Test-Path -LiteralPath $TrustAnchor) {
        $existingDigest = [IO.File]::ReadAllText($TrustAnchor)
        if ($existingDigest -cne $normalizedDigest) {
            throw 'A different recovery trust anchor already exists. Refusing implicit trust-anchor rotation.'
        }
    } else {
        [IO.File]::WriteAllText($TrustAnchor, $normalizedDigest, [Text.Encoding]::ASCII)
    }
    $trustSddl = "D:P(A;;RC;;;OW)(A;;GA;;;BA)(A;;0x00120089;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $TrustAnchor $trustSddl

    # Pre-create and secure the journal before restricting the audit directory.
    # The service receives no FILE_ADD_FILE on its parent directory and cannot
    # replace a missing/deleted journal with a fresh unaudited one.
    if (-not (Test-Path -LiteralPath $AuditJournal)) {
        [IO.File]::WriteAllBytes($AuditJournal, [byte[]]@())
    }
    $journalItem = Get-Item -LiteralPath $AuditJournal -Force
    if ($journalItem.PSIsContainer -or (($journalItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Audit journal path must be a regular, non-reparse file.'
    }
    $journalSddl = "D:P(A;;RC;;;OW)(A;;0x0012019B;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $AuditJournal $journalSddl

    # Pre-create the monotonic deployment journal and active-version pointer.
    # These are fixed files: the service can read/write their contents but has
    # no WRITE_DAC/WRITE_OWNER/DELETE rights and cannot add sibling files.
    if (-not (Test-Path -LiteralPath $DeploymentJournal)) {
        [IO.File]::WriteAllBytes($DeploymentJournal, [byte[]]@())
    }
    if (-not (Test-Path -LiteralPath $ActiveVersionPointer)) {
        [IO.File]::WriteAllBytes($ActiveVersionPointer, [byte[]]@())
    }
    foreach ($stateFile in @($DeploymentJournal, $ActiveVersionPointer)) {
        $stateItem = Get-Item -LiteralPath $stateFile -Force
        if ($stateItem.PSIsContainer -or (($stateItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
            throw "Deployment state path must be a regular, non-reparse file: $stateFile"
        }
    }
    $deploymentStateSddl = "D:P(A;;RC;;;OW)(A;;0x00120083;;;$serviceSid)(A;;GA;;;SY)"
    Set-FileDacl $DeploymentJournal $deploymentStateSddl
    Set-FileDacl $ActiveVersionPointer $deploymentStateSddl

    # Lock down the directory only after its fixed files have been provisioned.
    # The service can list/traverse/read attributes but cannot create or remove
    # files, change the DACL, or take ownership.
    $auditSddl = "D:P(A;;RC;;;OW)(A;;0x001200A1;;;$serviceSid)(A;;GA;;;SY)"
    Set-DirectoryDacl $AuditRoot $auditSddl

    # The service binary is immutable to the service account and interactive user.
    $installSddl = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)"
    Set-DirectoryDacl $InstallRoot $installSddl
    $exeAcl = Get-Acl -LiteralPath $InstalledExe
    $exeAcl.SetSecurityDescriptorSddlForm("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001200A9;;;$serviceSid)(A;;0x001200A9;;;$InteractiveUserSid)", [Security.AccessControl.AccessControlSections]::Access)
    Set-Acl -LiteralPath $InstalledExe -AclObject $exeAcl

    $imagePath = '"' + $InstalledExe + '" service-run ' + $InteractiveUserSid + ' ' + $serviceSid + ' "' + $AuditRoot + '"'
    Assert-ScSuccess @('config', $ServiceName, "binPath= $imagePath", 'start= auto') 'configure service image path'
    Assert-ScSuccess @('description', $ServiceName, 'Kira independent fail-closed recovery supervisor (health IPC only).') 'set service description'
    Assert-ScSuccess @('privs', $ServiceName, 'SeChangeNotifyPrivilege') 'restrict service privileges'
    Assert-ScSuccess @('failure', $ServiceName, 'reset= 86400', 'actions= restart/2000/restart/5000/none/0') 'configure bounded SCM restart policy'
    Assert-ScSuccess @('failureflag', $ServiceName, '1') 'enable non-crash failure actions'

    Assert-ScSuccess @('start', $ServiceName) 'start service'
    $service = Get-Service -Name $ServiceName
    $service.WaitForStatus([System.ServiceProcess.ServiceControllerStatus]::Running, [TimeSpan]::FromSeconds(20))
    Write-Host "[KSE] Installed and started $ServiceName."
    Write-Host "[KSE] Service SID: $serviceSid"
    Write-Host "[KSE] Client SID:  $InteractiveUserSid"
    Write-Host "[KSE] Audit root:  $AuditRoot"
    Write-Host '[KSE] The service exposes only authenticated health IPC. Process execution and deployment activation remain disabled.'
} catch {
    if ($CreatedService) {
        try {
            & sc.exe stop $ServiceName | Out-Null
            & sc.exe delete $ServiceName | Out-Null
        } catch {}
    }
    throw
}
