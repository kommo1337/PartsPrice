[CmdletBinding()]
param(
    [string]$ArtifactName = "r0-t03"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$artifactDir = Join-Path $root ("artifacts\" + $ArtifactName)
$exe = Join-Path $root "target\x86_64-pc-windows-msvc\release\PartsPrice.exe"
New-Item -ItemType Directory -Force -Path $artifactDir | Out-Null
$run = Join-Path $artifactDir ("run-" + [DateTime]::UtcNow.ToString("yyyyMMdd-HHmmss-fff"))
$stdoutPath = Join-Path $artifactDir "selftest-output.json"
$stderrPath = Join-Path $artifactDir "selftest-error.txt"

$info = [Diagnostics.ProcessStartInfo]::new()
$info.FileName = $exe
$info.Arguments = "--r0-t03 `"$run`""
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$info.RedirectStandardOutput = $true
$info.RedirectStandardError = $true
$process = [Diagnostics.Process]::new()
$process.StartInfo = $info
$timer = [Diagnostics.Stopwatch]::StartNew()
$peak = [uint64]0
$process.Start() | Out-Null
while (-not $process.WaitForExit(20)) {
    $process.Refresh()
    $peak = [Math]::Max($peak, [uint64]$process.PrivateMemorySize64)
    if ($timer.Elapsed.TotalSeconds -gt 120) {
        $process.Kill()
        $process.WaitForExit()
        $timeoutStderr = $process.StandardError.ReadToEnd()
        throw "The SQLite self-test exceeded 120 seconds. $timeoutStderr"
    }
}
$process.Refresh()
$peak = [Math]::Max($peak, [uint64]$process.PrivateMemorySize64)
$stdout = $process.StandardOutput.ReadToEnd()
$stderr = $process.StandardError.ReadToEnd()
$stdout | Set-Content -Path $stdoutPath -Encoding UTF8
$stderr | Set-Content -Path $stderrPath -Encoding UTF8
$timer.Stop()

$database = Join-Path $run "partsprice.db"
$schemaDump = Join-Path $artifactDir "schema-dump.json"
if (Test-Path $database) {
    & python (Join-Path $PSScriptRoot "inspect_sqlite.py") $database $schemaDump
    if ($LASTEXITCODE -ne 0) {
        throw "Independent SQLite inspection failed."
    }
}
$backups = @()
$backupDir = Join-Path $run "backups"
if (Test-Path $backupDir) {
    $backups = @(Get-ChildItem $backupDir -File | ForEach-Object {
        [ordered]@{
            name = $_.Name
            size_bytes = $_.Length
            sha256 = (Get-FileHash -Algorithm SHA256 $_.FullName).Hash
        }
    })
}
$report = [ordered]@{
    task = "R0-T03"
    process_exit_code = $process.ExitCode
    elapsed_ms = $timer.ElapsedMilliseconds
    private_bytes_peak_sampled = $peak
    private_bytes_limit = 96MB
    memory_pass = $peak -le 96MB
    sampling_interval_ms = 20
    exe_sha256 = (Get-FileHash -Algorithm SHA256 $exe).Hash
    schema_source_sha256 = (Get-FileHash -Algorithm SHA256 (Join-Path $root "src\schema.sql")).Hash
    database = if (Test-Path $database) { [ordered]@{ size_bytes = (Get-Item $database).Length; sha256 = (Get-FileHash -Algorithm SHA256 $database).Hash } } else { $null }
    backups = $backups
    stdout = $stdout.Trim()
    stderr = $stderr.Trim()
}
$report | ConvertTo-Json -Depth 8 | Set-Content -Path (Join-Path $artifactDir "storage-report.json") -Encoding UTF8
if ($process.ExitCode -ne 0) {
    throw "SQLite self-test failed with exit code $($process.ExitCode): $stderr"
}
$inner = $stdout.Trim() | ConvertFrom-Json
if ($inner.status -ne "PASS" -or -not $report.memory_pass) {
    throw "SQLite self-test or memory check failed."
}
Write-Output "R0-T03 storage checks: PASS"
Write-Output "Elapsed: $($timer.ElapsedMilliseconds) ms; sampled private bytes peak: $peak"
Write-Output "Database: $database"
