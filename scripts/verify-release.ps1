[CmdletBinding()]
param(
    [switch]$SkipRuntime,
    [switch]$AllowSingleBuild,
    [switch]$VerifyExisting,
    [string]$ArtifactName = "r0-t01"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$artifactDir = Join-Path $root ("artifacts\" + $ArtifactName)
$builtExe = Join-Path $root "target\x86_64-pc-windows-msvc\release\PartsPrice.exe"
$exe = Join-Path $artifactDir "PartsPrice.exe"
$noticesPath = Join-Path $root "resources\NOTICES.txt"
$manifestPath = Join-Path $root "resources\PartsPrice.manifest"
$fontPath = Join-Path $root "resources\NotoSans-PartsPrice.ttf"
$sizeLimit = 3MB

function Require-Condition {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) {
        throw $Message
    }
}

function Get-BytesHash {
    param([byte[]]$Data)
    $algorithm = [System.Security.Cryptography.SHA256]::Create()
    try {
        return ([BitConverter]::ToString($algorithm.ComputeHash($Data))).Replace("-", "")
    }
    finally {
        $algorithm.Dispose()
    }
}

New-Item -ItemType Directory -Force -Path $artifactDir | Out-Null
if ($VerifyExisting) {
    Require-Condition (Test-Path $exe) "Existing executable not found: $exe"
} else {
    Require-Condition (Test-Path $builtExe) "Release executable not found: $builtExe"
    Copy-Item $builtExe $exe -Force
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
$vsPath = [string](& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Select-Object -First 1)
Require-Condition ([bool]$vsPath) "MSVC C++ x64/x86 build tools are not installed."
$msvcBin = Get-ChildItem -Path (Join-Path $vsPath "VC\Tools\MSVC\*\bin\Hostx64\x64") -Directory |
    Sort-Object FullName | Select-Object -Last 1
Require-Condition ($null -ne $msvcBin) "MSVC Hostx64/x64 tools were not found."
$link = Join-Path $msvcBin.FullName "link.exe"
$dumpbin = Join-Path $msvcBin.FullName "dumpbin.exe"
Require-Condition ((Test-Path $link) -and (Test-Path $dumpbin)) "link.exe or dumpbin.exe is missing."

$sdkBinRoot = "C:\Program Files (x86)\Windows Kits\10\bin"
$resourceCompiler = Get-ChildItem -Path (Join-Path $sdkBinRoot "*\x64\rc.exe") |
    Sort-Object FullName | Select-Object -Last 1
Require-Condition ($null -ne $resourceCompiler) "Windows SDK rc.exe was not found."

Push-Location $root
try {
    $rustcVersion = (& rustc --version) -join "`n"
    $rustcVerbose = (& rustc --version --verbose) -join "`n"
    $cargoVersion = (& cargo --version) -join "`n"
    $cargoMetadataJson = (& cargo metadata --locked --format-version 1) -join "`n"
    $cargoTree = (& cargo tree --locked -e features) -join "`n"
}
finally {
    Pop-Location
}

$cargoMetadata = $cargoMetadataJson | ConvertFrom-Json
$thirdPartyCargoPackages = @($cargoMetadata.packages | Where-Object { $null -ne $_.source } | ForEach-Object {
    [ordered]@{
        name = $_.name
        version = $_.version
        source = $_.source
        license = $_.license
        features = $_.features
    }
})
$cargoMetadataJson | Set-Content -Path (Join-Path $artifactDir "cargo-metadata.json") -Encoding UTF8
$cargoTree | Set-Content -Path (Join-Path $artifactDir "cargo-features.txt") -Encoding UTF8

$headers = & $dumpbin /nologo /headers $exe
Require-Condition ($LASTEXITCODE -eq 0) "dumpbin /headers failed."
$importsText = & $dumpbin /nologo /imports $exe
Require-Condition ($LASTEXITCODE -eq 0) "dumpbin /imports failed."
$headers | Set-Content -Path (Join-Path $artifactDir "pe-headers.txt") -Encoding ASCII
$importsText | Set-Content -Path (Join-Path $artifactDir "pe-imports.txt") -Encoding ASCII

$imports = @($importsText | ForEach-Object {
    if ($_ -match '^\s*([A-Za-z0-9_.-]+\.dll)\s*$') {
        $matches[1]
    }
} | Sort-Object -Unique)
$allowedImports = @("KERNEL32.dll", "USER32.dll", "GDI32.dll", "COMCTL32.dll", "comdlg32.dll", "ADVAPI32.dll", "CRYPT32.dll", "SHELL32.dll", "bcrypt.dll", "bcryptprimitives.dll", "WINHTTP.dll", "OLE32.dll", "CABINET.dll", "api-ms-win-core-synch-l1-2-0.dll", "ntdll.dll")
$unexpectedImports = @($imports | Where-Object { $allowedImports -notcontains $_ })
$dynamicCrt = @($imports | Where-Object {
    $_ -match '^(?:msvcr|msvcp|vcruntime|ucrtbase|api-ms-win-crt-).*\.dll$'
})
Require-Condition ($unexpectedImports.Count -eq 0) "Unexpected PE imports: $($unexpectedImports -join ', ')"
Require-Condition ($dynamicCrt.Count -eq 0) "Dynamic CRT imports: $($dynamicCrt -join ', ')"
Require-Condition ([bool]($headers -match '8664 machine \(x64\)')) "PE is not x64."
Require-Condition ([bool]($headers -match '2 subsystem \(Windows GUI\)')) "PE is not a Windows GUI executable."

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class NativeResources
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr LoadLibraryExW(string fileName, IntPtr file, uint flags);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr FindResourceW(IntPtr module, IntPtr name, IntPtr type);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern IntPtr LoadResource(IntPtr module, IntPtr resource);

    [DllImport("kernel32.dll")]
    public static extern IntPtr LockResource(IntPtr resourceData);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern uint SizeofResource(IntPtr module, IntPtr resource);

    [DllImport("kernel32.dll")]
    public static extern bool FreeLibrary(IntPtr module);

    [DllImport("cabinet.dll", SetLastError = true)]
    public static extern bool CreateDecompressor(uint algorithm, IntPtr routines, out IntPtr decompressor);

    [DllImport("cabinet.dll", SetLastError = true)]
    public static extern bool Decompress(IntPtr decompressor, byte[] source, UIntPtr sourceSize, byte[] destination, UIntPtr destinationCapacity, out UIntPtr destinationSize);

    [DllImport("cabinet.dll")]
    public static extern bool CloseDecompressor(IntPtr decompressor);
}

public static class NativeGui
{
    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool PostMessageW(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr childAfter, string className, string windowName);

    [DllImport("user32.dll")]
    public static extern IntPtr GetMenu(IntPtr window);

    [DllImport("user32.dll")]
    public static extern IntPtr GetSubMenu(IntPtr menu, int position);

    [DllImport("user32.dll")]
    public static extern uint GetMenuItemID(IntPtr menu, int position);

    [DllImport("user32.dll")]
    public static extern IntPtr SendMessageW(IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

    public delegate bool EnumWindowsProc(IntPtr window, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetClassNameW(IntPtr window, StringBuilder className, int maxCount);

    public static IntPtr FindPartsPriceWindow(uint processId)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, parameter) =>
        {
            uint windowProcessId;
            GetWindowThreadProcessId(window, out windowProcessId);
            if (windowProcessId != processId) return true;
            var className = new StringBuilder(256);
            GetClassNameW(window, className, className.Capacity);
            if (className.ToString() != "PartsPriceWindow") return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    [DllImport("user32.dll")]
    public static extern int GetWindowLongW(IntPtr window, int index);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessageW(IntPtr window, uint message, UIntPtr wParam, StringBuilder text);
}
"@

function Get-ResourceBytes {
    param([IntPtr]$Module, [int]$Id, [int]$Type)
    $resource = [NativeResources]::FindResourceW($Module, [IntPtr]$Id, [IntPtr]$Type)
    if ($resource -eq [IntPtr]::Zero) {
        throw "Resource $Type/$Id was not found."
    }
    $size = [NativeResources]::SizeofResource($Module, $resource)
    $loaded = [NativeResources]::LoadResource($Module, $resource)
    if ($loaded -eq [IntPtr]::Zero -or $size -eq 0) {
        throw "Resource $Type/$Id could not be loaded."
    }
    $pointer = [NativeResources]::LockResource($loaded)
    if ($pointer -eq [IntPtr]::Zero) {
        throw "Resource $Type/$Id could not be locked."
    }
    $bytes = New-Object byte[] $size
    [Runtime.InteropServices.Marshal]::Copy($pointer, $bytes, 0, $size)
    return ,$bytes
}

function Expand-Notices {
    param([byte[]]$Data)
    Require-Condition ($Data.Length -gt 8) "Compressed notices resource is too short."
    $originalSize = [BitConverter]::ToUInt64($Data, 0)
    Require-Condition ($originalSize -gt 0 -and $originalSize -le 16MB) "Compressed notices size is invalid."
    $compressed = New-Object byte[] ($Data.Length - 8)
    [Array]::Copy($Data, 8, $compressed, 0, $compressed.Length)
    $output = New-Object byte[] ([int]$originalSize)
    $decompressor = [IntPtr]::Zero
    Require-Condition ([NativeResources]::CreateDecompressor(4, [IntPtr]::Zero, [ref]$decompressor)) "CreateDecompressor failed for notices."
    try {
        $written = [UIntPtr]::Zero
        $success = [NativeResources]::Decompress($decompressor, $compressed, [UIntPtr]::new([uint64]$compressed.Length), $output, [UIntPtr]::new($originalSize), [ref]$written)
        Require-Condition ($success -and $written.ToUInt64() -eq $originalSize) "Notices decompression failed or returned a partial result."
        return ,$output
    }
    finally {
        [NativeResources]::CloseDecompressor($decompressor) | Out-Null
    }
}

$module = [NativeResources]::LoadLibraryExW($exe, [IntPtr]::Zero, 0x22)
Require-Condition ($module -ne [IntPtr]::Zero) "LoadLibraryExW failed for the release PE."
try {
    $noticesBytes = Get-ResourceBytes $module 1000 10
    $manifestBytes = Get-ResourceBytes $module 1 24
    $versionBytes = Get-ResourceBytes $module 1 16
    $fontBytes = Get-ResourceBytes $module 1001 10
}
finally {
    [NativeResources]::FreeLibrary($module) | Out-Null
}

$noticesSource = [IO.File]::ReadAllBytes($noticesPath)
$manifestSource = [IO.File]::ReadAllBytes($manifestPath)
$noticesDecoded = Expand-Notices $noticesBytes
$noticesResourceHash = Get-BytesHash $noticesBytes
$noticesHash = Get-BytesHash $noticesDecoded
$noticesSourceHash = Get-BytesHash $noticesSource
$manifestHash = Get-BytesHash $manifestBytes
$manifestSourceHash = Get-BytesHash $manifestSource
Require-Condition ($noticesHash -eq $noticesSourceHash) "Embedded notices differ from resources/NOTICES.txt."
Require-Condition ($manifestHash -eq $manifestSourceHash) "Embedded manifest differs from its source."
$fontSource = [IO.File]::ReadAllBytes($fontPath)
$fontHash = Get-BytesHash $fontBytes
Require-Condition ($fontHash -eq (Get-BytesHash $fontSource)) "Embedded PDF font differs from resources/NotoSans-PartsPrice.ttf."

$file = Get-Item $exe
$exeHash = (Get-FileHash -Algorithm SHA256 $exe).Hash
Require-Condition ($file.Length -le $sizeLimit) "PE size $($file.Length) exceeds $sizeLimit bytes."

$reproPath = Join-Path $artifactDir "reproducibility.json"
Require-Condition (Test-Path $reproPath) "Reproducibility report is missing. Run scripts/build-release.ps1."
$repro = Get-Content $reproPath -Raw | ConvertFrom-Json
Require-Condition (($AllowSingleBuild -and $repro.first_sha256 -eq $exeHash) -or ($repro.match -and $repro.first_sha256 -eq $exeHash -and $repro.second_sha256 -eq $exeHash)) "The release PE did not pass the reproducible rebuild check."

$runtimeResult = [ordered]@{
    status = "NOT_RUN"
    scope = "window_create_close_smoke_only"
    menu_licenses_command_id = $null
    notices_text_match = $null
    process_exit_code = $null
    error = $null
}

if (-not $SkipRuntime) {
    $process = $null
    $mainWindow = [IntPtr]::Zero
    try {
        $runtimeData = Join-Path $artifactDir "runtime-smoke-data"
        $process = Start-Process -FilePath $exe -WorkingDirectory $artifactDir -ArgumentList @("--r1-ui-smoke", ('"{0}"' -f $runtimeData)) -PassThru
        Require-Condition ($process.WaitForInputIdle(10000)) "The process did not become idle."
        for ($attempt = 0; $attempt -lt 100 -and $mainWindow -eq [IntPtr]::Zero; $attempt++) {
            $process.Refresh()
            if ($process.HasExited) { break }
            $candidate = [NativeGui]::FindPartsPriceWindow($process.Id)
            if ($candidate -ne [IntPtr]::Zero) {
                $mainWindow = $candidate
            }
            if ($mainWindow -eq [IntPtr]::Zero) {
                Start-Sleep -Milliseconds 100
            }
        }
        Require-Condition ($mainWindow -ne [IntPtr]::Zero) "The main window was not created; process exited=$($process.HasExited)."

        Require-Condition ([NativeGui]::PostMessageW($mainWindow, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero)) "Failed to close the main window."
        Require-Condition ($process.WaitForExit(5000)) "The process did not exit after WM_CLOSE."
        $runtimeResult.process_exit_code = $process.ExitCode
        Require-Condition ($process.ExitCode -eq 0) "The process exited with code $($process.ExitCode)."
        $runtimeResult.status = "PASS"
    }
    catch {
        $runtimeResult.status = "FAIL"
        $runtimeResult.error = $_.Exception.Message
    }
    finally {
        if ($null -ne $process -and -not $process.HasExited) {
            if ($mainWindow -is [IntPtr] -and $mainWindow -ne [IntPtr]::Zero) {
                [NativeGui]::PostMessageW($mainWindow, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero) | Out-Null
                $process.WaitForExit(2000) | Out-Null
            }
            if (-not $process.HasExited) {
                Stop-Process -Id $process.Id -Force
            }
        }
    }
}

$os = Get-CimInstance Win32_OperatingSystem
$resources = @(
    [ordered]@{
        name = "notices"
        id = 1000
        type = 10
        size_bytes = $noticesBytes.Length
        sha256 = $noticesResourceHash
        compression = "XPRESS_HUFF with 8-byte original-size header"
        uncompressed_size_bytes = $noticesDecoded.Length
        uncompressed_sha256 = $noticesHash
        matches_source = $noticesHash -eq $noticesSourceHash
    },
    [ordered]@{
        name = "pdf_font_noto_sans_subset"
        id = 1001
        type = 10
        size_bytes = $fontBytes.Length
        sha256 = $fontHash
        matches_source = $fontHash -eq (Get-BytesHash $fontSource)
    },
    [ordered]@{
        name = "manifest"
        id = 1
        type = 24
        size_bytes = $manifestBytes.Length
        sha256 = $manifestHash
        matches_source = $manifestHash -eq $manifestSourceHash
    },
    [ordered]@{
        name = "version_info"
        id = 1
        type = 16
        size_bytes = $versionBytes.Length
        sha256 = Get-BytesHash $versionBytes
    }
)

$report = [ordered]@{
    task = $ArtifactName.ToUpperInvariant()
    status = if ($SkipRuntime) { "STATIC_PASS" } elseif ($runtimeResult.status -eq "PASS") { "PASS" } else { "FAIL" }
    os = [ordered]@{
        caption = $os.Caption
        version = $os.Version
        build = $os.BuildNumber
        architecture = $os.OSArchitecture
    }
    toolchain = [ordered]@{
        rustc = $rustcVersion
        rustc_verbose = $rustcVerbose
        cargo = $cargoVersion
        target = "x86_64-pc-windows-msvc"
        crt = "static"
        linker = $link
        linker_version = (Get-Item $link).VersionInfo.FileVersion
        resource_compiler = $resourceCompiler.FullName
        resource_compiler_version = $resourceCompiler.VersionInfo.FileVersion
        toolchain_file_sha256 = (Get-FileHash -Algorithm SHA256 (Join-Path $root "rust-toolchain.toml")).Hash
        cargo_lock_sha256 = (Get-FileHash -Algorithm SHA256 (Join-Path $root "Cargo.lock")).Hash
        cargo_config_sha256 = (Get-FileHash -Algorithm SHA256 (Join-Path $root ".cargo\config.toml")).Hash
    }
    third_party_cargo_packages = $thirdPartyCargoPackages
    exe = [ordered]@{
        path = "artifacts/$ArtifactName/PartsPrice.exe"
        size_bytes = $file.Length
        size_limit_bytes = $sizeLimit
        size_pass = $file.Length -le $sizeLimit
        sha256 = $exeHash
        machine = "x64"
        subsystem = "Windows GUI"
    }
    imports = [ordered]@{
        dlls = $imports
        allowed_system_dlls = $allowedImports
        unexpected = $unexpectedImports
        dynamic_crt = $dynamicCrt
    }
    resources = [ordered]@{
        items = $resources
        total_payload_bytes = ($noticesBytes.Length + $fontBytes.Length + $manifestBytes.Length + $versionBytes.Length)
        external_runtime_resources_required = $false
    }
    reproducibility = $repro
    runtime = $runtimeResult
}

$reportPath = Join-Path $artifactDir "pe-report.json"
$report | ConvertTo-Json -Depth 8 | Set-Content -Path $reportPath -Encoding UTF8
@(
    $rustcVerbose,
    $cargoVersion,
    "link.exe: $link",
    "link.exe version: $((Get-Item $link).VersionInfo.FileVersion)",
    "rc.exe: $($resourceCompiler.FullName)",
    "rc.exe version: $($resourceCompiler.VersionInfo.FileVersion)",
    "PE: $exe",
    "Size: $($file.Length) bytes",
    "SHA-256: $exeHash"
) | Set-Content -Path (Join-Path $artifactDir "toolchain.txt") -Encoding UTF8

if ($report.status -eq "FAIL") {
    throw "AT-67 runtime check failed: $($runtimeResult.error)"
}
Write-Output "AT-67 automated checks: $($report.status)"
Write-Output "Report: $reportPath"
Write-Output "Imports: $($imports -join ', ')"
Write-Output "Size: $($file.Length) bytes"
Write-Output "SHA-256: $exeHash"
