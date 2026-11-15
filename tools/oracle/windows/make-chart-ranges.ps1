# Has Excel for Windows make chart-ranges-src.xlsx, two charts reading
# cells on two sheets, and the same book after each edit that moves or
# loses cells the charts read, as Excel rewrites the charts' ranges and
# caches:
#
#   pwsh tools/oracle/windows/make-chart-ranges.ps1 [-Out dir]
#
#   chart-ranges-src.xlsx           Data!A1:C5 charted on Data (title from
#                                   Data!B1), and a chart on Summary
#                                   reading Data!B and Other!A
#   chart-ranges-cut.xlsx           Data!B1:B5 cut to Data!E1
#   chart-ranges-cut-over.xlsx      Data!F1 cut onto Data!B1, which the
#                                   title and a series name read
#   chart-ranges-cut-away.xlsx      Data!B1:B5 cut to Other!D1
#   chart-ranges-inserted.xlsx      Insert Cells at Data!B3, shifting down
#   chart-ranges-deleted.xlsx       Delete Cells Data!B2:B5, shifting up
#   chart-ranges-sheet-deleted.xlsx Other deleted
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle.
# `charts_follow_moved_and_lost_cells_as_in_excel` in
# crates/zcel_io/tests/excel_oracle.rs makes the same edits in zcel and
# compares the chart parts.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
trap {
    "FAILED: " + $_.Exception.Message
    $_.InvocationInfo.PositionMessage
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    break
}

$src = "$Out\chart-ranges-src.xlsx"
$wb = $x.Workbooks.Add()
$d = $wb.Sheets(1); $d.Name = 'Data'
$o = $wb.Sheets.Add([Type]::Missing, $d); $o.Name = 'Other'
$m = $wb.Sheets.Add([Type]::Missing, $o); $m.Name = 'Summary'
$rows = @(@('Month', 'North', 'South'), @('Jan', 1, 5), @('Feb', 2, 6), @('Mar', 3, 7), @('Apr', 4, 8))
for ($r = 0; $r -lt 5; $r++) { for ($c = 0; $c -lt 3; $c++) { $d.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] } }
$d.Range('F1').Formula = 'Moved'
$o.Range('A1').Formula = 'West'
for ($r = 2; $r -le 5; $r++) { $o.Cells($r, 1).Formula = [string](7 + $r) }
$chart = $d.Shapes.AddChart2(-1, 51, 300, 10, 300, 180).Chart
$chart.SetSourceData($d.Range('A1:C5'), 2)
$chart.HasTitle = $true
$chart.ChartTitle.Formula = '=Data!$B$1'
$chart = $m.Shapes.AddChart2(-1, 4, 10, 10, 300, 180).Chart
while ($chart.SeriesCollection().Count -gt 0) { $chart.SeriesCollection(1).Delete() }
$series = $chart.SeriesCollection().NewSeries()
$series.Name = '=Data!$B$1'
$series.Values = '=Data!$B$2:$B$5'
$series.XValues = '=Data!$A$2:$A$5'
$series = $chart.SeriesCollection().NewSeries()
$series.Name = '=Other!$A$1'
$series.Values = '=Other!$A$2:$A$5'
$d.Activate()
$wb.SaveAs($src, 51)
$wb.Close($false)
"chart-ranges-src.xlsx"

$edits = [ordered]@{
    'cut'           = { param($wb) $s = $wb.Sheets('Data'); $s.Range('B1:B5').Cut($s.Range('E1')) | Out-Null }
    'cut-over'      = { param($wb) $s = $wb.Sheets('Data'); $s.Range('F1').Cut($s.Range('B1')) | Out-Null }
    'cut-away'      = { param($wb) $s = $wb.Sheets('Data'); $s.Range('B1:B5').Cut($wb.Sheets('Other').Range('D1')) | Out-Null }
    'inserted'      = { param($wb) $wb.Sheets('Data').Range('B3').Insert(-4121) | Out-Null }
    'deleted'       = { param($wb) $wb.Sheets('Data').Range('B2:B5').Delete(-4162) | Out-Null }
    'sheet-deleted' = { param($wb) $wb.Sheets('Other').Delete() }
}
foreach ($name in $edits.Keys) {
    $wb = $x.Workbooks.Open($src)
    & $edits[$name] $wb
    $wb.SaveAs("$Out\chart-ranges-$name.xlsx", 51)
    foreach ($sh in @($wb.Sheets)) {
        foreach ($co in @($sh.ChartObjects())) {
            foreach ($se in @($co.Chart.SeriesCollection())) {
                $f = try { $se.Formula } catch { '' }
                "  $name [$($sh.Name)] $f"
            }
        }
    }
    $wb.Close($false)
    "chart-ranges-$name.xlsx"
}
$x.Quit()
