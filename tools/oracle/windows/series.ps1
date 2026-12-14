# What Excel's Fill > Series writes: for each case of series-cases.txt
# the cells are entered on an empty sheet and Range.DataSeries is called
# on the selection with the dialog's choices.
#
#     pwsh tools/oracle/windows/series.ps1
#
# writes crates/zcel_core/tests/oracle/series.txt, one line per case:
#   name | cells | selection | choices => A1=1 A2=2 ... | format A2 General
# (the values of A1:H12 afterwards, and the number format of the second
# cell of the selection, or of the cell after a single one), or
# `=> error` where Excel refuses. crates/zcel_core/tests/series_oracle.rs
# compares zcel with it. It needs a desktop Excel, which stays hidden,
# and it closes only the Excel it started.
param(
    [string] $Cases = "$PSScriptRoot\series-cases.txt",
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\series.txt"
)
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null
Add-Type -Namespace SeriesOracle -Name User32 -MemberDefinition '
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);'
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[SeriesOracle.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$x.DisplayAlerts = $false

function Stop-Excel {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) }; $x.Quit() } catch {}
    Start-Sleep -Milliseconds 800
    $p = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($p -and $p.ProcessName -eq 'EXCEL') { Stop-Process -Id $ExcelPid -Force }
}

# Should Excel stop answering, the run ends and takes its Excel with it.
$watch = Start-Job -ArgumentList $ExcelPid {
    param($p)
    Start-Sleep 300
    $q = Get-Process -Id $p -ErrorAction SilentlyContinue
    if ($q -and $q.ProcessName -eq 'EXCEL') { Stop-Process -Id $p -Force }
}
$types = @{ linear = -4132; growth = 2; date = 3; autofill = 4 }
$units = @{ day = 1; weekday = 2; month = 3; year = 4 }
$inv = [Globalization.CultureInfo]::InvariantCulture
$missing = [Type]::Missing
try {
    $book = $x.Workbooks.Add()
    $lines = @('# Written by tools/oracle/windows/series.ps1 from Excel; do not edit.')
    foreach ($line in Get-Content $Cases) {
        if ($line -match '^\s*(#|$)') { continue }
        $name, $cells, $selection, $choices = $line.Split('|').ForEach({ $_.Trim() })
        $s = $book.Worksheets.Add()
        foreach ($cell in ($cells -split ' (?=[A-H]\d+=)')) {
            $at, $value = $cell.Split('=', 2)
            $format = $null
            if ($value -match '^(-?[\d.]+)@(.+)$') { $value = $Matches[1]; $format = $Matches[2] }
            if ($format) {
                $s.Range($at).Value2 = [double]::Parse($value, $inv)
                $s.Range($at).NumberFormat = $format
            } else {
                $s.Range($at).Formula = $value
            }
        }
        $in, $type, $unit, $step, $stop, $trend = $choices.Split(' ')
        $range = $s.Range($selection)
        $stepArg = if ($step -eq '-') { $missing } else { [double]::Parse($step, $inv) }
        $stopArg = if ($stop -eq '-') { $missing } else { [double]::Parse($stop, $inv) }
        $rowcol = if ($in -eq 'rows') { 1 } else { 2 }
        try {
            $range.DataSeries($rowcol, $types[$type], $units[$unit], $stepArg, $stopArg, ($trend -eq 'yes')) | Out-Null
            $values = $s.Range('A1:H12').Value2
            $got = @()
            for ($r = 1; $r -le 12; $r++) {
                for ($c = 1; $c -le 8; $c++) {
                    $v = $values[$r, $c]
                    if ($null -eq $v) { continue }
                    $a = $s.Cells($r, $c).Address($false, $false)
                    $text = if ($v -is [double]) { $v.ToString('R', $inv) } else { [string]$v }
                    $got += "$a=$text"
                }
            }
            $second = if ($range.Cells.Count -gt 1) { $range.Cells.Item(2) }
                      elseif ($rowcol -eq 1) { $range.Offset(0, 1) } else { $range.Offset(1, 0) }
            $result = "$($got -join ' ') | format $($second.Address($false, $false)) $($second.NumberFormat)"
        } catch {
            $result = 'error'
        }
        $lines += "$name | $cells | $selection | $choices => $result"
        $s.Visible = 0
    }
    [IO.File]::WriteAllLines($Out, $lines)
    "wrote $Out ($($lines.Count - 1) cases)"
} finally { Stop-Excel; Remove-Job $watch -Force }
