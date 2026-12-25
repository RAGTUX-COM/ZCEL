# Has Excel for Windows format parts of charts through the object model,
# as Shape Fill, Shape Outline and Home's font commands do on a part that
# is selected (crates/zcel_io/tests/chart_part_formats.rs):
#
#   pwsh tools/oracle/windows/make-chart-part-formats.ps1
#
# chart-part-formats.xlsx has a pair of sheets for each thing set, named
# after it: AreaFillWas with the chart as Excel makes it, AreaFill with
# the same chart and that set. The charts of the Labels sheets show data
# labels before, the LineSeries ones are line charts.
#
#   pwsh tools/oracle/windows/make-chart-part-formats.ps1 -Check file.xlsx
#
# prints the same properties of every chart of a workbook, one line each,
# which is how a file zcel wrote is read back.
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

$column, $line = 51, 4
$red, $green, $blue = 0x0000FF, 0x50B000, 0xC07000   # as COM counts: blue, green, red
$rows = 'Month North South', 'Jan 10 30', 'Feb 40 25', 'Mar 25 15'

# Sheet, XlChartType, and what is set on its chart.
$cases = @(
    @('AreaFill', $column, { param($c) $c.ChartArea.Format.Fill.ForeColor.RGB = $red }),
    @('AreaNoFill', $column, { param($c) $c.ChartArea.Format.Fill.Visible = 0 }),
    @('AreaLine', $column, { param($c)
        $c.ChartArea.Format.Line.ForeColor.RGB = $blue
        $c.ChartArea.Format.Line.Weight = 3
        $c.ChartArea.Format.Line.DashStyle = 4 }),
    @('AreaNoLine', $column, { param($c) $c.ChartArea.Format.Line.Visible = 0 }),
    @('PlotFill', $column, { param($c) $c.PlotArea.Format.Fill.ForeColor.RGB = $green }),
    @('PlotLine', $column, { param($c)
        $c.PlotArea.Format.Line.ForeColor.RGB = $red
        $c.PlotArea.Format.Line.Weight = 1.5 }),
    @('TitleFill', $column, { param($c)
        $c.ChartTitle.Format.Fill.ForeColor.RGB = $green
        $c.ChartTitle.Format.Line.ForeColor.RGB = $blue }),
    @('TitleText', $column, { param($c)
        $c.ChartTitle.Format.TextFrame2.TextRange.Font.Bold = -1
        $c.ChartTitle.Format.TextFrame2.TextRange.Font.Size = 20
        $c.ChartTitle.Format.TextFrame2.TextRange.Font.Fill.ForeColor.RGB = $red }),
    @('LegendBox', $column, { param($c)
        $c.Legend.Format.Fill.ForeColor.RGB = $green
        $c.Legend.Format.Line.ForeColor.RGB = $red
        $c.Legend.Format.Line.Weight = 2.25 }),
    @('LegendText', $column, { param($c)
        $c.Legend.Format.TextFrame2.TextRange.Font.Bold = -1
        $c.Legend.Format.TextFrame2.TextRange.Font.Size = 12
        $c.Legend.Format.TextFrame2.TextRange.Font.Fill.ForeColor.RGB = $blue }),
    @('AxisLine', $column, { param($c)
        $c.Axes(1).Format.Line.ForeColor.RGB = $red
        $c.Axes(1).Format.Line.Weight = 2.25 }),
    @('AxisText', $column, { param($c)
        $c.Axes(2).TickLabels.Font.Bold = $true
        $c.Axes(2).TickLabels.Font.Size = 12
        $c.Axes(2).TickLabels.Font.Color = $red }),
    @('Grid', $column, { param($c)
        $c.Axes(2).MajorGridlines.Format.Line.ForeColor.RGB = $red
        $c.Axes(2).MajorGridlines.Format.Line.Weight = 1.5
        $c.Axes(2).MajorGridlines.Format.Line.DashStyle = 4 }),
    @('GridRoundDot', $column, { param($c) $c.Axes(2).MajorGridlines.Format.Line.DashStyle = 11 }),
    @('GridSquareDot', $column, { param($c) $c.Axes(2).MajorGridlines.Format.Line.DashStyle = 10 }),
    @('GridLongDash', $column, { param($c) $c.Axes(2).MajorGridlines.Format.Line.DashStyle = 7 }),
    @('SeriesFill', $column, { param($c) $c.SeriesCollection(1).Format.Fill.ForeColor.RGB = $red }),
    @('SeriesNoFill', $column, { param($c) $c.SeriesCollection(1).Format.Fill.Visible = 0 }),
    @('SeriesLine', $column, { param($c)
        $c.SeriesCollection(2).Format.Line.ForeColor.RGB = $blue
        $c.SeriesCollection(2).Format.Line.Weight = 2.25
        $c.SeriesCollection(2).Format.Line.DashStyle = 4 }),
    @('PointFill', $column, { param($c) $c.SeriesCollection(1).Points(2).Format.Fill.ForeColor.RGB = $green }),
    @('PointLine', $column, { param($c)
        $c.SeriesCollection(1).Points(2).Format.Line.ForeColor.RGB = $red
        $c.SeriesCollection(1).Points(2).Format.Line.Weight = 3 }),
    # The colour given to the labels' line shows no line: Excel writes none.
    @('LabelsBox', $column, { param($c)
        $c.SeriesCollection(1).DataLabels().Format.Fill.ForeColor.RGB = $green
        $c.SeriesCollection(1).DataLabels().Format.Line.ForeColor.RGB = $red }),
    @('LabelsText', $column, { param($c)
        $c.SeriesCollection(1).DataLabels().Format.TextFrame2.TextRange.Font.Bold = -1
        $c.SeriesCollection(1).DataLabels().Format.TextFrame2.TextRange.Font.Size = 12
        $c.SeriesCollection(1).DataLabels().Format.TextFrame2.TextRange.Font.Fill.ForeColor.RGB = $blue }),
    @('LineSeries', $line, { param($c)
        $c.SeriesCollection(1).Format.Line.ForeColor.RGB = $red
        $c.SeriesCollection(1).Format.Line.Weight = 4.5
        $c.SeriesCollection(1).Format.Line.DashStyle = 4 })
)

