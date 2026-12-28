# Has Excel for Windows set, through its object model, the looks of a
# chart's parts that come after fill, line and font
# (crates/zcel_io/tests/chart_part_looks.rs): markers, the angle and
# explosion of a pie, transparency, gradients, labels with text of their
# own or from cells, how text is turned, the type of a category axis,
# shadows, glows and soft edges, and Data Callout labels.
#
#   pwsh tools/oracle/windows/make-chart-part-looks.ps1
#
# chart-part-looks.xlsx has a pair of sheets for each thing set, named
# after it: PieAngleWas with the chart before, PieAngle with the same
# chart and that set.
#
#   pwsh tools/oracle/windows/make-chart-part-looks.ps1 -Check file.xlsx
#
# prints what Excel reads of the same settings of every chart of a
# workbook, which is how a file zcel wrote is read back.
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

$rows = 'Month North South Note', 'Jan 10000 30000 low', 'Feb 40000 25000 peak', 'Mar 25000 15000 fair'
$days = 'Day North South Note', '1/5/2026 10000 30000 low', '1/8/2026 40000 25000 peak', '1/9/2026 25000 15000 fair'
$red, $green = 255, 5287936
$none = { param($c) }
$labels = { param($c) $c.SeriesCollection(1).HasDataLabels = $true }
$title = { param($c) $c.HasTitle = $true; $c.ChartTitle.Text = 'Sales' }
$axisTitle = { param($c) $c.Axes(2).HasTitle = $true; $c.Axes(2).AxisTitle.Text = 'Sold' }
$column, $line, $marked, $pie, $ring = 51, 4, 65, 5, -4120
# Sheet, kind, what its chart has before, and what is set on it.
$cases = @(
    @('MarkerKinds', $marked, $none, { param($c)
        $s = $c.SeriesCollection(1)
        $s.MarkerStyle = 1; $s.MarkerSize = 12
        $c.SeriesCollection(2).MarkerStyle = 2 }),
    @('MarkerMore', $marked, $none, { param($c)
        $c.SeriesCollection(1).MarkerStyle = 3
        $c.SeriesCollection(2).MarkerStyle = -4168 }),
    @('MarkerStars', $marked, $none, { param($c)
        $c.SeriesCollection(1).MarkerStyle = 5
        $c.SeriesCollection(2).MarkerStyle = 9 }),
    @('MarkerDashes', $marked, $none, { param($c)
        $c.SeriesCollection(1).MarkerStyle = -4118
        $c.SeriesCollection(2).MarkerStyle = -4115 }),
    @('MarkerNone', $marked, $none, { param($c) $c.SeriesCollection(1).MarkerStyle = -4142 }),
    @('MarkerAdded', $line, $none, { param($c)
        $c.SeriesCollection(1).MarkerStyle = 8; $c.SeriesCollection(1).MarkerSize = 9 }),
    @('MarkerAuto', $marked, { param($c) $c.SeriesCollection(1).MarkerStyle = 1 }, { param($c)
        $c.SeriesCollection(1).MarkerStyle = -4105 }),
    @('MarkerFill', $marked, $none, { param($c) $c.SeriesCollection(1).MarkerBackgroundColor = $red }),
    @('MarkerLine', $marked, $none, { param($c) $c.SeriesCollection(1).MarkerForegroundColor = $red }),
    @('MarkerEmpty', $marked, $none, { param($c)
        $c.SeriesCollection(1).MarkerBackgroundColorIndex = -4142
        $c.SeriesCollection(2).MarkerForegroundColorIndex = -4142 }),
    @('PieAngle', $pie, $none, { param($c) $c.ChartGroups(1).FirstSliceAngle = 90 }),
    @('PieExplosion', $pie, $none, { param($c) $c.SeriesCollection(1).Explosion = 25 }),
    @('SliceExplosion', $pie, $none, { param($c) $c.SeriesCollection(1).Points(2).Explosion = 30 }),
    @('RingExplosion', $ring, $none, { param($c) $c.SeriesCollection(1).Explosion = 25 }),
    @('FillClear', $column, $none, { param($c)
        $c.SeriesCollection(1).Format.Fill.ForeColor.RGB = $red
        $c.SeriesCollection(1).Format.Fill.Transparency = 0.4 }),
    @('AreaClear', $column, $none, { param($c) 
        $c.ChartArea.Format.Fill.ForeColor.RGB = $red; $c.ChartArea.Format.Fill.Transparency = 0.25 }),
    @('LineClear', $line, $none, { param($c) 
        $c.SeriesCollection(1).Format.Line.ForeColor.RGB = $red
        $c.SeriesCollection(1).Format.Line.Transparency = 0.5 }),
    @('GridClear', $column, $none, { param($c) 
        $c.Axes(2).MajorGridlines.Format.Line.ForeColor.RGB = $red
        $c.Axes(2).MajorGridlines.Format.Line.Transparency = 0.5 }),
    @('TextClear', $column, $title, { param($c)
        $c.ChartTitle.Format.TextFrame2.TextRange.Font.Fill.Transparency = 0.3 }),
    @('Gradient', $column, $none, { param($c)
        $f = $c.SeriesCollection(1).Format.Fill
        $f.TwoColorGradient(1, 1); $f.ForeColor.RGB = $red; $f.BackColor.RGB = $green; $f.GradientAngle = 45 }),
    @('GradientPlot', $column, $none, { param($c)
        $f = $c.PlotArea.Format.Fill
        $f.TwoColorGradient(7, 1); $f.ForeColor.RGB = $red; $f.BackColor.RGB = $green }),
    @('LabelOwnText', $column, $labels, { param($c) $c.SeriesCollection(1).Points(2).DataLabel.Text = 'Peak' }),
    @('LabelRange', $column, $labels, { param($c)
        $l = $c.SeriesCollection(1).DataLabels()
        $l.Format.TextFrame2.TextRange.InsertChartField(7, "='$($c.Parent.Parent.Name)'!`$D`$2:`$D`$4") | Out-Null
        $l.ShowRange = $true; $l.ShowValue = $false }),
    @('LabelRangeToo', $column, $labels, { param($c)
        $l = $c.SeriesCollection(1).DataLabels()
        $l.Format.TextFrame2.TextRange.InsertChartField(7, "='$($c.Parent.Parent.Name)'!`$D`$2:`$D`$4") | Out-Null
        $l.ShowRange = $true }),
    @('TitleTurned', $column, $title, { param($c) $c.ChartTitle.Orientation = 30 }),
    @('AxisTitleLevel', $column, $axisTitle, { param($c) $c.Axes(2).AxisTitle.Orientation = -4128 }),
    @('AxisTitleStacked', $column, $axisTitle, { param($c) $c.Axes(2).AxisTitle.Orientation = -4166 }),
    @('AxisTurned', $column, $none, { param($c) $c.Axes(1).TickLabels.Orientation = 45 }),
    @('AxisDown', $column, $none, { param($c) $c.Axes(1).TickLabels.Orientation = -4170 }),
    @('AxisUp', $column, $none, { param($c) $c.Axes(1).TickLabels.Orientation = -4171 }),
    @('LabelsTurned', $column, $labels, { param($c) $c.SeriesCollection(1).DataLabels().Orientation = 45 }),
    @('DayText', $column, $none, { param($c) $c.Axes(1).CategoryType = 2 }),
    @('DayDate', $column, { param($c) $c.Axes(1).CategoryType = 2 }, { param($c) $c.Axes(1).CategoryType = 3 }),
    @('DayAuto', $column, { param($c) $c.Axes(1).CategoryType = 2 }, { param($c) $c.Axes(1).CategoryType = -4105 }),
    @('MonthDate', $column, $none, { param($c) $c.Axes(1).CategoryType = 3 }),
    @('Shadow', $column, $none, { param($c)
        $s = $c.SeriesCollection(1).Format.Shadow
        $s.Visible = -1; $s.ForeColor.RGB = 0; $s.Transparency = 0.6; $s.Size = 100
        $s.Blur = 4; $s.OffsetX = 2; $s.OffsetY = 2 }),
    @('Glow', $column, $none, { param($c)
        $g = $c.SeriesCollection(1).Format.Glow
        $g.Color.RGB = $red; $g.Radius = 8; $g.Transparency = 0.5 }),
    @('SoftEdge', $column, $none, { param($c) $c.PlotArea.Format.Fill.ForeColor.RGB = $green
        $c.PlotArea.Format.SoftEdge.Radius = 5 }),
    @('AreaShadow', $column, $none, { param($c)
        $s = $c.ChartArea.Format.Shadow
        $s.Visible = -1; $s.ForeColor.RGB = 0; $s.Transparency = 0.6; $s.Size = 100
        $s.Blur = 4; $s.OffsetX = 2; $s.OffsetY = 2 }),
    @('Callout', $column, $none, { param($c) $c.SetElement(211) }),
    @('CalloutPie', $pie, $none, { param($c) $c.SetElement(211) }),
    @('CalloutLine', $marked, $none, { param($c) $c.SetElement(211) }),
    @('CalloutOver', $column, $labels, { param($c) $c.SetElement(211) })
)

