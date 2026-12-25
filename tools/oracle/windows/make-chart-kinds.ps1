# Has Excel for Windows make the charts zcel writes its stacked, doughnut,
# lined scatter, radar, bubble, stock, surface and combination charts
# after, each in every style of its kind's gallery (picked from Excel's
# own Chart Styles gallery through UI Automation, so Excel is shown while
# it runs), as make-chart-styles.ps1 does for the plain kinds:
#
#   pwsh tools/oracle/windows/make-chart-kinds.ps1 [-Images dir]
#
# chart-kinds.xlsx (in crates/zcel_io/src/package/chart_parts, which zcel
# builds in and its tests read) has a sheet for each variant below, with
# its data and a chart for each style, named for its place in the gallery
# and its number. The volume stock charts stand for those without volume,
# and a clustered column and line on the secondary axis and a stacked
# area and clustered column for the combinations. What it prints is the
# style Excel makes each variant in (322 for stock charts and combinations,
# which are made of columns here) and its gallery's styles by number.
#
# With -Images the first chart of each variant is exported as a PNG there.
# Scrub with scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\src\package\chart_parts",
    [string] $Images,
    [string[]] $Only,
    [string] $Theme = "$env:ProgramFiles\Microsoft Office\root\Document Themes 16\Office 2013 - 2022 Theme.thmx"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$TS = [System.Windows.Automation.TreeScope]
$CT = [System.Windows.Automation.ControlType]
$Select = [System.Windows.Automation.SelectionItemPattern]::Pattern
if ($Images) { New-Item -ItemType Directory -Force $Images | Out-Null }

$sales = @(
    @('Month', 'North', 'South', 'West'),
    @('Jan', 10, 30, 12),
    @('Feb', 40, 25, 18),
    @('Mar', 25, 15, 30),
    @('Apr', 35, 20, 24)
)
$prices = @(
    @('Day', 'Volume', 'Open', 'High', 'Low', 'Close'),
    @('Mon', 100, 20, 30, 12, 24),
    @('Tue', 140, 24, 35, 18, 22),
    @('Wed', 90, 22, 40, 20, 38),
    @('Thu', 160, 38, 42, 24, 30)
)
$bubbles = @(
    @('Width', 'Height', 'Size'),
    @(1, 10, 5),
    @(2, 40, 9),
    @(3, 25, 2),
    @(4, 35, 6)
)
# Each variant: its type (XlChartType), its data and what it charts.
$variants = [ordered]@{
    StackedColumn  = @(52, $sales, 'A1:D5')
    StackedBar     = @(58, $sales, 'A1:D5')
    Doughnut       = @(-4120, $sales, 'A1:D5')
    ScatterLines   = @(75, $sales, 'A1:D5')
    ScatterMarkers = @(74, $sales, 'A1:D5')
    Radar          = @(-4151, $sales, 'A1:D5')
    RadarMarkers   = @(81, $sales, 'A1:D5')
    RadarFilled    = @(82, $sales, 'A1:D5')
    Bubble         = @(15, $bubbles, 'A1:C5')
    VolumeHlc      = @(90, $prices, 'A1:B5,D1:F5')
    VolumeOhlc     = @(91, $prices, 'A1:F5')
    Contour        = @(85, $sales, 'A1:D5')
    Wireframe      = @(86, $sales, 'A1:D5')
    ColumnLine     = @(51, $sales, 'A1:D5')
    AreaColumn     = @(51, $sales, 'A1:D5')
}
$x = Start-OwnExcel -Seconds 1500
try {
    Show-OwnExcel $x
    function Find($name, $type) {
        $c = New-Object System.Windows.Automation.AndCondition(
            (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)),
            (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $type)))
        $A::FromHandle([IntPtr]$x.Hwnd).FindFirst($TS::Descendants, $c)
    }
    # Picks gallery item `n` ("Style n") for the chart of `shape`; false
    # when the gallery has no such item.
    function Pick($shape, $n) {
        $shape.Select() | Out-Null
        $tab = $null
        for ($try = 0; -not $tab -and $try -lt 20; $try++) {
            Start-Sleep -Milliseconds 300
            $tab = Find 'Chart Design' $CT::TabItem
        }
        $tab.GetCurrentPattern($Select).Select()
        Start-Sleep -Milliseconds 400
        $item = Find "Style $n" $CT::ListItem
        if (-not $item) {
            Start-Sleep -Milliseconds 600
            $item = Find "Style $n" $CT::ListItem
        }
        if (-not $item) { return $false }
        $item.GetCurrentPattern($Select).Select()
        Start-Sleep -Milliseconds 400
        $true
    }
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $wb.ApplyTheme($Theme)
    $sheets = 0
    foreach ($kind in $variants.Keys) {
        if ($Only -and $kind -notin $Only) { continue }
        $type, $rows, $range = $variants[$kind]
        $s = if (-not $sheets++) { $wb.Sheets(1) } else { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
        $s.Name = $kind
        $s.Activate()
        for ($r = 0; $r -lt $rows.Count; $r++) {
            for ($c = 0; $c -lt $rows[$r].Count; $c++) { $s.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] }
        }
        $ids = @()
        $made = $null
        for ($n = 1; ; $n++) {
            # A stock chart is only made of the right number of series, so
            # it is made of columns that have it.
            $stock = $kind -like 'Volume*'
            $first = if ($stock) { 51 } else { $type }
            $shape = $s.Shapes.AddChart2(-1, $first, 400, 10 + 230 * ($n - 1), 360, 220)
            $ch = $shape.Chart
            $ch.SetSourceData($s.Range($range), 2)
            if ($stock) { $ch.ChartType = $type }
            if ($kind -eq 'ColumnLine') {
                $ch.SeriesCollection(3).ChartType = 4
                $ch.SeriesCollection(3).AxisGroup = 2
            }
            if ($kind -eq 'AreaColumn') { foreach ($i in 1, 2) { $ch.SeriesCollection($i).ChartType = 76 } }
            if (-not $made) { $made = $ch.ChartStyle }
            if (-not (Pick $shape $n)) { $shape.Delete(); break }
            $style = $ch.ChartStyle
            $shape.Name = "$kind $n ($style)"
            $ids += $style
            if ($Images -and $n -eq 1) { $null = $ch.Export("$Images\$kind.png") }
        }
        "${kind}: made $made; $($ids -join ',')"
    }
    $wb.Sheets(1).Activate()
    $null = $wb.Sheets(1).Range('A1').Select()
    $wb.SaveAs("$Out\chart-kinds.xlsx", 51)
} finally { Stop-OwnExcel $x }
