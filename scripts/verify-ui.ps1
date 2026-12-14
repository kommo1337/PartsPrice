[CmdletBinding()]
param([string]$ArtifactName = "r0-t02", [string]$StockDatabase = "", [string]$UiFixture = "search", [string]$ExePath = "")

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$artifactDir = Join-Path $root ("artifacts\" + $ArtifactName)
$exe = Join-Path $root "target\x86_64-pc-windows-msvc\release\PartsPrice.exe"
if ($ExePath) { $exe = [IO.Path]::GetFullPath((Join-Path $root $ExePath)) }
New-Item -ItemType Directory -Force -Path $artifactDir | Out-Null
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName Accessibility
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies @("Accessibility", "System", "System.Core") -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class R0UiNative
{
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    public struct POINT { public int X, Y; }
    [DllImport("user32.dll", SetLastError=true)] public static extern bool PostMessageW(IntPtr window, uint message, UIntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr window, uint message, UIntPtr w, IntPtr l);
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTextW(IntPtr window, uint message, UIntPtr w, string l);
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageBuilderW(IntPtr window, uint message, UIntPtr w, StringBuilder l);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr parent, int id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr window, StringBuilder className, int capacity);
    [DllImport("oleacc.dll")] public static extern int AccessibleObjectFromWindow(IntPtr window, uint objectId, ref Guid interfaceId, [MarshalAs(UnmanagedType.Interface)] out object accessible);
    public static string GetAccessibleName(IntPtr window) {
        Guid interfaceId = new Guid("618736e0-3c3d-11cf-810c-00aa00389b71");
        object accessible;
        if (AccessibleObjectFromWindow(window, 0xfffffffc, ref interfaceId, out accessible) != 0 || accessible == null) return "";
        return ((Accessibility.IAccessible)accessible).get_accName(0);
    }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out RECT rectangle);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out RECT rectangle);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref POINT point);
    [StructLayout(LayoutKind.Sequential)]
    public struct GUITHREADINFO {
        public uint Size, Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public RECT CaretRectangle;
    }
    [DllImport("user32.dll")] public static extern bool GetGUIThreadInfo(uint thread, ref GUITHREADINFO info);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint from, uint to, bool attach);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr window);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern IntPtr GetFocus();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    public delegate bool EnumChildProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr parent, EnumChildProc callback, IntPtr parameter);
}
"@
if ([R0UiNative]::SetThreadDpiAwarenessContext([IntPtr]::new(-4)) -eq [IntPtr]::Zero) {
    throw "SetThreadDpiAwarenessContext failed"
}

function Require([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}

function Get-MsaaName([IntPtr]$Window) {
    return [R0UiNative]::GetAccessibleName($Window)
}

function Get-Text([IntPtr]$Window) {
    $length = [R0UiNative]::SendMessageW($Window, 0x000e, [UIntPtr]::Zero, [IntPtr]::Zero).ToInt32()
    $text = [Text.StringBuilder]::new($length + 1)
    [R0UiNative]::SendMessageBuilderW($Window, 0x000d, [UIntPtr]::new([uint64]($length + 1)), $text) | Out-Null
    return $text.ToString()
}

function Find-Child([IntPtr]$Parent, [string]$Class, [int]$Index = 0) {
    $children = [Collections.Generic.List[IntPtr]]::new()
    $callback = [R0UiNative+EnumChildProc]{
        param($window, $parameter)
        $name = [Text.StringBuilder]::new(256)
        [R0UiNative]::GetClassNameW($window, $name, $name.Capacity) | Out-Null
        if ($name.ToString() -ieq $Class) { $children.Add($window) }
        return $true
    }
    [R0UiNative]::EnumChildWindows($Parent, $callback, [IntPtr]::Zero) | Out-Null
    if ($Index -lt $children.Count) { return $children[$Index] }
    return [IntPtr]::Zero
}

function Get-Status {
    return Get-Text ([R0UiNative]::GetDlgItem($script:mainWindow, 1205))
}

function Wait-Status([string]$Expected, [int]$TimeoutMs = 10000) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.ElapsedMilliseconds -lt $TimeoutMs) {
        $script:process.Refresh()
        $script:peak = [Math]::Max($script:peak, [uint64]$script:process.PrivateMemorySize64)
        $status = Get-Status
        if ($status.Contains($Expected)) { return $timer.ElapsedMilliseconds }
        Start-Sleep -Milliseconds 5
    }
    $script:process.Refresh()
    throw "Status '$Expected' was not observed. Actual: $(Get-Status); responding=$($script:process.Responding); status HWND=$([R0UiNative]::GetDlgItem($script:mainWindow, 1205))"
}

