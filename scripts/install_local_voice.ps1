# Installs the optional local voice (Piper executable + default Persian Mana voice).
# No Python is used. Existing downloads and user data are never deleted.
param([string]$DataDir = $env:KIRA_DATA_DIR)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if (-not $DataDir) { Write-Error 'KIRA_DATA_DIR is not set.'; exit 1 }

$voiceRoot = Join-Path $DataDir 'voice'
$piperDir = Join-Path $voiceRoot 'piper'
$modelDir = Join-Path $voiceRoot 'models'
New-Item -ItemType Directory -Force -Path $piperDir, $modelDir | Out-Null

$piperExe = Join-Path $piperDir 'piper.exe'
$piperUrl = 'https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip'
$modelBase = 'https://huggingface.co/MahtaFetrat/Mana-Persian-Piper/resolve/main'
$modelName = 'fa_IR-mana-medium.onnx'

function Get-Atomic($url, $target) {
    $tmp = "$target.part"
    Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing
    Move-Item -Force $tmp $target
}

try {
    if (-not (Test-Path $piperExe)) {
        Write-Host 'Downloading Piper...'
        $zip = Join-Path $voiceRoot 'piper.zip'
        Get-Atomic $piperUrl $zip
        $extract = Join-Path $voiceRoot 'piper_extract'
        if (Test-Path $extract) { Remove-Item -Recurse -Force $extract }
        Expand-Archive -Path $zip -DestinationPath $extract -Force
        Copy-Item -Recurse -Force (Join-Path $extract 'piper\*') $piperDir
        Remove-Item -Recurse -Force $extract, $zip
    }
    foreach ($file in @($modelName, "$modelName.json")) {
        $target = Join-Path $modelDir $file
        if (-not (Test-Path $target)) {
            Write-Host "Downloading $file..."
            Get-Atomic "$modelBase/$file" $target
        }
    }
    if (-not (Test-Path $piperExe)) { throw 'piper.exe is missing after install.' }
    Write-Host 'Local voice is ready.'
    exit 0
} catch {
    Write-Host "Local voice setup failed: $($_.Exception.Message)"
    exit 1
}