function Hex($bgr) {
    $n = [int]$bgr
    '{0:X2}{1:X2}{2:X2}' -f ($n -band 255), (($n -shr 8) -band 255), (($n -shr 16) -band 255)
}
function Shape($what, $format) {
    $fill = if ($format.Fill.Visible) { Hex $format.Fill.ForeColor.RGB } else { 'none' }
    $ln = if ($format.Line.Visible) {
        "$(Hex $format.Line.ForeColor.RGB) $($format.Line.Weight)pt dash $($format.Line.DashStyle)"
    } else { 'none' }
    "  $what fill $fill line $ln"
}
function Text($what, $font) {
    "  $what text bold $([bool]$font.Bold) size $($font.Size) colour $(Hex $font.Color)"
}
function Read-Chart($sheet, $c) {
    "$($sheet.Name)"
    Shape 'Chart Area' $c.ChartArea.Format
    Shape 'Plot Area' $c.PlotArea.Format
    if ($c.HasTitle) {
        Shape 'Chart Title' $c.ChartTitle.Format
        Text 'Chart Title' $c.ChartTitle.Font
    }
    if ($c.HasLegend) {
        Shape 'Legend' $c.Legend.Format
        Text 'Legend' $c.Legend.Font
    }
    foreach ($n in 1, 2) {
        if ($c.HasAxis($n)) {
            $axis = $c.Axes($n)
            $what = if ($n -eq 1) { 'Category Axis' } else { 'Value Axis' }
            Shape $what $axis.Format
            Text $what $axis.TickLabels.Font
            if ($axis.HasMajorGridlines) { Shape "$what Major Gridlines" $axis.MajorGridlines.Format }
        }
    }
    for ($i = 1; $i -le $c.SeriesCollection().Count; $i++) {
        $s = $c.SeriesCollection($i)
        Shape "Series $i" $s.Format
        for ($p = 1; $p -le $s.Points().Count; $p++) { Shape "Series $i Point $p" $s.Points($p).Format }
        if ($s.HasDataLabels) {
            Shape "Series $i Data Labels" $s.DataLabels().Format
            Text "Series $i Data Labels" $s.DataLabels().Font
        }
    }
}

$excel = Start-OwnExcel -Seconds 600
try {
    $excel.DisplayAlerts = $false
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
        $name, $type, $set = $case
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
            $null = $sheet.Range('A1:C4').Select()
            $chart = $sheet.Shapes.AddChart2(-1, $type).Chart
            if ($name -like 'Labels*') { $chart.SeriesCollection(1).HasDataLabels = $true }
            if ($done) { & $set $chart }
            Read-Chart $sheet $chart
        }
    }
    $book.RemovePersonalInformation = $true
    $book.SaveAs("$Out\chart-part-formats.xlsx", 51)
    'wrote chart-part-formats.xlsx'
} finally {
    Stop-OwnExcel $excel
}
