param(
    [Parameter(Mandatory = $true)][int]$AppProcessId
)

$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class ClickThroughCheck {
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
    public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern long GetWindowLongPtr(IntPtr hWnd, int index);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int command);
    public struct POINT { public int X; public int Y; }
}
'@

function Get-AppWindow {
    param([int]$OwnerProcessId, [string]$TitleLike)
    $script:found = [IntPtr]::Zero
    $callback = [ClickThroughCheck+EnumProc]{
        param($hWnd, $lParam)
        $windowPid = [uint32]0
        [void][ClickThroughCheck]::GetWindowThreadProcessId($hWnd, [ref]$windowPid)
        if ($windowPid -eq $OwnerProcessId) {
            $title = New-Object System.Text.StringBuilder 512
            [void][ClickThroughCheck]::GetWindowText($hWnd, $title, 512)
            if ($title.ToString() -like $TitleLike) {
                $script:found = $hWnd
                return $false
            }
        }
        return $true
    }
    [void][ClickThroughCheck]::EnumWindows($callback, [IntPtr]::Zero)
    return $script:found
}

$overlay = Get-AppWindow -OwnerProcessId $AppProcessId -TitleLike '*Overlay*'
$settings = Get-AppWindow -OwnerProcessId $AppProcessId -TitleLike '*Settings*'
if ($overlay -eq [IntPtr]::Zero) { throw "Overlay window not found for pid $AppProcessId" }
if ($settings -ne [IntPtr]::Zero) {
    [void][ClickThroughCheck]::ShowWindow($settings, 6) # SW_MINIMIZE
    Start-Sleep -Milliseconds 300
}

$exStyle = [ClickThroughCheck]::GetWindowLongPtr($overlay, -20)
$required = 0x20 -bor 0x80000 -bor 0x8 -bor 0x8000000
$styleOk = (($exStyle -band $required) -eq $required)

$screenW = [ClickThroughCheck]::GetSystemMetrics(0)
$screenH = [ClickThroughCheck]::GetSystemMetrics(1)
$point = New-Object ClickThroughCheck+POINT
$point.X = [int]($screenW / 2)
$point.Y = [int]($screenH / 2)

$underlying = [ClickThroughCheck]::WindowFromPoint($point)
$underlyingPid = [uint32]0
[void][ClickThroughCheck]::GetWindowThreadProcessId($underlying, [ref]$underlyingPid)
$underlyingTitle = New-Object System.Text.StringBuilder 256
[void][ClickThroughCheck]::GetWindowText($underlying, $underlyingTitle, 256)

# WM_NCHITTEST = 0x0084, HTTRANSPARENT = -1.
$lParam = [IntPtr](($point.Y -shl 16) -bor ($point.X -band 0xffff))
$hitTest = [ClickThroughCheck]::SendMessage($overlay, 0x0084, [IntPtr]::Zero, $lParam).ToInt64()
$hitIsOverlay = ($underlying -eq $overlay)
$clickThrough = ($styleOk -and !$hitIsOverlay -and $hitTest -eq -1)

$result = [pscustomobject]@{
    OverlayHwnd    = ('0x{0:X}' -f $overlay.ToInt64())
    OverlayExStyle = ('0x{0:X}' -f $exStyle)
    StyleOk        = $styleOk
    UnderlyingHwnd = ('0x{0:X}' -f $underlying.ToInt64())
    UnderlyingPid  = $underlyingPid
    UnderlyingTitle = $underlyingTitle.ToString()
    HitIsOverlay   = $hitIsOverlay
    HitTest        = $hitTest
    ClickThrough   = $clickThrough
}
$result | Format-List

if (!$styleOk) { exit 2 }
if ($hitIsOverlay) { exit 3 }
if ($hitTest -ne -1) { exit 4 }
exit 0