function Read-Format($what, $f) {
    $line = "  $what"
    try {
        $line += " fill $($f.Fill.Visible) type $($f.Fill.Type) clear $([math]::Round($f.Fill.Transparency, 2)) colour $($f.Fill.ForeColor.RGB)"
        if ($f.Fill.Type -eq 3) {
            foreach ($i in 1..$f.Fill.GradientStops.Count) {
                $g = $f.Fill.GradientStops.Item($i)
                $line += " stop $([math]::Round($g.Position, 2)) $($g.Color.RGB)"
            }
            try { $line += " angle $($f.Fill.GradientAngle)" } catch { }
        }
        $line += " line $($f.Line.Visible) clear $([math]::Round($f.Line.Transparency, 2)) weight $([math]::Round($f.Line.Weight, 2))"
        $line += " shadow $($f.Shadow.Visible)"
        if ($f.Shadow.Visible) { $line += " blur $([math]::Round($f.Shadow.Blur, 1)) by $([math]::Round($f.Shadow.OffsetX, 1)),$([math]::Round($f.Shadow.OffsetY, 1)) clear $([math]::Round($f.Shadow.Transparency, 2))" }
        $line += " glow $($f.Glow.Radius) soft $($f.SoftEdge.Radius)"
    } catch { $line += " ($($_.Exception.Message.Trim()))" }
    $line
}

