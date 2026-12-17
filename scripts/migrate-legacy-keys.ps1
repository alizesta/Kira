<#
.SYNOPSIS
    Migrates legacy DPAPI-protected API keys from Kira's settings.json (and GEMINI_API_KEY env var)
    into Windows Credential Manager using Kira's current target names and UTF-8 blob format.

.DESCRIPTION
    Standalone, auditable migration script that respects SEC-014 (does not re-introduce DPAPI
    decryption into the Rust runtime). Matches:
      - Legacy DpapiSecretStore format: "dpapi:<standard-base64>", CurrentUser scope, no entropy,
        CRYPTPROTECT_UI_FORBIDDEN (0x1), max encoded length 8192.
      - WindowsCredentialVault format: CRED_TYPE_GENERIC (1), CRED_PERSIST_LOCAL_MACHINE (2),
        raw UTF-8 CredentialBlob bytes (max 2560 bytes), null UserName/Comment.
      - secret_migration journal schema: v = 1, entries.<id>.state = "migrated".

    Never prints, logs, or exposes any API key value, length, or prefix.

.PARAMETER SettingsPath
    Optional explicit path to Kira's settings.json.

.PARAMETER Force
    Overwrite existing credentials in Windows Credential Manager if already present.

.PARAMETER WhatIf
    Dry-run mode: inspect and decrypt in memory, print planned actions, and make no changes.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\scripts\migrate-legacy-keys.ps1 -WhatIf

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\scripts\migrate-legacy-keys.ps1
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $false)]
    [string]$SettingsPath,

    [Parameter(Mandatory = $false)]
    [switch]$Force,

    [Parameter(Mandatory = $false)]
    [switch]$WhatIf
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Native Win32 helpers for exact parity with Kira's Rust DPAPI and WindowsCredentialVault code.
$NativeSource = @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

public static class KiraLegacyMigrateNative
{
    public const int CRED_TYPE_GENERIC = 1;
    public const int CRED_PERSIST_LOCAL_MACHINE = 2;
    public const int ERROR_NOT_FOUND = 1168;
    public const int MAX_CREDENTIAL_BLOB_BYTES = 2560;
    public const uint CRYPTPROTECT_UI_FORBIDDEN = 0x1;

    [StructLayout(LayoutKind.Sequential)]
    private struct DATA_BLOB
    {
        public uint cbData;
        public IntPtr pbData;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct CREDENTIAL
    {
        public uint Flags;
        public uint Type;
        public string TargetName;
        public string Comment;
        public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten;
        public uint CredentialBlobSize;
        public IntPtr CredentialBlob;
        public uint Persist;
        public uint AttributeCount;
        public IntPtr Attributes;
        public string TargetAlias;
        public string UserName;
    }

