# Has a hidden Excel for Windows make chart-text.xlsx and chart-text.xls:
# four charts whose texts look in every way Excel ties to its older records
# by a sum: turned, struck through, raised, in two lines and in more than
# one look, for crates/zcel_io/tests/xls_charts.rs.
#
#   pwsh tools/oracle/windows/make-chart-text.ps1 [-Out dir]
#   python tools/oracle/windows/scrub.py <dir>/chart-text.xlsx <dir>/chart-text.xls
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$x = Start-OwnExcel -Seconds 300
try {
    $x.DisplayAlerts = $false
    $w = $x.Workbooks.Add(); $w.RemovePersonalInformation = $true; $s = $w.Worksheets.Item(1)
    foreach ($r in 1..4) {
        $s.Cells.Item($r + 1, 1).Value2 = "n$r"
        foreach ($c in 2..4) {
            $s.Cells.Item(1, $c).Value2 = "s$c"
            $s.Cells.Item($r + 1, $c).Value2 = 1000 * $r * $c
        }
    }
    function New-Chart([int]$i, [int]$kind) { $o = $s.ChartObjects().Add(300, 10 + 260 * $i, 400, 240); $c = $o.Chart; $c.SetSourceData($s.Range('A1:D5')); $c.ChartType = $kind; $c }
    $c = New-Chart 0 51
    $c.HasTitle = $true; $c.ChartTitle.Text = 'Mixed words here'
    $c.ChartTitle.Characters(1, 5).Font.Bold = $true; $c.ChartTitle.Characters(7, 5).Font.Italic = $true; $c.ChartTitle.Characters(7, 5).Font.Color = 255
    foreach ($k in 1, 2) { $a = $c.Axes($k); $a.HasTitle = $true; $a.AxisTitle.Text = "Axis $k" }
    $c.SeriesCollection(2).AxisGroup = 2
    $c.HasAxis(1, 2) = $true
    foreach ($k in 1, 2) { $a = $c.Axes($k, 2); $a.HasTitle = $true; $a.AxisTitle.Text = "Second $k" }
    $c.Axes(2).DisplayUnit = -3; $c.Axes(2).HasDisplayUnitLabel = $true; $c.Axes(2).DisplayUnitLabel.Text = 'Kilo'
    $c = New-Chart 1 51
    $c.HasTitle = $true; $c.ChartTitle.Text = 'Struck'; $c.ChartTitle.Font.Strikethrough = $true
    foreach ($k in 1, 2) { $a = $c.Axes($k); $a.HasTitle = $true; $a.AxisTitle.Text = "Turn $k"; $a.AxisTitle.Orientation = 30 }
    foreach ($k in 1, 2, 3) { $q = $c.SeriesCollection($k); $q.HasDataLabels = $true; $q.Points(1).DataLabel.Text = "own $k"; $q.Points(3).DataLabel.Text = "b $k" }
    $c.SeriesCollection(2).Points(3).DataLabel.Position = 3
    $c.SeriesCollection(3).Points(3).DataLabel.Top = 40
    $c.SeriesCollection(3).Points(1).DataLabel.Font.Underline = 2
    $c.Axes(1).TickLabels.Font.Strikethrough = $true; $c.Axes(2).TickLabels.Font.Bold = $true; $c.Axes(2).TickLabels.Orientation = 45
    $c.Legend.Font.Superscript = $false
    $c = New-Chart 2 -4100
    $c.HasTitle = $true; $c.ChartTitle.Text = "Two`nlines"; $c.ChartTitle.Characters(1, 3).Font.Size = 20; $c.ChartTitle.Orientation = -45
    foreach ($k in 1, 2, 3) { $a = $c.Axes($k); $a.HasTitle = $true; $a.AxisTitle.Text = "Deep $k" }
    $c.Axes(1).TickLabels.Orientation = -4166; $c.Axes(2).TickLabels.Orientation = -90; $c.Axes(3).TickLabels.Orientation = 90
    $c = New-Chart 3 5
    $c.HasTitle = $true; $c.ChartTitle.Text = 'H2O'; $c.ChartTitle.Characters(2, 1).Font.Subscript = $true
    $c.SeriesCollection(1).HasDataLabels = $true; $c.SeriesCollection(1).Points(2).DataLabel.Text = 'x2'; $c.SeriesCollection(1).Points(2).DataLabel.Characters(2, 1).Font.Superscript = $true
    $w.CheckCompatibility = $false
    foreach ($p in @('xls', 56), @('xlsx', 51)) {
        $f = Join-Path $Out "chart-text.$($p[0])"
        if (Test-Path $f) { Remove-Item $f }
        $w.SaveAs($f, $p[1])
    }
    $w.Close($false)
} finally { Stop-OwnExcel $x }
