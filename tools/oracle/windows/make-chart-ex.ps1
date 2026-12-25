# Has Excel for Windows make the charts zcel reads, draws and writes its
# waterfall, funnel, histogram, Pareto, box and whisker, treemap and
# sunburst charts after:
#
#   pwsh tools/oracle/windows/make-chart-ex.ps1 [-Images dir]
#
# chart-ex.xlsx (in crates/zcel_io/tests/fixtures/excel-oracle) has a
# sheet for each variant below: its data from A1 and one chart, of which
# the options are set as Excel's Format pane sets them. With -Images each
# chart is exported as a PNG there, which stays out of the repository.
# Excel ignores the bins its object model is given and has no property for
# a box's mean line, so those are written into the parts, and Excel opens
# and saves the file again. -Only Waterfall,Funnel,Histogram,BoxWhisker,
# Treemap,Sunburst makes the file zcel_io takes the style of each kind from
# (crates/zcel_io/src/package/chart_parts/chart-ex.xlsx).
# Scrub with scrub.py before committing. PowerShell 7 and a desktop Excel,
# which is shown while it runs: it draws these charts only then.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Images,
    [string[]] $Only,
    [string] $Theme = "$env:ProgramFiles\Microsoft Office\root\Document Themes 16\Office 2013 - 2022 Theme.thmx"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
New-Item -ItemType Directory -Force $Out | Out-Null
if ($Images) { New-Item -ItemType Directory -Force $Images | Out-Null }

# One column of numbers under a heading.
function Column([double[]] $values, $head = 'Score') { , (@(, @($head)) + @($values | ForEach-Object { , @($_) })) }
$flow = @(@('Item', 'Amount'), @('Start', 100), @('Sales', 40), @('Costs', -30), @('Tax', -20), @('Net', 90))
$deep = @(@('Item', 'Amount'), @('One', 20), @('Two', -55), @('Three', -12.5), @('Four', 80), @('Five', 5), @('Six', -60))
$stage = @(@('Stage', 'People'), @('Seen', 500), @('Asked', 320), @('Tried', 180), @('Bought', 90), @('Kept', 60))
$scores = Column (12, 15, 18, 21, 22, 24, 25, 27, 28, 29, 31, 33, 34, 36, 38, 41, 44, 47, 52, 60)
$small = Column (0.12, 0.5, 0.33, 0.71, 0.48, 0.92, 0.41, 0.55, 0.62, 0.37, 0.44)
$large = Column (1..60 | ForEach-Object { [math]::Round(1000 + 400 * [math]::Sin($_ * 1.7) + 7 * $_) })
$skew = Column (1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 3, 4, 4, 5, 5, 6, 7, 9, 12, 17, 25, 38, 60)
$minus = Column (-14.2, -9, -7.5, -3, -1, 0, 2.5, 4, 4, 6, 11, 13.7, 15)
$why = @(@('Reason', 'Count'), @('Late', 12), @('Wrong', 30), @('Broken', 45), @('Lost', 8), @('Other', 5))
$again = @(@('Reason', 'Count'), @('Late', 12), @('Wrong', 30), @('Late', 25), @('Lost', 8), @('Wrong', 9), @('Other', 8))
$box = @(, @('Group', 'North', 'South'))
$n = 0
foreach ($g in 'A', 'B') { foreach ($i in 1..9) { $n++; $box += , @($g, (10 + 3 * $i + ($n % 4)), (20 + 2 * $i * ($n % 3 + 1))) } }
$box += , @('A', 95, 12)
$even = Column (3, 4, 4, 5, 7, 8, 10, 12, 13, 30)
$tree = @(@('Region', 'Country', 'City', 'Sales'), @('Europe', 'France', 'Paris', 40), @('Europe', 'France', 'Lyon', 18),
    @('Europe', 'Spain', 'Madrid', 25), @('Asia', 'Japan', 'Tokyo', 52), @('Asia', 'Japan', 'Osaka', 21),
    @('Asia', 'India', 'Delhi', 30), @('Africa', 'Egypt', 'Cairo', 16), @('Africa', 'Kenya', 'Nairobi', 9))
$gaps = @(@('Region', 'Country', 'City', 'Sales'), @('Europe', 'France', 'Paris', 40), @('', '', 'Lyon', 18),
    @('', 'Spain', '', 25), @('Asia', 'Japan', 'Tokyo', 52), @('', '', 'Osaka', 21), @('', 'India', '', 30), @('Africa', '', '', 16))
$flat = @(@('Fruit', 'Tons'), @('Apple', 60), @('Pear', 44), @('Plum', 31), @('Fig', 22), @('Kiwi', 17), @('Lime', 13),
    @('Date', 9), @('Quince', 6), @('Medlar', 4), @('Sloe', 2))
$two = @(@('Kind', 'Name', 'Tons'), @('Tree', 'Apple', 60), @('Tree', 'Pear', 44), @('Tree', 'Plum', 31), @('Bush', 'Currant', 22),
    @('Bush', 'Gooseberry', 17), @('Vine', 'Grape', 73), @('Vine', 'Kiwi', 13), @('Low', 'Strawberry', 39), @('Low', 'Cranberry', 6), @('Bush', 'Blueberry', 28))

