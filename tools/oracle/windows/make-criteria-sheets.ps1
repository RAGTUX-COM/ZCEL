# Asks Excel for Windows which sheet a computed criterion reads when the
# list is on one sheet and the criteria on another, and writes the answers
# to crates/zcel_core/tests/fixtures/criteria-sheets.txt (or $Out):
#
#   pwsh tools/oracle/windows/make-criteria-sheets.ps1 [-Out file]
#
# On sheets L and C every cell of A1:H12 holds 1000 or 2000 + 10 * row +
# column, but L!A1:C1, the headings of the list L!A1:C5. For each reference
# x and each test of it below, the criterion is in C!J2, under a heading of
# no column. A line has the formula, the rows the Advanced Filter copies,
# and what DSUM makes of the first column.
#
# `criteria_on_another_sheet_read_as_excels_do` in
# crates/zcel_core/src/book/advanced_filter.rs compares them. PowerShell 7
# and a desktop Excel.
[CmdletBinding()]
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\fixtures\criteria-sheets.txt")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$references = @(
    '$B$2', 'B$2', '$B2', 'B2', '$B$8', '$H$2', 'H2', '$H2', 'B1', 'B$1', '$B$1',
    'SUM($B$2:$B$3)', 'SUM(B$2:B$3)', 'SUM(B$2:B2)', 'SUM($B$2:$B3)', 'SUM(B2:B3)',
    'SUM(A2:H2)', 'SUM(B2:B$9)', 'SUM(H$2:H$3)', 'SUM($H$2:H2)', 'SUM($B:$B)', 'SUM(B:B)',
    'SUM(2:2)', 'SUM($B$2:$B$3 B:B)', 'SUM(($B$2,B2))', 'L!$B$2', 'C!$B$2', 'L!B2', 'C!B2',
    'Qty', 'Abs', 'AbsL', 'ROW($B$2)', 'OFFSET($B$2,1,0)', 'OFFSET(B2,0,1)', 'INDIRECT("B2")',
    'INDEX($B:$B,3)', 'SUMPRODUCT(($B$2:$B$5>0)*$C$2:$C$5)', '$B$2+B2', 'COUNTIF($B$2:$B$5,B2)',
    'IFERROR(H2,-7)', 'IFERROR(A9,-7)'
)
$tests = 'x<1000', 'AND(x>=1000,x<2000)', 'AND(x>=2000,x<3000)', 'AND(x>=3000,x<4000)', 'x>=4000', 'ISERROR(x)'
$lines = [Collections.Generic.List[string]]::new()
$x = Start-OwnExcel -Seconds 600
try {
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -lt 2) { [void]$wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
    $l = $wb.Sheets(1)
    $c = $wb.Sheets(2)
    $l.Name = 'L'
    $c.Name = 'C'
    foreach ($row in 1..12) {
        foreach ($col in 1..8) {
            $l.Cells($row, $col).Value2 = 1000 + $row * 10 + $col
            $c.Cells($row, $col).Value2 = 2000 + $row * 10 + $col
        }
    }
    $l.Range('A1').Formula = 'Name'
    $l.Range('B1').Formula = 'Qty'
    $l.Range('C1').Formula = 'Price'
    $c.Range('J1').Formula = 'test'
    [void]$wb.Names.Add('Abs', '=C!$B$3')
    [void]$wb.Names.Add('AbsL', '=L!$B$3')
    [void]$c.Activate()
    foreach ($reference in $references) {
        foreach ($test in $tests) {
            $formula = '=' + $test.Replace('x', $reference)
            $c.Range('J2').Formula = $formula
            [void]$l.Range('A1:C5').AdvancedFilter(2, $c.Range('J1:J2'), $c.Range('M20'), $false)
            $rows = foreach ($row in 21..24) {
                $value = $c.Cells($row, 13).Value2
                if ($value) { ($value - 1001) / 10 }
            }
            [void]$c.Range('M20:P24').ClearContents()
            $c.Range('L20').Formula = '=DSUM(L!$A$1:$C$5,1,$J$1:$J$2)'
            $sum = $c.Range('L20').Value2
            [void]$c.Range('L20').ClearContents()
            $lines.Add("$formula`t$($rows -join ' ')`t$sum")
        }
    }
} finally {
    Stop-OwnExcel $x
}
[IO.File]::WriteAllText([IO.Path]::GetFullPath($Out), ($lines -join "`n") + "`n")
