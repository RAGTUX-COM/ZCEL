# Has Excel for Windows make the charts in three dimensions zcel writes its
# own after, and some turned otherwise for its tests:
#
#   pwsh tools/oracle/windows/make-chart-3d.ps1 [-Images dir]
#
# chart-3d.xlsx (in crates/zcel_io/src/package/chart_parts, which zcel
# builds in and its tests read) has a sheet for each kind of 3-D chart
# Insert Chart offers, but for the bubbles, as Excel makes it.
# chart-3d-views.xlsx (a fixture) has charts with other settings of 3-D
# Rotation, shapes of column, coloured walls and slices pulled out, each
# named for what it has; what Excel says of each is printed.
#
# With -Images each is exported as a PNG there: measure them, do not
# commit them. Scrub both files with scrub.py before committing.
# PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\src\package\chart_parts",
    [string] $Fixtures = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Images,
    [string] $Theme = "$env:ProgramFiles\Microsoft Office\root\Document Themes 16\Office 2013 - 2022 Theme.thmx"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$Fixtures = [IO.Path]::GetFullPath($Fixtures)
if ($Images) { $Images = (New-Item -ItemType Directory -Force $Images).FullName }

$sales = @(
    @('Month', 'North', 'South', 'West'),
    @('Jan', 10, 30, 12),
    @('Feb', 40, 25, 18),
    @('Mar', 25, 15, 30),
    @('Apr', 35, 20, 24)
)
# The kinds, by their number (XlChartType).
$kinds = [ordered]@{
    Column = 54; StackedColumn = 55; PercentColumn = 56; DeepColumn = -4100
    Line = -4101; Pie = -4102
    Bar = 60; StackedBar = 61; PercentBar = 62
    Area = -4098; StackedArea = 78; PercentArea = 79
    Surface = 83; WireframeSurface = 84
}
# Name, kind and what is done to it.
$views = @(
    @('Turned', 54, { param($c) $c.RightAngleAxes = $false; $c.Rotation = 200; $c.Elevation = 35; $c.Perspective = 60 }),
    @('Flat', 54, { param($c) $c.Rotation = 45; $c.Elevation = 10; $c.AutoScaling = $false; $c.HeightPercent = 60; $c.DepthPercent = 250 }),
    @('Cylinder', 54, { param($c) $c.BarShape = 3; $c.GapDepth = 50 }),
    @('Cone', 55, { param($c) $c.BarShape = 4 }),
    @('PyramidToMax', 60, { param($c) $c.BarShape = 2 }),
    @('Walls', -4100, {
        param($c)
        foreach ($p in @($c.Floor, 0x808080), @($c.SideWall, 0xD0D0D0), @($c.BackWall, 0xF0F0F0)) {
            $p[0].Format.Fill.Visible = -1; $p[0].Format.Fill.Solid(); $p[0].Format.Fill.ForeColor.RGB = $p[1]
        }
    }),
    @('Exploded', -4102, { param($c) $c.SeriesCollection(1).Explosion = 20; $c.SeriesCollection(1).Points(2).Explosion = 60; $c.Rotation = 90 }),
    @('Below', -4101, { param($c) $c.Elevation = -20; $c.HasAxis(3) = $false }),
    @('Surface', 83, { param($c) $c.Rotation = 130; $c.Elevation = 40; $c.Perspective = 0 })
)
$x = Start-OwnExcel -Seconds 600
try {
    function Make($path, $charts) {
        $wb = $x.Workbooks.Add()
        $wb.RemovePersonalInformation = $true
        $wb.ApplyTheme($Theme)
        while ($wb.Sheets.Count -lt $charts.Count) { $null = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
        $n = 0
        foreach ($one in $charts) {
            $n++
            $s = $wb.Sheets($n)
            $s.Name = $one[0]
            for ($r = 0; $r -lt $sales.Count; $r++) {
                for ($k = 0; $k -lt $sales[$r].Count; $k++) {
                    # As text or as a number, which the binder keeps apart.
                    $v = $sales[$r][$k]
                    if ($v -is [string]) { $s.Cells($r + 1, $k + 1).Value2 = [string]$v } else { $s.Cells($r + 1, $k + 1).Formula = "$v" }
                }
            }
            $s.Activate()
            $shape = $s.Shapes.AddChart2(-1, $one[1], 250, 10, 360, 220)
            $shape.Name = $one[0]
            $c = $shape.Chart
            $c.SetSourceData($s.Range('A1:D5'), 2)
            if ($one[2]) { & $one[2] $c }
            $said = foreach ($p in 'ChartStyle', 'Rotation', 'Elevation', 'RightAngleAxes', 'Perspective', 'AutoScaling', 'HeightPercent', 'DepthPercent', 'GapDepth') {
                try { "$p=" + $c.$p } catch { "$p=" }
            }
            "$($one[0]) $($said -join ' ') inside=$($c.PlotArea.InsideLeft),$($c.PlotArea.InsideTop),$($c.PlotArea.InsideWidth),$($c.PlotArea.InsideHeight)"
            if ($Images) { $null = $s.ChartObjects(1).Activate(); $null = $c.Export("$Images\$($one[0]).png") }
            $null = $s.Range('A1').Select()
        }
        $wb.Sheets(1).Activate()
        if (Test-Path $path) { Remove-Item $path }
        $wb.SaveAs($path, 51)
        $wb.Close($false)
    }
    Make "$Out\chart-3d.xlsx" @($kinds.Keys | ForEach-Object { , @($_, $kinds[$_], $null) })
    Make "$Fixtures\chart-3d-views.xlsx" $views
} finally { Stop-OwnExcel $x }
