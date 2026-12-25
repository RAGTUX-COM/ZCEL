# Has Excel for Windows make dialogs.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out), each sheet set
# through Excel's automation as one of the dialogs zcel 0.3 added would:
#   Fill*, Font*, Icon*, NoIcon  filtered by colour or icon. Every sheet
#           holds 10..80 in A2:A9 under "N": A2, A3 and A6 filled yellow,
#           A4 red, A5 in a red font and A6 in a blue one; a conditional
#           format fills cells over 65 green (A8, A9) and writes 60 (A7)
#           in red; 3 Arrows icons on A2:A7, none on A8:A9
#   Custom* filtered by a Custom AutoFilter of two conditions
#   Sizes   rows and columns sized by RowHeight and ColumnWidth (2 and C
#           hidden by a size of 0, row 4 at 30 points and 5 at 20.25,
#           column B 12.3 characters typed and D 20)
#   Ranges  Allow Edit Ranges: Range1 (B2:C4) under "secret", Open
#           (E1:E4 and G5) under none
# Scrub it with scrub.py before committing. A desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 3600
try {
    $wb = $x.Workbooks.Add()
    $names = 'FillYellow', 'FillGreenCF', 'NoFill', 'FontRed', 'FontAuto', 'IconUp', 'IconDown',
        'NoIcon', 'CustomOr', 'CustomBegins', 'CustomNotContain', 'CustomAndBetween', 'Sizes', 'Ranges'
    while ($wb.Sheets.Count -lt $names.Count) {
        $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) | Out-Null
    }
    for ($i = 0; $i -lt $names.Count; $i++) { $wb.Sheets($i + 1).Name = $names[$i] }

    function Fill-Data($ws) {
        $ws.Range('A1').Value2 = 'N'
        $ws.Range('B1').Value2 = 'Name'
        $words = 'apple', 'apricot', 'banana', 'cherry', 'grape', 'pear', 'plum', 'peach'
        for ($r = 2; $r -le 9; $r++) {
            $ws.Cells.Item($r, 1).Value2 = [double](($r - 1) * 10)
            $ws.Cells.Item($r, 2).Value2 = $words[$r - 2]
        }
        $ws.Range('A2:A3').Interior.Color = 0x00FFFF
        $ws.Range('A6').Interior.Color = 0x00FFFF
        $ws.Range('A4').Interior.Color = 0x0000FF
        $ws.Range('A5').Font.Color = 0x0000FF
        $ws.Range('A6').Font.Color = 0xFF0000
        $green = $ws.Range('A2:A9').FormatConditions.Add(1, 5, '=65')
        $green.Interior.Color = 0x00FF00
        $red = $ws.Range('A2:A9').FormatConditions.Add(1, 3, '=60')
        $red.Font.Color = 0x0000FF
        $icons = $ws.Range('A2:A7').FormatConditions.AddIconSetCondition()
        $icons.IconSet = $wb.IconSets.Item(1)   # 3 Arrows
    }
    $arrows = $wb.IconSets.Item(1)
    # Operators: 8 cell colour, 9 font colour, 10 icon, 12 no fill,
    # 13 automatic font colour, 14 no icon; 1 and, 2 or.
    $filters = @{
        'FillYellow'       = @(0x00FFFF, 8)
        'FillGreenCF'      = @(0x00FF00, 8)
        'NoFill'           = @($null, 12)
        'FontRed'          = @(0x0000FF, 9)
        'FontAuto'         = @($null, 13)
        'IconUp'           = @($arrows.Item(3), 10)
        'IconDown'         = @($arrows.Item(1), 10)
        'NoIcon'           = @($null, 14)
    }
    foreach ($n in $filters.Keys) {
        $ws = $wb.Sheets($n)
        Fill-Data $ws
        $f = $filters[$n]
        # No icon takes no criterion at all, not an empty one.
        $c = if ($null -eq $f[0]) { [Type]::Missing } else { $f[0] }
        $ws.Range('A1:B9').AutoFilter(1, $c, $f[1]) | Out-Null
    }
    foreach ($n in 'CustomOr', 'CustomBegins', 'CustomNotContain', 'CustomAndBetween') { Fill-Data $wb.Sheets($n) }
    $wb.Sheets('CustomOr').Range('A1:B9').AutoFilter(1, '<20', 2, '>=70') | Out-Null
    $wb.Sheets('CustomBegins').Range('A1:B9').AutoFilter(2, 'ap*', 2, '=*ch') | Out-Null
    $wb.Sheets('CustomNotContain').Range('A1:B9').AutoFilter(2, '<>*an*', 1, '<>p?ar') | Out-Null
    $wb.Sheets('CustomAndBetween').Range('A1:B9').AutoFilter(1, '>=30', 1, '<=50') | Out-Null

    $s = $wb.Sheets('Sizes')
    $s.Range('A1').Value2 = 'sized'
    $s.Rows.Item(2).RowHeight = [double]0
    $s.Rows.Item(4).RowHeight = [double]30
    $s.Rows.Item(5).RowHeight = [double]20.25
    $s.Columns.Item(2).ColumnWidth = [double]12.3
    $s.Columns.Item(3).ColumnWidth = [double]0
    $s.Columns.Item(4).ColumnWidth = [double]20

    $r = $wb.Sheets('Ranges')
    $r.Protection.AllowEditRanges.Add('Range1', $r.Range('B2:C4'), 'secret') | Out-Null
    $r.Protection.AllowEditRanges.Add('Open', $r.Range('E1:E4,G5')) | Out-Null

    foreach ($n in $names) {
        $ws = $wb.Sheets($n)
        $hidden = @(1..12 | Where-Object { $ws.Rows.Item($_).Hidden })
        "{0}: rows hidden {1}" -f $n, ($hidden -join ',')
    }
    $wb.Sheets(1).Activate()
    $wb.SaveAs("$Out\dialogs.xlsx", 51)
    $wb.Close($false)
    "wrote $Out\dialogs.xlsx"
} finally {
    Stop-OwnExcel $x
}
