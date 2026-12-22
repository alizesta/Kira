# Strict owner-pinned KSE recovery trust-policy validation.
# Compatible with Windows PowerShell 5.1; uses only inbox .NET and PowerShell APIs.

function Assert-KseExactJsonFields {
    param(
        [Parameter(Mandatory=$true)][object]$Value,
        [Parameter(Mandatory=$true)][string[]]$Expected,
        [Parameter(Mandatory=$true)][string]$Label
    )
    if ($Value -isnot [System.Management.Automation.PSCustomObject]) {
        throw "$Label must be a JSON object."
    }
    $actual = @($Value.PSObject.Properties | ForEach-Object { $_.Name })
    if ($actual.Count -ne $Expected.Count) {
        throw "$Label contains missing or unknown fields."
    }
    foreach ($field in $Expected) {
        if ($actual -cnotcontains $field) {
            throw "$Label contains missing or incorrectly-cased fields."
        }
    }
    foreach ($field in $actual) {
        if ($Expected -cnotcontains $field) {
            throw "$Label contains an unknown field."
        }
    }
}

function Test-KseIdentifier {
    param([object]$Value)
    return ($Value -is [string] -and $Value.Length -ge 1 -and
        $Value.Length -le 128 -and
        $Value -cmatch '^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$')
}

function Test-KseCanonicalSemVer {
    param([object]$Value)
    if ($Value -isnot [string] -or
        $Value -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') {
        return $false
    }
    foreach ($part in $Value.Split('.')) {
        $parsed = [UInt64]0
        if (-not [UInt64]::TryParse(
            $part,
            [Globalization.NumberStyles]::None,
            [Globalization.CultureInfo]::InvariantCulture,
            [ref]$parsed
        )) {
            return $false
        }
    }
    return $true
}

function Compare-KseSemVer {
    param(
        [Parameter(Mandatory=$true)][string]$Left,
        [Parameter(Mandatory=$true)][string]$Right
    )
    $leftParts = $Left.Split('.')
    $rightParts = $Right.Split('.')
    for ($index = 0; $index -lt 3; $index++) {
        $leftValue = [UInt64]::Parse($leftParts[$index], [Globalization.CultureInfo]::InvariantCulture)
        $rightValue = [UInt64]::Parse($rightParts[$index], [Globalization.CultureInfo]::InvariantCulture)
        if ($leftValue -lt $rightValue) { return -1 }
        if ($leftValue -gt $rightValue) { return 1 }
    }
    return 0
}

