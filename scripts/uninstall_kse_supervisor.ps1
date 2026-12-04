[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$ServiceName = 'KiraRecoverySupervisor'

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this uninstaller from an elevated PowerShell session.'
}

$service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
if ($null -eq $service) {
    Write-Host "[KSE] Service $ServiceName is not installed."
    exit 0
}

if ($service.Status -ne [System.ServiceProcess.ServiceControllerStatus]::Stopped) {
    & sc.exe stop $ServiceName | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Could not request service stop (exit $LASTEXITCODE)." }
    $service.WaitForStatus(
        [System.ServiceProcess.ServiceControllerStatus]::Stopped,
        [TimeSpan]::FromSeconds(45)
    )
}

& sc.exe delete $ServiceName | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Could not delete service registration (exit $LASTEXITCODE)." }

# Deliberately retain ProgramData recovery bundles, audit journal, trust anchor,
# and the installed binary. Uninstall must not destroy the last recovery assets.
Write-Host "[KSE] Service registration removed."
Write-Host "[KSE] Recovery data and trust anchor were preserved."
Write-Host "[KSE] Remove the protected install directory manually only after owner review."
