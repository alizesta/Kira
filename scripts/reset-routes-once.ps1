# One-shot route & provider reset script for AOne (2026-12-17).
# Clears non-Google provider configs and cached routes once without touching
# Windows Credential Manager or unrelated user settings.

$ErrorActionPreference = 'Stop'

function Resolve-AOneDataDir {
    $candidates = New-Object System.Collections.Generic.List[string]

    if (-not [string]::IsNullOrWhiteSpace($env:KIRA_DATA_DIR)) {
        $candidates.Add($env:KIRA_DATA_DIR.Trim())
    }

    if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        $installPathFile = Join-Path $env:LOCALAPPDATA 'ProjectKira\install_path.txt'
        if (Test-Path -LiteralPath $installPathFile -PathType Leaf) {
            try {
                $rawLine = Get-Content -LiteralPath $installPathFile -TotalCount 1 -ErrorAction Stop
                if (-not [string]::IsNullOrWhiteSpace($rawLine)) {
                    $candidates.Add($rawLine.Trim())
                }
            } catch {
                Write-Warning "[reset-routes-once] Could not read install_path.txt: $($_.Exception.Message)"
            }
        }
    }

    $candidates.Add('A:\Project KIRA\Kira Attachments')

    if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        $candidates.Add((Join-Path $env:LOCALAPPDATA 'Kira'))
    }

    if (-not [string]::IsNullOrWhiteSpace($env:APPDATA)) {
        $candidates.Add((Join-Path $env:APPDATA 'Kira'))
    }

    foreach ($dir in $candidates) {
        if (-not [string]::IsNullOrWhiteSpace($dir) -and (Test-Path -LiteralPath $dir -PathType Container)) {
            return $dir
        }
    }

    return $null
}

function Write-Utf8NoBom {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Content
    )
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $Content, $utf8NoBom)
}

try {
    $dataDir = Resolve-AOneDataDir
    if (-not $dataDir) {
        Write-Warning '[reset-routes-once] AOne data directory not found; skipping one-shot reset.'
        exit 0
    }

    $markerPath = Join-Path $dataDir '.routes_reset_20261217.done'
    if (Test-Path -LiteralPath $markerPath -PathType Leaf) {
        exit 0
    }

    $runningAOne = Get-Process -Name 'aone-desktop', 'aone_host', 'aone-host' -ErrorAction SilentlyContinue
    if ($runningAOne) {
        throw 'AOne is running; close the application before applying the one-shot route reset.'
    }

    $timestamp = Get-Date -Format 'yyyyMMdd_HHmmss'
    $providersPath = Join-Path $dataDir 'providers_user.json'
    $settingsPath = Join-Path $dataDir 'settings.json'

    $updatedItems = New-Object System.Collections.Generic.List[string]
    $hadError = $false

    if (Test-Path -LiteralPath $providersPath -PathType Leaf) {
        try {
            $providersBackup = "$providersPath.bak.$timestamp"
            Copy-Item -LiteralPath $providersPath -Destination $providersBackup -Force
            Write-Utf8NoBom -Path $providersPath -Content '{"providers":[],"routes":[]}'
            $updatedItems.Add('providers_user.json')
        } catch {
            $hadError = $true
            Write-Warning "[reset-routes-once] Could not update providers_user.json: $($_.Exception.Message)"
        }
    }

    if (Test-Path -LiteralPath $settingsPath -PathType Leaf) {
        try {
            $settingsBackup = "$settingsPath.bak.$timestamp"
            Copy-Item -LiteralPath $settingsPath -Destination $settingsBackup -Force

            $rawSettings = Get-Content -LiteralPath $settingsPath -Raw -Encoding UTF8
            if (-not [string]::IsNullOrWhiteSpace($rawSettings)) {
                $settings = $rawSettings | ConvertFrom-Json

                $settings | Add-Member -NotePropertyName 'provider_order' -NotePropertyValue @() -Force
                # Keep the legacy Google alias, if present; discard every custom provider record.
                $googleProvider = $null
                if ($null -ne $settings.providers -and $null -ne $settings.providers.PSObject.Properties['google']) {
                    $googleProvider = $settings.providers.google
                }
                $remainingProviders = [PSCustomObject]@{}
                if ($null -ne $googleProvider) {
                    $remainingProviders | Add-Member -NotePropertyName 'google' -NotePropertyValue $googleProvider -Force
                }
                $settings | Add-Member -NotePropertyName 'providers' -NotePropertyValue $remainingProviders -Force

                $allowlist = [PSCustomObject]@{
                    surface    = @()
                    deep       = @()
                    reflection = @()
                    memory     = @()
                }
                $settings | Add-Member -NotePropertyName 'role_provider_allowlist' -NotePropertyValue $allowlist -Force

                $settings | Add-Member -NotePropertyName 'gemini_live_provider' -NotePropertyValue '' -Force

                # Keep the journal intact: Host startup uses provider:* entries to retire
                # orphaned non-Google Credential Manager entries. Clearing it would orphan secrets.
                if ($null -eq $settings.PSObject.Properties['secret_migration']) {
                    $settings | Add-Member -NotePropertyName 'secret_migration' -NotePropertyValue ([PSCustomObject]@{
                        v = 1
                        entries = [PSCustomObject]@{}
                    }) -Force
                } elseif ($settings.secret_migration.v -ne 1 -or $null -eq $settings.secret_migration.entries) {
                    throw 'secret_migration journal is malformed; refusing to discard credential ownership records.'
                }

                $settings | Add-Member -NotePropertyName 'default_route_id' -NotePropertyValue '' -Force
                $settings | Add-Member -NotePropertyName 'manual_route_id' -NotePropertyValue '' -Force
                $settings | Add-Member -NotePropertyName 'failover_enabled' -NotePropertyValue $true -Force

                $jsonOut = $settings | ConvertTo-Json -Depth 32
                Write-Utf8NoBom -Path $settingsPath -Content $jsonOut
                $updatedItems.Add('settings.json')
            } else {
                $hadError = $true
                Write-Warning '[reset-routes-once] settings.json is empty; leaving untouched and refusing to mark reset complete.'
            }
        } catch {
            $hadError = $true
            Write-Warning "[reset-routes-once] Could not update settings.json: $($_.Exception.Message)"
        }
    }

    if ($hadError) {
        Write-Error '[reset-routes-once] Finished with warnings; marker not created so it can retry next update.'
        exit 1
    }

    $markerContent = "reset-routes-once completed at $(Get-Date -Format 'o')`n"
    Write-Utf8NoBom -Path $markerPath -Content $markerContent

    if ($updatedItems.Count -gt 0) {
        Write-Host "[OK] One-shot routes reset complete in $dataDir ($($updatedItems -join ', ')); backups saved with suffix .bak.$timestamp."
    } else {
        Write-Host "[OK] One-shot routes reset marker written in $dataDir (no existing provider/settings files to clear)."
    }
} catch {
    Write-Error "[reset-routes-once] Unexpected error: $($_.Exception.Message)"
    exit 1
}
