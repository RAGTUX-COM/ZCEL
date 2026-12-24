# Has Excel for Windows make direction.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out): three sheets with
# the direction Excel was told to give each (Worksheet.DisplayRightToLeft,
# which is the sheet's own and changes no setting of Excel's).
#   Ltr     from left to right, as a new sheet here is
#   Rtl     from right to left
#   Frozen  from right to left, with row 1 and column A frozen
# Each has text in A1 and numbers beside it. direction.txt beside it (in
# $Report, if given) lists what Excel says of each sheet.
#
# The file is saved without personal information and then scrubbed
# (scrub.py) of the name Excel stamps; check it before committing.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Report = ''
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$file = "$Out\direction.xlsx"
$lines = New-Object System.Collections.Generic.List[string]
$x = Start-OwnExcel -Seconds 300
Write-Host "excel pid $OwnExcelPid"
try {
    $x.Visible = $true
    $name = $x.UserName
    $b = $x.Workbooks.Add()
    while ($b.Worksheets.Count -lt 3) { [void] $b.Worksheets.Add() }
    $names = 'Ltr', 'Rtl', 'Frozen'
    for ($i = 0; $i -lt 3; $i++) {
        $s = $b.Worksheets.Item($i + 1)
        $s.Name = $names[$i]
        $s.Range('A1').Value2 = 'first'
        $s.Range('B1').Value2 = 2
        $s.Range('C1').Value2 = 3
    }
    $w = $x.ActiveWindow
    $b.Worksheets('Rtl').DisplayRightToLeft = $true
    $s = $b.Worksheets('Frozen'); $s.Activate()
    $s.DisplayRightToLeft = $true
    $w.SplitRow = 1; $w.SplitColumn = 1; $w.FreezePanes = $true
    foreach ($n in $names) {
        $s = $b.Worksheets($n)
        $lines.Add("$n`trightToLeft $($s.DisplayRightToLeft)")
    }
    $b.Worksheets('Ltr').Activate()
    $b.RemovePersonalInformation = $true
    $b.SaveAs($file, 51)
    $b.Close($false)
} finally {
    Stop-OwnExcel $x
}
python "$PSScriptRoot\scrub.py" --name $name $file | Out-Null
if ($Report) { $lines | Set-Content "$Report\direction.txt" } else { $lines }