# Each variant: its type (XlChartType), its data, its size in points and
# what is set on its chart.
$variants = [ordered]@{
    Waterfall        = @(119, $flow, 480, 288, {})
    WaterfallTotals  = @(119, $flow, 360, 216, { param($c) $c.FullSeriesCollection(1).Points(1).IsTotal = $true; $c.FullSeriesCollection(1).Points(5).IsTotal = $true })
    WaterfallDeep    = @(119, $deep, 480, 288, {})
    Funnel           = @(123, $stage, 480, 288, {})
    FunnelSmall      = @(123, $flat, 300, 200, {})
    Histogram        = @(118, $scores, 480, 288, {})
    HistogramSmall   = @(118, $small, 360, 216, {})
    HistogramLarge   = @(118, $large, 480, 288, {})
    HistogramSkew    = @(118, $skew, 480, 288, {})
    HistogramMinus   = @(118, $minus, 480, 288, {})
    HistogramWidth   = @(118, $scores, 480, 288, {})
    HistogramCount   = @(118, $scores, 480, 288, {})
    HistogramEnds    = @(118, $scores, 480, 288, {})
    Pareto           = @(122, $why, 480, 288, {})
    ParetoAgain      = @(122, $again, 360, 216, {})
    ParetoNumbers    = @(122, $scores, 360, 216, {})
    BoxWhisker       = @(121, $box, 480, 288, {})
    BoxInclusive     = @(121, $box, 480, 288, { param($c) foreach ($i in 1, 2) { $s = $c.FullSeriesCollection($i); $s.QuartileCalculationInclusiveMedian = $true; } })
    BoxPlain         = @(121, $even, 360, 216, {})
    Treemap          = @(117, $tree, 480, 288, {})
    TreemapBanner    = @(117, $two, 480, 288, { param($c) $c.FullSeriesCollection(1).ParentDataLabelOption = 1 })
    TreemapNone      = @(117, $two, 360, 260, { param($c) $c.FullSeriesCollection(1).ParentDataLabelOption = 0 })
    TreemapFlat      = @(117, $flat, 480, 288, {})
    TreemapGaps      = @(117, $gaps, 300, 300, {})
    Sunburst         = @(120, $tree, 480, 288, {})
    SunburstGaps     = @(120, $gaps, 300, 300, {})
    SunburstFlat     = @(120, $flat, 360, 216, {})
}
$x = Start-OwnExcel -Seconds 900
try {
    Show-OwnExcel $x
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $wb.ApplyTheme($Theme)
    $sheets = 0
    $made = @()
    foreach ($name in $variants.Keys) {
        if ($Only -and $name -notin $Only) { continue }
        $type, $rows, $w, $h, $set = $variants[$name]
        $s = if (-not $sheets++) { $wb.Sheets(1) } else { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
        $s.Name = $name
        $s.Activate()
        $cols = 1
        for ($r = 0; $r -lt $rows.Count; $r++) {
            $row = @($rows[$r])
            $cols = [math]::Max($cols, $row.Count)
            for ($c = 0; $c -lt $row.Count; $c++) { $s.Cells($r + 1, $c + 1).Formula = [string]$row[$c] }
        }
        $null = $s.Range($s.Cells(1, 1), $s.Cells($rows.Count, $cols)).Select()
        $shape = $s.Shapes.AddChart2(-1, $type, 330, 10, $w, $h)
        $shape.Name = $name
        Start-Sleep -Milliseconds 700
        try { & $set $shape.Chart } catch { "${name}: $($_.Exception.Message)" }
        $null = $s.Range('A1').Select()
        Start-Sleep -Milliseconds 700
        "${name}: style $($shape.Chart.ChartStyle)"
        $made += $name
    }
    $wb.Sheets(1).Activate()
    $file = "$Out\chart-ex.xlsx"
    $wb.RemovePersonalInformation = $true
    $wb.SaveAs($file, 51)
    $wb.Close($false)
    # What only the parts can be given, by the variant it is for.
    $plain = '<cx:binning intervalClosed="r" />'
    $written = @{
        HistogramWidth = @($plain, '<cx:binning intervalClosed="r"><cx:binSize val="7.5"/></cx:binning>')
        HistogramCount = @($plain, '<cx:binning intervalClosed="r"><cx:binCount val="6"/></cx:binning>')
        HistogramEnds  = @($plain, '<cx:binning intervalClosed="r" underflow="20" overflow="50"><cx:binSize val="10"/></cx:binning>')
        HistogramMinus = @($plain, '<cx:binning intervalClosed="l"/>')
        BoxInclusive   = @('meanLine="0" meanMarker="1" nonoutliers="0"', 'meanLine="1" meanMarker="1" nonoutliers="1"')
    }
    $zip = [IO.Compression.ZipFile]::Open($file, 'Update')
    for ($i = 0; $i -lt $made.Count; $i++) {
        $change = $written[$made[$i]]
        if (-not $change) { continue }
        $entry = $zip.GetEntry("xl/charts/chartEx$($i + 1).xml")
        $reader = [IO.StreamReader]::new($entry.Open())
        $xml = $reader.ReadToEnd()
        $reader.Dispose()
        if (-not $xml.Contains($change[0])) { throw "$($made[$i]): nothing to change" }
        $entry.Delete()
        $writer = [IO.StreamWriter]::new($zip.CreateEntry("xl/charts/chartEx$($i + 1).xml").Open())
        $writer.Write($xml.Replace($change[0], $change[1]))
        $writer.Dispose()
    }
    $zip.Dispose()
    $wb = $x.Workbooks.Open($file)
    foreach ($s in $wb.Sheets) {
        $s.Activate()
        Start-Sleep -Milliseconds 700
        if ($Images) { $null = $s.ChartObjects(1).Chart.Export("$Images\$($s.Name).png") }
    }
    $wb.Sheets(1).Activate()
    $wb.Save()
} finally { Stop-OwnExcel $x }
