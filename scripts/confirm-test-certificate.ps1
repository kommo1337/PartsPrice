[CmdletBinding()]
param(
    [int]$ProcessId,
    [string]$ExpectedThumbprint
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName UIAutomationClient
if (-not ("R0CertificateDialog" -as [type])) {
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class R0CertificateDialog {
    [DllImport("user32.dll")]
    public static extern IntPtr SendMessage(IntPtr window, uint message, UIntPtr w, IntPtr l);
}
"@
}
$process = Get-Process -Id $ProcessId -ErrorAction Stop
$expected = $ExpectedThumbprint.Replace(" ", "").ToUpperInvariant()
$items = $null
for ($attempt = 0; $attempt -lt 100; $attempt++) {
    $process.Refresh()
    if ($process.HasExited) { throw "The certificate process exited before confirmation" }
    if ($process.MainWindowHandle -ne [IntPtr]::Zero) {
        $root = [System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
        if ($null -ne $root) {
            $candidateItems = $root.FindAll([System.Windows.Automation.TreeScope]::Subtree, [System.Windows.Automation.Condition]::TrueCondition)
            $text = ($candidateItems | ForEach-Object { $_.Current.Name }) -join "`n"
            $normalized = $text.Replace(" ", "").ToUpperInvariant()
            if ($normalized.Contains($expected) -and $text.Contains("PartsPrice R0-T04 Test CA")) {
                $items = $candidateItems
                break
            }
        }
    }
    Start-Sleep -Milliseconds 100
}
if ($null -eq $items) { throw "The certificate dialog does not match the generated test CA" }
$yes = $items | Where-Object { $_.Current.Name -eq "Да" -and $_.Current.NativeWindowHandle -ne 0 } | Select-Object -First 1
if ($null -eq $yes) { throw "The confirmation button was not found" }
[R0CertificateDialog]::SendMessage([IntPtr]$yes.Current.NativeWindowHandle, 0x00f5, [UIntPtr]::Zero, [IntPtr]::Zero) | Out-Null