function Start-Main([switch]$Capture) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    if ($Capture) {
        $process = Start-Process -FilePath $exe -ArgumentList @("--r1-ui", $UiFixture) -WorkingDirectory $artifactDir -PassThru -RedirectStandardOutput (Join-Path $artifactDir "ui-app-output.txt") -RedirectStandardError (Join-Path $artifactDir "ui-app-error.txt")
    } else {
        $process = Start-Process -FilePath $exe -ArgumentList @("--r1-ui", $UiFixture) -WorkingDirectory $artifactDir -PassThru
    }
    for ($attempt = 0; $attempt -lt 500; $attempt++) {
        $process.Refresh()
        if ($process.MainWindowHandle -ne [IntPtr]::Zero -and [R0UiNative]::IsWindowVisible($process.MainWindowHandle)) { break }
        if ($process.HasExited) { throw "PartsPrice exited during startup: $($process.ExitCode)" }
        Start-Sleep -Milliseconds 5
    }
    $timer.Stop()
    Require ($process.MainWindowHandle -ne [IntPtr]::Zero) "Main window was not created"
    $script:mainWindow = $process.MainWindowHandle
    $script:startupMs = $timer.ElapsedMilliseconds
    return $process
}

function Close-Main($Process) {
    if ($null -ne $Process -and -not $Process.HasExited) {
        [R0UiNative]::PostMessageW($Process.MainWindowHandle, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        if (-not $Process.WaitForExit(5000)) {
            Stop-Process -Id $Process.Id -Force
            throw "The process did not close within five seconds"
        }
    }
    return $Process.ExitCode
}

function Focus-Control([IntPtr]$Control) {
    $owner = 0
    $targetThread = [R0UiNative]::GetWindowThreadProcessId($script:mainWindow, [ref]$owner)
    $currentThread = [R0UiNative]::GetCurrentThreadId()
    [R0UiNative]::SetForegroundWindow($script:mainWindow) | Out-Null
    $attached = $false
    for ($attempt = 0; $attempt -lt 20; $attempt++) {
        if ([R0UiNative]::AttachThreadInput($currentThread, $targetThread, $true)) { $attached = $true; break }
        Start-Sleep -Milliseconds 20
    }
    Require $attached "AttachThreadInput failed"
    try {
        [R0UiNative]::ShowWindow($script:mainWindow, 9) | Out-Null
        [R0UiNative]::BringWindowToTop($script:mainWindow) | Out-Null
        [R0UiNative]::SetForegroundWindow($script:mainWindow) | Out-Null
        [R0UiNative]::SetFocus($Control) | Out-Null
        Require ([R0UiNative]::GetFocus() -eq $Control) "SetFocus did not select the requested control"
        Require ([R0UiNative]::GetForegroundWindow() -eq $script:mainWindow) "Main window is not the foreground window"
    }
    finally {
        [R0UiNative]::AttachThreadInput($currentThread, $targetThread, $false) | Out-Null
    }
}

function Get-FocusedWindow {
    $owner = 0
    $targetThread = [R0UiNative]::GetWindowThreadProcessId($script:mainWindow, [ref]$owner)
    $info = [R0UiNative+GUITHREADINFO]::new()
    $info.Size = [Runtime.InteropServices.Marshal]::SizeOf($info)
    Require ([R0UiNative]::GetGUIThreadInfo($targetThread, [ref]$info)) "GetGUIThreadInfo failed"
    return $info.Focus
}

function Press-Key([byte]$Key) {
    [R0UiNative]::keybd_event($Key, 0, 0, [UIntPtr]::Zero)
    [R0UiNative]::keybd_event($Key, 0, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 60
}

function Send-CtrlKey([byte]$Key) {
    [R0UiNative]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
    Press-Key $Key
    [R0UiNative]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
}

function Set-EditorText([IntPtr]$Control, [string]$Text) {
    [R0UiNative]::SendMessageTextW($Control, 0x000c, [UIntPtr]::Zero, $Text) | Out-Null
    Focus-Control $Control
    Start-Sleep -Milliseconds 60
    if ((Get-Text $Control) -ne $Text) { throw "WM_SETTEXT did not update the edit control" }
}

function Copy-SelectedText {
    [R0UiNative]::SendMessageW($script:mainWindow, 0x0111, [UIntPtr]::new(1106), [IntPtr]::Zero) | Out-Null
    for ($attempt = 0; $attempt -lt 20; $attempt++) {
        $text = Get-Clipboard -Raw
        if (-not [string]::IsNullOrEmpty($text)) { return $text }
        Start-Sleep -Milliseconds 20
        if ($attempt % 5 -eq 4) { [R0UiNative]::SendMessageW($script:mainWindow, 0x0111, [UIntPtr]::new(1106), [IntPtr]::Zero) | Out-Null }
    }
    return ""
}

function Invoke-Sort([int]$Column) {
    Require ($Column -eq 0) "The prototype test clicks the first column"
    $list = Find-Child $script:mainWindow "SysListView32"
    $header = Find-Child $list "SysHeader32"
    Require ($header -ne [IntPtr]::Zero) "The native ListView header is missing"
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $point = [IntPtr]::new(30 -bor (10 -shl 16))
    [R0UiNative]::SendMessageW($header, 0x0201, [UIntPtr]::new(1), $point) | Out-Null
    [R0UiNative]::SendMessageW($header, 0x0202, [UIntPtr]::Zero, $point) | Out-Null
    Wait-Status "Сортировка завершена" 5000 | Out-Null
    $timer.Stop()
    return $timer.Elapsed.TotalMilliseconds
}

function Save-WindowImage([string]$Path) {
    $rectangle = [R0UiNative+RECT]::new()
    [R0UiNative]::GetWindowRect($script:mainWindow, [ref]$rectangle) | Out-Null
    $width = $rectangle.Right - $rectangle.Left
    $height = $rectangle.Bottom - $rectangle.Top
    $bitmap = [Drawing.Bitmap]::new($width, $height)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $hdc = $graphics.GetHdc()
        try {
            $printed = [R0UiNative]::PrintWindow($script:mainWindow, $hdc, 2)
        }
        finally {
            $graphics.ReleaseHdc($hdc)
        }
        if (-not $printed) {
            $graphics.CopyFromScreen($rectangle.Left, $rectangle.Top, 0, 0, $bitmap.Size)
        }
        $bitmap.Save($Path, [Drawing.Imaging.ImageFormat]::Png)
    }
    finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }
}

