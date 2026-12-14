# What Excel's AutoSum writes: for each case of autosum-cases.txt, the
# cells are entered on an empty sheet, the selection is made and the
# ribbon's command is run through CommandBars.ExecuteMso. Excel either
# writes formulas at once (a selection of several cells) or starts
# editing the active cell with a formula proposed; the second is read
# from the cell editor through UI Automation (its text and the part of it
# selected) and cancelled with an Escape posted to Excel's own editor
# window, since COM is refused while a cell is edited.
#
#     pwsh tools/oracle/windows/autosum.ps1
#
# writes crates/zcel_core/tests/oracle/autosum.txt, one line per case:
#   name | cells | selection | command => edit TEXT | SELECTED
#   name | cells | selection | command => wrote A4==SUM(A1:A3) ... | sel A1:A4
# which crates/zcel_core/tests/autosum_oracle.rs compares with zcel. It
# needs a desktop Excel, which it shows (the editor has no automation
# tree while Excel is hidden), and it closes only the Excel it started.
param(
    [string] $Cases = "$PSScriptRoot\autosum-cases.txt",
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\autosum.txt",
    # Where the run says which case it is at.
    [string] $Log = "$env:TEMP\zcel-autosum-oracle.log",
    # Run only the cases whose name is like this, adding them to the file.
    [string] $Only = ''
)
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace AutoSumOracle -Name User32 -MemberDefinition '
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string cls, string t);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);'
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[AutoSumOracle.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$x.DisplayAlerts = $false
Set-Content $Log "Excel pid $ExcelPid"

function Stop-Excel {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) }; $x.Quit() } catch {}
    Start-Sleep -Milliseconds 800
    $p = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($p -and $p.ProcessName -eq 'EXCEL') { Stop-Process -Id $ExcelPid -Force }
}

# The text of the cell being edited and the part of it selected.
function Read-Editor($root) {
    $cond = New-Object Windows.Automation.PropertyCondition(
        [Windows.Automation.AutomationElement]::AutomationIdProperty, 'CellEdit')
    $e = $root.FindFirst('Descendants', $cond)
    if (-not $e) { return $null }
    $tp = $e.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern)
    $sel = ''
    foreach ($r in $tp.GetSelection()) { $sel = $r.GetText(-1) }
    return ($tp.DocumentRange.GetText(-1).TrimEnd("`r", "`n")) + ' | ' + $sel
}

function Send-Escape($hwnd) {
    $desk = [AutoSumOracle.User32]::FindWindowEx($hwnd, [IntPtr]::Zero, 'XLDESK', $null)
    $edit = [AutoSumOracle.User32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL6', $null)
    [AutoSumOracle.User32]::PostMessage($edit, 0x100, [IntPtr]0x1B, [IntPtr]0x00010001) | Out-Null
    [AutoSumOracle.User32]::PostMessage($edit, 0x101, [IntPtr]0x1B, [IntPtr]0xC0010001) | Out-Null
}

function Editing { try { $null = $x.ActiveCell.Address(); return $false } catch { return $true } }

# Excel is stopped if a case takes longer than this many seconds (a
# question it asks, which no one answers), and the case is named.
$watch = Start-Job -ArgumentList $ExcelPid, $Log {
    param($ExcelPid, $Log)
    while ($true) {
        Start-Sleep -Seconds 5
        $age = ((Get-Date) - (Get-Item $Log).LastWriteTime).TotalSeconds
        if ($age -gt 40) {
            $p = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
            if ($p -and $p.ProcessName -eq 'EXCEL') { Stop-Process -Id $ExcelPid -Force }
            return
        }
    }
}

try {
    $x.Visible = $true
    $hwnd = [IntPtr]$x.Hwnd
    $root = [Windows.Automation.AutomationElement]::FromHandle($hwnd)
    $wb = $x.Workbooks.Add()
    if (-not $Only) {
        [IO.File]::WriteAllLines($Out, @("# Written by tools/oracle/windows/autosum.ps1 from Excel $($x.Version) build $($x.Build)."))
    }
    foreach ($case in Get-Content -Encoding utf8 $Cases) {
        if (-not $case -or $case.StartsWith('#')) { continue }
        $name, $cells, $selection, $command = $case.Split('|') | ForEach-Object { $_.Trim() }
        if ($Only -and $name -notlike $Only) { continue }
        Add-Content $Log "case $name"
        $s = $wb.Sheets.Add()
        $given = @{}
        foreach ($cell in $cells.Split(' ', [StringSplitOptions]::RemoveEmptyEntries)) {
            if ($cell.StartsWith('table:')) {
                $s.ListObjects.Add(1, $s.Range($cell.Substring(6)), [Type]::Missing, 1) | Out-Null
            } elseif ($cell.StartsWith('filter:')) {
                $null, $from, $to, $field, $criteria = $cell.Split(':')
                $s.Range("${from}:$to").AutoFilter([int]$field, $criteria) | Out-Null
            } elseif ($cell.StartsWith('hide:')) {
                $s.Rows([int]$cell.Substring(5)).Hidden = $true
            } else {
                $at, $input = $cell.Split('=', 2)
                $s.Range($at).Formula = $input
                $given[$at] = $true
            }
        }
        $s.Range($selection).Select() | Out-Null
        $x.CommandBars.ExecuteMso($command)
        Start-Sleep -Milliseconds 250
        if (Editing) {
            $read = Read-Editor $root
            Send-Escape $hwnd
            for ($i = 0; $i -lt 20 -and (Editing); $i++) { Start-Sleep -Milliseconds 100 }
            if (Editing) { throw "still editing after $name" }
            $result = "edit $read"
        } else {
            # The sheet's top left corner, which holds every case.
            $wrote = @()
            $formulas = $s.Range('A1:H12').Formula
            for ($r = 1; $r -le 12; $r++) {
                for ($c = 1; $c -le 8; $c++) {
                    $f = [string]$formulas[$r, $c]
                    $a = $s.Cells($r, $c).Address($false, $false)
                    if ($f.StartsWith('=') -and -not $given.ContainsKey($a)) { $wrote += "$a=$f" }
                }
            }
            $result = "wrote $($wrote -join ' ') | sel $($x.Selection.Address($false, $false))"
        }
        Add-Content -Encoding utf8 $Out "$name | $cells | $selection | $command => $result"
        $s.Visible = 0
    }
    "wrote $Out"
} finally { Stop-Excel; Remove-Job $watch -Force }
