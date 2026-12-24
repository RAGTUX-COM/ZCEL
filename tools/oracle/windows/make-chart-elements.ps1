# Has Excel for Windows give charts the elements of Chart Design > Add
# Chart Element that zcel adds, and switch one's rows and columns
# (crates/zcel_io/tests/chart_elements.rs):
#
#   pwsh tools/oracle/windows/make-chart-elements.ps1
#
# chart-elements.xlsx has a sheet for each, named after it: Column, Line
# and Area hold the charts as Excel makes them, the others one of those
# with something picked (Chart.SetElement, Chart.PlotBy). Combo and Single
# are columns with a line on the secondary axes, and one series.
# chart-layouts.xlsx has the layouts of Quick Layout (Chart.ApplyLayout),
# each on a sheet named after its chart and number.
#
# Scrub with scrub.py before committing. PowerShell 7 and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$column, $line, $area, $stacked, $pie, $scatter, $combo = 51, 4, 1, 52, 5, -4169, -4152
# Sheet, XlChartType, MsoChartElementType values.
$cases = @(
    @('Column', $column, @()), @('Line', $line, @()), @('Area', $area, @()),
    @('NoAxes', $column, @(348, 352)), @('AxisTitles', $column, @(301, 309)),
    @('CategoryGrid', $column, @(334)), @('NoGrid', $column, @(328)),
    @('Table', $column, @(501)), @('TableKeys', $column, @(502)),
    @('NoLegend', $column, @(100)), @('DropLines', $line, @(801)),
    @('HighLowLines', $line, @(802)), @('UpDownBars', $line, @(901)),
    @('AreaDropLines', $area, @(801)), @('Switched', $column, @()),
    @('Stacked', $stacked, @()), @('Pie', $pie, @()), @('Scatter', $scatter, @()),
    @('Combo', $combo, @()), @('Single', $column, @()),
    @('Overlay', $column, @(1)), @('Minor', $column, @(331, 333)),
    @('Labels', $column, @(201)), @('LabelsInEnd', $column, @(203)),
    @('LineLabels', $line, @(208)), @('AreaLabels', $area, @(201)),
    @('PieLabels', $pie, @(205)), @('StackedLabels', $stacked, @(202)),
    @('StdError', $column, @(701)), @('LinePercent', $line, @(702)),
    @('ScatterStdDev', $scatter, @(703)), @('Linear', 'Single', @(601)),
    @('Exponential', 'Single', @(602)), @('Forecast', 'Single', @(603)),
    @('Average', 'Single', @(604)), @('ScatterLinear', $scatter, @(601)),
    @('SecondaryNone', $combo, @(362)), @('SecondaryCategory', $combo, @(359)),
    @('SecondaryTitles', $combo, @(359, 313, 321)),
    @('SecondaryGrid', $combo, @(339))
)
$layouts = @(
    @('Column', $column, (1..11)), @('Stacked', $stacked, @(4, 8, 9)),
    @('Line', $line, @(2, 7, 8, 10)), @('Pie', $pie, @(1, 2, 4)),
    @('Scatter', $scatter, @(3, 5, 9))
)
$rows = 'Month North South West', 'Jan 10 30 12', 'Feb 40 25 18', 'Mar 25 15 30', 'Apr 35 20 24'

# The data on a new sheet of $book, or its first, and a chart of it.
function New-Chart($book, [string] $name, $type) {
    $first = $book.Sheets.Count -eq 1 -and $book.Sheets(1).ChartObjects().Count -eq 0
    $sheet = if ($first) { $book.Sheets(1) } else {
        $book.Sheets.Add([Type]::Missing, $book.Sheets($book.Sheets.Count))
    }
    $sheet.Name = $name
    for ($r = 0; $r -lt $rows.Count; $r++) {
        $cells = $rows[$r].Split(' ')
        for ($c = 0; $c -lt $cells.Count; $c++) { $sheet.Cells($r + 1, $c + 1).Formula = $cells[$c] }
    }
    $single = $type -eq 'Single' -or $name -eq 'Single'
    $range = if ($single -or $type -eq $pie) { 'A1:B5' } elseif ($type -eq $combo) { 'A1:C5' } elseif ($type -eq $scatter) { 'B1:C5' } else { 'A1:D5' }
    $null = $sheet.Range($range).Select()
    if ($type -eq 'Single') { $type = $column }
    $chart = $sheet.Shapes.AddChart2($(if ($type -eq $combo) { 322 } else { -1 }), $type).Chart
    if ($type -eq $combo) {
        $chart.FullSeriesCollection(1).ChartType = $column
        $chart.FullSeriesCollection(1).AxisGroup = 1
        $chart.FullSeriesCollection(2).ChartType = $line
        $chart.FullSeriesCollection(2).AxisGroup = 2
    }
    $chart
}

$excel = Start-OwnExcel -Seconds 600
try {
    $excel.DisplayAlerts = $false
    # SetElement does nothing in a hidden Excel.
    $excel.Visible = $true
    $book = $excel.Workbooks.Add()
    foreach ($case in $cases) {
        $name, $type, $elements = $case
        $chart = New-Chart $book $name $type
        foreach ($element in $elements) { $chart.SetElement($element) }
        if ($name -eq 'Switched') { $chart.PlotBy = 1 }
    }
    $book.SaveAs("$Out\chart-elements.xlsx", 51)
    'wrote chart-elements.xlsx'
    $book = $excel.Workbooks.Add()
    foreach ($kind in $layouts) {
        $name, $type, $numbers = $kind
        $null = New-Chart $book $name $type
        foreach ($n in $numbers) { (New-Chart $book "$name$n" $type).ApplyLayout($n) }
    }
    $book.SaveAs("$Out\chart-layouts.xlsx", 51)
    'wrote chart-layouts.xlsx'
} finally {
    Stop-OwnExcel $excel
}