function Test-Layout([int]$Dpi) {
    $client = [R0UiNative+RECT]::new()
    $origin = [R0UiNative+POINT]::new()
    [R0UiNative]::GetClientRect($script:mainWindow, [ref]$client) | Out-Null
    [R0UiNative]::ClientToScreen($script:mainWindow, [ref]$origin) | Out-Null
    $children = [Collections.Generic.List[IntPtr]]::new()
    $callback = [R0UiNative+EnumChildProc]{ param($window, $parameter) $children.Add($window); return $true }
    [R0UiNative]::EnumChildWindows($script:mainWindow, $callback, [IntPtr]::Zero) | Out-Null
    $clipped = @()
    foreach ($child in $children) {
        if (-not [R0UiNative]::IsWindowVisible($child)) { continue }
        $rectangle = [R0UiNative+RECT]::new()
        [R0UiNative]::GetWindowRect($child, [ref]$rectangle) | Out-Null
        if ($rectangle.Right - $origin.X -gt $client.Right + 1 -or $rectangle.Bottom - $origin.Y -gt $client.Bottom + 1 -or $rectangle.Left -lt $origin.X - 1 -or $rectangle.Top -lt $origin.Y - 1) {
            $clipped += $child.ToInt64()
        }
    }
    return [ordered]@{ dpi_sent = $Dpi; visible_controls = $children.Count; clipped_controls = $clipped; client_width = $client.Right; client_height = $client.Bottom; pass = $clipped.Count -eq 0 }
}

