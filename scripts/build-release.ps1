[CmdletBinding()]
param(
    [switch]$SingleBuild,
    [string]$ArtifactName = "r0-t01"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"

if (-not (Test-Path $vswhere)) {
    throw "Visual Studio Installer with vswhere.exe is required."
}

$vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vsPath) {
    throw "MSVC C++ x64/x86 build tools are not installed."
}

$vsDevCmd = Join-Path $vsPath "Common7\Tools\VsDevCmd.bat"
if (-not (Test-Path $vsDevCmd)) {
    throw "VsDevCmd.bat was not found under $vsPath."
}

function Invoke-ReleaseBuild {
    $command = 'call "{0}" -arch=x64 -host_arch=x64 && cargo build --release --locked' -f $vsDevCmd
    & cmd.exe /d /c $command
    if ($LASTEXITCODE -ne 0) {
        throw "Release build failed with exit code $LASTEXITCODE."
    }
}

Push-Location $root
try {
    Invoke-ReleaseBuild
    $exe = Join-Path $root "target\x86_64-pc-windows-msvc\release\PartsPrice.exe"
    $firstHash = (Get-FileHash -Algorithm SHA256 $exe).Hash

    if (-not $SingleBuild) {
        & cargo clean --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo clean --release failed with exit code $LASTEXITCODE."
        }
        Invoke-ReleaseBuild
        $secondHash = (Get-FileHash -Algorithm SHA256 $exe).Hash
        if ($firstHash -ne $secondHash) {
            throw "Rebuild hash mismatch: $firstHash / $secondHash"
        }
        Write-Output "Reproducible rebuild: SHA-256 $secondHash"
    }

    $file = Get-Item $exe
    $finalHash = (Get-FileHash -Algorithm SHA256 $exe).Hash
    $artifactDir = Join-Path $root ("artifacts\" + $ArtifactName)
    New-Item -ItemType Directory -Force -Path $artifactDir | Out-Null
    [ordered]@{
        task = $ArtifactName.ToUpperInvariant()
        status = if ($SingleBuild) { "NOT_RUN" } else { "PASS" }
        first_sha256 = $firstHash
        second_sha256 = if ($SingleBuild) { $null } else { $finalHash }
        match = -not $SingleBuild
    } | ConvertTo-Json | Set-Content -Path (Join-Path $artifactDir "reproducibility.json") -Encoding UTF8

    Write-Output "Release PE: $($file.FullName)"
    Write-Output "Size: $($file.Length) bytes"
    Write-Output "SHA-256: $finalHash"
}
finally {
    Pop-Location
}
