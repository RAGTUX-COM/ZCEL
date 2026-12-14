# Captures the README screenshots on Windows: builds the demo workbook,
# opens it in zcel once in each appearance, sizes the window to 1280 by
# 800 logical pixels and saves assets/screenshots/{light,dark}.png.
#
#   pwsh tools/screenshots/capture.ps1 [-Zcel path\to\zcel.exe]
#
# Needs uv (for openpyxl). It starts a zcel of its own and captures that
# window by its handle, so other windows may cover it and none of them can
# be in the picture; the window is neither activated nor raised.

param(
    [string]$Zcel = ""
)

$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\..\.."
if (-not $Zcel) {
    $target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    $Zcel = Join-Path $target "release\zcel.exe"
}
if (-not (Test-Path $Zcel)) { throw "no zcel at $Zcel; run cargo build --release first" }

$work = Join-Path ([IO.Path]::GetTempPath()) "zcel-screenshots"
New-Item -ItemType Directory -Force $work | Out-Null
$book = Join-Path $work "demo.xlsx"
uv run -q --with openpyxl "$root\tools\screenshots\demo.py" $book
if ($LASTEXITCODE) { throw "demo.py failed" }

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class ZcelShot {
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int s);
  public struct RECT { public int L, T, R, B; }
}
"@
[ZcelShot]::SetProcessDPIAware() | Out-Null

$out = Join-Path $root "assets\screenshots"
New-Item -ItemType Directory -Force $out | Out-Null
# A process of its own, not a window in a zcel that is already running.
$env:ZCEL_SINGLE_INSTANCE = "0"
foreach ($appearance in "light", "dark") {
    $env:ZCEL_APPEARANCE = $appearance
    $p = Start-Process $Zcel -ArgumentList "`"$book`"" -PassThru
    try {
        $h = [IntPtr]::Zero
        for ($i = 0; $i -lt 60 -and $h -eq [IntPtr]::Zero; $i++) {
            Start-Sleep -Milliseconds 500
            $p.Refresh()
            $h = $p.MainWindowHandle
        }
        if ($h -eq [IntPtr]::Zero) { throw "zcel opened no window" }
        $scale = [ZcelShot]::GetDpiForWindow($h) / 96
        [ZcelShot]::SetWindowPos($h, [IntPtr]::Zero, 40, 40, [int](1280 * $scale), [int](800 * $scale), 0x0014) | Out-Null
        Start-Sleep -Seconds 3
        # The frame without the invisible resize border (DWMWA_EXTENDED_FRAME_BOUNDS).
        $w = New-Object ZcelShot+RECT
        [ZcelShot]::GetWindowRect($h, [ref]$w) | Out-Null
        $r = New-Object ZcelShot+RECT
        [ZcelShot]::DwmGetWindowAttribute($h, 9, [ref]$r, 16) | Out-Null
        $whole = New-Object System.Drawing.Bitmap ($w.R - $w.L), ($w.B - $w.T)
        $g = [System.Drawing.Graphics]::FromImage($whole)
        $dc = $g.GetHdc()
        # PW_RENDERFULLCONTENT: what the window draws, composed surfaces too.
        [ZcelShot]::PrintWindow($h, $dc, 2) | Out-Null
        $g.ReleaseHdc($dc)
        $g.Dispose()
        $frame = New-Object System.Drawing.Rectangle ($r.L - $w.L), ($r.T - $w.T), ($r.R - $r.L), ($r.B - $r.T)
        $bmp = $whole.Clone($frame, $whole.PixelFormat)
        $file = Join-Path $out "$appearance.png"
        $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        $whole.Dispose()
        Write-Output $file
    } finally {
        Stop-Process -Id $p.Id -ErrorAction SilentlyContinue
    }
}
Remove-Item Env:ZCEL_APPEARANCE
Remove-Item Env:ZCEL_SINGLE_INSTANCE
