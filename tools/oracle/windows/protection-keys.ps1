# Drives a visible Excel by keyboard over a workbook laid out as
# protection.xlsx (make-protection.ps1) and reports what Excel did:
#   Select  where each key moves the active cell when only unlocked cells
#           may be selected
#   Ranges  for each cell typed into, whether Excel asked for a range's
#           password, and what the cell holds after a wrong password, the
#           right one, or none asked for
# zcel's tests encode the answers (state/protection.rs and
# book/protection.rs). Excel takes the keyboard and focus while this runs;
# leave the machine alone until it ends. Only the Excel it starts is
# stopped. Usage: protection-keys.ps1 [-File protection.xlsx] [-Shift 0]
# where -Shift is how many rows the Ranges sheet's ranges were moved down
# (2 for zcel's protection-moved.xlsx).
param(
    [string] $File = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle\protection.xlsx",
    [int] $Shift = 0
)
$File = [IO.Path]::GetFullPath($File)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms
$A = [System.Windows.Automation.AutomationElement]
$TS = [System.Windows.Automation.TreeScope]
Add-Type -Namespace ProtectionKeys -Name U -MemberDefinition '
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, IntPtr extra);
'
$U = [ProtectionKeys.U]
$x = New-Object -ComObject Excel.Application
# The window and pid come first: while Excel shows a dialog it refuses
# calls through COM.
$H = [IntPtr]$x.Hwnd
$p = [uint32]0
$U::GetWindowThreadProcessId($H, [ref]$p) | Out-Null

function Key([byte] $vk, [byte] $mod = 0) {
    if ($mod) { $U::keybd_event($mod, 0, 0, [IntPtr]::Zero) }
    $U::keybd_event($vk, 0, 0, [IntPtr]::Zero)
    $U::keybd_event($vk, 0, 2, [IntPtr]::Zero)
    if ($mod) { $U::keybd_event($mod, 0, 2, [IntPtr]::Zero) }
    Start-Sleep -Milliseconds 300
}
function Front { $null = $U::SetForegroundWindow($H); Start-Sleep -Milliseconds 400 }
# A dialog of this Excel's: the range password prompt is a bosa_sdm_XL9
# window, Excel's messages NUIDialog ones.
function Dialog {
    $cond = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, [int]$p)
    $tops = @($A::RootElement.FindAll($TS::Children, $cond))
    $all = $tops + @($tops | ForEach-Object { $_.FindAll($TS::Children, [System.Windows.Automation.Condition]::TrueCondition) })
    $all | Where-Object { $_.Current.ClassName -in '#32770', 'NUIDialog', 'bosa_sdm_XL9' } | Select-Object -First 1
}

$V = @{ Right = 0x27; Left = 0x25; Up = 0x26; Down = 0x28; Tab = 0x09; Enter = 0x0D; Home = 0x24 }
$M = @{ Shift = 0x10; Ctrl = 0x11 }
function Walk($ws, $start, $keys) {
    $null = $ws.Range($start).Select()
    Front
    $line = "from ${start}:"
    foreach ($k in $keys) {
        $parts = $k -split '\+'
        Key $V[$parts[-1]] $(if ($parts.Count -gt 1) { $M[$parts[0]] } else { 0 })
        $line += " $k>" + $x.ActiveCell.Address($false, $false)
    }
    $line
}

# Types digit `$digit` into `$cell`; answers a password prompt with `$pw`
# ('wrong' is expected to be refused, and Excel's message is dismissed).
function Attempt($ws, $cell, [string] $digit, $pw) {
    $null = $ws.Range($cell).Select()
    Front
    $vk = [byte][char]$digit
    Key $vk
    Start-Sleep -Milliseconds 800
    $line = "${cell}:"
    $d = Dialog
    if ($d -and $d.Current.ClassName -eq 'bosa_sdm_XL9') {
        $line += ' asked;'
        [System.Windows.Forms.SendKeys]::SendWait($pw + '{ENTER}')
        Start-Sleep -Milliseconds 900
        if ($pw -eq 'wrong') {
            $line += ' wrong password refused;'
            [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
            Start-Sleep -Milliseconds 700
        } else {
            Front
            Key $vk
        }
    } elseif ($d) {
        $line += ' refused (' + $d.Current.Name + ');'
        [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
        Start-Sleep -Milliseconds 700
    } else {
        $line += ' not asked;'
    }
    Key 0x0D
    $line + ' holds "' + $ws.Range($cell).Formula + '"'
}
function At($col, [int] $row) { "$col$($row + $Shift)" }

try {
    $x.Visible = $true
    $wb = $x.Workbooks.Open($File)
    $s = $wb.Sheets('Select'); $s.Activate()
    "-- Select: only unlocked cells may be selected"
    Walk $s 'B2' @('Right', 'Right', 'Right', 'Right', 'Down', 'Down', 'Left', 'Up')
    Walk $s 'C5' @('Tab', 'Tab', 'Enter', 'Enter', 'Shift+Tab')
    Walk $s 'D2' @('Shift+Enter', 'Shift+Tab', 'Left', 'Left')
    Walk $s 'B2' @('Ctrl+Down', 'Ctrl+Right', 'Shift+Right', 'Shift+Down')
    Walk $s 'C5' @('Home')
    $r = $wb.Sheets('Ranges'); $r.Activate()
    "-- Ranges: One and Same under 'one', Two under 'two', Open under none"
    Attempt $r (At 'A' 1) '1' 'wrong'
    Attempt $r (At 'A' 1) '2' 'one'
    Attempt $r (At 'A' 2) '3' 'one'
    Attempt $r (At 'C' 1) '4' 'one'
    Attempt $r (At 'E' 1) '5' 'two'
    Attempt $r (At 'G' 1) '6' ''
    Attempt $r (At 'F' 1) '7' ''
    $r.Unprotect(''); $r.Protect('', $true, $true)
    "-- protected again"
    Attempt $r (At 'A' 3) '8' 'one'
} catch { 'FAILED: ' + $_.Exception.Message; $_.InvocationInfo.PositionMessage } finally {
    Start-Sleep 1
    try { $wb.Close($false) } catch {}
    try { $x.Quit() } catch {}
    [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($x)
    $proc = Get-Process -Id $p -ErrorAction SilentlyContinue
    if ($proc -and -not $proc.WaitForExit(10000)) { $proc.Kill() }
}
