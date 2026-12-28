# Has Excel for Windows draw charts over dates and says where it puts
# their columns and which labels it gives their axis
# (crates/zcel_io/tests/chart_dates.rs).
#
#   pwsh tools/oracle/windows/make-chart-dates.ps1
#
# chart-dates.xlsx has a sheet with one chart for each case, named after
# it. chart-dates.txt has a line for each: its name, the labels along the
# axis, each with how far it is turned, and the middle of each column as a
# share of the way along the plot, with a tab between.
#
# Excel stays hidden. Scrub with scrub.py before committing. PowerShell 7
# and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

function Days($from, $steps) {
    $day = [datetime] $from
    $day
    foreach ($step in $steps) { $day = $day.AddDays($step); $day }
}
function Months($from, $count, $by = 1) {
    0..($count - 1) | ForEach-Object { ([datetime] $from).AddMonths($_ * $by) }
}
function Ends($from, $count) { Months $from $count | ForEach-Object { $_.AddMonths(1).AddDays(-1) } }
function Weekdays($from, $count) {
    Days $from (@(1) * ($count * 2)) | Where-Object DayOfWeek -NotIn 0, 6 | Select-Object -First $count
}

$column, $bar, $line = 51, 57, 4
$none = { param($c) }
$gap = Days '2026-01-05' (3, 1)
# Sheet, kind, dates, and what is set on the chart.
$cases = @(
    @('Gap', $column, $gap, $none),
    @('GapBar', $bar, $gap, $none),
    @('Weekdays', $column, (Weekdays '2026-01-05' 15), $none),
    @('Quarter', $line, (Days '2026-01-01' (@(1) * 89)), $none),
    @('YearOfDays', $line, (Days '2026-01-01' (@(1) * 364)), $none),
    @('Weeks', $column, (Days '2026-01-05' (@(7) * 51)), $none),
    @('MonthEnds', $column, (Ends '2026-01-01' 12), $none),
    @('FourYears', $line, (Months '2022-03-01' 48), $none),
    @('Years', $column, (Months '2015-01-01' 10 12), $none),
    @('LongAgo', $line, (Months '1990-06-30' 35 12), $none),
    @('MonthTimes', $column, @([datetime] '2026-01-31 12:00', [datetime] '2026-02-28 06:00', [datetime] '2026-03-31 18:00'), $none),
    @('Unsorted', $column, @([datetime] '2026-01-09', [datetime] '2026-01-05', [datetime] '2026-01-08'), $none),
    @('Twice', $column, (Days '2026-01-05' (0, 1, 2)), $none),
    @('Blank', $column, @([datetime] '2026-01-05', $null, [datetime] '2026-01-09', [datetime] '2026-01-12'), $none),
    @('BaseDays', $column, (Ends '2026-01-01' 12), { param($c)
        $c.Axes(1).BaseUnit = 0; $c.Axes(1).CategoryType = -4105 }),
    @('BaseMonths', $column, (Weekdays '2026-01-05' 45), { param($c) $c.Axes(1).BaseUnit = 1 }),
    @('EachMonth', $line, (Weekdays '2026-01-05' 100), { param($c)
        $c.Axes(1).MajorUnit = 1; $c.Axes(1).MajorUnitScale = 1 }),
    @('EachWeek', $line, (Days '2026-01-05' (@(1) * 60)), { param($c)
        $c.Axes(1).MajorUnit = 7; $c.Axes(1).MajorUnitScale = 0 }),
    @('EachThird', $column, (Ends '2026-01-01' 12), { param($c)
        $c.Axes(1).MajorUnit = 3; $c.Axes(1).MajorUnitScale = 1 }),
    @('Bounds', $column, (Days '2026-01-05' (@(1) * 10)), { param($c)
        $c.Axes(1).MinimumScale = 46020; $c.Axes(1).MaximumScale = 46040 }),
    @('Reversed', $column, $gap, { param($c) $c.Axes(1).ReversePlotOrder = $true }),
    @('Named', $column, (Ends '2024-01-01' 24), { param($c)
        $c.Axes(1).TickLabels.NumberFormat = 'mmm-yy' }),
    @('Trend', $column, (Ends '2026-01-01' 6), { param($c)
        $t = $c.SeriesCollection(1).Trendlines().Add(-4132)
        $t.Forward2 = 2; $t.DisplayEquation = $true })
)

