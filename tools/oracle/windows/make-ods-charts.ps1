# Has Excel for Windows save charts as OpenDocument and read them again, to
# see what it writes of each look and what it makes of it
# (crates/zcel_io/tests/ods_charts.rs).
#
#   pwsh tools/oracle/windows/make-ods-charts.ps1
#
# chart-ods.xlsx has a chart for each case, named after it, chart-ods.ods is
# the same workbook saved as OpenDocument, and chart-ods-read.xlsx is what
# Excel reads of that.
#
# Excel stays hidden. Scrub with scrub.py before committing. PowerShell 7
# and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$column, $line, $pie, $scatter = 51, 65, 5, -4169
$none = { param($c) }
$one, $two = 'A1:B6', 'A1:C6'
# Name, kind, cells, and what is set on the chart.
$cases = @(
    @('Plain', $column, $two, $none),
    @('Effects', $column, $two, { param($c)
        $a = $c.SeriesCollection(1).Format; $b = $c.SeriesCollection(2).Format
        $a.Shadow.Visible = -1; $a.Shadow.OffsetX = 4; $a.Shadow.OffsetY = 3; $a.Shadow.Blur = 5
        $a.Shadow.Transparency = 0.4; $a.Shadow.ForeColor.RGB = 255
        $a.Fill.ForeColor.RGB = 0x00FF00; $a.Fill.Transparency = 0.35
        $b.Fill.TwoColorGradient(1, 1); $b.Glow.Radius = 8; $b.Glow.Color.RGB = 0xFF0000
        $c.PlotArea.Format.Fill.ForeColor.RGB = 0xEEEEEE; $c.PlotArea.Format.Fill.Transparency = 0.5 }),
    @('Pattern', $column, $two, { param($c)
        $c.SeriesCollection(1).Format.Fill.Patterned(22)
        $l = $c.SeriesCollection(2).Format.Line
        $l.Visible = -1; $l.ForeColor.RGB = 255; $l.Weight = 2; $l.DashStyle = 4; $l.Transparency = 0.3 }),
    @('Marks', $line, $two, { param($c)
        $a = $c.SeriesCollection(1); $b = $c.SeriesCollection(2)
        $a.MarkerStyle = 1; $a.MarkerSize = 11; $a.MarkerBackgroundColor = 255; $a.MarkerForegroundColor = 0xFF0000
        $b.MarkerStyle = 3; $b.MarkerSize = 9; $b.Smooth = $true
        $p = $a.Points(2); $p.MarkerStyle = 8; $p.MarkerSize = 15
        $a.Points(4).Format.Line.ForeColor.RGB = 0x00AA00 }),
    @('Kinds of marks', $scatter, 'B1:C6', { param($c)
        while ($c.SeriesCollection().Count) { [void] $c.SeriesCollection(1).Delete() }
        foreach ($mark in 1, 2, 3, -4168, 5, -4115, -4118, 8, 9, -4142, -4105) {
            $s = $c.SeriesCollection().NewSeries(); $s.Name = "m$mark"
            $s.XValues = $c.Parent.Parent.Range('B2:B6'); $s.Values = $c.Parent.Parent.Range('C2:C6')
            $s.MarkerStyle = $mark } }),
    @('Pulled out', $pie, $one, { param($c)
        $s = $c.SeriesCollection(1); $s.Explosion = 10; $s.Points(2).Explosion = 35
        $s.HasDataLabels = $true; $l = $s.DataLabels()
        $l.ShowPercentage = $true; $l.ShowValue = $true; $l.ShowCategoryName = $true
        $l.Separator = '; '; $l.Position = 2; $l.NumberFormat = '0.0' }),
    @('Labels', $column, $one, { param($c)
        $s = $c.SeriesCollection(1); $s.HasDataLabels = $true; $l = $s.DataLabels()
        $l.Orientation = 45; $l.Font.Color = 255; $l.Font.Size = 14; $l.Font.Bold = $true
        $l.Font.Italic = $true; $l.Font.Name = 'Arial'; $l.Position = 3
        $s.Points(2).DataLabel.Text = 'my own words'
        $s.Points(3).DataLabel.Format.Fill.ForeColor.RGB = 0xFFFF00
        $s.Points(3).DataLabel.Format.Line.ForeColor.RGB = 255
        $s.Points(4).DataLabel.Left += 25; $s.Points(4).DataLabel.Top -= 12
        [void] $s.Points(5).DataLabel.Delete() }),
    @('Cells', $column, $one, { param($c)
        $s = $c.SeriesCollection(1); $s.HasDataLabels = $true; $l = $s.DataLabels()
        [void] $l.Format.TextFrame2.TextRange.InsertChartField(7, '=Sheet1!$E$2:$E$6')
        $l.ShowRange = $true; $l.ShowValue = $false }),
    @('Callouts', $column, $one, { param($c)
        $s = $c.SeriesCollection(1); $s.HasDataLabels = $true
        1..5 | ForEach-Object { $s.Points($_).DataLabel.Format.AutoShapeType = 106 } }),
    @('Axes', $column, $two, { param($c)
        $x = $c.Axes(1); $y = $c.Axes(2)
        $x.TickLabels.Orientation = 45; $x.TickLabels.Font.Size = 12; $x.TickLabels.Font.Name = 'Arial'
        $x.HasTitle = $true; $x.AxisTitle.Text = 'along'; $x.AxisTitle.Orientation = 20
        $y.HasTitle = $true; $y.AxisTitle.Text = 'up'
        $y.TickLabels.NumberFormat = '0.00'; $y.MinimumScale = 1; $y.MaximumScale = 7
        $y.MajorUnit = 2; $y.MinorUnit = 0.5; $y.HasMinorGridlines = $true; $y.CrossesAt = 2
        $y.MajorGridlines.Format.Line.DashStyle = 4; $x.TickLabelSpacing = 2 }),
    @('Places', $column, $two, { param($c)
        $c.HasTitle = $true; $t = $c.ChartTitle; $t.Text = "Two`nlines"
        $t.Left = 20; $t.Top = 30; $t.Format.Shadow.Visible = -1; $t.Font.Name = 'Arial'
        $l = $c.Legend; $l.Left = 200; $l.Top = 50; $l.Width = 120; $l.Height = 60
        $l.Format.Fill.ForeColor.RGB = 0xCCFFCC
        $p = $c.PlotArea; $p.InsideLeft = 60; $p.InsideTop = 70; $p.InsideWidth = 150; $p.InsideHeight = 90 }),
    @('Trends', $line, $two, { param($c)
        $t = $c.SeriesCollection(1).Trendlines().Add(-4132)
        $t.DisplayEquation = $true; $t.DisplayRSquared = $true; $t.Format.Line.ForeColor.RGB = 255
        $t.Forward = 1; $t.Name = 'fit'
        [void] $c.SeriesCollection(2).Trendlines().Add(6, [Type]::Missing, 3)
        [void] $c.SeriesCollection(1).ErrorBar(1, 1, 2, 15) }),
    @('Custom bars', $line, $two, { param($c)
        [void] $c.SeriesCollection(2).ErrorBar(1, 1, -4114, '=Sheet1!$C$2:$C$6', '=Sheet1!$B$2:$B$6') }),
    @('Drop lines', $line, $two, { param($c) $c.ChartGroups(1).HasDropLines = $true }),
    @('Data table', $line, $two, { param($c) $c.HasDataTable = $true; $c.ChartGroups(1).HasUpDownBars = $true }),
    @('Ring', -4120, $two, { param($c)
        $c.ChartGroups(1).DoughnutHoleSize = 30; $c.ChartGroups(1).FirstSliceAngle = 120 }),
    @('Pie 0', $pie, $one, { param($c) $c.ChartGroups(1).FirstSliceAngle = 0 }),
    @('Pie 45', $pie, $one, { param($c) $c.ChartGroups(1).FirstSliceAngle = 45 }),
    @('Pie 90', $pie, $one, { param($c) $c.ChartGroups(1).FirstSliceAngle = 90 }),
    @('Pie 270', $pie, $one, { param($c) $c.ChartGroups(1).FirstSliceAngle = 270 }),
    @('Pie in depth', -4102, $one, { param($c) $c.ChartGroups(1).FirstSliceAngle = 60 }),
    @('Turned', 54, $two, { param($c)
        $c.RightAngleAxes = $false; $c.Rotation = 40; $c.Elevation = 25; $c.Perspective = 40 }),
    @('In depth', -4100, $two, $none),
    @('Ribbons', -4101, $two, $none),
    @('Cones', 99, $two, $none),
    @('Surface', 83, $two, $none),
    @('From above', 85, $two, $none),
    @('Second axis', $column, $two, { param($c)
        $c.SeriesCollection(2).ChartType = 65; $c.SeriesCollection(2).AxisGroup = 2 }),
    @('Second axes', $column, $two, { param($c)
        $c.SeriesCollection(2).AxisGroup = 2; $c.HasAxis(1, 2) = $true }),
    @('Radar', 81, $two, $none),
    @('Filled radar', 82, $two, $none),
    @('Bubbles', 15, 'B2:D6', $none),
    @('Pie of pie', 68, $one, $none),
    @('Areas', 1, $two, $none),
    @('Stacked areas', 76, $two, $none),
    @('Columns and areas', 1, $two, { param($c) $c.SeriesCollection(1).ChartType = 51 }),
    @('Point', 57, $one, { param($c)
        $p = $c.SeriesCollection(1).Points(3)
        $p.Format.Fill.ForeColor.RGB = 255; $p.Format.Fill.Transparency = 0.5; $p.Format.Shadow.Visible = -1 }),
    @('Both ways', $scatter, 'B1:C6', { param($c)
        $s = $c.SeriesCollection(1)
        [void] $s.ErrorBar(1, 1, 1, 0.5); [void] $s.ErrorBar(-4168, 2, 2, 10) }),
    @('Title of a cell', $column, $two, { param($c)
        $c.HasTitle = $true; $c.ChartTitle.Formula = '=Sheet1!$E$2' }),
    @('Prices', 89, 'G1:K6', $none),
    @('Joined', 52, $two, { param($c) $c.ChartGroups(1).HasSeriesLines = $true }),
    @('Dates', 4, 'G1:H6', { param($c)
        $c.Axes(1).BaseUnit = 1; $c.Axes(1).MajorUnit = 2 }),
    @('Logarithm', $column, $two, { param($c) $c.Axes(2).ScaleType = -4133; $c.Axes(2).LogBase = 2 })
)

