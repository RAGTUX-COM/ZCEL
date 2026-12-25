# Watches one Excel, which own-excel.ps1 started and names here by its
# process id and start time, and ends it when it shows a window, when its
# time is up, or when the script that started it has gone and left it. What
# it saw goes into the ledger. Start-OwnExcel runs one of these beside every
# Excel; nobody else need.
#
# Two windows are no reason, as they ask nothing: they are hidden within a
# tenth of a second. While Windows connects to the printer Excel may show
# "Please wait for printer connection or cancel connection.", whatever the
# script does; and when a chart is activated a hidden Excel puts the chart's
# little buttons, 28 pixels wide, in the corner of the screen.
#
# A script that has said it takes the screen sets the event `on-screen`:
# from then on windows are let be, and the rest still holds.
#
# Every desktop of the session is watched, not only the one on the screen.
# One allowance is made: an Excel started with -PrivateDesktop may show its
# windows on the desktop rundesk.ps1 made for it, named here, as nobody
# sees those. It holds for that desktop alone, only while that desktop is
# not the one on the screen, and never for another's name. A window of
# that Excel anywhere else ends it like any other.
#
# Dot-sourced without an Excel it only defines Get-ShownWindow.
param(
    [int] $ExcelPid, [long] $Started, [int] $Seconds = 900, [string] $Script, [string] $Ledger,
    [int] $Owner, [long] $OwnerStarted, [string] $PrivateDesktop
)
if (-not ('ZcelOracle.Shown' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
namespace ZcelOracle {
    public static class Shown {
        delegate bool Each(IntPtr window, IntPtr with);
        delegate bool EachName([MarshalAs(UnmanagedType.LPWStr)] string name, IntPtr with);
        [DllImport("user32.dll")] static extern IntPtr GetProcessWindowStation();
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDesktops(IntPtr station, EachName each, IntPtr with);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr OpenDesktop(string name, uint flags, bool inherit, uint access);
        [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
        [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop, Each each, IntPtr with);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetUserObjectInformation(IntPtr of, int which, out int value, int size, out int needed);
        [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr window, Each each, IntPtr with);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int size);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
        [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, int which, out int value, int size);
        struct Rect { public int Left, Top, Right, Bottom; }
        [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr window, int how);
        static string Say(IntPtr window) {
            var name = new StringBuilder(256); GetClassName(window, name, 256);
            var text = new StringBuilder(1024); GetWindowText(window, text, 1024);
            return name + " [" + text + "]";
        }
        // Whether windows on this desktop are nobody's to see: it is the
        // one allowed, by a name only rundesk.ps1 gives, and gets no input.
        static bool Unseen(IntPtr desktop, string name, string allowed) {
            int input, needed;
            return name == allowed && Regex.IsMatch(name, "^zcelgal[0-9]+$")
                && GetUserObjectInformation(desktop, 6, out input, 4, out needed) && input == 0;
        }
        public static List<string> Of(uint process, string hide, string allowed) {
            var shown = new List<string>();
            var names = new List<string>();
            EnumDesktops(GetProcessWindowStation(), (name, _) => { names.Add(name); return true; }, IntPtr.Zero);
            if (!names.Contains("Default")) names.Add("Default");
            foreach (var name in names) {
                // DESKTOP_READOBJECTS and DESKTOP_ENUMERATE. Those of
                // Windows' own, as the one that asks to sign in, are closed
                // to everybody.
                var desktop = OpenDesktop(name, 0, false, 0x41);
                if (desktop == IntPtr.Zero) {
                    if (name == "Default") shown.Add("the desktop could not be watched");
                    continue;
                }
                try { if (!Unseen(desktop, name, allowed)) On(desktop, name, process, hide, shown); }
                finally { CloseDesktop(desktop); }
            }
            return shown;
        }
        static void On(IntPtr desktop, string on, uint process, string hide, List<string> shown) {
            EnumDesktopWindows(desktop, (window, _) => {
                uint owner;
                GetWindowThreadProcessId(window, out owner);
                if (owner != process || !IsWindowVisible(window)) return true;
                Rect at;
                int cloaked;
                GetWindowRect(window, out at);
                DwmGetWindowAttribute(window, 14, out cloaked, 4);
                var line = Say(window) + " " + (at.Right - at.Left) + "x" + (at.Bottom - at.Top) + " at " + at.Left + "," + at.Top + (cloaked != 0 ? " cloaked" : "") + (on != "Default" ? " on desktop " + on : "");
                EnumChildWindows(window, (child, __) => { line += " {" + Say(child) + "}"; return true; }, IntPtr.Zero);
                if (hide != null && Regex.IsMatch(line, hide, RegexOptions.IgnoreCase)) ShowWindowAsync(window, 0);
                else shown.Add(line);
                return true;
            }, IntPtr.Zero);
        }
    }
}
'@
}

# The windows of a process that show, wherever they stand: the class and
# title of each, its size and place, and the class and title of what is in
# it. Those the pattern $Hide fits are hidden and not among them, and those
# on the private desktop $Allowed are not looked at.
function Get-ShownWindow([int] $Of, [string] $Hide, [string] $Allowed) {
    [ZcelOracle.Shown]::Of($Of, $(if ($Hide) { $Hide } else { [NullString]::Value }), $Allowed)
}

$AsksNothing = 'wait for printer connection|^NUIDialog \[\] \d\dx\d\d at '

if (-not $ExcelPid) { return }
. "$PSScriptRoot\own-excel.ps1"
$excel = Get-ExcelProcess $ExcelPid $Started
$onScreen = New-OracleEvent $ExcelPid $Started 'on-screen'
$until = [Diagnostics.Stopwatch]::StartNew()
$owning = $null
try {
    $owning = [Diagnostics.Process]::GetProcessById($Owner)
    [void] $owning.Handle
    if ($owning.StartTime.ToUniversalTime().Ticks -ne $OwnerStarted) { $owning = $null }
} catch {}
[void] (New-OracleEvent $ExcelPid $Started 'ready').Set()
while ($excel -and -not $excel.HasExited) {
    $why = $null
    $shown = if ($onScreen.WaitOne(0)) { @() } else { @(Get-ShownWindow $ExcelPid $AsksNothing $PrivateDesktop) }
    # Asked again: the script may have been let to show it just now.
    if ($shown.Count -and -not $onScreen.WaitOne(0)) { $why = 'it showed a window: ' + ($shown -join ' ; ') }
    elseif ($until.Elapsed.TotalSeconds -ge $Seconds) { $why = "its $Seconds seconds were up" }
    elseif (-not $owning -or $owning.HasExited) {
        # Excel may be on its way out by itself.
        if (-not $excel.WaitForExit(3000)) { $why = 'its script had gone' }
    }
    if ($why) {
        try { $excel.Kill(); [void] $excel.WaitForExit(5000) } catch {}
        if ($excel.HasExited) { Write-Ledger 'stopped' $ExcelPid $Started $Script $why $Ledger }
        else { Start-Sleep 1; continue }
        break
    }
    Start-Sleep -Milliseconds 100
}
