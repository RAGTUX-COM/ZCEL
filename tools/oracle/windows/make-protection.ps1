# Has Excel for Windows make protection.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out):
#   Ranges  a protected sheet with editable ranges: One (A1:A3) and Same
#           (C1:C3) under the password "one", Two (E1:E3) under "two",
#           Open (G1:G3) under none; B2 unlocked
#   Select  a protected sheet on which only unlocked cells may be selected
#           (B2, D2, E3, B4, C5 and B8), with 1s in B2:B6
# Scrub it with scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
trap {
    "FAILED: " + $_.Exception.Message
    $_.InvocationInfo.PositionMessage
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    break
}

$wb = $x.Workbooks.Add()
while ($wb.Sheets.Count -lt 2) { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) | Out-Null }
$r = $wb.Sheets(1); $r.Name = 'Ranges'
$r.Range('B2').Locked = $false
$r.Protection.AllowEditRanges.Add('One', $r.Range('A1:A3'), 'one') | Out-Null
$r.Protection.AllowEditRanges.Add('Same', $r.Range('C1:C3'), 'one') | Out-Null
$r.Protection.AllowEditRanges.Add('Two', $r.Range('E1:E3'), 'two') | Out-Null
$r.Protection.AllowEditRanges.Add('Open', $r.Range('G1:G3')) | Out-Null
$r.Protect('', $true, $true)

$s = $wb.Sheets(2); $s.Name = 'Select'
foreach ($a in 'B2', 'D2', 'E3', 'B4', 'C5', 'B8') { $s.Range($a).Locked = $false }
foreach ($a in 'B2', 'B3', 'B4', 'B5', 'B6') { $s.Range($a).Formula = '1' }
$s.Protect('', $true, $true)
$s.EnableSelection = 1   # xlUnlockedCells

$wb.SaveAs("$Out\protection.xlsx", 51)
$wb.Close($false)
"protection.xlsx"
$x.Quit()
