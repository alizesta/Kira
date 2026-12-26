# Integration test for the BUG-063 build-revision gate in update_aone.bat.
# Runs the real updater against a real local Git repository and a fake build script:
#   1. Source HEAD is already updated, artifacts exist, but built_revision.txt is stale.
#   2. First build deliberately fails -> exit 1, manifest unchanged, explicit pending message.
#   3. Second run with no Git change must retry the build and only then record HEAD.
#   4. Third run may report up-to-date without running the compiler again.
param([string]$RepoRoot = (Split-Path -Parent $PSScriptRoot))
$ErrorActionPreference = "Stop"

$sourceScript = Join-Path $RepoRoot "update_aone.bat"
if (-not (Test-Path $sourceScript)) { throw "update_aone.bat not found at $sourceScript" }

$work = Join-Path $env:TEMP ("aone-updater-gate-" + [guid]::NewGuid().ToString("N"))
$repo = Join-Path $work "repo"
$remote = Join-Path $work "remote.git"
$state = Join-Path $work "build-state"
try {
    New-Item -ItemType Directory -Path $repo, $state -Force | Out-Null
    Copy-Item $sourceScript (Join-Path $repo "update_aone.bat")

    & git -C $repo init -q
    if ($LASTEXITCODE -ne 0) { throw "git init failed." }
    & git -C $repo checkout -q -b new-main
    if ($LASTEXITCODE -ne 0) { throw "git checkout new-main failed." }
    & git -C $repo config user.email "updater-test@example.invalid"
    & git -C $repo config user.name "Updater Gate Test"
    # The fixture scripts are untracked in this synthetic checkout; ignore them so the
    # worktree is clean like it is in the real repository where they are tracked files.
    Set-Content -Path (Join-Path $repo ".gitignore") -Value "rust/target/`nui/dist/`nupdate_aone.bat`nbuild_aone.bat`n" -Encoding ASCII
    Set-Content -Path (Join-Path $repo "tracked.txt") -Value "source" -Encoding ASCII
    & git -C $repo add .gitignore tracked.txt
    & git -C $repo commit -q -m "test fixture"
    if ($LASTEXITCODE -ne 0) { throw "git commit failed." }
    $head = (& git -C $repo rev-parse HEAD).Trim()
    $oldBuilt = "0000000000000000000000000000000000000000"

    & git init -q --bare $remote
    if ($LASTEXITCODE -ne 0) { throw "git init --bare failed." }
    & git -C $repo push -q $remote "new-main:new-main"
    if ($LASTEXITCODE -ne 0) { throw "git push to local remote failed." }
    $remoteUrl = "file:///" + ($remote -replace "\\", "/")
    & git -C $repo config "url.$remoteUrl.insteadOf" "https://github.com/alizesta/Kira.git"
    if ($LASTEXITCODE -ne 0) { throw "git config insteadOf failed." }

    $buildBat = @'
@echo off
setlocal EnableExtensions
set "STATE=%~dp0..\build-state"
if not exist "%STATE%" mkdir "%STATE%"
set /a count=0
if exist "%STATE%\build_count.txt" set /p count=<"%STATE%\build_count.txt"
set /a count+=1
> "%STATE%\build_count.txt" echo %count%
if not exist "%STATE%\fail_once_done.txt" (
  > "%STATE%\fail_once_done.txt" echo failed
  echo FAKE BUILD FAILURE
  exit /b 1
)
> "rust\target\release\aone-desktop.exe" echo stub
> "rust\target\release\aone_voice_asr_host.exe" echo stub
> "ui\dist\index.html" echo stub
echo FAKE BUILD SUCCESS
exit /b 0
'@
    Set-Content -Path (Join-Path $repo "build_aone.bat") -Value $buildBat -Encoding ASCII

    $artifactPaths = @(
        "rust\target\release\aone-desktop.exe",
        "rust\target\release\aone_voice_asr_host.exe",
        "ui\dist\index.html"
    )
    foreach ($artifact in $artifactPaths) {
        $full = Join-Path $repo $artifact
        New-Item -ItemType Directory -Path (Split-Path -Parent $full) -Force | Out-Null
        Set-Content -Path $full -Value "stale" -Encoding ASCII
    }
    $manifest = Join-Path $repo "rust\target\built_revision.txt"
    Set-Content -Path $manifest -Value $oldBuilt -Encoding ASCII

    function Invoke-Updater {
        $outFile = Join-Path $work "updater-output.txt"
        if (Test-Path $outFile) { Remove-Item -Force $outFile }
        Push-Location $repo
        try {
            & cmd.exe /c "update_aone.bat < nul > `"$outFile`" 2>&1"
            $code = $LASTEXITCODE
            $output = if (Test-Path $outFile) { Get-Content -Raw -Path $outFile } else { "" }
            return [pscustomobject]@{ ExitCode = $code; Output = $output }
        } finally {
            Pop-Location
        }
    }
    function Get-BuildCount {
        $path = Join-Path $state "build_count.txt"
        if (-not (Test-Path $path)) { return 0 }
        return [int](Get-Content -Raw -Path $path).Trim()
    }
    function Get-Manifest {
        return (Get-Content -Raw -Path $manifest).Trim()
    }

    $first = Invoke-Updater
    if ($first.ExitCode -eq 0) { throw "Run 1 unexpectedly succeeded.`n$($first.Output)" }
    if ($first.Output -notmatch "source updated / build pending") { throw "Run 1 did not report source updated / build pending (exit $($first.ExitCode)).`n$($first.Output)" }
    if ((Get-Manifest) -ne $oldBuilt) { throw "Run 1 changed built_revision.txt on build failure." }
    if ((Get-BuildCount) -ne 1) { throw "Run 1 did not attempt the build exactly once (count=$(Get-BuildCount))." }

    $second = Invoke-Updater
    if ($second.ExitCode -ne 0) { throw "Run 2 failed.`n$($second.Output)" }
    if ($second.Output -notmatch "\[SUCCESS\]") { throw "Run 2 did not report success.`n$($second.Output)" }
    if ((Get-Manifest) -ne $head) { throw "Run 2 did not record HEAD after a successful build." }
    if ((Get-BuildCount) -ne 2) { throw "Run 2 did not retry the build for the stale manifest (count=$(Get-BuildCount))." }

    $third = Invoke-Updater
    if ($third.ExitCode -ne 0) { throw "Run 3 failed.`n$($third.Output)" }
    if ($third.Output -notmatch "Reusing the existing compiled application") { throw "Run 3 did not reuse the built application.`n$($third.Output)" }
    if ((Get-BuildCount) -ne 2) { throw "Run 3 ran the build again despite a matching manifest (count=$(Get-BuildCount))." }

    Write-Host "PASS: updater retried a failed build and only recorded HEAD after success."
} finally {
    if (Test-Path $work) { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue }
}