    [DllImport("crypt32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool CryptUnprotectData(
        ref DATA_BLOB pDataIn,
        IntPtr ppszDataDescr,
        IntPtr pOptionalEntropy,
        IntPtr pvReserved,
        IntPtr pPromptStruct,
        uint dwFlags,
        out DATA_BLOB pDataOut);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr LocalFree(IntPtr hMem);

    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool CredReadW(
        string target,
        uint type,
        uint reservedFlag,
        out IntPtr credentialPtr);

    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    private static extern bool CredWriteW(
        ref CREDENTIAL credential,
        uint flags);

    [DllImport("advapi32.dll", SetLastError = true)]
    private static extern void CredFree(IntPtr cred);

    public static byte[] UnprotectCurrentUserNoEntropy(byte[] protectedBytes)
    {
        if (protectedBytes == null || protectedBytes.Length == 0)
        {
            throw new ArgumentException("Empty protected payload.");
        }

        IntPtr inPtr = Marshal.AllocHGlobal(protectedBytes.Length);
        DATA_BLOB outBlob = new DATA_BLOB();
        try
        {
            Marshal.Copy(protectedBytes, 0, inPtr, protectedBytes.Length);
            DATA_BLOB inBlob = new DATA_BLOB
            {
                cbData = (uint)protectedBytes.Length,
                pbData = inPtr
            };

            bool ok = CryptUnprotectData(
                ref inBlob,
                IntPtr.Zero,
                IntPtr.Zero,
                IntPtr.Zero,
                IntPtr.Zero,
                CRYPTPROTECT_UI_FORBIDDEN,
                out outBlob);

            if (!ok)
            {
                int err = Marshal.GetLastWin32Error();
                throw new Win32Exception(err, "DPAPI decryption failed (Win32 error " + err + ").");
            }

            if (outBlob.cbData == 0 || outBlob.pbData == IntPtr.Zero)
            {
                throw new InvalidOperationException("DPAPI returned an empty secret.");
            }

            byte[] plain = new byte[outBlob.cbData];
            Marshal.Copy(outBlob.pbData, plain, 0, (int)outBlob.cbData);
            return plain;
        }
        finally
        {
            for (int i = 0; i < protectedBytes.Length; i++) { }
            Marshal.FreeHGlobal(inPtr);
            if (outBlob.pbData != IntPtr.Zero)
            {
                if (outBlob.cbData > 0)
                {
                    byte[] zeros = new byte[outBlob.cbData];
                    Marshal.Copy(zeros, 0, outBlob.pbData, (int)outBlob.cbData);
                }
                LocalFree(outBlob.pbData);
            }
        }
    }

    public static bool CredentialExists(string targetName)
    {
        IntPtr credPtr;
        bool ok = CredReadW(targetName, CRED_TYPE_GENERIC, 0, out credPtr);
        if (ok)
        {
            CredFree(credPtr);
            return true;
        }
        int err = Marshal.GetLastWin32Error();
        if (err == ERROR_NOT_FOUND)
        {
            return false;
        }
        throw new Win32Exception(err, "CredReadW failed (Win32 error " + err + ").");
    }

    public static void WriteGenericUtf8(string targetName, byte[] utf8SecretBytes)
    {
        if (utf8SecretBytes == null || utf8SecretBytes.Length == 0)
        {
            throw new ArgumentException("Secret is empty.");
        }
        if (utf8SecretBytes.Length > MAX_CREDENTIAL_BLOB_BYTES)
        {
            throw new ArgumentException("Secret exceeds Windows Credential Manager 2560-byte limit.");
        }

        IntPtr blobPtr = Marshal.AllocHGlobal(utf8SecretBytes.Length);
        try
        {
            Marshal.Copy(utf8SecretBytes, 0, blobPtr, utf8SecretBytes.Length);
            CREDENTIAL cred = new CREDENTIAL
            {
                Flags = 0,
                Type = CRED_TYPE_GENERIC,
                TargetName = targetName,
                Comment = null,
                CredentialBlobSize = (uint)utf8SecretBytes.Length,
                CredentialBlob = blobPtr,
                Persist = CRED_PERSIST_LOCAL_MACHINE,
                AttributeCount = 0,
                Attributes = IntPtr.Zero,
                TargetAlias = null,
                UserName = null
            };

            if (!CredWriteW(ref cred, 0))
            {
                int err = Marshal.GetLastWin32Error();
                throw new Win32Exception(err, "CredWriteW failed (Win32 error " + err + ").");
            }
        }
        finally
        {
            byte[] zeros = new byte[utf8SecretBytes.Length];
            Marshal.Copy(zeros, 0, blobPtr, utf8SecretBytes.Length);
            Marshal.FreeHGlobal(blobPtr);
        }
    }
}
'@

if ($env:OS -ne 'Windows_NT') {
    throw 'This migration script must be run on Windows.'
}

if (-not ('KiraLegacyMigrateNative' -as [type])) {
    Add-Type -TypeDefinition $NativeSource -Language CSharp
}

function Resolve-KiraSettingsPath {
    param([string]$ExplicitPath)

    if (-not [string]::IsNullOrWhiteSpace($ExplicitPath)) {
        return $ExplicitPath
    }

    $candidates = New-Object System.Collections.Generic.List[string]

    if (-not [string]::IsNullOrWhiteSpace($env:KIRA_DATA_DIR)) {
        $candidates.Add((Join-Path $env:KIRA_DATA_DIR 'settings.json'))
    }

    if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        $installMarker = Join-Path $env:LOCALAPPDATA 'ProjectKira\install_path.txt'
        if (Test-Path -LiteralPath $installMarker -PathType Leaf) {
            try {
                $markerText = (Get-Content -LiteralPath $installMarker -Raw -ErrorAction Stop).Trim()
                if (-not [string]::IsNullOrWhiteSpace($markerText)) {
                    $candidates.Add((Join-Path $markerText 'settings.json'))
                }
            } catch {
                # Ignore unreadable installer marker and continue checking other candidates.
            }
        }
    }

    $driveADir = 'A:\Project KIRA\Kira Attachments'
    if (Test-Path -LiteralPath $driveADir -PathType Container) {
        $candidates.Add((Join-Path $driveADir 'settings.json'))
    }

    if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        $candidates.Add((Join-Path $env:LOCALAPPDATA 'Kira\settings.json'))
    }

    if (-not [string]::IsNullOrWhiteSpace($env:APPDATA)) {
        $candidates.Add((Join-Path $env:APPDATA 'Kira\settings.json'))
    }

    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return $candidate
        }
    }

    return $null
}

