# Has Excel for Windows make the chart styles zcel's Edit Chart offers:
#
#   pwsh tools/oracle/windows/make-chart-styles.ps1 [-Count 8] [-Images dir]
#
# chart-styles.xlsx (in crates/zcel_io/src/package/chart_parts, which
# zcel builds in and its tests read) has a sheet for each kind zcel makes
# (Column, Bar, Line, Pie, Area, Scatter): the same data and, for each of
# the first -Count styles of the kind's gallery (Chart.ChartStyle, from
# the style Excel gives a new chart of the kind: 201, 216, 227, 251, 276
# and 240), a chart of the kind made by AddChart2 and given that style.
# Every chart is in the Office 2013 - 2022 theme a new zcel book has.
#
# chart-styles-kept.xlsx (in tests/fixtures/excel-oracle) has a column
# chart whose South series and Feb column were coloured by hand before it
# was given style 209 and then Colorful Palette 3 (ChartColor 12) and
# style 205, so what Excel keeps of colours set by hand shows.
#
# With -Images each chart is exported as a PNG there (Chart.Export).
# Scrub with scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\src\package\chart_parts",
    [string] $Fixtures = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [int] $Count = 8,
    [string] $Images,
    [string] $Theme = "$env:ProgramFiles\Microsoft Office\root\Document Themes 16\Office 2013 - 2022 Theme.thmx"
)
$Out = [IO.Path]::GetFullPath($Out)
$Fixtures = [IO.Path]::GetFullPath($Fixtures)
$ErrorActionPreference = 'Stop'
if ($Images) { New-Item -ItemType Directory -Force $Images | Out-Null }
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
try {
    function Book {
        $wb = $x.Workbooks.Add()
        while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
        $wb.ApplyTheme($Theme)
        $wb
    }
    function Fill($s) {
        $rows = @(
            @('Month', 'North', 'South', 'West'),
            @('Jan', 10, 30, 12),
            @('Feb', 40, 25, 18),
            @('Mar', 25, 15, 30),
            @('Apr', 35, 20, 24)
        )
        for ($r = 0; $r -lt $rows.Count; $r++) {
            for ($c = 0; $c -lt 4; $c++) { $s.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] }
        }
    }
    $kinds = [ordered]@{ Column = 51; Bar = 57; Line = 4; Pie = 5; Area = 1; Scatter = -4169 }
    $wb = Book
    $first = $true
    foreach ($kind in $kinds.Keys) {
        $s = if ($first) { $wb.Sheets(1) } else { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
        $first = $false
        $s.Name = $kind
        Fill $s
        $range = if ($kind -eq 'Pie') { 'A1:B5' } else { 'A1:D5' }
        for ($i = 0; $i -lt $Count; $i++) {
            $shape = $s.Shapes.AddChart2(-1, $kinds[$kind], 300, 10 + 230 * $i, 360, 220)
            $ch = $shape.Chart
            $ch.SetSourceData($s.Range($range), 2)
            $style = $ch.ChartStyle + $i
            $ch.ChartStyle = $style
            $shape.Name = "$kind $style"
            if ($Images) { $null = $ch.Export("$Images\$kind-$style.png") }
        }
        "${kind}: $($s.ChartObjects(1).Chart.ChartStyle) to $($s.ChartObjects($Count).Chart.ChartStyle)"
    }
    $wb.Sheets(1).Activate()
    $wb.SaveAs("$Out\chart-styles.xlsx", 51)
    $wb.Close($false)

    $wb = Book
    $s = $wb.Sheets(1); $s.Name = 'Sales'
    Fill $s
    $shape = $s.Shapes.AddChart2(-1, 51, 300, 10, 360, 220)
    $shape.Name = 'Kept'
    $ch = $shape.Chart
    $ch.SetSourceData($s.Range('A1:D5'), 2)
    $ch.SeriesCollection(2).Format.Fill.ForeColor.RGB = 0x0000FF   # FF0000
    $ch.SeriesCollection(1).Points(2).Format.Fill.ForeColor.RGB = 0x50B000   # 00B050
    $ch.ChartStyle = 209
    $ch.ChartColor = 12
    $ch.ChartStyle = 205
    foreach ($ser in $ch.SeriesCollection()) {
        '{0}: fill {1:X6}' -f $ser.Name, $ser.Format.Fill.ForeColor.RGB
    }
    'Feb North: fill {0:X6}' -f $ch.SeriesCollection(1).Points(2).Format.Fill.ForeColor.RGB
    "Kept: ChartStyle $($ch.ChartStyle) ChartColor $($ch.ChartColor)"
    if ($Images) { $null = $ch.Export("$Images\Kept.png") }
    $wb.SaveAs("$Fixtures\chart-styles-kept.xlsx", 51)
    $wb.Close($false)
} finally {
    $x.Quit()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x)
}
