# Has Excel for Windows make chart-style-src.xlsx and, editing its charts
# as zcel's Edit Chart can, chart-style-edited.xlsx:
#
#   pwsh tools/oracle/windows/make-chart-style.ps1 [-Out dir] [-Images dir]
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle. The
# source has three charts on the Sales sheet: Columns (North and South as
# columns, West as a line on a secondary axis, the value axis titled from
# a cell), Pie (North by month) and Mono (North and South as columns).
# The edits: Columns gets its category title from a cell, its second
# column red, and the secondary axis a title, bounds, a unit and a format;
# Pie its third slice green and Colorful Palette 2; Mono Monochromatic
# Palette 1 and a new series. With -Images each edited chart is exported
# as a PNG there (Chart.Export), and what Excel reads back is printed.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Images
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
try {
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1); $s.Name = 'Sales'
    $rows = @(
        @('Month', 'North', 'South', 'West', '', 'Amount (GBP)', 'Month of sale', 'West units'),
        @('Jan', 10, 30, 12),
        @('Feb', 40, 25, 18),
        @('Mar', 25, 15, 30),
        @('Apr', 35, 20, 24)
    )
    for ($r = 0; $r -lt $rows.Count; $r++) {
        for ($c = 0; $c -lt $rows[$r].Count; $c++) {
            if ($rows[$r][$c] -ne '') { $s.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] }
        }
    }
    function Chart($name, $type, $top, $range) {
        $c = $s.Shapes.AddChart2(-1, $type, 520, $top, 360, 220)
        $c.Name = $name
        $c.Chart.SetSourceData($s.Range($range), 2)
        $c.Chart
    }
    $ch = Chart 'Columns' 51 10 'A1:D5'
    $ch.SeriesCollection(3).AxisGroup = 2
    $ch.SeriesCollection(3).ChartType = 4
    $ch.Axes(2).HasTitle = $true
    $ch.Axes(2).AxisTitle.Formula = '=Sales!$F$1'
    $null = Chart 'Pie' 5 240 'A1:B5'
    $null = Chart 'Mono' 51 470 'A1:C5'
    $wb.SaveAs("$Out\chart-style-src.xlsx", 51)

    $ch = $s.ChartObjects('Columns').Chart
    $ch.Axes(1).HasTitle = $true
    $ch.Axes(1).AxisTitle.Formula = '=Sales!$G$1'
    $ch.SeriesCollection(1).Points(2).Format.Fill.ForeColor.RGB = 0x0000FF   # FF0000
    $a = $ch.Axes(2, 2)
    $a.MinimumScale = 0; $a.MaximumScale = 40; $a.MajorUnit = 10
    $a.TickLabels.NumberFormat = '0.0'
    $a.HasTitle = $true; $a.AxisTitle.Text = 'West units'

    $ch = $s.ChartObjects('Pie').Chart
    $ch.SeriesCollection(1).Points(3).Format.Fill.ForeColor.RGB = 0x50B000   # 00B050
    $ch.ChartColor = 11

    $ch = $s.ChartObjects('Mono').Chart
    $ch.ChartColor = 14
    $n = $ch.SeriesCollection().NewSeries()
    $n.Name = '=Sales!$D$1'
    $n.Values = '=Sales!$D$2:$D$5'
    $n.XValues = '=Sales!$A$2:$A$5'
    $wb.SaveAs("$Out\chart-style-edited.xlsx", 51)

    if ($Images) {
        New-Item -ItemType Directory -Force $Images | Out-Null
        foreach ($o in $s.ChartObjects()) {
            $c = $o.Chart
            $null = $c.Export("$Images\$($o.Name).png")
            "$($o.Name): ChartColor $($c.ChartColor)"
            foreach ($ser in $c.SeriesCollection()) {
                $points = @(1..$ser.Points().Count | ForEach-Object {
                    '{0:X6}' -f $ser.Points($_).Format.Fill.ForeColor.RGB })
                "  $($ser.Name): $($points -join ' ')"
            }
        }
    }
    $wb.Close($false)
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    [System.Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
}
