# Has Excel for Windows make page-views.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out): four sheets in the
# views Excel has, each view with the zoom Excel was told to give it.
#   Preview  120 rows by 20 columns, a page break above row 30, in Page
#            Break Preview at 85% (the normal view left at 100%)
#   Area     40 rows by 12 columns, the print areas C3:H20 and J5:K12, in
#            Page Break Preview at the 60% Excel first shows it at
#   Zooms    in the normal view at 120%, after Page Break Preview at 75%
#            and Page Layout view at 90%
#   Layout   in Page Layout view at 100%
# page-views.txt beside it (in $Report, if given) lists what Excel says of
# each: its view, the zoom there, and the rows and columns its page breaks
# lie above and left of, with whether someone put each in. Excel lays the
# pages out for the printer of the machine, so the automatic breaks are
# that machine's.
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
$file = "$Out\page-views.xlsx"
$lines = New-Object System.Collections.Generic.List[string]
$x = Start-OwnExcel -Seconds 300
try {
    $x.Visible = $true
    $name = $x.UserName
    $b = $x.Workbooks.Add()
    while ($b.Worksheets.Count -lt 4) { [void] $b.Worksheets.Add() }
    $names = 'Preview', 'Area', 'Zooms', 'Layout'
    for ($i = 0; $i -lt 4; $i++) { $b.Worksheets.Item($i + 1).Name = $names[$i] }
    $w = $x.ActiveWindow
    $numbers = { param($s, $rows, $cols)
        $v = New-Object 'object[,]' $rows, $cols
        for ($r = 0; $r -lt $rows; $r++) { for ($c = 0; $c -lt $cols; $c++) { $v[$r, $c] = ($r + 1) * 100 + $c + 1 } }
        $s.Range($s.Cells(1, 1), $s.Cells($rows, $cols)).Value2 = $v
    }

    $s = $b.Worksheets('Preview'); $s.Activate()
    & $numbers $s 120 20
    [void] $s.HPageBreaks.Add($s.Range('A30'))
    $w.View = 2; $w.Zoom = 85

    $s = $b.Worksheets('Area'); $s.Activate()
    & $numbers $s 40 12
    $s.PageSetup.PrintArea = '$C$3:$H$20,$J$5:$K$12'
    $w.View = 2

    $s = $b.Worksheets('Zooms'); $s.Activate()
    $s.Range('A1').Value2 = 1
    $w.Zoom = 120; $w.View = 2; $w.Zoom = 75; $w.View = 3; $w.Zoom = 90; $w.View = 1

    $s = $b.Worksheets('Layout'); $s.Activate()
    $s.Range('A1').Value2 = 1
    $w.View = 3

    foreach ($n in $names) {
        $s = $b.Worksheets($n); $s.Activate()
        $rows = @($s.HPageBreaks | ForEach-Object { "$($_.Location.Row)$(if ($_.Type -eq -4135) { 'm' } else { 'a' })" }) -join ','
        $cols = @($s.VPageBreaks | ForEach-Object { "$($_.Location.Column)$(if ($_.Type -eq -4135) { 'm' } else { 'a' })" }) -join ','
        $lines.Add("$n`tview $($w.View)`tzoom $($w.Zoom)`trows $rows`tcolumns $cols")
    }
    $b.Worksheets('Preview').Activate()
    $b.RemovePersonalInformation = $true
    $b.SaveAs($file, 51)
    $b.Close($false)
} finally {
    Stop-OwnExcel $x
}
python "$PSScriptRoot\scrub.py" --name $name $file | Out-Null
if ($Report) { $lines | Set-Content "$Report\page-views.txt" } else { $lines }
