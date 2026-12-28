# Has Excel for Windows save more charts as OpenDocument and read them
# again: kinds put together, second axes, axes of dates and logarithms,
# blanks, and series of other sheets, names and other workbooks
# (crates/zcel_io/tests/ods_charts.rs).
#
#   pwsh tools/oracle/windows/make-ods-charts-more.ps1
#
# The three files are those of make-ods-charts.ps1, called
# chart-ods-more. Excel stays hidden. Scrub with scrub.py before
# committing. PowerShell 7 and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$column, $bar, $line, $pie, $scatter, $area, $ring = 51, 57, 65, 5, -4169, 1, -4120
$one, $two, $three = 'A1:B6', 'A1:C6', 'A1:D6'
$none = { param($c) }
# Name, kind, cells, and what is set on the chart.
$cases = @(
    @('Columns and dots', $column, $two, { param($c) $c.SeriesCollection(2).ChartType = -4169 }),
    @('Columns and far dots', $column, $two, { param($c)
        $s = $c.SeriesCollection(2); $s.ChartType = -4169; $s.AxisGroup = 2
        $s.XValues = $c.Parent.Parent.Range('D2:D6') }),
    @('Gauge', $ring, $one, { param($c)
        $s = $c.SeriesCollection().NewSeries(); $s.ChartType = 74; $s.Name = 'needle'
        $s.XValues = $c.Parent.Parent.Range('D2:D3'); $s.Values = $c.Parent.Parent.Range('C2:C3') }),
    @('Pie on pie', $pie, $two, { param($c)
        $c.SeriesCollection(2).AxisGroup = 2; $c.ChartGroups(1).FirstSliceAngle = 30 }),
    @('Title of a closed book', $column, $two, { param($c)
        $c.HasTitle = $true; $c.ChartTitle.Formula = "='[zcel-far.xlsx]Far'!`$A`$1" }),
    @('Ring and pie', $ring, $two, { param($c) $c.SeriesCollection(2).ChartType = 5 }),
    @('Pie and columns', $column, $two, { param($c) $c.SeriesCollection(2).ChartType = 5 }),
    @('Other categories', $column, $two, { param($c)
        $s = $c.SeriesCollection(2); $s.ChartType = 65; $s.AxisGroup = 2
        $s.XValues = $c.Parent.Parent.Range('E2:E6'); $c.HasAxis(1, 2) = $true }),
    @('Areas of other categories', $area, $two, { param($c)
        $c.SeriesCollection(2).XValues = $c.Parent.Parent.Range('E2:E6') }),
    @('Levels', $column, 'M1:O6', $none),
    @('Blanks as nothing', $line, 'Q1:R6', { param($c) $c.DisplayBlanksAs = 2 }),
    @('Blanks joined', $line, 'Q1:R6', { param($c) $c.DisplayBlanksAs = 3 }),
    @('Hidden too', $line, $two, { param($c) $c.PlotVisibleOnly = $false }),
    @('Reversed', $bar, $two, { param($c)
        $c.Axes(1).ReversePlotOrder = $true; $c.Axes(2).ReversePlotOrder = $true
        $c.Axes(1).Crosses = 2 }),
    @('Reversed second', $column, $two, { param($c)
        $s = $c.SeriesCollection(2); $s.ChartType = 65; $s.AxisGroup = 2; $c.HasAxis(1, 2) = $true
        $c.Axes(2, 2).ReversePlotOrder = $true; $c.Axes(2, 2).MaximumScale = 9; $c.Axes(1, 2).Crosses = -4114
        $c.Axes(1, 2).CrossesAt = 3 }),
    @('Logarithm with ends', $line, $two, { param($c)
        $a = $c.Axes(2); $a.ScaleType = -4133; $a.MinimumScale = 0.1; $a.MaximumScale = 1000
        $a.CrossesAt = 0.1; $a.HasMinorGridlines = $true }),
    @('Logarithms both ways', $scatter, 'B1:C6', { param($c)
        $c.Axes(1).ScaleType = -4133; $c.Axes(2).ScaleType = -4133 }),
    @('Months', $column, 'G1:H6', { param($c)
        $a = $c.Axes(1); $a.CategoryType = 3; $a.BaseUnit = 1; $a.MajorUnitScale = 1; $a.MajorUnit = 2
        $a.MinorUnitScale = 0; $a.MinorUnit = 15; $a.TickLabels.NumberFormat = 'mmm yy' }),
    @('Dates with ends', $line, 'G1:H6', { param($c)
        $a = $c.Axes(1); $a.CategoryType = 3; $a.BaseUnit = 0
        $a.MinimumScale = 46000; $a.MaximumScale = 46200 }),
    @('Dates as words', $line, 'G1:H6', { param($c) $c.Axes(1).CategoryType = 2 }),
    @('Volume and prices', 90, 'G1:G6,P1:P6,I1:K6', $none),
    @('Volume and all prices', 91, 'G1:G6,P1:P6,H1:K6', $none),
    @('Near and far areas', $area, $three, { param($c)
        $c.SeriesCollection(3).AxisGroup = 2; $c.HasAxis(1, 2) = $true }),
    @('Stacked with a line', 52, $three, { param($c) $c.SeriesCollection(3).ChartType = 65 }),
    @('Bars both ways', $bar, $two, { param($c)
        $c.SeriesCollection(2).AxisGroup = 2; $c.ChartGroups(2).GapWidth = 300 }),
    @('Radars', -4151, $three, { param($c) $c.SeriesCollection(3).ChartType = 82 }),
    @('Lines both ways', 63, $three, { param($c)
        $c.SeriesCollection(3).AxisGroup = 2 }),
    @('Order', $column, $three, { param($c) $c.SeriesCollection(3).PlotOrder = 1 }),
    @('Filtered', $column, $three, { param($c) $c.FullSeriesCollection(2).IsFiltered = $true }),
    @('Dots without places', $scatter, $one, { param($c)
        $c.SeriesCollection(1).Formula = "=SERIES(,,Sheet1!`$B`$2:`$B`$6,1)" }),
    # Excel saves no .ods of a workbook with a chart of whole columns.
    @('Curve alone', 73, 'B1:C6', $none),
    @('Entry gone', $column, $three, { param($c) [void] $c.Legend.LegendEntries(2).Delete() }),
    @('Thousands', $column, $two, { param($c)
        $a = $c.Axes(2); $a.DisplayUnit = -3; $a.HasDisplayUnitLabel = $true }),
    @('In the middle', $line, $two, { param($c)
        $c.Axes(1).AxisBetweenCategories = $false; $c.Axes(1).CrossesAt = 3 }),
    @('Every colour', $column, $one, { param($c) $c.ChartGroups(1).VaryByCategories = $true }),
    @('Another sheet', $column, $one, { param($c)
        $c.SeriesCollection(1).Formula = "=SERIES('Other (1) & it''s'!`$B`$1,'Other (1) & it''s'!`$A`$2:`$A`$6,'Other (1) & it''s'!`$B`$2:`$B`$6,1)"
        $c.HasTitle = $true; $c.ChartTitle.Formula = "='Other (1) & it''s'!`$A`$1" }),
    @('Names', $column, $one, { param($c)
        $c.SeriesCollection(1).Formula = "=SERIES(Sheet1!`$B`$1,Sheet1!cats,Sheet1!moving,1)" }),
    @('In parts', $column, $one, { param($c)
        $c.SeriesCollection(1).Formula = "=SERIES(Sheet1!`$B`$1,(Sheet1!`$A`$2:`$A`$3,Sheet1!`$A`$5:`$A`$6),(Sheet1!`$B`$2:`$B`$3,Sheet1!`$B`$5:`$B`$6),1)" }),
    @('Its own numbers', $column, $one, { param($c)
        $c.SeriesCollection(1).Formula = '=SERIES("own, ""it""",{"p","q","r"},{1,2.5,-3},1)' }),
    @('Closed book', $column, $one, { param($c)
        $c.SeriesCollection(1).Formula = "=SERIES('[zcel-far.xlsx]Far'!`$B`$1,'[zcel-far.xlsx]Far'!`$A`$2:`$A`$6,'[zcel-far.xlsx]Far'!`$B`$2:`$B`$6,1)"
        $c.HasTitle = $true; $c.ChartTitle.Formula = "='[zcel-far.xlsx]Far'!`$A`$1" }),
    @('Shares', 53, $two, { param($c)
        $s = $c.SeriesCollection(1); $s.HasDataLabels = $true; $s.DataLabels().ShowSeriesName = $true }),
    @('Slices named outside', $pie, $one, { param($c)
        $s = $c.SeriesCollection(1); $s.HasDataLabels = $true; $l = $s.DataLabels()
        $l.Position = 2; $s.HasLeaderLines = $true; $s.LeaderLines.Format.Line.ForeColor.RGB = 255 }),
    @('Wire', 84, $three, $none),
    @('Bars in depth', 60, $two, $none),
    @('Nothing', $column, $one, { param($c) [void] $c.SeriesCollection(1).Delete() })
)

