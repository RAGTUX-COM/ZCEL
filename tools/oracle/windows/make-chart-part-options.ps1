# Has Excel for Windows set, through its object model, what the options
# pages of its Format pane set on parts of a chart
# (crates/zcel_io/tests/chart_part_options.rs): the units, tick marks and
# display units of an axis, a legend over the plot, the gap, overlap and
# axis of a series, and what data labels say.
#
#   pwsh tools/oracle/windows/make-chart-part-options.ps1
#
# chart-part-options.xlsx has a pair of sheets for each thing set, named
# after it: MinorUnitWas with the chart before, MinorUnit with the same
# chart and that set.
#
#   pwsh tools/oracle/windows/make-chart-part-options.ps1 -Check file.xlsx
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

$rows = 'Month North South', 'Jan 10000 30000', 'Feb 40000 25000', 'Mar 25000 15000'
$none = { param($c) }
$labels = { param($c) $c.SeriesCollection(1).HasDataLabels = $true }
$units = { param($c) $c.Axes(2).DisplayUnit = -3 }
# Sheet, what its chart has before, and what is set on it.
$cases = @(
    @('MinorUnit', $none, { param($c)
        $c.Axes(2).HasMinorGridlines = $true; $c.Axes(2).MinorUnit = 2500 }),
    @('MinorTicks', $none, { param($c)
        $c.Axes(2).MajorTickMark = 3; $c.Axes(2).MinorTickMark = 2
        $c.Axes(2).Format.Line.Visible = -1 }),
    @('NameTicks', $none, { param($c)
        $c.Axes(1).MajorTickMark = 4; $c.Axes(1).MinorTickMark = 3 }),
    @('Thousands', $none, $units),
    @('NoUnitsLabel', $units, { param($c) $c.Axes(2).HasDisplayUnitLabel = $false }),
    @('NoUnits', $units, { param($c) $c.Axes(2).DisplayUnit = -4142 }),
    @('OwnUnits', $none, { param($c) $c.Axes(2).DisplayUnitCustom = 500 }),
    @('LegendOver', $none, { param($c) $c.Legend.IncludeInLayout = $false }),
    @('GapOverlap', $none, { param($c)
        $c.ChartGroups(1).GapWidth = 100; $c.ChartGroups(1).Overlap = 20 }),
    @('Secondary', $none, { param($c) $c.SeriesCollection(2).AxisGroup = 2 }),
    @('LabelParts', $labels, { param($c)
        $l = $c.SeriesCollection(1).DataLabels()
        $l.ShowSeriesName = $true; $l.ShowCategoryName = $true
        $l.Separator = '; '; $l.Position = 3 }),
    @('AxisFormat', $none, { param($c) $c.Axes(2).TickLabels.NumberFormat = '#,##0.0' }),
    @('Bounds', $none, { param($c)
        $c.Axes(2).MinimumScale = 5000; $c.Axes(2).MaximumScale = 45000; $c.Axes(2).MajorUnit = 8000 }),
    @('Reversed', $none, { param($c)
        $c.Axes(1).ReversePlotOrder = $true; $c.Axes(1).TickLabelPosition = -4127 })
)

function Read-Chart($sheet, $c) {
    "$($sheet.Name)"
    "  legend position $($c.Legend.Position) in layout $($c.Legend.IncludeInLayout)"
    foreach ($group in 1, 2) {
        foreach ($n in 1, 2) {
            if (-not $c.HasAxis($n, $group)) { continue }
            $a = $c.Axes($n, $group)
            $line = "  axis $n of group $group major $($a.MajorTickMark) minor $($a.MinorTickMark) labels $($a.TickLabelPosition) reversed $($a.ReversePlotOrder) crosses $($a.Crosses) format '$($a.TickLabels.NumberFormat)' linked $($a.TickLabels.NumberFormatLinked)"
            if ($n -eq 2) {
                $line += " from $($a.MinimumScale) to $($a.MaximumScale) by $($a.MajorUnit) and $($a.MinorUnit) automatic $($a.MinorUnitIsAuto) scale $($a.ScaleType) unit $($a.DisplayUnit)"
                if ($a.DisplayUnit -ne -4142) {
                    $line += " of $($a.DisplayUnitCustom) label $($a.HasDisplayUnitLabel)"
                    if ($a.HasDisplayUnitLabel) {
                        $u = $a.DisplayUnitLabel
                        $line += " '$($u.Text)' turned $($u.Orientation) size $($u.Font.Size) bold $($u.Font.Bold)"
                        # Where it is, which only the sheet drawn tells.
                        if (-not $Check) { $line += " at $([math]::Round($u.Left, 1)),$([math]::Round($u.Top, 1)) axis at $([math]::Round($a.Left, 1)),$([math]::Round($a.Top, 1)) high $([math]::Round($a.Height, 1)) plot at $([math]::Round($c.PlotArea.InsideLeft, 1))" }
                    }
                }
            }
            $line
        }
    }
    for ($g = 1; $g -le $c.ChartGroups().Count; $g++) {
        "  group $g gap $($c.ChartGroups($g).GapWidth) overlap $($c.ChartGroups($g).Overlap) axes $($c.ChartGroups($g).AxisGroup)"
    }
    for ($i = 1; $i -le $c.SeriesCollection().Count; $i++) {
        $s = $c.SeriesCollection($i)
        $line = "  series $i '$($s.Name)' on $($s.AxisGroup)"
        if ($s.HasDataLabels) {
            $l = $s.DataLabels()
            $line += " labels name $($l.ShowSeriesName) category $($l.ShowCategoryName) value $($l.ShowValue) separator '$($l.Separator)' position $($l.Position)"
        }
        $line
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
        $name, $before, $set = $case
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
            $chart = $sheet.Shapes.AddChart2(-1, 51).Chart
            $chart.HasLegend = $true
            & $before $chart
            if ($done) { & $set $chart }
            Read-Chart $sheet $chart
        }
    }
    $book.RemovePersonalInformation = $true
    $book.SaveAs("$Out\chart-part-options.xlsx", 51)
    'wrote chart-part-options.xlsx'
} finally {
    Stop-OwnExcel $excel
}