function Has-JsonProperty {
    param(
        [Parameter(Mandatory = $false)]$Object,
        [Parameter(Mandatory = $true)][string]$Name
    )
    if ($null -eq $Object) { return $false }
    return ($null -ne $Object.PSObject.Properties[$Name])
}

function Ensure-JournalEntryState {
    param(
        [Parameter(Mandatory = $true)]$SettingsObject,
        [Parameter(Mandatory = $true)][string]$JournalId,
        [Parameter(Mandatory = $true)][string]$State
    )
    if (-not (Has-JsonProperty -Object $SettingsObject -Name 'secret_migration') -or $null -eq $SettingsObject.secret_migration) {
        $journal = [PSCustomObject]@{
            v       = 1
            entries = [PSCustomObject]@{}
        }
        $SettingsObject | Add-Member -NotePropertyName 'secret_migration' -NotePropertyValue $journal -Force
    }
    $journalObj = $SettingsObject.secret_migration
    if (-not (Has-JsonProperty -Object $journalObj -Name 'v')) {
        $journalObj | Add-Member -NotePropertyName 'v' -NotePropertyValue 1 -Force
    } else {
        $journalObj.v = 1
    }
    if (-not (Has-JsonProperty -Object $journalObj -Name 'entries') -or $null -eq $journalObj.entries) {
        $journalObj | Add-Member -NotePropertyName 'entries' -NotePropertyValue ([PSCustomObject]@{}) -Force
    }
    $entriesObj = $journalObj.entries
    if (-not (Has-JsonProperty -Object $entriesObj -Name $JournalId) -or $null -eq $entriesObj.$JournalId) {
        $entriesObj | Add-Member -NotePropertyName $JournalId -NotePropertyValue ([PSCustomObject]@{ state = $State }) -Force
    } else {
        $entryObj = $entriesObj.$JournalId
        if (-not (Has-JsonProperty -Object $entryObj -Name 'state')) {
            $entryObj | Add-Member -NotePropertyName 'state' -NotePropertyValue $State -Force
        } else {
            $entryObj.state = $State
        }
    }
}

function ConvertFrom-LegacyDpapiToUtf8Bytes {
    param([Parameter(Mandatory = $true)][string]$StoredValue)

    if (-not $StoredValue.StartsWith('dpapi:', [System.StringComparison]::Ordinal)) {
        throw 'Value does not have dpapi: prefix.'
    }
    $encoded = $StoredValue.Substring(6)
    if ($encoded.Length -eq 0 -or $encoded.Length -gt 8192) {
        throw 'Invalid legacy DPAPI payload size.'
    }

    $cipherBytes = [Convert]::FromBase64String($encoded)
    $plainBytes = $null
    $trimmedBytes = $null
    try {
        $plainBytes = [KiraLegacyMigrateNative]::UnprotectCurrentUserNoEntropy($cipherBytes)
        $utf8Strict = New-Object System.Text.UTF8Encoding($false, $true)
        $decoded = $utf8Strict.GetString($plainBytes).Trim()
        if ([string]::IsNullOrEmpty($decoded)) {
            throw 'Decrypted value is empty.'
        }
        $trimmedBytes = [System.Text.Encoding]::UTF8.GetBytes($decoded)
        $decoded = $null
        if ($trimmedBytes.Length -gt [KiraLegacyMigrateNative]::MAX_CREDENTIAL_BLOB_BYTES) {
            throw 'Decrypted secret exceeds Windows Credential Manager 2560-byte limit.'
        }
        return ,$trimmedBytes
    }
    finally {
        if ($null -ne $cipherBytes) { [Array]::Clear($cipherBytes, 0, $cipherBytes.Length) }
        if ($null -ne $plainBytes) { [Array]::Clear($plainBytes, 0, $plainBytes.Length) }
    }
}

function Add-ResultRow {
    param(
        [System.Collections.Generic.List[object]]$Results,
        [string]$Key,
        [string]$Target,
        [string]$Source,
        [string]$Status,
        [string]$Note
    )
    $Results.Add([PSCustomObject]@{
        Key    = $Key
        Target = $Target
        Source = $Source
        Status = $Status
        Note   = $Note
    })
}

$results = New-Object System.Collections.Generic.List[object]
$resolvedSettingsPath = Resolve-KiraSettingsPath -ExplicitPath $SettingsPath
$settings = $null
$settingsChanged = $false
$googleHandledByDpapi = $false

