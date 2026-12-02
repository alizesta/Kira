# Read-only Windows environment probe for the Kira Web UI platform spike.
# This script does not install packages, change registry values, or launch the app.

$ErrorActionPreference = "SilentlyContinue"
$repoRoot = Split-Path -Parent $PSScriptRoot

function Get-CommandVersion([string]$Name, [string[]]$Arguments = @("--version")) {
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if (-not $cmd) { return "NOT INSTALLED" }
    $value = (& $cmd.Source @Arguments 2>&1 | Out-String).Trim()
    if ([string]::IsNullOrWhiteSpace($value)) { return "FOUND (version unavailable)" }
    return $value
}

function Get-PythonProbe {
    $candidates = @(
        (Join-Path $repoRoot ".venv\Scripts\python.exe"),
        (Join-Path $repoRoot "venv\Scripts\python.exe")
    )
    $python = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $python) {
        $command = Get-Command python -ErrorAction SilentlyContinue
        if ($command) { $python = $command.Source }
    }
    if (-not $python) { return @{ executable = "NOT INSTALLED"; result = "Python not found" } }

    $code = @'
import json
result = {"python": None, "pyside6": None, "qt": None, "webengine": False, "webchannel": False, "errors": []}
import sys
result["python"] = sys.version.split()[0]
try:
    import PySide6
    result["pyside6"] = PySide6.__version__
    from PySide6.QtCore import qVersion
    result["qt"] = qVersion()
except Exception as exc:
    result["errors"].append("PySide6: " + type(exc).__name__ + ": " + str(exc))
try:
    from PySide6.QtWebEngineWidgets import QWebEngineView
    result["webengine"] = True
except Exception as exc:
    result["errors"].append("QtWebEngine: " + type(exc).__name__ + ": " + str(exc))
try:
    from PySide6.QtWebChannel import QWebChannel
    result["webchannel"] = True
except Exception as exc:
    result["errors"].append("QtWebChannel: " + type(exc).__name__ + ": " + str(exc))
print(json.dumps(result))
'@
    $raw = & $python -c $code 2>&1 | Out-String
    try { return @{ executable = $python; result = ($raw.Trim() | ConvertFrom-Json) } }
    catch { return @{ executable = $python; result = $raw.Trim() } }
}

function Get-WebView2Runtime {
    $found = @()
    $roots = @(
        "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients",
        "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients"
    )
    foreach ($root in $roots) {
        if (-not (Test-Path $root)) { continue }
        foreach ($key in Get-ChildItem $root) {
            $item = Get-ItemProperty $key.PSPath
            $label = "$($item.name) $($item.appName) $($key.PSChildName)"
            if ($label -match "WebView2") {
                $found += [pscustomobject]@{
                    Name = ($item.name, $item.appName | Where-Object { $_ } | Select-Object -First 1)
                    Version = $item.pv
                    RegistryPath = $key.Name
                }
            }
        }
    }
    if ($found.Count -eq 0) { return @("NOT FOUND IN EDGEUPDATE REGISTRY") }
    return $found
}

$os = Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion"
$computer = Get-CimInstance Win32_ComputerSystem
$gpu = @(Get-CimInstance Win32_VideoController | ForEach-Object {
    [pscustomobject]@{ Name = $_.Name; DriverVersion = $_.DriverVersion }
})
$display = $null
try {
    Add-Type -AssemblyName System.Windows.Forms
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen
    if ($screen) {
        $display = @{
            Width = $screen.Bounds.Width
            Height = $screen.Bounds.Height
        }
    }
} catch {}
$dpi = (Get-ItemProperty "HKCU:\Control Panel\Desktop").LogPixels
$dpiScale = if ($dpi -and [int]$dpi -gt 0) { [math]::Round(([int]$dpi / 96.0) * 100, 1) } else { "UNKNOWN" }

$result = [ordered]@{
    captured_at = (Get-Date).ToString("o")
    computer = $env:COMPUTERNAME
    windows = @{
        product = $os.ProductName
        display_version = $os.DisplayVersion
        build = "$($os.CurrentBuild).$($os.UBR)"
    }
    hardware = @{
        cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name)
        memory_gb = if ($computer.TotalPhysicalMemory) { [math]::Round($computer.TotalPhysicalMemory / 1GB, 1) } else { "UNKNOWN" }
        gpus = $gpu
    }
    display = @{ primary = $display; scale_percent = $dpiScale }
    toolchain = @{
        node = Get-CommandVersion "node"
        npm = Get-CommandVersion "npm"
        rustc = Get-CommandVersion "rustc"
        cargo = Get-CommandVersion "cargo"
        python = Get-PythonProbe
    }
    webview2_runtime = Get-WebView2Runtime
}

$result | ConvertTo-Json -Depth 8