$script:peak = [uint64]0
$process = $null
$testError = $null
$checks = [ordered]@{}
$startupRuns = @()
$sortTimes = @()
$cycleMemory = @()
$dpiResults = @()
$env:LOCALAPPDATA = Join-Path $artifactDir "local-app-data"
New-Item -ItemType Directory -Force -Path $env:LOCALAPPDATA | Out-Null
if ($StockDatabase) {
    $sourceHashBefore = (Get-FileHash -Algorithm SHA256 $StockDatabase).Hash
    $stockData = Join-Path $env:LOCALAPPDATA "PartsPrice"
    $importStdout = Join-Path $artifactDir "ui-stock-import.json"
    $importStderr = Join-Path $artifactDir "ui-stock-import-error.txt"
    $importInfo = [Diagnostics.ProcessStartInfo]::new()
    $importInfo.FileName = $exe
    $importInfo.Arguments = "--r0-t06 `"$StockDatabase`" `"$stockData`""
    $importInfo.UseShellExecute = $false
    $importInfo.CreateNoWindow = $true
    $importInfo.RedirectStandardOutput = $true
    $importInfo.RedirectStandardError = $true
    $import = [Diagnostics.Process]::new()
    $import.StartInfo = $importInfo
    $import.Start() | Out-Null
    if (-not $import.WaitForExit(30000)) {
        $import.Kill()
        throw "Stock fixture import exceeded 30 seconds"
    }
    $importStdoutText = $import.StandardOutput.ReadToEnd()
    $importStderrText = $import.StandardError.ReadToEnd()
    [IO.File]::WriteAllText($importStdout, $importStdoutText)
    [IO.File]::WriteAllText($importStderr, $importStderrText)
    if ($import.ExitCode -ne 0) { throw "Stock fixture import failed with $($import.ExitCode): $importStderrText" }
    Write-Output "UI fixture import: PASS"
}
$accessibleNames = [ordered]@{}
try {
    for ($iteration = 1; $iteration -le 5; $iteration++) {
        $warm = Start-Main
        Start-Sleep -Milliseconds 100
        $warm.Refresh()
        $memory = [uint64]$warm.PrivateMemorySize64
        $elapsed = $script:startupMs
        $exitCode = Close-Main $warm
        Require ($exitCode -eq 0) "Warm launch $iteration exited with $exitCode"
        $startupRuns += [ordered]@{ iteration = $iteration; visible_ms = $elapsed; private_bytes = $memory; exit_code = $exitCode; kind = "warm_same_boot" }
        Require ($elapsed -le 1000) "Warm startup exceeded one second"
        Require ($memory -le 64MB) "Idle memory exceeded 64 MiB"
    }

    $script:process = Start-Main -Capture:([bool]$ExePath)
    Write-Output "UI warm launches: PASS"
    $process = $script:process
    $script:peak = [uint64]$process.PrivateMemorySize64
    [R0UiNative]::SetForegroundWindow($script:mainWindow) | Out-Null
    $inputControl = [R0UiNative]::GetDlgItem($script:mainWindow, 1201)
    $start = [R0UiNative]::GetDlgItem($script:mainWindow, 1101)
    $list = Find-Child $script:mainWindow "SysListView32"
    Require ($inputControl -ne [IntPtr]::Zero -and $start -ne [IntPtr]::Zero -and $list -ne [IntPtr]::Zero) "Native controls are missing. main=$script:mainWindow input=$inputControl start=$start list=$list title=$(Get-Text $script:mainWindow)"
    $inputClass = [Text.StringBuilder]::new(256)
    [R0UiNative]::GetClassNameW($inputControl, $inputClass, $inputClass.Capacity) | Out-Null
    Require ($inputClass.ToString() -ieq "EDIT") "Input control class is '$inputClass'"
    $msaaNames = [ordered]@{ input = Get-MsaaName $inputControl; start = Get-MsaaName $start; list = Get-MsaaName $list }
    $inputControlElement = [System.Windows.Automation.AutomationElement]::FromHandle($inputControl)
    $listElement = [System.Windows.Automation.AutomationElement]::FromHandle($list)
    $startElement = [System.Windows.Automation.AutomationElement]::FromHandle($start)
    $accessibleNames.input = $inputControlElement.Current.Name
    $accessibleNames.start = $startElement.Current.Name
    $accessibleNames.list = $listElement.Current.Name
    $checks.accessible_names = -not [string]::IsNullOrWhiteSpace($msaaNames.input) -and -not [string]::IsNullOrWhiteSpace($msaaNames.start) -and -not [string]::IsNullOrWhiteSpace($msaaNames.list)
    $checks.native_list = $listElement.Current.ClassName -eq "SysListView32"
    Focus-Control $inputControl
    $inputBeforeEnter = Get-Text $inputControl
    Save-WindowImage (Join-Path $artifactDir "window-before-search.png")
    if ($UiFixture -eq "limit") {
        Require ($inputBeforeEnter.Contains("N101")) "The limit fixture is missing"
    } else {
        Require ($inputBeforeEnter.Contains("Toyota 17801-F0060")) "The search fixture is missing: '$inputBeforeEnter'"
    }
    $checks.status_before_enter = Get-Status
    Send-CtrlKey 0x0d
    $checks.status_after_enter = Get-Status
    $checks.input_retained_after_enter = (Get-Text $inputControl) -eq $inputBeforeEnter
    $checks.enter_focus_handle = (Get-FocusedWindow).ToInt64()
    $checks.expected_input_handle = $inputControl.ToInt64()
    if ($UiFixture -eq "limit") {
        Wait-Status "лимит 100 превышен" | Out-Null
        $checks.r1_batch_limit_visible = $true
    } elseif ($StockDatabase) {
        Wait-Status "строк: 6" | Out-Null
        $checks.enter_starts_stock_search = $true
        $rowCount = [R0UiNative]::SendMessageW($list, 0x1004, [UIntPtr]::Zero, [IntPtr]::Zero).ToInt32()
        $checks.r1_duplicate_groups_six_rows = $rowCount -eq 6
        Focus-Control $list
        Press-Key 0x24
        Press-Key 0x28
        [R0UiNative]::PostMessageW($script:mainWindow, 0x0111, [UIntPtr]::new(1109), [IntPtr]::Zero) | Out-Null
        Wait-Status "Ручная цена сохранена" | Out-Null
        $checks.r1_manual_price = (Copy-SelectedText).Contains("123.45 RUB")
        Save-WindowImage (Join-Path $artifactDir "window-stock-results.png")
        $typeControl = [R0UiNative]::GetDlgItem($script:mainWindow, 1206)
        [R0UiNative]::SendMessageW($typeControl, 0x014e, [UIntPtr]::new(3), [IntPtr]::Zero) | Out-Null
        Set-EditorText $inputControl "Toyota 17801-F0060"
        Press-Key 0x0d
        Wait-Status "строк: 0" | Out-Null
        $checks.r1_explicit_type_filter = $true
        [R0UiNative]::SendMessageW($typeControl, 0x014e, [UIntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        Press-Key 0x0d
        Wait-Status "строк: 3" | Out-Null
        $checks.r1_single_line_enter = $true
    } else {
        Wait-Status "Выберите sklad.db" | Out-Null
        $checks.enter_starts_stock_search = $true
    }
    Focus-Control $inputControl
    [R0UiNative]::PostMessageW($script:mainWindow, 0x0111, [UIntPtr]::new(1110), [IntPtr]::Zero) | Out-Null
    Wait-Status "Выполняется" | Out-Null
    $checks.enter_starts_worker = $true
    $idleThreads = $process.Threads.Count
    Press-Key 0x09
    $checks.tab_forward_handle = (Get-FocusedWindow).ToInt64()
    $checks.expected_type_handle = [R0UiNative]::GetDlgItem($script:mainWindow, 1206).ToInt64()
    $checks.tab_forward = $checks.tab_forward_handle -eq $checks.expected_type_handle
    Focus-Control $inputControl
    Press-Key 0x1b
    Wait-Status "Отменено" | Out-Null
    $checks.escape_cancels = $true
    $checks.ui_responsive_during_worker = $true

    for ($cycle = 1; $cycle -le 3; $cycle++) {
        $before = [uint64]$process.PrivateMemorySize64
        [R0UiNative]::PostMessageW($script:mainWindow, 0x0111, [UIntPtr]::new(1110), [IntPtr]::Zero) | Out-Null
        Wait-Status "Фоновая проверка завершена" 10000 | Out-Null
        $process.Refresh()
        $after = [uint64]$process.PrivateMemorySize64
        $cycleMemory += [ordered]@{ cycle = $cycle; before = $before; after = $after; sampled_peak = $script:peak }
    }
    $checks.three_worker_cycles = $cycleMemory.Count -eq 3
    $checks.no_monotonic_memory_growth = $cycleMemory[2].after -le $cycleMemory[0].after + 1MB

    [R0UiNative]::PostMessageW($script:mainWindow, 0x0111, [UIntPtr]::new(1103), [IntPtr]::Zero) | Out-Null
    Wait-Status "5000 технических строк" | Out-Null
    $rowCount = [R0UiNative]::SendMessageW($list, 0x1004, [UIntPtr]::Zero, [IntPtr]::Zero).ToInt32()
    $checks.virtual_5000_rows = $rowCount -eq 5000
    $script:childCount = 0
    $callback = [R0UiNative+EnumChildProc]{ param($window, $parameter) $script:childCount++; return $true }
    [R0UiNative]::EnumChildWindows($script:mainWindow, $callback, [IntPtr]::Zero) | Out-Null
    $checks.no_window_per_row = $script:childCount -lt 30
    Focus-Control $list
    Press-Key 0x24
    for ($row = 0; $row -lt 10; $row++) { Press-Key 0x28 }
    $checks.list_focus_after_navigation = (Get-FocusedWindow).ToInt64()
    $checks.expected_list_handle = $list.ToInt64()
    $checks.initial_selection_copy = Copy-SelectedText
    $checks.selection_status = Get-Status
    $selectedId = ($checks.initial_selection_copy -split "`t")[0]
    Require ($selectedId -match '^\d+$') "Keyboard selection was not created"
    for ($iteration = 0; $iteration -lt 30; $iteration++) {
        if ($iteration -eq 0) { Write-Output "UI sort series: started" }
        $sortTimes += Invoke-Sort 0
        $copiedAfterSort = Copy-SelectedText
        Require ($copiedAfterSort.Contains("Техническая строка $selectedId")) "Selection was lost after sorting: '$copiedAfterSort'; status=$(Get-Status)"
    }
    $sortedTimes = @($sortTimes | Sort-Object)
    Write-Output "UI sort series: PASS"
    $p95Index = [Math]::Ceiling($sortedTimes.Count * 0.95) - 1
    $sortP95 = $sortedTimes[$p95Index]
    $checks.sort_p95_under_100ms = $sortP95 -le 100
    $checks.selection_preserved = $true

    [R0UiNative]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
    [R0UiNative]::keybd_event(0x10, 0, 0, [UIntPtr]::Zero)
    Press-Key 0x43
    [R0UiNative]::keybd_event(0x10, 0, 2, [UIntPtr]::Zero)
    [R0UiNative]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
    $clipboard = Get-Clipboard -Raw
    $checks.keyboard_copy = $clipboard.Contains("Техническая строка $selectedId")
    Save-WindowImage (Join-Path $artifactDir "window.png")

    foreach ($dpi in @(96, 120, 144, 96)) {
        $rectangle = [R0UiNative+RECT]::new()
        $rectangle.Left = 50
        $rectangle.Top = 40
        $rectangle.Right = 50 + [int](900 * $dpi / 96)
        $rectangle.Bottom = 40 + [int](600 * $dpi / 96)
        $memory = [Runtime.InteropServices.Marshal]::AllocHGlobal([Runtime.InteropServices.Marshal]::SizeOf($rectangle))
        try {
            [Runtime.InteropServices.Marshal]::StructureToPtr($rectangle, $memory, $false)
            [R0UiNative]::SendMessageW($script:mainWindow, 0x02e0, [UIntPtr]::new([uint64]($dpi -bor ($dpi -shl 16))), $memory) | Out-Null
            Start-Sleep -Milliseconds 100
            $dpiResult = Test-Layout $dpi
            $dpiResults += $dpiResult
            if ($dpi -eq 144) { Save-WindowImage (Join-Path $artifactDir "window-150.png") }
        }
        finally { [Runtime.InteropServices.Marshal]::FreeHGlobal($memory) }
    }
    $checks.dpi_100_125_150_layout = @($dpiResults | Where-Object { -not $_.pass }).Count -eq 0
    $checks.per_monitor_v2_manifest = [IO.File]::ReadAllText((Join-Path $root "resources\PartsPrice.manifest")).Contains("PerMonitorV2")

    if ($StockDatabase) {
        $checks.r1_source_unchanged = (Get-FileHash -Algorithm SHA256 $StockDatabase).Hash -eq $sourceHashBefore
        Save-WindowImage (Join-Path $artifactDir "window-r1-stock.png")
    }

    $script:process.Refresh()
    $threadCountDuringIdle = $process.Threads.Count
    $tcp = @(Get-NetTCPConnection -OwningProcess $process.Id -ErrorAction SilentlyContinue)
    $checks.no_network_traffic = $tcp.Count -eq 0
    $second = Start-Process -FilePath $exe -WorkingDirectory $artifactDir -PassThru
    Require ($second.WaitForExit(5000)) "Second instance did not exit"
    $checks.second_instance_rejected = $second.ExitCode -eq 0 -and -not $process.HasExited
    $serviceCount = @(Get-CimInstance Win32_Service -Filter "Name LIKE '%PartsPrice%'" -ErrorAction SilentlyContinue).Count
    $runKeys = @("HKCU:\Software\Microsoft\Windows\CurrentVersion\Run", "HKLM:\Software\Microsoft\Windows\CurrentVersion\Run")
    $autoRun = @($runKeys | ForEach-Object { if (Test-Path $_) { (Get-ItemProperty $_).PSObject.Properties | Where-Object Name -Match "PartsPrice" } })
    $checks.no_service_or_autorun = $serviceCount -eq 0 -and $autoRun.Count -eq 0
    $exitCode = Close-Main $process
    $checks.clean_exit = $exitCode -eq 0 -and $null -eq (Get-Process -Id $process.Id -ErrorAction SilentlyContinue)
    $checks.memory_under_budget = $script:peak -le 96MB
    $checks.all = @($checks.GetEnumerator() | Where-Object { $_.Key -ne "all" -and -not $_.Value }).Count -eq 0
}
catch {
    $testError = $_
}
finally {
    if ($null -ne $process -and -not $process.HasExited) {
        [R0UiNative]::PostMessageW($script:mainWindow, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        if (-not $process.WaitForExit(2000)) { Stop-Process -Id $process.Id -Force }
    }
}

$os = Get-CimInstance Win32_OperatingSystem
$report = [ordered]@{
    task = if ($StockDatabase) { "R1-T03" } else { "R0-T02" }
    status = if ($null -eq $testError -and $checks.all) { if ($StockDatabase) { "PASS" } else { "PASS_PROTOTYPE" } } else { "FAIL" }
    error = if ($null -eq $testError) { $null } else { $testError.Exception.Message }
    os = [ordered]@{ caption = $os.Caption; version = $os.Version; build = $os.BuildNumber; architecture = $os.OSArchitecture }
    monitor_count = [R0UiNative]::GetSystemMetrics(80)
    exe_sha256 = (Get-FileHash -Algorithm SHA256 $exe).Hash
    startup_runs = $startupRuns
    startup_scope = "five warm launches in the same boot; cold reboot series belongs to the physical stand"
    worker_cycles = $cycleMemory
    sampled_private_bytes_peak = $script:peak
    ordinary_memory_limit = 64MB
    peak_memory_limit = 96MB
    sort_iterations_ms = $sortTimes
    sort_p95_ms = if ($sortTimes.Count) { (@($sortTimes | Sort-Object))[[Math]::Ceiling($sortTimes.Count * 0.95) - 1] } else { $null }
    dpi_results = $dpiResults
    dpi_scope = "synthetic WM_DPICHANGED at 100/125/150%; physical monitor transitions not tested"
    accessible_names = $accessibleNames
    msaa_names = $msaaNames
    checks = $checks
}
$report | ConvertTo-Json -Depth 10 | Set-Content -Path (Join-Path $artifactDir "ui-report.json") -Encoding UTF8
if ($report.status -eq "FAIL") { throw "UI checks failed: $($report.error); checks: $($checks | ConvertTo-Json -Compress)" }
Write-Output "$($report.task) UI checks: PASS"
Write-Output "Startup runs: $($startupRuns.visible_ms -join ', ') ms"
Write-Output "Sort p95: $($report.sort_p95_ms) ms; sampled private bytes peak: $script:peak"