$excel = Start-OwnExcel -Seconds 900
try {
    $book = $excel.Workbooks.Add()
    $book.RemovePersonalInformation = $true
    $book.CheckCompatibility = $false
    $sheet = $book.Worksheets.Item(1)
    $sheet.Name = 'Sheet1'
    $rows = @(
        @('k', 'one', 'two', 'three', 'note', '', 'd', 'open', 'high', 'low', 'close'),
        @('a', 3, 2, 1, 'note 1', '', '=DATE(2026,1,2)', 12, 17, 10, 16),
        @('b', 5, 4, 2, 'note 2', '', '=DATE(2026,2,3)', 13, 18, 11, 15),
        @('c', 2, 6, 3, 'note 3', '', '=DATE(2026,3,4)', 14, 19, 12, 14),
        @('d', 4, 3, 2, 'note 4', '', '=DATE(2026,4,5)', 15, 20, 13, 13),
        @('e', 6, 1, 1, 'note 5', '', '=DATE(2026,5,6)', 16, 21, 14, 12))
    for ($r = 0; $r -lt $rows.Count; $r++) {
        for ($c = 0; $c -lt $rows[$r].Count; $c++) {
            $sheet.Cells.Item($r + 1, $c + 1).Formula = "$($rows[$r][$c])"
        }
    }
    $n = 0
    foreach ($case in $cases) {
        $name, $kind, $cells, $set = $case
        $frame = $sheet.ChartObjects().Add(700 + 380 * ($n % 4), 10 + 240 * [math]::Floor($n / 4), 360, 220)
        $frame.Name = $name
        $frame.Chart.SetSourceData($sheet.Range($cells))
        $frame.Chart.ChartType = $kind
        # Excel names the setting that fails, and not where.
        try { & $set $frame.Chart } catch { throw "$($name): $($_.Exception.Message)" }
        $n++
    }
    foreach ($file in 'chart-ods.xlsx', 'chart-ods.ods', 'chart-ods-read.xlsx') {
        if (Test-Path "$Out\$file") { Remove-Item "$Out\$file" }
    }
    $book.SaveAs("$Out\chart-ods.xlsx", 51)
    $book.SaveAs("$Out\chart-ods.ods", 60)
    $book.Close($false)
    $book = $excel.Workbooks.Open("$Out\chart-ods.ods")
    $book.RemovePersonalInformation = $true
    $book.CheckCompatibility = $false
    $book.SaveAs("$Out\chart-ods-read.xlsx", 51)
    $book.Close($false)
} finally {
    Stop-OwnExcel $excel
}
