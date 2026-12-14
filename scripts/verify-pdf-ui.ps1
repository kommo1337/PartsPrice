[CmdletBinding()]
param(
    [string]$Exe = "",
    [Parameter(Mandatory=$true)][string]$Output
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrEmpty($Exe)) {
    $Exe = Join-Path $root "target\x86_64-pc-windows-msvc\release\PartsPrice.exe"
}
$Exe = [IO.Path]::GetFullPath($Exe)
$Output = [IO.Path]::GetFullPath($Output)
if (Test-Path $Output) { throw "Refusing to overwrite UI evidence: $Output" }
New-Item -ItemType Directory -Force -Path $Output | Out-Null
$dataRoot = Join-Path $Output "local-app-data"
New-Item -ItemType Directory -Force -Path $dataRoot | Out-Null

Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class PdfUiNative {
    [DllImport("user32.dll", SetLastError=true)] public static extern bool PostMessageW(IntPtr window, uint message, UIntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr window, StringBuilder text, int capacity);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr parent, int id);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out RECT rectangle);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

function Require([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}

function Read-Status([IntPtr]$Window) {
    $control = [PdfUiNative]::GetDlgItem($Window, 1205)
    if ($control -eq [IntPtr]::Zero) { return "" }
    $text = New-Object Text.StringBuilder 2048
    [PdfUiNative]::GetWindowTextW($control, $text, $text.Capacity) | Out-Null
    return $text.ToString()
}

$oldLocalAppData = $env:LOCALAPPDATA
$process = $null
$cycles = @()
$closeResult = [ordered]@{}
try {
    $env:LOCALAPPDATA = $dataRoot
    $started = Get-Date
    $process = Start-Process -FilePath $Exe -WorkingDirectory $Output -PassThru
    Require ($process.WaitForInputIdle(10000)) "Window did not become idle"
    $window = [IntPtr]::Zero
    for ($attempt = 0; $attempt -lt 200 -and $window -eq [IntPtr]::Zero; $attempt++) {
        $process.Refresh()
        $window = $process.MainWindowHandle
        if ($window -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 10 }
    }
    Require ($window -ne [IntPtr]::Zero) "Main window was not created"
    $openMs = ((Get-Date) - $started).TotalMilliseconds
    Start-Sleep -Milliseconds 500
    $process.Refresh()
    $baseline = $process.PrivateMemorySize64
    $exports = Join-Path $dataRoot "PartsPrice\exports"

    for ($cycle = 1; $cycle -le 3; $cycle++) {
        $process.Refresh()
        $before = $process.PrivateMemorySize64
        $peak = $before
        $cycleStarted = Get-Date
        Require ([PdfUiNative]::PostMessageW($window, 0x0111, [UIntPtr]::new([uint64]1107), [IntPtr]::Zero)) "PDF command failed"
        $status = ""
        for ($attempt = 0; $attempt -lt 1000; $attempt++) {
            Start-Sleep -Milliseconds 10
            $process.Refresh()
            $peak = [Math]::Max($peak, $process.PrivateMemorySize64)
            $status = Read-Status $window
            $currentFileCount = @(Get-ChildItem $exports -Filter 'PartsPrice-R0-T05-*.pdf').Count
            if ($status -match '^PDF: 3 .*; SHA-256 [0-9A-F]{64};' -and $currentFileCount -eq $cycle) { break }
            if ($status -match 'PDF_') { throw "PDF UI error: $status" }
        }
        $elapsedMs = ((Get-Date) - $cycleStarted).TotalMilliseconds
        Require ($status -match '^PDF: 3 .*; SHA-256 [0-9A-F]{64};') "PDF cycle $cycle did not finish: $status"
        Start-Sleep -Milliseconds 500
        $process.Refresh()
        $after = $process.PrivateMemorySize64
        $files = @(Get-ChildItem $exports -Filter 'PartsPrice-R0-T05-*.pdf')
        Require ($files.Count -eq $cycle) "PDF file count after cycle $cycle is $($files.Count)"
        Require (@(Get-ChildItem $exports -Filter '*.tmp').Count -eq 0) "Temporary PDF survived cycle $cycle"
        $cycles += [ordered]@{
            cycle = $cycle
            before_private_bytes = $before
            peak_private_bytes = $peak
            after_private_bytes = $after
            elapsed_ms = [Math]::Round($elapsedMs, 3)
            status = $status
            pdf_sha256 = (Get-FileHash -Algorithm SHA256 $files[-1].FullName).Hash
            pdf_size_bytes = $files[-1].Length
        }
    }

    $rectangle = New-Object PdfUiNative+RECT
    [PdfUiNative]::GetWindowRect($window, [ref]$rectangle) | Out-Null
    $bitmap = New-Object Drawing.Bitmap ($rectangle.Right - $rectangle.Left), ($rectangle.Bottom - $rectangle.Top)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rectangle.Left, $rectangle.Top, 0, 0, $bitmap.Size)
    $bitmap.Save((Join-Path $Output "window.png"), [Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose()
    $bitmap.Dispose()

    Require ([PdfUiNative]::PostMessageW($window, 0x0111, [UIntPtr]::new([uint64]1107), [IntPtr]::Zero)) "Fourth PDF command failed"
    Require ([PdfUiNative]::PostMessageW($window, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero)) "WM_CLOSE failed"
    Require ($process.WaitForExit(10000)) "Process did not close during PDF completion"
    $closeResult.exit_code = $process.ExitCode
    $closeResult.pdf_count_after_close = @(Get-ChildItem $exports -Filter 'PartsPrice-R0-T05-*.pdf').Count
    $closeResult.temporary_files_after_close = @(Get-ChildItem $exports -Filter '*.tmp').Count
    Require ($process.ExitCode -eq 0) "Process exit code $($process.ExitCode)"
    Require ($closeResult.pdf_count_after_close -eq 4) "Completed PDF was lost during close"
    Require ($closeResult.temporary_files_after_close -eq 0) "Temporary PDF survived close"
    $database = Join-Path $dataRoot "PartsPrice\partsprice.db"
    $countOutput = & python -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); print(c.execute('select count(*) from export_records').fetchone()[0]); print(c.execute('select count(*) from export_records e join proposal_versions v on v.id=e.version_id where length(e.sha256)=32').fetchone()[0])" $database
    Require (($countOutput -join ',') -eq '4,4') "Export registration mismatch after UI close: $countOutput"
    $closeResult.export_records = 4
    $closeResult.registered_hashes = 4
    $monotonic = $cycles[2]['after_private_bytes'] -gt $cycles[1]['after_private_bytes'] -and $cycles[1]['after_private_bytes'] -gt $cycles[0]['after_private_bytes']
    $peak = ($cycles | ForEach-Object { [int64]$_['peak_private_bytes'] } | Measure-Object -Maximum).Maximum
    $report = [ordered]@{
        status = if ($peak -le 96MB -and $baseline -le 64MB) { "MEASURED" } else { "NFR_FAIL" }
        exe = $Exe
        exe_sha256 = (Get-FileHash -Algorithm SHA256 $Exe).Hash
        warm_window_open_ms = [Math]::Round($openMs, 3)
        baseline_private_bytes = $baseline
        cycles = $cycles
        peak_private_bytes = $peak
        monotonic_after_growth = $monotonic
        close_during_pdf = $closeResult
        acceptance = "Development warm UI series; five cold OS restarts and minimum HDD stand remain required"
    }
    $report | ConvertTo-Json -Depth 8 | Set-Content -Path (Join-Path $Output "pdf-ui-report.json") -Encoding UTF8
    Write-Output "PDF UI cycles: $($report.status); baseline $baseline; peak $peak; warm open $openMs ms"
}
finally {
    $env:LOCALAPPDATA = $oldLocalAppData
    if ($null -ne $process -and -not $process.HasExited) {
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) {
            [PdfUiNative]::PostMessageW($process.MainWindowHandle, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero) | Out-Null
            $process.WaitForExit(2000) | Out-Null
        }
        if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force }
    }
}
