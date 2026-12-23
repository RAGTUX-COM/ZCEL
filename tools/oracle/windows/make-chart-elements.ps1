# Has Excel for Windows give charts the elements of Chart Design > Add
# Chart Element that zcel adds, and switch one's rows and columns
# (crates/zcel_io/tests/chart_elements.rs):
#
#   pwsh tools/oracle/windows/make-chart-elements.ps1
#
# chart-elements.xlsx has a sheet for each, named after it: Column, Line
# and Area hold the charts as Excel makes them, the others one of those
# with something picked (Chart.SetElement, Chart.PlotBy).
#
# Scrub with scrub.py before committing. PowerShell 7 and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$column, $line, $area = 51, 4, 1
# Sheet, XlChartType, MsoChartElementType values.
$cases = @(
    @('Column', $column, @()), @('Line', $line, @()), @('Area', $area, @()),
    @('NoAxes', $column, @(348, 352)), @('AxisTitles', $column, @(301, 309)),
    @('CategoryGrid', $column, @(334)), @('NoGrid', $column, @(328)),
    @('Table', $column, @(501)), @('TableKeys', $column, @(502)),
    @('NoLegend', $column, @(100)), @('DropLines', $line, @(801)),
    @('HighLowLines', $line, @(802)), @('UpDownBars', $line, @(901)),
    @('AreaDropLines', $area, @(801)), @('Switched', $column, @())
)
$rows = 'Month North South West', 'Jan 10 30 12', 'Feb 40 25 18', 'Mar 25 15 30', 'Apr 35 20 24'
$excel = Start-OwnExcel -Seconds 300
try {
    $excel.DisplayAlerts = $false
    # SetElement does nothing in a hidden Excel.
    $excel.Visible = $true
    $book = $excel.Workbooks.Add()
    foreach ($case in $cases) {
        $name, $type, $elements = $case
        $sheet = if ($name -eq 'Column') { $book.Sheets(1) } else {
            $book.Sheets.Add([Type]::Missing, $book.Sheets($book.Sheets.Count))
        }
        $sheet.Name = $name
        for ($r = 0; $r -lt $rows.Count; $r++) {
            $cells = $rows[$r].Split(' ')
            for ($c = 0; $c -lt $cells.Count; $c++) { $sheet.Cells($r + 1, $c + 1).Formula = $cells[$c] }
        }
        $null = $sheet.Range('A1:D5').Select()
        $chart = $sheet.Shapes.AddChart2(-1, $type).Chart
        foreach ($element in $elements) { $chart.SetElement($element) }
        if ($name -eq 'Switched') { $chart.PlotBy = 1 }
    }
    $book.SaveAs("$Out\chart-elements.xlsx", 51)
    'wrote chart-elements.xlsx'
} finally {
    Stop-OwnExcel $excel
}
