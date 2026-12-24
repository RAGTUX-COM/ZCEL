# Has Excel for Windows show the scenarios of a small model and make the
# Scenario Summary of them, and writes what it did to
# crates/zcel_core/tests/fixtures/scenarios.txt, which the tests of
# crates/zcel_core/src/book/scenarios.rs replay on the same model.
#
#     pwsh tools/oracle/windows/make-scenarios.ps1
#
# Fields are separated by tabs. A `show` line is a changing cell after a
# scenario was shown on the model as it started: the scenario, the cell,
# its value and its number format. A `cell` line is a cell of the report
# that holds or looks like anything: its value, number format, fill
# (RRGGBB) and the weight of the line below it. The comments are given,
# as Excel's own would name the user. A value typed with an apostrophe
# before it is left out: Excel's Show keeps the apostrophe in the text and
# its report does not.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\fixtures\scenarios.txt"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

# name, cells, values, comment
$scenarios = @(
    @('Best', 'B1:B3', @('12', '8', '0.05'), 'best case'),
    @('Worst', 'B1:B2', @('8', '3'), 'worst case'),
    @('Text', 'B2', @('abc'), 'line1'),
    @('Dates', 'B2:B3', @('1/2/2024', '12%'), 'x'),
    @('Kinds', 'B3,B1:B2', @('#N/A', '', 'TRUE'), 'y'),
    @('Typed', 'B1:B2', @('$5.50', '1E3'), 'z')
)

function Set-Model($s) {
    $s.Range('A1:Z50').Clear() | Out-Null
    $s.Range('B1').Formula = '10'
    $s.Range('B2').Formula = '5'
    $s.Range('B3').Formula = '10.00%'
    $s.Range('B5').Formula = '=B1*B2*(1+B3)'
    $s.Range('B6').Formula = '=B5/2'
    $s.Range('B5').NumberFormat = '#,##0.00'
}

$x = Start-OwnExcel -Seconds 300
$lines = [Collections.Generic.List[string]]::new()
try {
    $lines.Add("# Excel $($x.Version) build $($x.Build); written by tools/oracle/windows/make-scenarios.ps1")
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1)
    $s.Name = 'Model'
    Set-Model $s
    [void] $wb.Names.Add('Price', '=Model!$B$1')
    [void] $s.Names.Add('loc', '=Model!$B$2')
    [void] $wb.Names.Add('Total', '=Model!$B$5')
    foreach ($c in $scenarios) {
        [void] $s.Scenarios().Add($c[0], $s.Range($c[1]), [object[]] $c[2], $c[3])
    }
    foreach ($c in $scenarios) {
        Set-Model $s
        [void] $s.Scenarios($c[0]).Show()
        foreach ($cell in 'B1', 'B2', 'B3') {
            $r = $s.Range($cell)
            $lines.Add("show`t$($c[0])`t$cell`t$(Format-OracleValue $r.Value2)`t$($r.NumberFormat)")
        }
    }
    Set-Model $s
    [void] $s.Scenarios().CreateSummary(1, $s.Range('B5:B6'))
    $q = $wb.ActiveSheet
    foreach ($row in 2..($q.UsedRange.Row + $q.UsedRange.Rows.Count - 1)) {
        foreach ($col in 2..($q.UsedRange.Column + $q.UsedRange.Columns.Count - 1)) {
            $r = $q.Cells.Item($row, $col)
            $fill = ''
            if ($r.Interior.ColorIndex -ne -4142) {
                $bgr = [int] $r.Interior.Color
                $fill = '{0:X2}{1:X2}{2:X2}' -f ($bgr -band 255), (($bgr -shr 8) -band 255), (($bgr -shr 16) -band 255)
            }
            $edge = $r.Borders.Item(9)
            $below = switch ($(if ($edge.LineStyle -eq -4142) { 0 } else { $edge.Weight })) { 0 { '' } 2 { 'thin' } -4138 { 'medium' } default { "$_" } }
            $value = Format-OracleValue $r.Value2
            if ("$value$fill$below") {
                $lines.Add("cell`t$($r.Address($false, $false))`t$value`t$($r.NumberFormat)`t$fill`t$below")
            }
        }
    }
} finally { Stop-OwnExcel $x }
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
"wrote $Out ($($lines.Count) lines)"