function Read-Chart($sheet, $c) {
    "$($sheet.Name) kind $($c.ChartType)"
    Read-Format 'area' $c.ChartArea.Format
    Read-Format 'plot' $c.PlotArea.Format
    if ($c.HasTitle) {
        Read-Format "title '$($c.ChartTitle.Text)' turned $($c.ChartTitle.Orientation) text clear $([math]::Round($c.ChartTitle.Format.TextFrame2.TextRange.Font.Fill.Transparency, 2))" $c.ChartTitle.Format
    }
    $round = $c.ChartType -in $pie, $ring
    if ($round) { "  angle $($c.ChartGroups(1).FirstSliceAngle)" }
    else {
        $a = $c.Axes(1)
        "  axis type $($a.CategoryType) turned $($a.TickLabels.Orientation)"
        $v = $c.Axes(2)
        if ($v.HasTitle) { "  axis title '$($v.AxisTitle.Text)' turned $($v.AxisTitle.Orientation)" }
        if ($v.HasMajorGridlines) { "  gridlines clear $([math]::Round($v.MajorGridlines.Format.Line.Transparency, 2))" }
    }
    for ($i = 1; $i -le $c.SeriesCollection().Count; $i++) {
        $s = $c.SeriesCollection($i)
        Read-Format "series $i" $s.Format
        if ($round) { "    explosion $($s.Explosion) points $((1..$s.Points().Count | ForEach-Object { $s.Points($_).Explosion }) -join ' ')" }
        elseif ($c.ChartType -in $line, $marked -or $s.ChartType -in $line, $marked) {
            "    marker $($s.MarkerStyle) size $($s.MarkerSize) fill $($s.MarkerBackgroundColor) index $($s.MarkerBackgroundColorIndex) line $($s.MarkerForegroundColor) index $($s.MarkerForegroundColorIndex)"
        }
        if ($s.HasDataLabels) {
            $l = $s.DataLabels()
            "    labels name $($l.ShowSeriesName) category $($l.ShowCategoryName) value $($l.ShowValue) percent $($l.ShowPercentage) range $($l.ShowRange) separator '$($l.Separator)' position $($l.Position) turned $($l.Orientation) shape $($l.Format.AutoShapeType)"
            foreach ($p in 1..$s.Points().Count) {
                $d = $s.Points($p).DataLabel
                "      '$($d.Text -replace "`n", '|')' own $(-not $d.AutoText)"
            }
        }
    }
}

$excel = Start-OwnExcel -Seconds 900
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
        $name, $kind, $before, $set = $case
        foreach ($done in $false, $true) {
            $sheet = if ($first) { $book.Sheets(1) } else {
                $book.Sheets.Add([Type]::Missing, $book.Sheets($book.Sheets.Count))
            }
            $first = $false
            $sheet.Name = if ($done) { $name } else { "${name}Was" }
            $from = if ($name -like 'Day*') { $days } else { $rows }
            for ($r = 0; $r -lt $from.Count; $r++) {
                $cells = $from[$r].Split(' ')
                for ($c = 0; $c -lt $cells.Count; $c++) { $sheet.Cells($r + 1, $c + 1).Formula = $cells[$c] }
            }
            $to = if ($kind -in $pie, $ring) { 'A1:B4' } else { 'A1:C4' }
            $null = $sheet.Range($to).Select()
            $chart = $sheet.Shapes.AddChart2(-1, $kind).Chart
            $chart.HasLegend = $true
            & $before $chart
            if ($done) { & $set $chart }
            Read-Chart $sheet $chart
        }
    }
    $book.RemovePersonalInformation = $true
    $book.SaveAs("$Out\chart-part-looks.xlsx", 51)
    'wrote chart-part-looks.xlsx'
} finally {
    Stop-OwnExcel $excel
}
