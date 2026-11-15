# Has Excel for Windows make chart-draw.xlsx, charts with what zcel draws
# beyond the bars and lines: data labels, trendlines, error bars and a
# secondary value axis, and reports what Excel computes for them:
#
#   pwsh tools/oracle/windows/make-chart-draw.ps1 [-Out dir] [-Images dir]
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle. The
# Fit sheet holds LINEST over the scatter data for each trendline type,
# which Excel caches in the file. Each trendline's equation label as
# Excel shows it is printed, and with -Images each chart is exported as
# a PNG there (Chart.Export), to set beside zcel's drawing of the file.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Images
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

$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Data'
$rows = @(
    @('Month', 'North', 'South', 'West', 'East', 'Margin', 'Spread', 'X', 'Y'),
    @('Jan', 10, 30, 12, 22, 0.12, 2, 1, 3),
    @('Feb', 40, 25, 18, 26, 0.3, 4, 2, 5),
    @('Mar', 25, 15, 30, 19, 0.22, 3, 3, 9),
    @('Apr', 35, 20, 24, 31, 0.28, 5, 4, 14),
    @('May', 45, 28, 27, 24, 0.33, 2, 5, 22),
    @('Jun', 30, 33, 21, 28, 0.25, 3, 6, 35)
)
for ($r = 0; $r -lt $rows.Count; $r++) {
    for ($c = 0; $c -lt $rows[$r].Count; $c++) { $s.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] }
}
$s.Range('B2:E7').NumberFormat = '#,##0'
$s.Range('F2:F7').NumberFormat = '0%'

$charts = [ordered]@{}
function Chart($name, $type, $left, $top, $range, $by = 2) {
    $c = $s.Shapes.AddChart2(-1, $type, $left, $top, 360, 220)
    $c.Name = $name
    $c.Chart.SetSourceData($s.Range($range), $by)
    $c.Chart.HasTitle = $true
    $c.Chart.ChartTitle.Text = $name
    $script:charts[$name] = $c.Chart
    $c.Chart
}

# ---- Data labels ------------------------------------------------------
$ch = Chart 'Labels' 51 600 10 'A1:C7'                     # clustered column
$ch.SeriesCollection(1).HasDataLabels = $true              # values, outside end
$ch.SeriesCollection(2).HasDataLabels = $true
$l = $ch.SeriesCollection(2).DataLabels()
$l.ShowCategoryName = $true
$l.Position = 3                                            # inside end

$ch = Chart 'Stacked' 52 980 10 'A1:C7'                    # stacked column
$ch.SeriesCollection(1).HasDataLabels = $true              # centre
$ch.SeriesCollection(2).HasDataLabels = $true

$ch = Chart 'Line labels' 4 600 240 'A1:B7'                # line
$ch.SeriesCollection(1).HasDataLabels = $true
$l = $ch.SeriesCollection(1).DataLabels()
$l.ShowSeriesName = $true
$l.Position = 0                                            # above

$ch = Chart 'Pie' 5 980 240 'A1:B7'                        # pie
$ch.SeriesCollection(1).HasDataLabels = $true
$l = $ch.SeriesCollection(1).DataLabels()
$l.ShowValue = $false
$l.ShowCategoryName = $true
$l.ShowPercentage = $true

# ---- Trendlines -------------------------------------------------------
$ch = Chart 'Linear' -4169 600 470 'H1:I7'                 # scatter
$t = $ch.SeriesCollection(1).Trendlines().Add(-4132)       # linear
$t.DisplayEquation = $true
$t.DisplayRSquared = $true
$t.Forward = 1
$t.Backward = 0.5
$t = $ch.SeriesCollection(1).Trendlines().Add(3, 2)        # polynomial, order 2
$t.DisplayEquation = $true

$ch = Chart 'Curves' -4169 980 470 'H1:I7'
foreach ($type in 5, -4133, 4) {                           # exponential, logarithmic, power
    $t = $ch.SeriesCollection(1).Trendlines().Add($type)
    $t.DisplayEquation = $true
}

$ch = Chart 'Column trend' 51 600 700 'A1:B7'
$t = $ch.SeriesCollection(1).Trendlines().Add(-4132)       # linear over 1..n
$t.DisplayEquation = $true
$t = $ch.SeriesCollection(1).Trendlines().Add(6)            # moving average of 3
$t.Period = 3
$t = $ch.SeriesCollection(1).Trendlines().Add(3, 3)        # polynomial, order 3
$t.DisplayEquation = $true

