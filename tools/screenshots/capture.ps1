# Captures the README screenshots on Windows: builds the demo workbook,
# opens it in zcel once in each appearance, sizes the window to 1280 by
# 800 logical pixels and saves assets/screenshots/{light,dark}.png.
#
#   pwsh tools/screenshots/capture.ps1 [-Zcel path\to\zcel.exe]
#
# Needs uv (for openpyxl). The window is asked to print itself, so another
# window over it does not end up in the picture; look at both files all the
# same.
#
# zcel's window stands on the screen meanwhile, some ten seconds in each
# appearance, so this refuses unless ZCEL_ORACLE_ON_SCREEN is 1.

param(
    [string]$Zcel = ""
)

$ErrorActionPreference = "Stop"
if ($env:ZCEL_ORACLE_ON_SCREEN -ne "1") {
    throw "this shows zcel on the screen; set ZCEL_ORACLE_ON_SCREEN=1 to let it, when nobody is using the machine"
}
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
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int s);
  public struct RECT { public int L, T, R, B; }
}
"@
[ZcelShot]::SetProcessDPIAware() | Out-Null

$out = Join-Path $root "assets\screenshots"
New-Item -ItemType Directory -Force $out | Out-Null
# A process of its own: a zcel already running would take the file and
# leave this one with no window.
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
        [ZcelShot]::SetWindowPos($h, [IntPtr]::Zero, 40, 40, [int](1280 * $scale), [int](800 * $scale), 0x0050) | Out-Null
        # The window draws its title bar greyed unless it is the active
        # one. It is told that it is, and the foreground is left to
        # whatever program is being used.
        Start-Sleep -Seconds 3
        [ZcelShot]::PostMessage($h, 0x0006, [IntPtr]1, [IntPtr]::Zero) | Out-Null
        Start-Sleep -Seconds 1
        # The window prints itself (PW_RENDERFULLCONTENT), whatever lies
        # over it on the screen.
        $w = New-Object ZcelShot+RECT
        [ZcelShot]::GetWindowRect($h, [ref]$w) | Out-Null
        $whole = New-Object System.Drawing.Bitmap ($w.R - $w.L), ($w.B - $w.T)
        $g = [System.Drawing.Graphics]::FromImage($whole)
        $dc = $g.GetHdc()
        $printed = [ZcelShot]::PrintWindow($h, $dc, 2)
        $g.ReleaseHdc($dc)
        $g.Dispose()
        if (-not $printed) { throw "the window did not print itself" }
        # The frame without the invisible resize border (DWMWA_EXTENDED_FRAME_BOUNDS).
        $r = New-Object ZcelShot+RECT
        [ZcelShot]::DwmGetWindowAttribute($h, 9, [ref]$r, 16) | Out-Null
        $frame = New-Object System.Drawing.Rectangle ($r.L - $w.L), ($r.T - $w.T), ($r.R - $r.L), ($r.B - $r.T)
        $bmp = $whole.Clone($frame, $whole.PixelFormat)
        $whole.Dispose()
        $file = Join-Path $out "$appearance.png"
        $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        Write-Output $file
    } finally {
        Stop-Process -Id $p.Id -ErrorAction SilentlyContinue
    }
}
Remove-Item Env:ZCEL_APPEARANCE