function Assert-KseRecoveryTrustPolicy {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory=$true)][string]$Path,
        [Parameter(Mandatory=$true)]
        [ValidatePattern('^[0-9a-fA-F]{64}$')]
        [string]$ExpectedSha256
    )

    $resolved = (Resolve-Path -LiteralPath $Path -ErrorAction Stop).Path
    $item = Get-Item -LiteralPath $resolved -Force -ErrorAction Stop
    $attributes = [IO.File]::GetAttributes($resolved)
    if ($item.PSIsContainer -or
        (($attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        throw 'Recovery trust policy must be a regular, non-reparse file.'
    }
    if ($item.Length -le 0 -or $item.Length -gt 65536) {
        throw 'Recovery trust policy must be between 1 and 65536 bytes.'
    }

    $bytes = [IO.File]::ReadAllBytes($resolved)
    if ($bytes.Length -ne $item.Length -or $bytes.Length -le 0 -or $bytes.Length -gt 65536) {
        throw 'Recovery trust policy changed while it was being read or exceeded its size ceiling.'
    }

    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $digestBytes = $sha.ComputeHash($bytes)
    } finally {
        $sha.Dispose()
    }
    $actualDigest = ([BitConverter]::ToString($digestBytes)).Replace('-', '').ToLowerInvariant()
    if (-not [string]::Equals($actualDigest, $ExpectedSha256, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Recovery trust-policy bytes do not match the supplied SHA-256 digest.'
    }

    try {
        $utf8 = [System.Text.UTF8Encoding]::new($false, $true)
        $jsonText = $utf8.GetString($bytes)
        $policy = $jsonText | ConvertFrom-Json -ErrorAction Stop
    } catch {
        throw "Recovery trust policy is not valid UTF-8 JSON: $($_.Exception.Message)"
    }

    Assert-KseExactJsonFields -Value $policy -Expected @(
        'channel_floors',
        'keys',
        'minimum_supervisor_version',
        'policy_id',
        'revoked_key_ids',
        'schema_version'
    ) -Label 'Recovery trust policy'

    if ($policy.schema_version -cne '1.0' -or
        -not (Test-KseIdentifier $policy.policy_id) -or
        -not (Test-KseCanonicalSemVer $policy.minimum_supervisor_version)) {
        throw 'Recovery trust policy identity, schema version or supervisor version is invalid.'
    }

    if ($policy.keys -isnot [System.Array] -or
        $policy.keys.Length -lt 1 -or $policy.keys.Length -gt 32) {
        throw 'Recovery trust policy must contain 1..32 trusted keys in an array.'
    }

    $keyIds = @()
    foreach ($key in $policy.keys) {
        Assert-KseExactJsonFields -Value $key -Expected @(
            'channels', 'key_id', 'public_key_hex'
        ) -Label 'Recovery trusted key'

        if (-not (Test-KseIdentifier $key.key_id) -or
            $key.public_key_hex -isnot [string] -or
            $key.public_key_hex -cnotmatch '^[0-9a-fA-F]{64}$') {
            throw 'Recovery trust key ID or Ed25519 public key is malformed.'
        }

        $normalizedKeyId = $key.key_id.ToLowerInvariant()
        if ($keyIds -contains $normalizedKeyId) {
            throw 'Recovery trust policy contains a duplicate key ID.'
        }
        $keyIds += $normalizedKeyId

        if ($key.channels -isnot [System.Array] -or
            $key.channels.Length -lt 1 -or $key.channels.Length -gt 3) {
            throw 'Recovery trusted key must contain a non-empty channel array.'
        }
        $seenChannels = @()
        foreach ($channel in $key.channels) {
            if ($channel -isnot [string] -or
                $channel -cnotin @('stable', 'preview', 'recovery') -or
                $seenChannels -ccontains $channel) {
                throw 'Recovery trusted key has an invalid or duplicate channel.'
            }
            $seenChannels += $channel
        }
    }

    if ($policy.channel_floors -isnot [System.Array] -or
        $policy.channel_floors.Length -ne 3) {
        throw 'Recovery trust policy must define exactly three channel floors.'
    }

    $floorChannels = @()
    foreach ($floor in $policy.channel_floors) {
        Assert-KseExactJsonFields -Value $floor -Expected @(
            'channel', 'minimum_release_version', 'minimum_sequence'
        ) -Label 'Recovery channel floor'

        if ($floor.channel -isnot [string] -or
            $floor.channel -cnotin @('stable', 'preview', 'recovery') -or
            $floorChannels -ccontains $floor.channel -or
            ($floor.minimum_sequence -isnot [int] -and $floor.minimum_sequence -isnot [long]) -or
            [long]$floor.minimum_sequence -lt 1 -or
            -not (Test-KseCanonicalSemVer $floor.minimum_release_version) -or
            $floor.minimum_release_version -ceq '0.0.0') {
            throw 'Recovery channel floor is invalid.'
        }
        $floorChannels += $floor.channel
    }

    foreach ($requiredChannel in @('stable', 'preview', 'recovery')) {
        if ($floorChannels -cnotcontains $requiredChannel) {
            throw 'Recovery trust policy must define stable, preview and recovery floors.'
        }
    }

    if ($policy.revoked_key_ids -isnot [System.Array] -or
        $policy.revoked_key_ids.Length -gt 32) {
        throw 'Recovery revoked-key list must be an array with no more than 32 entries.'
    }
    $revokedIds = @()
    foreach ($keyId in $policy.revoked_key_ids) {
        if (-not (Test-KseIdentifier $keyId)) {
            throw 'Recovery trust policy contains an invalid revoked key ID.'
        }
        $normalized = $keyId.ToLowerInvariant()
        if ($revokedIds -contains $normalized) {
            throw 'Recovery trust policy contains duplicate revoked key IDs.'
        }
        $revokedIds += $normalized
    }

    return [PSCustomObject]@{
        Path = $resolved
        Bytes = $bytes
        Sha256 = $actualDigest
        Policy = $policy
    }
}

function Assert-KsePolicySupervisorCompatibility {
    param(
        [Parameter(Mandatory=$true)][object]$Policy,
        [Parameter(Mandatory=$true)][string]$SupervisorVersion
    )
    if (-not (Test-KseCanonicalSemVer $SupervisorVersion)) {
        throw 'Supervisor version is not canonical MAJOR.MINOR.PATCH.'
    }
    if ((Compare-KseSemVer $SupervisorVersion $Policy.minimum_supervisor_version) -lt 0) {
        throw 'Installed recovery supervisor is below the trust-policy minimum version.'
    }
}

function Assert-KseTrustPolicyRotationIsMonotonic {
    param(
        [Parameter(Mandatory=$true)][object]$CurrentPolicy,
        [Parameter(Mandatory=$true)][object]$NextPolicy
    )
    if ((Compare-KseSemVer $NextPolicy.minimum_supervisor_version $CurrentPolicy.minimum_supervisor_version) -lt 0) {
        throw 'Trust-policy rotation cannot lower the minimum supervisor version.'
    }

    foreach ($currentFloor in $CurrentPolicy.channel_floors) {
        $nextFloor = @($NextPolicy.channel_floors | Where-Object { $_.channel -ceq $currentFloor.channel })
        if ($nextFloor.Count -ne 1) {
            throw "Trust-policy rotation must preserve the $($currentFloor.channel) channel floor."
        }
        if ([long]$nextFloor[0].minimum_sequence -lt [long]$currentFloor.minimum_sequence -or
            (Compare-KseSemVer $nextFloor[0].minimum_release_version $currentFloor.minimum_release_version) -lt 0) {
            throw "Trust-policy rotation cannot lower the $($currentFloor.channel) downgrade floor."
        }
    }

    foreach ($revokedKeyId in $CurrentPolicy.revoked_key_ids) {
        if (@($NextPolicy.revoked_key_ids | Where-Object {
            [string]::Equals($_, $revokedKeyId, [StringComparison]::OrdinalIgnoreCase)
        }).Count -ne 1) {
            throw "Trust-policy rotation cannot silently un-revoke key '$revokedKeyId'."
        }
    }
}
