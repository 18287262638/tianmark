# Interactive Windows regression test. Only change the placement of the process we start.
[CmdletBinding()]
param([switch]$Gpu, [ValidateRange(1, 3600)][int]$BackgroundSeconds = 2)
$ErrorActionPreference = 'Stop'
if (-not ('TianMarkWindowTest' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class TianMarkWindowTest {
    [StructLayout(LayoutKind.Sequential)]
    struct Placement {
        public int length, flags, show, minX, minY, maxX, maxY, left, top, right, bottom;
    }
    [DllImport("user32.dll")] static extern bool GetWindowPlacement(IntPtr h, ref Placement p);
    [DllImport("user32.dll")] static extern bool SetWindowPlacement(IntPtr h, ref Placement p);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    static Placement Read(IntPtr h) {
        var p = new Placement { length = Marshal.SizeOf<Placement>() };
        if (!GetWindowPlacement(h, ref p)) throw new Exception("Cannot read placement");
        return p;
    }
    public static void ShrinkRestoreRect(IntPtr h) {
        var p = Read(h);
        if (!IsIconic(h)) throw new Exception("Expected a minimized window");
        p.right = p.left + 24;
        p.bottom = p.top + 47;
        if (!SetWindowPlacement(h, ref p)) throw new Exception("Cannot set placement");
        if (Size(h) != "24x47") throw new Exception("Tiny restore rectangle was not applied");
    }
    public static string Size(IntPtr h) {
        var p = Read(h);
        return (p.right-p.left) + "x" + (p.bottom-p.top);
    }
}
'@
}
$info = [Diagnostics.ProcessStartInfo]::new()
$info.FileName = (Resolve-Path -LiteralPath "$PSScriptRoot\..\dist\TianMark.exe").Path
$info.UseShellExecute = $false
$info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
if ($Gpu) { $info.ArgumentList.Add('--gpu') }
$process = [Diagnostics.Process]::Start($info)
# Compare physical pixels to avoid 1 px rounding differences at fractional scale.
$priorDpi = [TianMarkWindowTest]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    $limit = [DateTime]::UtcNow.AddSeconds(10)
    do {
        Start-Sleep -Milliseconds 100
        $process.Refresh()
        # A graphics driver can create a temporary top-level window first.
        $handle = if ($process.MainWindowTitle -match ' · TianMark$') {
            $process.MainWindowHandle
        } else { [IntPtr]::Zero }
    } until ($handle -ne [IntPtr]::Zero -or $process.HasExited -or [DateTime]::UtcNow -gt $limit)
    if ($handle -eq [IntPtr]::Zero) { throw 'Test window unavailable' }
    Start-Sleep -Milliseconds 500
    $initial = [TianMarkWindowTest]::Size($handle)
    [void][TianMarkWindowTest]::ShowWindowAsync($handle, 6) # SW_MINIMIZE
    Start-Sleep -Milliseconds 500
    [TianMarkWindowTest]::ShrinkRestoreRect($handle)
    Start-Sleep -Seconds $BackgroundSeconds
    if (![TianMarkWindowTest]::IsIconic($handle)) { throw 'Window restored itself too early' }
    [void][TianMarkWindowTest]::ShowWindowAsync($handle, 9) # SW_RESTORE
    Start-Sleep -Milliseconds 800
    $restored = [TianMarkWindowTest]::Size($handle)
    if ([TianMarkWindowTest]::IsIconic($handle) -or !$process.Responding -or $restored -ne $initial) {
        throw "Restore failed ($initial -> 24x47 -> $restored)"
    }
    Write-Output "Passed ($initial -> 24x47 -> $restored)"
} finally {
    [void][TianMarkWindowTest]::SetThreadDpiAwarenessContext($priorDpi)
    $process.Refresh()
    if (!$process.HasExited) {
        [void]$process.CloseMainWindow()
        if (!$process.WaitForExit(4000)) { Write-Warning 'Please check the test window.' }
    }
    $process.Dispose()
}