if ($null -ne $resolvedSettingsPath) {
    Write-Host "Using settings file: $resolvedSettingsPath"
    $rawJson = Get-Content -LiteralPath $resolvedSettingsPath -Raw -Encoding UTF8
    $settings = $rawJson | ConvertFrom-Json
} else {
    Write-Host "settings.json not found in Kira's default locations; checking GEMINI_API_KEY env var only."
}

$migrateItem = {
    param(
        [string]$Label,
        [string]$Target,
        [string]$JournalId,
        [string]$StoredValue,
        [scriptblock]$ClearLegacyField
    )

    $exists = $false
    try {
        $exists = [KiraLegacyMigrateNative]::CredentialExists($Target)
    } catch {
        Add-ResultRow -Results $results -Key $Label -Target $Target -Source 'settings.json' -Status 'failed' -Note $_.Exception.Message
        return $false
    }

    if ($exists -and -not $Force) {
        Add-ResultRow -Results $results -Key $Label -Target $Target -Source 'settings.json' -Status 'skipped-already-present' -Note 'Use -Force to overwrite'
        return $false
    }

    $utf8Bytes = $null
    try {
        $utf8Bytes = ConvertFrom-LegacyDpapiToUtf8Bytes -StoredValue $StoredValue
        if ($WhatIf) {
            Add-ResultRow -Results $results -Key $Label -Target $Target -Source 'settings.json' -Status 'would-migrate' -Note 'Dry run (no changes written)'
            return $true
        }
        [KiraLegacyMigrateNative]::WriteGenericUtf8($Target, $utf8Bytes)
        & $ClearLegacyField
        Ensure-JournalEntryState -SettingsObject $settings -JournalId $JournalId -State 'migrated'
        $script:settingsChanged = $true
        Add-ResultRow -Results $results -Key $Label -Target $Target -Source 'settings.json' -Status 'migrated' -Note 'Stored in Credential Manager'
        return $true
    }
    catch {
        Add-ResultRow -Results $results -Key $Label -Target $Target -Source 'settings.json' -Status 'failed' -Note $_.Exception.Message
        return $false
    }
    finally {
        if ($null -ne $utf8Bytes) { [Array]::Clear($utf8Bytes, 0, $utf8Bytes.Length) }
    }
}

if ($null -ne $settings) {
    # 1. google_api_key -> kira:provider:google
    if ((Has-JsonProperty -Object $settings -Name 'google_api_key') -and ($settings.google_api_key -is [string]) -and $settings.google_api_key.StartsWith('dpapi:', [System.StringComparison]::Ordinal)) {
        $googleHandledByDpapi = $true
        [void](& $migrateItem 'google_api_key' 'kira:provider:google' 'provider:google' $settings.google_api_key { $settings.google_api_key = '' })
    }

    # 2. Legacy providers.google.api_key -> kira:provider:google
    if ((Has-JsonProperty -Object $settings -Name 'providers') -and $null -ne $settings.providers -and (Has-JsonProperty -Object $settings.providers -Name 'google')) {
        $googleProvider = $settings.providers.google
        if ((Has-JsonProperty -Object $googleProvider -Name 'api_key') -and ($googleProvider.api_key -is [string]) -and $googleProvider.api_key.StartsWith('dpapi:', [System.StringComparison]::Ordinal)) {
            if (-not $googleHandledByDpapi) {
                $googleHandledByDpapi = $true
                [void](& $migrateItem 'providers.google.api_key' 'kira:provider:google' 'provider:google' $googleProvider.api_key { $googleProvider.api_key = '' })
            } else {
                Add-ResultRow -Results $results -Key 'providers.google.api_key' -Target 'kira:provider:google' -Source 'settings.json' -Status 'skipped-already-present' -Note 'Handled via google_api_key'
            }
        }
    }

    # 3. tavily_api_key -> kira:tavily
    if ((Has-JsonProperty -Object $settings -Name 'tavily_api_key') -and ($settings.tavily_api_key -is [string]) -and $settings.tavily_api_key.StartsWith('dpapi:', [System.StringComparison]::Ordinal)) {
        [void](& $migrateItem 'tavily_api_key' 'kira:tavily' 'tavily' $settings.tavily_api_key { $settings.tavily_api_key = '' })
    }

    # 4. Custom providers.<id>.api_key -> kira:provider:<lowercase-id>
    if ((Has-JsonProperty -Object $settings -Name 'providers') -and $null -ne $settings.providers) {
        foreach ($prop in $settings.providers.PSObject.Properties) {
            $rawId = [string]$prop.Name
            $lowerId = $rawId.ToLowerInvariant()
            if ($lowerId -eq 'google') { continue }
            if ($lowerId -notmatch '^[a-z0-9_-]{1,64}$') {
                Add-ResultRow -Results $results -Key "providers.$rawId.api_key" -Target '(invalid-id)' -Source 'settings.json' -Status 'failed' -Note 'Provider ID failed validation'
                continue
            }
            $providerObj = $prop.Value
            if ($null -ne $providerObj -and (Has-JsonProperty -Object $providerObj -Name 'api_key') -and ($providerObj.api_key -is [string]) -and $providerObj.api_key.StartsWith('dpapi:', [System.StringComparison]::Ordinal)) {
                $targetName = "kira:provider:$lowerId"
                $journalId = "provider:$lowerId"
                $localProviderObj = $providerObj
                [void](& $migrateItem "providers.$rawId.api_key" $targetName $journalId $providerObj.api_key { $localProviderObj.api_key = '' })
            }
        }
    }
}

