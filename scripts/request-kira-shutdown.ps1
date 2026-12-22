$ErrorActionPreference = "Stop"

$base = if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { $env:TEMP }
if (-not $base) { throw "Neither LOCALAPPDATA nor TEMP is available." }

$projectDirectory = Join-Path $base "ProjectKira"
$markerPath = Join-Path $projectDirectory "updater-shutdown.request"
New-Item -ItemType Directory -Path $projectDirectory -Force | Out-Null
Remove-Item -LiteralPath $markerPath -Force -ErrorAction SilentlyContinue
[System.IO.File]::WriteAllText($markerPath, "KIRA_UPDATE_SHUTDOWN_V1", [System.Text.Encoding]::ASCII)

try {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class KiraUpdaterWindowCloser
{
    private const uint WmClose = 0x0010;
    private const uint SmtoAbortIfHung = 0x0002;

    private delegate bool EnumWindowsCallback(IntPtr window, IntPtr state);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsCallback callback, IntPtr state);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

    [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", SetLastError = true)]
    private static extern IntPtr SendMessageTimeout(
        IntPtr window,
        uint message,
        IntPtr wParam,
        IntPtr lParam,
        uint flags,
        uint timeout,
        out IntPtr result);

    public static int RequestClose(int processId)
    {
        var targets = new List<IntPtr>();
        EnumWindows(delegate(IntPtr window, IntPtr state)
        {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner == (uint)processId)
                targets.Add(window);
            return true;
        }, IntPtr.Zero);

        foreach (var window in targets)
        {
            IntPtr result;
            SendMessageTimeout(window, WmClose, IntPtr.Zero, IntPtr.Zero,
                SmtoAbortIfHung, 2000, out result);
        }
        return targets.Count;
    }
}
'@ -ErrorAction Stop

    $processes = @(Get-Process -Name "kira-desktop" -ErrorAction SilentlyContinue)
    if ($processes.Count -eq 0) {
        Remove-Item -LiteralPath $markerPath -Force -ErrorAction SilentlyContinue
        Write-Output "[OK] Kira exited before the close request."
        return
    }

    $windowCount = 0
    foreach ($process in $processes) {
        $windowCount += [KiraUpdaterWindowCloser]::RequestClose($process.Id)
    }

    if ($windowCount -eq 0) {
        throw "Kira is running but no top-level Kira window could receive a graceful close request."
    }

    Write-Output "[ACTION] Sent a graceful close request to $windowCount Kira window(s)."
}
catch {
    Remove-Item -LiteralPath $markerPath -Force -ErrorAction SilentlyContinue
    throw
}
