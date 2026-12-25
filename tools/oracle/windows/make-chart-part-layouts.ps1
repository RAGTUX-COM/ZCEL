# Has Excel for Windows move and size parts of charts through the object
# model, as dragging them does (crates/zcel_io/tests/chart_part_layouts.rs):
#
#   pwsh tools/oracle/windows/make-chart-part-layouts.ps1
#
# chart-part-layouts.xlsx has a pair of sheets for each part moved, named
# after it: TitleWas with the chart as Excel makes it, Title with the same
# chart and that part moved. Beside each move the script prints where every
# part of the chart is, in points from the chart's corner.
#
#   pwsh tools/oracle/windows/make-chart-part-layouts.ps1 -Check file.xlsx
#
# prints the same of every chart of a workbook, which is how a file zcel
# wrote is read back.
#
# Excel stays hidden. Scrub with scrub.py before committing. PowerShell 7
# and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Check
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$column, $line, $pie = 51, 4, 5
$rows = 'Month North South', 'Jan 10 30', 'Feb 40 25', 'Mar 25 15'

# Sheet, XlChartType, and what is moved on its chart, in points.
$cases = @(
    @('Title', $column, { param($c) $c.ChartTitle.Left = 20; $c.ChartTitle.Top = 40 }),
    @('AxisTitle', $column, { param($c) $c.Axes(2).AxisTitle.Left = 30; $c.Axes(2).AxisTitle.Top = 20 }),
    @('CategoryTitle', $column, { param($c) $c.Axes(1).AxisTitle.Left = 40; $c.Axes(1).AxisTitle.Top = 170 }),
    @('Legend', $column, { param($c) $c.Legend.Left = 250; $c.Legend.Top = 30 }),
    @('LegendSize', $column, { param($c)
        $c.Legend.Left = 240; $c.Legend.Top = 40; $c.Legend.Width = 80; $c.Legend.Height = 90 }),
    @('PlotOuter', $column, { param($c)
        # Smaller before it is moved: it may not leave the chart.
        $c.PlotArea.Width = 200; $c.PlotArea.Height = 120; $c.PlotArea.Left = 60; $c.PlotArea.Top = 50 }),
    @('PlotInner', $column, { param($c)
        $c.PlotArea.InsideWidth = 200; $c.PlotArea.InsideHeight = 100
        $c.PlotArea.InsideLeft = 60; $c.PlotArea.InsideTop = 50 }),
    @('Label', $column, { param($c)
        $l = $c.SeriesCollection(1).Points(2).DataLabel
        $l.Left = $l.Left + 25; $l.Top = $l.Top - 18 }),
    @('PieLabel', $pie, { param($c)
        $l = $c.SeriesCollection(1).Points(1).DataLabel
        $l.Left = $l.Left + 30; $l.Top = $l.Top + 20 }),
    @('PiePlot', $pie, { param($c)
        $c.PlotArea.InsideWidth = 100; $c.PlotArea.InsideHeight = 100
        $c.PlotArea.InsideLeft = 30; $c.PlotArea.InsideTop = 60 }),
    # Moved, then put back where Excel would have it.
    @('TitleBack', $column, { param($c) $c.ChartTitle.Left = 20; $c.ChartTitle.Position = -4105 }),
    @('LegendBack', $column, { param($c)
        $c.Legend.Left = 20; $c.Legend.Width = 90; $c.Legend.Position = -4152 })
)

function Place($what, $of) {
    try {
        $all = foreach ($side in 'Left', 'Top', 'Width', 'Height') { '{0:0.00}' -f $of.$side }
        "  $what $($all -join ' ')"
    } catch { "  $what cannot say" }
}
function Read-Chart($sheet, $c) {
    "$($sheet.Name) $('{0:0.00} {1:0.00}' -f $c.ChartArea.Width, $c.ChartArea.Height)"
    if ($c.HasTitle) { Place 'Title' $c.ChartTitle }
    if ($c.HasLegend) { Place 'Legend' $c.Legend }
    Place 'Plot Area' $c.PlotArea
    $p = $c.PlotArea
    '  Inside {0:0.00} {1:0.00} {2:0.00} {3:0.00}' -f $p.InsideLeft, $p.InsideTop, $p.InsideWidth, $p.InsideHeight
    foreach ($n in 1, 2) {
        if ($c.HasAxis($n) -and $c.Axes($n).HasTitle) { Place "Axis $n Title" $c.Axes($n).AxisTitle }
    }
    $s = $c.SeriesCollection(1)
    if ($s.HasDataLabels) {
        for ($i = 1; $i -le $s.Points().Count; $i++) { Place "Label $i" $s.Points($i).DataLabel }
    }
}

$excel = Start-OwnExcel -Seconds 600
try {
    if ($Check) {
        $book = $excel.Workbooks.Open([IO.Path]::GetFullPath($Check), 0, $true)
        foreach ($sheet in $book.Worksheets) {
            foreach ($o in $sheet.ChartObjects()) { Read-Chart $sheet $o.Chart }
        }
        $book.Close($false)
        return
    }
    $book = $excel.Workbooks.Add()
    while ($book.Sheets.Count -gt 1) { $book.Sheets($book.Sheets.Count).Delete() }
    $first = $true
    foreach ($case in $cases) {
        $name, $type, $move = $case
        foreach ($done in $false, $true) {
            $sheet = if ($first) { $book.Sheets(1) } else {
                $book.Sheets.Add([Type]::Missing, $book.Sheets($book.Sheets.Count))
            }
            $first = $false
            $sheet.Name = if ($done) { $name } else { "${name}Was" }
            for ($r = 0; $r -lt $rows.Count; $r++) {
                $cells = $rows[$r].Split(' ')
                for ($c = 0; $c -lt $cells.Count; $c++) { $sheet.Cells($r + 1, $c + 1).Formula = $cells[$c] }
            }
            $source = if ($type -eq $pie) { 'A1:B4' } else { 'A1:C4' }
            $null = $sheet.Range($source).Select()
            $chart = $sheet.Shapes.AddChart2(-1, $type).Chart
            $chart.HasLegend = $true
            if ($name -like 'Legend*') { $chart.Legend.Position = -4152 }
            if ($name -like '*Label') { $chart.SeriesCollection(1).HasDataLabels = $true }
            if ($name -like '*?Title') {
                foreach ($n in 1, 2) { $chart.Axes($n).HasTitle = $true }
            }
            # The first thing asked of a new plot area is refused, once.
            if ($done -and $name -match 'Plot') {
                try { $chart.PlotArea.Width = $chart.PlotArea.Width } catch {}
            }
            if ($done) { & $move $chart }
            Read-Chart $sheet $chart
        }
    }
    $book.RemovePersonalInformation = $true
    $book.SaveAs("$Out\chart-part-layouts.xlsx", 51)
    'wrote chart-part-layouts.xlsx'
} finally {
    Stop-OwnExcel $excel
}
