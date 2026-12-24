# Run on an interactive Windows desktop. Leaves the GUI open.
param([Parameter(Mandatory)][string]$Shortcut)
$ErrorActionPreference = 'Stop'
$path = (Resolve-Path -LiteralPath $Shortcut).Path
$exe = (New-Object -ComObject WScript.Shell).CreateShortcut($path).TargetPath
if ((Split-Path $exe -Leaf) -ne 'automatic.exe' -or !(Test-Path -LiteralPath $exe)) {
    throw 'Expected a shortcut to automatic.exe'
}
$running = @(Get-Process automatic -ErrorAction SilentlyContinue | Where-Object MainWindowTitle)
if ($running.Count -gt 1 -or ($running.Count -eq 1 -and $running[0].Path -ne $exe)) {
    throw 'Close other Automatic windows before testing'
}
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class AutomaticWindowTest {
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr handle);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr handle, int command);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}
'@
function Start-AutomaticShortcut {
    Start-Process -FilePath $path -PassThru
}
$first = if ($running.Count) { $running[0] } else { Start-AutomaticShortcut }
for ($i = 0; $i -lt 100 -and !$first.MainWindowTitle; $i++) {
    Start-Sleep -Milliseconds 150
    $first.Refresh()
}
Start-Sleep -Seconds 2
$first.Refresh()
$hwnd = $first.MainWindowHandle
if (!$hwnd -or $first.HasExited -or !$first.MainWindowTitle) { throw 'No main window' }
Write-Output "Initial window $($first.MainWindowTitle) PID $($first.Id), HWND $hwnd"
foreach ($minimized in @($false, $true)) {
    if ($minimized) {
        [void][AutomaticWindowTest]::ShowWindowAsync($hwnd, 6)
        Start-Sleep -Milliseconds 500
        if (![AutomaticWindowTest]::IsIconic($hwnd)) { throw 'Could not minimize' }
    }
    $second = Start-AutomaticShortcut
    if (!$second.WaitForExit(10000) -or $second.ExitCode -ne 0) { throw 'Second GUI did not exit cleanly' }
    Start-Sleep -Milliseconds 750
    $first.Refresh()
    if ($first.HasExited -or $first.MainWindowHandle -ne $hwnd -or !$first.Responding) {
        throw "Original window did not survive: exited=$($first.HasExited), HWND=$($first.MainWindowHandle)"
    }
    if ([AutomaticWindowTest]::IsIconic($hwnd) -or [AutomaticWindowTest]::GetForegroundWindow() -ne $hwnd) {
        throw "Original window did not regain focus: minimized=$([AutomaticWindowTest]::IsIconic($hwnd)), foreground=$([AutomaticWindowTest]::GetForegroundWindow())"
    }
    Write-Output "Restored original PID $($first.Id), HWND $hwnd, minimized=$minimized"
}
$cli = Start-Process -FilePath $exe -ArgumentList 'projects','--help' -WindowStyle Hidden -PassThru
if (!$cli.WaitForExit(10000) -or $cli.ExitCode -ne 0) { throw 'CLI failed' }
Write-Output 'CLI exited successfully'