# The labels of the picture of a chart that have a letter or a stroke in
# them, each with its turn.
function Read-Labels($svg) {
    foreach ($text in ([xml](Get-Content -Raw $svg)).GetElementsByTagName('text')) {
        if ($text.InnerText -notmatch '^\d+/\d+/\d+$|^\w{3}-\d\d$') { continue }
        $turn = 0
        if ($text.transform -match 'matrix\((\S+) (\S+) ') {
            $turn = [math]::Round([math]::Atan2([double] $Matches[2], [double] $Matches[1]) * 180 / [math]::PI)
        }
        "$($text.InnerText)@$turn"
    }
}

$svg = [IO.Path]::ChangeExtension([IO.Path]::GetTempFileName(), '.svg')
$excel = Start-OwnExcel -Seconds 900
try {
    $book = $excel.Workbooks.Add()
    while ($book.Sheets.Count -gt 1) { $book.Sheets($book.Sheets.Count).Delete() }
    $lines = foreach ($case in $cases) {
        $name, $kind, $dates, $set = $case
        $sheet = if ($name -eq 'Gap') { $book.Sheets(1) } else {
            $book.Sheets.Add([Type]::Missing, $book.Sheets($book.Sheets.Count))
        }
        $sheet.Name = $name
        $sheet.Range('A1').Value2 = 'Day'
        $sheet.Range('B1').Value2 = 'Sold'
        $last = $dates.Count + 1
        $sheet.Range("A2:A$last").NumberFormat = 'm/d/yyyy'
        for ($i = 0; $i -lt $dates.Count; $i++) {
            if ($null -ne $dates[$i]) { $sheet.Cells($i + 2, 1).Value2 = $dates[$i].ToOADate() }
            $sheet.Cells($i + 2, 2).Value2 = [double](10 + ($i * 7) % 23)
        }
        $chart = $sheet.Shapes.AddChart2(-1, $kind, 150, 10, 360, 216).Chart
        while ($chart.SeriesCollection().Count -gt 0) { $null = $chart.SeriesCollection(1).Delete() }
        $series = $chart.SeriesCollection().NewSeries()
        $series.Name = "=$name!`$B`$1"
        $series.Values = $sheet.Range("B2:B$last")
        $series.XValues = $sheet.Range("A2:A$last")
        $chart.HasTitle = $false
        $chart.HasLegend = $false
        & $set $chart
        $null = $chart.Export($svg, 'SVG')
        $middles = if ($kind -ne $line) {
            $plot = $chart.PlotArea
            foreach ($i in 1..$dates.Count) {
                $p = $series.Points($i)
                $at = if ($kind -eq $bar) {
                    ($p.Top + $p.Height / 2 - $plot.InsideTop) / $plot.InsideHeight
                } else {
                    ($p.Left + $p.Width / 2 - $plot.InsideLeft) / $plot.InsideWidth
                }
                [string]::Format([cultureinfo]::InvariantCulture, '{0:0.000}', $at)
            }
        }
        "$name`t$((Read-Labels $svg) -join ' ')`t$($middles -join ' ')"
    }
    $lines | Set-Content "$Out\chart-dates.txt"
    $book.RemovePersonalInformation = $true
    $book.SaveAs("$Out\chart-dates.xlsx", 51)
    'wrote chart-dates.xlsx and chart-dates.txt'
} finally {
    Stop-OwnExcel $excel
    Remove-Item $svg -ErrorAction SilentlyContinue
}
