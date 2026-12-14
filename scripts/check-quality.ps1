[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
$vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vsPath) { throw "MSVC C++ x64/x86 build tools are not installed." }
$vsDevCmd = Join-Path $vsPath "Common7\Tools\VsDevCmd.bat"

Push-Location $root
try {
    & cargo fmt -- --check
    if ($LASTEXITCODE -ne 0) { throw "cargo fmt --check failed." }
    $command = 'call "{0}" -arch=x64 -host_arch=x64 && cargo clippy --release --locked -- -D warnings' -f $vsDevCmd
    & cmd.exe /d /c $command
    if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed with exit code $LASTEXITCODE." }
    Write-Output "Rust formatting and Clippy: PASS"
}
finally {
    Pop-Location
}
