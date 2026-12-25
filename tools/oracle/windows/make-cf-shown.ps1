# Has Excel for Windows make cf-shown.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out): conditional formats
# whose formats and answers are easy to get wrong, and on the sheet "Shown"
# what Excel shows for each cell of the others:
#
#   pwsh tools/oracle/windows/make-cf-shown.ps1 [-Out dir]
#
#   Formats   number formats, a pattern and a gradient fill, no fill, bold
#             and lines through turned off
#   Values    duplicates among numbers, text that reads as one, wildcards,
#             errors and empty text; standard deviations met exactly;
#             scales out of order and all alike; blanks and spaces
#   Formulas  ROW(), COLUMN(), references round the sheet's edge, text
#             results
#
# Each row of "Shown" is a cell: its sheet, its address, its fill (RRGGBB or
# "-"), whether it is bold, italic and struck through, and its text. Excel
# stamps the account's name in the file: scrub it with scrub.py before
# committing. PowerShell 7 and Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$none = [Type]::Missing
$x = Start-OwnExcel -Seconds 900
try {
    $wb = $x.Workbooks.Add()
    $wb.RemovePersonalInformation = $true
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() | Out-Null }
    function Set-Column($sheet, $column, $values) {
        $row = 0
        foreach ($value in $values) {
            $row++
            if ($null -eq $value) { continue }
            $cell = $sheet.Range("$column$row")
            # Text after an apostrophe goes in as text.
            if ("$value".StartsWith("'")) { $cell.NumberFormat = '@'; $value = "$value".Substring(1) }
            $cell.Formula = "$value"
        }
    }
    function Add-Rule($sheet, $range, $formula) {
        $sheet.Activate()
        $sheet.Range($range).Select() | Out-Null
        $rule = $sheet.Range($range).FormatConditions.Add(2, $none, $formula)
        $rule.StopIfTrue = $false
        $rule
    }

    $s = $wb.Sheets(1); $s.Name = 'Formats'
    foreach ($c in 'A', 'B', 'C', 'D', 'E', 'F') { Set-Column $s $c @(1, 2, 3, 4) }
    Set-Column $s 'B' @(1, -2, "'abc", 0)
    (Add-Rule $s 'A1:A4' '=A1>1').NumberFormat = '0.00"x"'
    $r = Add-Rule $s 'A1:A4' '=A1>3'; $r.NumberFormat = '"big" 0'; $r.Font.Bold = $true
    (Add-Rule $s 'B1:B4' '=TRUE').NumberFormat = '0.0;-0.0;"zero";"t:"@'
    $r = Add-Rule $s 'C1:C4' '=C1>1'
    $r.Interior.Pattern = -4121; $r.Interior.PatternColor = 255; $r.Interior.Color = 65535
    $s.Range('D1:D4').Interior.Color = 65535
    (Add-Rule $s 'D1:D4' '=D1>1').Interior.Pattern = -4142
    $s.Range('E1:E4').Font.Bold = $true; $s.Range('E1:E4').Font.Strikethrough = $true
    $r = Add-Rule $s 'E1:E4' '=E1>1'; $r.Font.Bold = $false; $r.Font.Strikethrough = $false
    $r = Add-Rule $s 'F1:F4' '=F1>1'; $r.Interior.Pattern = 4000
    $r.Interior.Gradient.ColorStops.Clear() | Out-Null
    $r.Interior.Gradient.ColorStops.Add(0).Color = 255
    $r.Interior.Gradient.ColorStops.Add(1).Color = 65535

    $s = $wb.Sheets.Add($none, $wb.Sheets($wb.Sheets.Count)); $s.Name = 'Values'
    $lists = @{
        A = '2', "'2", "'02", "'`$2", "3"
        B = '50%', "'50%", '0.5', "'1,000", '1000'
        C = '=0.1+0.2', '0.3', "'>1", '2', "'=2"
        D = 'b*', 'bcd', 'abc', "'a~?c", "'A?C"
        E = '=NA()', '=1/0', '=1/0', "'#N/A"
        F = 'TRUE', "'TRUE", "'true", 'a', 'A'
        G = '=""', $null, 'x', 'y'
    }
    foreach ($c in $lists.Keys) {
        Set-Column $s $c $lists[$c]
        $r = $s.Range("${c}1:${c}5").FormatConditions.AddUniqueValues()
        $r.DupeUnique = 1; $r.Interior.Color = 255
    }
    Set-Column $s 'H' @(0, 2)
    Set-Column $s 'I' @(2, 2, 2, 2, 3)
    Set-Column $s 'J' @(5, 5, 5)
    $deviations = @{ H = 1; I = 2; J = 1 }
    foreach ($c in 'H', 'I', 'J') {
        foreach ($side in 4, 5) {
            $r = $s.Range("${c}1:${c}5").FormatConditions.AddAboveAverage()
            $r.AboveBelow = $side; $r.NumStdDev = $deviations[$c]; $r.StopIfTrue = $false
            if ($side -eq 4) { $r.Interior.Color = 255 } else { $r.Font.Bold = $true }
        }
    }
    Set-Column $s 'K' @(1, 13, 21, 34, 55)
    Set-Column $s 'L' @(4, 4, 4)
    Set-Column $s 'M' @(4, 4)
    $r = $s.Range('K1:K5').FormatConditions.AddColorScale(2)
    $r.ColorScaleCriteria(1).Type = 0; $r.ColorScaleCriteria(1).Value = 50
    $r.ColorScaleCriteria(2).Type = 0; $r.ColorScaleCriteria(2).Value = 10
    $r.ColorScaleCriteria(1).FormatColor.Color = 200; $r.ColorScaleCriteria(2).FormatColor.Color = 51200
    $s.Range('L1:L5').FormatConditions.AddColorScale(3) | Out-Null
    $s.Range('M1:M5').FormatConditions.AddColorScale(2) | Out-Null
    $odd = "' ", '=CHAR(160)', '=CHAR(9)', '=NA()', '=""', $null
    Set-Column $s 'N' $odd; Set-Column $s 'O' $odd
    $s.Range('N1:N6').FormatConditions.Add(10).Interior.Color = 255
    $s.Range('O1:O6').FormatConditions.Add(13).Interior.Color = 255

    $s = $wb.Sheets.Add($none, $wb.Sheets($wb.Sheets.Count)); $s.Name = 'Formulas'
    Set-Column $s 'A' @(1, 2, 3, 4, 5)
    $formulas = @(
        '=MOD(ROW(),2)=0', '=ISODD(COLUMN())', '=INDIRECT("A"&ROW())=2', '=OFFSET($A$1,ROW()-1,0)=3',
        '=ADDRESS(ROW(),COLUMN())="$F$2"', '=INDEX($A$1:$A$5,ROW())=4', '=ROW(A1)=2', '="true"',
        '="1"', '=" TRUE"')
    $column = 1
    foreach ($formula in $formulas) {
        $column++
        $letter = [string][char](64 + $column)
        (Add-Rule $s "${letter}1:${letter}5" $formula).Interior.Color = 255
    }
    # Copied to the first column, the cell on the left is the sheet's last.
    Set-Column $s 'L' @(1, 2, 3); Set-Column $s 'M' @(2, 1, 3)
    (Add-Rule $s 'M1:M3' '=M1>L1').Font.Italic = $true
    Save-Clipboard
    $s.Range('M1:M3').Copy() | Out-Null
    $s.Range('A1').PasteSpecial(-4122) | Out-Null
    $x.CutCopyMode = 0
    $s.Range('XFD2').Value2 = 9

    $rows = [System.Collections.Generic.List[object]]::new()
    foreach ($name in 'Formats', 'Values', 'Formulas') {
        $s = $wb.Sheets($name)
        foreach ($column in 1..15) {
            foreach ($row in 1..6) {
                $cell = $s.Cells($row, $column); $look = $cell.DisplayFormat
                $color = [int] $look.Interior.Color
                $fill = if ($color -eq 0xFFFFFF) { '-' } else {
                    '{0:X2}{1:X2}{2:X2}' -f ($color -band 255), (($color -shr 8) -band 255), (($color -shr 16) -band 255)
                }
                if ($look.Interior.Pattern -eq 4000) { $fill = 'gradient' }
                $rows.Add(@($name, $cell.Address($false, $false), $fill, [int][bool] $look.Font.Bold,
                        [int][bool] $look.Font.Italic, [int][bool] $look.Font.Strikethrough, $cell.Text))
            }
        }
    }
    $shown = $wb.Sheets.Add($none, $wb.Sheets($wb.Sheets.Count)); $shown.Name = 'Shown'
    $shown.Columns('A:G').NumberFormat = '@'
    $grid = [object[,]]::new($rows.Count, 7)
    for ($i = 0; $i -lt $rows.Count; $i++) { for ($j = 0; $j -lt 7; $j++) { $grid[$i, $j] = [string] $rows[$i][$j] } }
    $shown.Range("A1:G$($rows.Count)").Value2 = $grid

    $path = Join-Path (Resolve-Path $Out) 'cf-shown.xlsx'
    $wb.SaveAs($path, 51)
    $wb.Close($false)
    "$path, $($rows.Count) cells"
} finally {
    Stop-OwnExcel $x
}