$excel = Start-OwnExcel -Seconds 1200
$folder = Join-Path ([IO.Path]::GetTempPath()) "zcel-ods-more-$PID"
[void] (New-Item -ItemType Directory $folder)
try {
    $far = $excel.Workbooks.Add()
    $far.RemovePersonalInformation = $true
    $sheet = $far.Worksheets.Item(1); $sheet.Name = 'Far'
    $n = 0
    foreach ($row in @(@('far k', 'far'), @('v', 4), @('w', 3), @('x', 6), @('y', 2), @('z', 5))) {
        $n++; $sheet.Cells.Item($n, 1).Formula = "$($row[0])"; $sheet.Cells.Item($n, 2).Formula = "$($row[1])"
    }
    $far.SaveAs("$folder\zcel-far.xlsx", 51)
    $book = $excel.Workbooks.Add()
    $book.RemovePersonalInformation = $true
    $book.CheckCompatibility = $false
    $sheet = $book.Worksheets.Item(1)
    $sheet.Name = 'Sheet1'
    $rows = @(
        @('k', 'one', 'two', 'three', 'note', '', 'd', 'open', 'high', 'low', 'close', '', 'g', 'h', 'lev', 'vol', 'q', 'gaps'),
        @('a', 3, 2, 1, 'note 1', '', '=DATE(2026,1,2)', 12, 17, 10, 16, '', 'X', 's', 3, 100, 'a', 3),
        @('b', 5, 4, 2, 'note 2', '', '=DATE(2026,2,3)', 13, 18, 11, 15, '', '', 't', 5, 150, 'b', ''),
        @('c', 2, 6, 3, 'note 3', '', '=DATE(2026,3,4)', 14, 19, 12, 14, '', 'Y', 's', 2, 120, 'c', 2),
        @('d', 4, 3, 2, 'note 4', '', '=DATE(2026,4,5)', 15, 20, 13, 13, '', '', 't', 4, 90, 'd', ''),
        @('e', 6, 1, 1, 'note 5', '', '=DATE(2026,5,6)', 16, 21, 14, 12, '', 'Z', 's', 6, 110, 'e', 5))
    for ($r = 0; $r -lt $rows.Count; $r++) {
        for ($c = 0; $c -lt $rows[$r].Count; $c++) {
            $sheet.Cells.Item($r + 1, $c + 1).Formula = "$($rows[$r][$c])"
        }
    }
    $other = $book.Worksheets.Add([Type]::Missing, $sheet)
    $other.Name = "Other (1) & it's"
    [void] $sheet.Range('A1:B6').Copy($other.Range('A1'))
    [void] $book.Names.Add('cats', '=Sheet1!$A$2:$A$6')
    [void] $book.Names.Add('moving', '=OFFSET(Sheet1!$B$1,1,0,COUNTA(Sheet1!$A$1:$A$9)-1,1)')
    $n = 0
    foreach ($case in $cases) {
        $name, $kind, $cells, $set = $case
        $frame = $sheet.ChartObjects().Add(1300 + 380 * ($n % 4), 10 + 240 * [math]::Floor($n / 4), 360, 220)
        $frame.Name = $name
        $frame.Chart.SetSourceData($sheet.Range($cells))
        $frame.Chart.ChartType = $kind
        # Excel names the setting that fails, and not where.
        try { & $set $frame.Chart } catch { throw "$($name): $($_.Exception.Message)" }
        $n++
    }
    $far.Close($false)
    foreach ($file in 'chart-ods-more.xlsx', 'chart-ods-more.ods', 'chart-ods-more-read.xlsx') {
        if (Test-Path "$Out\$file") { Remove-Item "$Out\$file" }
    }
    $book.SaveAs("$Out\chart-ods-more.xlsx", 51)
    $book.SaveAs("$Out\chart-ods-more.ods", 60)
    $book.Close($false)
    $book = $excel.Workbooks.Open("$Out\chart-ods-more.ods", 0)
    $book.RemovePersonalInformation = $true
    $book.CheckCompatibility = $false
    $book.SaveAs("$Out\chart-ods-more-read.xlsx", 51)
    $book.Close($false)
} finally {
    Stop-OwnExcel $excel
    Remove-Item -Recurse -Force $folder
}