# 5. Fallback: GEMINI_API_KEY env var -> kira:provider:google (only if missing & no DPAPI google key found)
if (-not $googleHandledByDpapi) {
    $envKey = $env:GEMINI_API_KEY
    if (-not [string]::IsNullOrWhiteSpace($envKey)) {
        $googleExists = $false
        try {
            $googleExists = [KiraLegacyMigrateNative]::CredentialExists('kira:provider:google')
        } catch {
            Add-ResultRow -Results $results -Key 'GEMINI_API_KEY' -Target 'kira:provider:google' -Source 'env:GEMINI_API_KEY' -Status 'failed' -Note $_.Exception.Message
            $googleExists = $true
        }

        if ($googleExists -and -not $Force) {
            Add-ResultRow -Results $results -Key 'GEMINI_API_KEY' -Target 'kira:provider:google' -Source 'env:GEMINI_API_KEY' -Status 'skipped-already-present' -Note 'Use -Force to overwrite'
        } else {
            $envBytes = $null
            try {
                $trimmed = $envKey.Trim()
                $envBytes = [System.Text.Encoding]::UTF8.GetBytes($trimmed)
                $trimmed = $null
                if ($envBytes.Length -gt [KiraLegacyMigrateNative]::MAX_CREDENTIAL_BLOB_BYTES) {
                    throw 'GEMINI_API_KEY exceeds Windows Credential Manager 2560-byte limit.'
                }
                if ($WhatIf) {
                    Add-ResultRow -Results $results -Key 'GEMINI_API_KEY' -Target 'kira:provider:google' -Source 'env:GEMINI_API_KEY' -Status 'would-migrate' -Note 'Dry run (no changes written)'
                } else {
                    [KiraLegacyMigrateNative]::WriteGenericUtf8('kira:provider:google', $envBytes)
                    if ($null -ne $settings) {
                        Ensure-JournalEntryState -SettingsObject $settings -JournalId 'provider:google' -State 'migrated'
                        $settingsChanged = $true
                    }
                    Add-ResultRow -Results $results -Key 'GEMINI_API_KEY' -Target 'kira:provider:google' -Source 'env:GEMINI_API_KEY' -Status 'migrated' -Note 'Stored in Credential Manager'
                }
            } catch {
                Add-ResultRow -Results $results -Key 'GEMINI_API_KEY' -Target 'kira:provider:google' -Source 'env:GEMINI_API_KEY' -Status 'failed' -Note $_.Exception.Message
            } finally {
                if ($null -ne $envBytes) { [Array]::Clear($envBytes, 0, $envBytes.Length) }
                $envKey = $null
            }
        }
    } else {
        Add-ResultRow -Results $results -Key 'google' -Target 'kira:provider:google' -Source 'none' -Status 'not-found' -Note 'No legacy DPAPI key or GEMINI_API_KEY found'
    }
}

# Backup and save settings.json if updated.
if ($settingsChanged -and -not $WhatIf -and $null -ne $resolvedSettingsPath) {
    $timestamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $backupPath = "$resolvedSettingsPath.bak-$timestamp"
    Copy-Item -LiteralPath $resolvedSettingsPath -Destination $backupPath -Force
    $updatedJson = $settings | ConvertTo-Json -Depth 32
    [System.IO.File]::WriteAllText($resolvedSettingsPath, $updatedJson, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host "Backup saved: $backupPath"
    Write-Host "Updated settings journal: $resolvedSettingsPath"
}

Write-Host ''
if ($results.Count -eq 0) {
    Write-Host 'No legacy DPAPI keys or GEMINI_API_KEY entries found.'
} else {
    $results | Format-Table -AutoSize
}

$failedCount = @($results | Where-Object { $_.Status -eq 'failed' }).Count
if ($failedCount -gt 0) {
    exit 1
}
exit 0
