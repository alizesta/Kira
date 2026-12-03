# Owner-run Windows sampler for Kira UI Task 8.
# Run from the repository root in Windows PowerShell 5.1 or newer.
[CmdletBinding()]
param(
    [int]$ProcessId = 0,
    [string]$Phase = "idle-visible",
    [int]$DurationSeconds = 90,
    [ValidateRange(250, 10000)]
    [int]$IntervalMilliseconds = 1000,
    [string]$OutputDirectory = ".\ui-performance-results"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if ($DurationSeconds -lt 5) {
    throw "DurationSeconds must be at least 5."
}

if ($ProcessId -le 0) {
    $candidate = Get-Process |
        Where-Object { $_.MainWindowTitle -match "Kira" } |
        Sort-Object StartTime |
        Select-Object -First 1
    if (-not $candidate) {
        throw "Could not find a process with a window title containing 'Kira'. Pass -ProcessId explicitly."
    }
    $ProcessId = $candidate.Id
}

$target = Get-Process -Id $ProcessId -ErrorAction Stop
$logicalProcessors = [Math]::Max(1, [int](Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors)
$computer = Get-CimInstance Win32_ComputerSystem
$os = Get-CimInstance Win32_OperatingSystem
$osVersion = Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion"
$gpuDevices = @(Get-CimInstance Win32_VideoController | ForEach-Object {
    [ordered]@{
        name = $_.Name
        driverVersion = $_.DriverVersion
        driverDate = $_.DriverDate
        adapterRamBytes = $_.AdapterRAM
    }
})

$systemDpi = $null
try {
    if (-not ("KiraUiDpi" -as [type])) {
        Add-Type -TypeDefinition @"
using System.Runtime.InteropServices;
public static class KiraUiDpi {
    [DllImport("user32.dll")]
    public static extern uint GetDpiForSystem();
}
"@
    }
    $systemDpi = [int][KiraUiDpi]::GetDpiForSystem()
} catch {
    $systemDpi = $null
}

$pythonRuntime = $null
try {
    $processPath = (Get-Process -Id $ProcessId).Path
    if ($processPath -and [IO.Path]::GetFileName($processPath) -match "^python(w)?\.exe$") {
        $pythonCode = @'
import json, sys
result = {"python": sys.version.split()[0]}
try:
    import PySide6
    from PySide6.QtCore import qVersion
    result["pyside6"] = PySide6.__version__
    result["qt"] = qVersion()
    from PySide6.QtWebEngineCore import qWebEngineChromiumVersion
    result["qtWebEngineChromium"] = qWebEngineChromiumVersion()
except Exception as exc:
    result["qtProbeError"] = str(exc)
print(json.dumps(result))
'@
        $pythonOutput = & $processPath -c $pythonCode 2>$null
        if ($LASTEXITCODE -eq 0 -and $pythonOutput) {
            $pythonRuntime = ($pythonOutput | Out-String | ConvertFrom-Json)
        }
    }
} catch {
    $pythonRuntime = @{ probeError = $_.Exception.Message }
}

$webView2Path = $null
$webView2Version = $null
$webViewCandidates = @(
    "${env:ProgramFiles(x86)}\Microsoft\EdgeWebView\Application\*\msedgewebview2.exe",
    "$env:ProgramFiles\Microsoft\EdgeWebView\Application\*\msedgewebview2.exe"
)
foreach ($pattern in $webViewCandidates) {
    $found = @(Get-ChildItem -Path $pattern -ErrorAction SilentlyContinue)
    if ($found.Count -gt 0) {
        $latest = $found | Sort-Object FullName -Descending | Select-Object -First 1
        $webView2Path = $latest.FullName
        $webView2Version = $latest.VersionInfo.ProductVersion
        break
    }
}

$nodeVersion = $null
try {
    $nodeVersion = (& node --version 2>$null | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { $nodeVersion = $null }
} catch {
    $nodeVersion = $null
}

$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$phaseSafe = ($Phase -replace "[^A-Za-z0-9_-]", "_")
$root = [System.IO.Path]::GetFullPath($OutputDirectory)
New-Item -ItemType Directory -Path $root -Force | Out-Null
$csvPath = Join-Path $root "kira-ui-$phaseSafe-$stamp.csv"
$metadataPath = Join-Path $root "kira-ui-$phaseSafe-$stamp.environment.json"
$summaryPath = Join-Path $root "kira-ui-$phaseSafe-$stamp.summary.json"

function Get-TargetProcessGroup {
    param([int]$RootProcessId)
    $inventory = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId)
    $ids = New-Object "System.Collections.Generic.HashSet[int]"
    [void]$ids.Add($RootProcessId)
    $changed = $true
    while ($changed) {
        $changed = $false
        foreach ($item in $inventory) {
            if ($ids.Contains([int]$item.ParentProcessId) -and $ids.Add([int]$item.ProcessId)) {
                $changed = $true
            }
        }
    }
    $group = @()
    foreach ($id in $ids) {
        $process = Get-Process -Id $id -ErrorAction SilentlyContinue
        if ($process) { $group += $process }
    }
    return $group
}

function Read-ProcessGpuUsage {
    param([int[]]$TargetProcessIds)
    try {
        $counter = Get-Counter -Counter "\GPU Engine(*)\Utilization Percentage" -MaxSamples 1 -ErrorAction Stop
        $matched = @($counter.CounterSamples | Where-Object {
            if ($_.InstanceName -match "(?i)(?:^|_)pid_(\d+)(?:_|$)") {
                $TargetProcessIds -contains [int]$Matches[1]
            } else {
                $false
            }
        })
        if ($matched.Count -eq 0) {
            return [ordered]@{ available = $true; totalEnginePercent = $null; engines = @() }
        }
        $engines = @($matched | ForEach-Object {
            $engineType = if ($_.InstanceName -match "(?i)engtype_([^_]+)") { $Matches[1] } else { "unknown" }
            [ordered]@{ engine = $engineType; utilizationPercent = [Math]::Round([double]$_.CookedValue, 3); instance = $_.InstanceName }
        })
        $total = ($engines | Measure-Object -Property utilizationPercent -Sum).Sum
        return [ordered]@{
            available = $true
            totalEnginePercent = [Math]::Round([double]$total, 3)
            engines = $engines
        }
    } catch {
        return [ordered]@{
            available = $false
            totalEnginePercent = $null
            engines = @()
            error = $_.Exception.Message
        }
    }
}

function Get-Percentile {
    param([double[]]$Values, [double]$Fraction)
    if (-not $Values -or $Values.Count -eq 0) { return $null }
    $orderedValues = @($Values | Sort-Object)
    $index = [Math]::Max(0, [Math]::Ceiling($Fraction * $orderedValues.Count) - 1)
    return [Math]::Round([double]$orderedValues[$index], 3)
}

function Get-MetricSummary {
    param([object[]]$Rows, [string]$Property)
    $values = @($Rows | ForEach-Object {
        $value = $_.$Property
        if ($null -ne $value -and -not [double]::IsNaN([double]$value) -and -not [double]::IsInfinity([double]$value)) { [double]$value }
    })
    if ($values.Count -eq 0) {
        return [ordered]@{ count = 0; p50 = $null; p95 = $null; p99 = $null; max = $null; mean = $null }
    }
    return [ordered]@{
        count = $values.Count
        p50 = (Get-Percentile -Values $values -Fraction 0.50)
        p95 = (Get-Percentile -Values $values -Fraction 0.95)
        p99 = (Get-Percentile -Values $values -Fraction 0.99)
        max = [Math]::Round([double](($values | Measure-Object -Maximum).Maximum), 3)
        mean = [Math]::Round([double](($values | Measure-Object -Average).Average), 3)
    }
}

$initial = Get-Process -Id $ProcessId -ErrorAction Stop
$processStart = $initial.StartTime
$initialGroup = @(Get-TargetProcessGroup -RootProcessId $ProcessId)
$previousCpuByPid = @{}
foreach ($process in $initialGroup) {
    $previousCpuByPid[[string]$process.Id] = [double]$process.CPU
    $seenProcessInfo[[string]$process.Id] = [ordered]@{ id = $process.Id; name = $process.ProcessName; executable = $process.Path }
}
$previousSampleTime = Get-Date
$startTime = $previousSampleTime
$endAt = $previousSampleTime.AddSeconds($DurationSeconds)
$rows = [System.Collections.Generic.List[object]]::new()
$gpuCounterAvailable = $true
$gpuCounterError = $null
$lastProcessTree = $initialGroup
$seenProcessInfo = @{}

Write-Host "Sampling process tree rooted at PID $ProcessId ($($initial.ProcessName)) for $DurationSeconds seconds."
Write-Host "Phase: $Phase | Interval: $IntervalMilliseconds ms"
Write-Host "Child QtWebEngine/WebView2 renderer and GPU processes are included when parented to the root process."
Write-Host "Keep the target UI in the requested workload state during the capture."

while ((Get-Date) -lt $endAt) {
    Start-Sleep -Milliseconds $IntervalMilliseconds
    $sampleTime = Get-Date
    $currentGroup = @(Get-TargetProcessGroup -RootProcessId $ProcessId)
    if (-not ($currentGroup | Where-Object { $_.Id -eq $ProcessId })) {
        Write-Warning "Target root process exited before the capture ended."
        break
    }

    $elapsedSeconds = [Math]::Max(0.001, ($sampleTime - $previousSampleTime).TotalSeconds)
    $cpuDelta = 0.0
    $currentCpuByPid = @{}
    foreach ($process in $currentGroup) {
        $pidKey = [string]$process.Id
        $seenProcessInfo[$pidKey] = [ordered]@{ id = $process.Id; name = $process.ProcessName; executable = $process.Path }
        $cpuNow = [double]$process.CPU
        if ($previousCpuByPid.ContainsKey($pidKey)) {
            $cpuDelta += [Math]::Max(0, ($cpuNow - [double]$previousCpuByPid[$pidKey]))
        }
        $currentCpuByPid[$pidKey] = $cpuNow
    }
    $cpuPercent = [Math]::Max(0, (($cpuDelta / $elapsedSeconds / $logicalProcessors) * 100))
    $processIds = @($currentGroup | ForEach-Object { $_.Id } | Sort-Object)
    $workingSetBytes = ($currentGroup | Measure-Object -Property WorkingSet64 -Sum).Sum
    $privateBytes = ($currentGroup | Measure-Object -Property PrivateMemorySize64 -Sum).Sum
    $threadCount = ($currentGroup | ForEach-Object { $_.Threads.Count } | Measure-Object -Sum).Sum
    $handleCount = ($currentGroup | Measure-Object -Property HandleCount -Sum).Sum
    $gpu = Read-ProcessGpuUsage -TargetProcessIds $processIds
    if (-not $gpu.available) {
        $gpuCounterAvailable = $false
        if (-not $gpuCounterError) { $gpuCounterError = $gpu.error }
    }

    $rows.Add([pscustomobject][ordered]@{
        timestamp = $sampleTime.ToString("o")
        phase = $Phase
        elapsedSeconds = [Math]::Round(($sampleTime - $startTime).TotalSeconds, 3)
        processCount = $currentGroup.Count
        processIds = ($processIds -join ",")
        cpuPercentOfTotalMachine = [Math]::Round($cpuPercent, 3)
        workingSetMB = [Math]::Round([double]$workingSetBytes / 1MB, 2)
        privateBytesMB = [Math]::Round([double]$privateBytes / 1MB, 2)
        threads = [int]$threadCount
        handles = [int]$handleCount
        processAgeSeconds = [Math]::Round(($sampleTime - $processStart).TotalSeconds, 1)
        gpuEnginePercentSummed = $gpu.totalEnginePercent
        gpuEngineCount = $gpu.engines.Count
    })

    $previousCpuByPid = $currentCpuByPid
    $previousSampleTime = $sampleTime
    $lastProcessTree = $currentGroup
    Write-Progress -Activity "Kira UI performance capture" -Status "$($rows.Count) samples ($Phase)" -PercentComplete ([Math]::Min(100, (($DurationSeconds - ($endAt - (Get-Date)).TotalSeconds) / $DurationSeconds) * 100))
}

Write-Progress -Activity "Kira UI performance capture" -Completed
if ($rows.Count -eq 0) {
    throw "No process samples were captured."
}

$rows | Export-Csv -Path $csvPath -NoTypeInformation -Encoding UTF8

$metadata = [ordered]@{
    schema = "kira.ui.windows-sampler.v1"
    capturedAt = (Get-Date).ToString("o")
    phase = $Phase
    process = [ordered]@{
        rootId = $ProcessId
        name = $initial.ProcessName
        executable = $initial.Path
        startTime = $processStart.ToString("o")
        ageAtCaptureEndSeconds = [Math]::Round(((Get-Date) - $processStart).TotalSeconds, 1)
        processTree = @($seenProcessInfo.Values | Sort-Object id)
    }
    workload = [ordered]@{
        durationRequestedSeconds = $DurationSeconds
        intervalRequestedMilliseconds = $IntervalMilliseconds
        samplesCaptured = $rows.Count
        outputCsv = [System.IO.Path]::GetFileName($csvPath)
    }
    system = [ordered]@{
        computerName = $env:COMPUTERNAME
        osCaption = $os.Caption
        osVersion = $os.Version
        osBuild = "$($osVersion.CurrentBuildNumber).$($osVersion.UBR)"
        osDisplayVersion = $osVersion.DisplayVersion
        cpuName = (Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name)
        logicalProcessors = $logicalProcessors
        totalPhysicalMemoryBytes = $computer.TotalPhysicalMemory
        systemDpi = $systemDpi
        gpuDevices = $gpuDevices
        webView2Executable = $webView2Path
        webView2Version = $webView2Version
        pythonQtRuntime = $pythonRuntime
        nodeVersion = $nodeVersion
    }
    gpuCounter = [ordered]@{
        available = $gpuCounterAvailable
        error = $gpuCounterError
        note = "GPU Engine utilization is summed across engines for the selected UI process tree; totals can exceed 100% and are not whole-adapter utilization."
    }
    tool = [ordered]@{
        powershellVersion = $PSVersionTable.PSVersion.ToString()
        counterPath = "\GPU Engine(*)\Utilization Percentage"
        sampleCount = $rows.Count
    }
}
$metadata | ConvertTo-Json -Depth 8 | Set-Content -Path $metadataPath -Encoding UTF8

$summary = [ordered]@{
    schema = "kira.ui.windows-summary.v1"
    phase = $Phase
    rootProcessId = $ProcessId
    sampleCount = $rows.Count
    cpuPercentOfTotalMachine = (Get-MetricSummary -Rows $rows.ToArray() -Property "cpuPercentOfTotalMachine")
    workingSetMB = (Get-MetricSummary -Rows $rows.ToArray() -Property "workingSetMB")
    privateBytesMB = (Get-MetricSummary -Rows $rows.ToArray() -Property "privateBytesMB")
    gpuEnginePercentSummed = (Get-MetricSummary -Rows $rows.ToArray() -Property "gpuEnginePercentSummed")
    note = "GPU values are sums across the selected UI process tree, not overall adapter utilization."
    csv = [System.IO.Path]::GetFileName($csvPath)
    environment = [System.IO.Path]::GetFileName($metadataPath)
}
$summary | ConvertTo-Json -Depth 6 | Set-Content -Path $summaryPath -Encoding UTF8

Write-Host ""
Write-Host "Capture complete."
Write-Host "CSV:      $csvPath"
Write-Host "Metadata: $metadataPath"
Write-Host "Summary:  $summaryPath"
Write-Host "Samples:  $($rows.Count)"
Write-Host "CPU P95:  $($summary.cpuPercentOfTotalMachine.p95)% of total machine capacity"
Write-Host "RAM P95:  $($summary.workingSetMB.p95) MB working set"
if ($gpuCounterAvailable) {
    Write-Host "GPU P95:  $($summary.gpuEnginePercentSummed.p95)% summed process-engine utilization"
} else {
    Write-Warning "GPU performance counters unavailable: $gpuCounterError"
}