# ---- Error bars -------------------------------------------------------
$ch = Chart 'Error bars' 51 980 700 'A1:E7'
$ch.SeriesCollection(1).ErrorBar(1, 1, 1, 5) | Out-Null        # fixed 5, both
$ch.SeriesCollection(2).ErrorBar(1, 2, 2, 20) | Out-Null       # 20%, plus
$ch.SeriesCollection(3).ErrorBar(1, 1, -4155, 1) | Out-Null    # 1 standard deviation
$ch.SeriesCollection(4).ErrorBar(1, 3, 4) | Out-Null           # standard error, minus
$ch.SeriesCollection(4).ErrorBars.EndStyle = 2                 # no cap

$ch = Chart 'Scatter errors' -4169 600 930 'H1:I7'
$ch.SeriesCollection(1).ErrorBar(-4168, 1, 1, 0.5) | Out-Null  # x, fixed
$ch.SeriesCollection(1).ErrorBar(1, 1, -4114, '=Data!$G$2:$G$7', '=Data!$G$2:$G$7') | Out-Null

# ---- A secondary axis --------------------------------------------------
$ch = Chart 'Secondary' 51 980 930 'A1:B7'
$m = $ch.SeriesCollection().NewSeries()
$m.Name = '=Data!$F$1'
$m.Values = '=Data!$F$2:$F$7'
$m.XValues = '=Data!$A$2:$A$7'
$m.ChartType = 65                                          # line with markers
$m.AxisGroup = 2
$m.HasDataLabels = $true
$ch.Axes(2, 2).MinimumScale = 0.1
$ch.Axes(2, 2).MaximumScale = 0.4

# ---- What Excel fits ----------------------------------------------------
$f = $wb.Sheets.Add([Type]::Missing, $s); $f.Name = 'Fit'
$fits = [ordered]@{
    'linear'      = '=LINEST(Data!I2:I7,Data!H2:H7)'
    'poly2'       = '=LINEST(Data!I2:I7,Data!H2:H7^{1,2})'
    'exponential' = '=LINEST(LN(Data!I2:I7),Data!H2:H7)'
    'logarithmic' = '=LINEST(Data!I2:I7,LN(Data!H2:H7))'
    'power'       = '=LINEST(LN(Data!I2:I7),LN(Data!H2:H7))'
    'rsq'         = '=RSQ(Data!I2:I7,Data!H2:H7)'
    'col-linear'  = '=LINEST(Data!B2:B7,{1;2;3;4;5;6})'
    'col-poly3'   = '=LINEST(Data!B2:B7,{1;2;3;4;5;6}^{1,2,3})'
    'stdev'       = '=STDEV.S(Data!D2:D7)'
    'stderr'      = '=SQRT(SUMSQ(Data!E2:E7)/(COUNT(Data!E2:E7)*(COUNT(Data!E2:E7)-1)))'
}
$r = 1
foreach ($k in $fits.Keys) {
    $f.Cells($r, 1).Value2 = $k
    $f.Cells($r, 2).Formula2 = $fits[$k]
    $r++
}
$x.Calculate()
for ($i = 1; $i -lt $r; $i++) {
    $vals = (2..5 | ForEach-Object { $f.Cells($i, $_).Text }) -join ' '
    "FIT $($f.Cells($i, 1).Text): $vals"
}

foreach ($name in $charts.Keys) {
    $c = $charts[$name]
    # Excel lays out (and so exports) only the charts in view.
    $s.Activate()
    $x.Goto($c.Parent.TopLeftCell, $true)
    foreach ($ser in @($c.SeriesCollection())) {
        $n = $ser.Trendlines().Count
        for ($i = 1; $i -le $n; $i++) {
            $t = $ser.Trendlines($i)
            if ($t.DisplayEquation -or $t.DisplayRSquared) {
                "TREND ${name}: " + ($t.DataLabel.Text -replace "[`r`n`v]+", ' | ')
            }
        }
    }
    if ($Images) {
        New-Item -ItemType Directory -Force $Images | Out-Null
        $c.Export((Join-Path ([IO.Path]::GetFullPath($Images)) "$name.png")) | Out-Null
    }
}

$wb.SaveAs("$Out\chart-draw.xlsx", 51)
$wb.Close($false)
"chart-draw.xlsx"
$x.Quit()
