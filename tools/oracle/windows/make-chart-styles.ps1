# Has Excel for Windows make the chart styles zcel's Edit Chart offers,
# picked from Excel's own Chart Styles gallery (Chart Design tab, driven
# through UI Automation, so Excel is shown while it runs):
#
#   pwsh tools/oracle/windows/make-chart-styles.ps1 [-Images dir]
#
# chart-styles.xlsx (in crates/zcel_io/src/package/chart_parts, which
# zcel builds in and its tests read) has a sheet for each kind zcel makes
# (Column, Bar, Line, Pie, Area, Scatter): the same data and, for each
# style of the kind's gallery, a chart of the kind made by AddChart2 and
# given that style from the gallery, named for the style's place in the
# gallery and its number (Chart.ChartStyle), "Column 4 (205)". Every
# chart is in the Office 2013 - 2022 theme a new zcel book has. What it
# prints is each gallery's styles by number.
#
# chart-styles-gallery-src.xlsx and chart-styles-gallery.xlsx (in
# tests/fixtures/excel-oracle) have a column chart whose South series and
# Feb column were coloured by hand, in Colorful Palette 3 (ChartColor 12),
# before and after Style 5 was picked from the gallery. COM's ChartStyle
# keeps such colours; the gallery does not, which this prints.
#
# With -Images each chart is exported as a PNG there (Chart.Export).
# Scrub with scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\src\package\chart_parts",
    [string] $Fixtures = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Images,
    [string] $Theme = "$env:ProgramFiles\Microsoft Office\root\Document Themes 16\Office 2013 - 2022 Theme.thmx"
)
$Out = [IO.Path]::GetFullPath($Out)
$Fixtures = [IO.Path]::GetFullPath($Fixtures)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$TS = [System.Windows.Automation.TreeScope]
$CT = [System.Windows.Automation.ControlType]
$Select = [System.Windows.Automation.SelectionItemPattern]::Pattern
if ($Images) { New-Item -ItemType Directory -Force $Images | Out-Null }
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
$x.Visible = $true
try {
    $root = $A::FromHandle([IntPtr]$x.Hwnd)
    function Find($name, $type) {
        $c = New-Object System.Windows.Automation.AndCondition(
            (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)),
            (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $type)))
        $root.FindFirst($TS::Descendants, $c)
    }
    # Picks gallery item `n` ("Style n") for the chart of `shape`; false
    # when the gallery has no such item.
    function Pick($shape, $n) {
        $shape.Select() | Out-Null
        Start-Sleep -Milliseconds 500
        $tab = Find 'Chart Design' $CT::TabItem
        $tab.GetCurrentPattern($Select).Select()
        Start-Sleep -Milliseconds 500
        $item = Find "Style $n" $CT::ListItem
        if (-not $item) { return $false }
        $item.GetCurrentPattern($Select).Select()
        Start-Sleep -Milliseconds 500
        $true
    }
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
        $s.Activate()
        Fill $s
        $range = if ($kind -eq 'Pie') { 'A1:B5' } else { 'A1:D5' }
        $ids = @()
        for ($n = 1; ; $n++) {
            $shape = $s.Shapes.AddChart2(-1, $kinds[$kind], 300, 10 + 230 * ($n - 1), 360, 220)
            $ch = $shape.Chart
            $ch.SetSourceData($s.Range($range), 2)
            if (-not (Pick $shape $n)) { $shape.Delete(); break }
            $style = $ch.ChartStyle
            $shape.Name = "$kind $n ($style)"
            $ids += $style
            if ($Images) { $null = $ch.Export("$Images\$kind-$n-$style.png") }
        }
        "${kind}: $($ids -join ',')"
    }
    $wb.Sheets(1).Activate()
    $null = $wb.Sheets(1).Range('A1').Select()
    $wb.SaveAs("$Out\chart-styles.xlsx", 51)
    $wb.Close($false)

    $wb = Book
    $s = $wb.Sheets(1); $s.Name = 'Sales'
    Fill $s
    $shape = $s.Shapes.AddChart2(-1, 51, 300, 10, 360, 220)
    $shape.Name = 'Coloured'
    $ch = $shape.Chart
    $ch.SetSourceData($s.Range('A1:D5'), 2)
    $ch.ChartColor = 12
    $ch.SeriesCollection(2).Format.Fill.ForeColor.RGB = 0x0000FF   # FF0000
    $ch.SeriesCollection(1).Points(2).Format.Fill.ForeColor.RGB = 0x50B000   # 00B050
    function Colours($what) {
        $series = foreach ($ser in $ch.SeriesCollection()) {
            $c = $ser.Format.Fill.ForeColor.RGB
            '{0} {1:X2}{2:X2}{3:X2}' -f $ser.Name, ($c -band 0xFF), (($c -shr 8) -band 0xFF), ($c -shr 16)
        }
        $c = $ch.SeriesCollection(1).Points(2).Format.Fill.ForeColor.RGB
        $feb = '{0:X2}{1:X2}{2:X2}' -f ($c -band 0xFF), (($c -shr 8) -band 0xFF), ($c -shr 16)
        "${what}: ChartStyle $($ch.ChartStyle), ChartColor $($ch.ChartColor); $($series -join ', '); Feb North $feb"
    }
    Colours 'Before'
    $null = $s.Range('A1').Select()
    $wb.SaveAs("$Fixtures\chart-styles-gallery-src.xlsx", 51)
    $null = Pick $shape 5
    Colours 'Style 5 from the gallery'
    if ($Images) { $null = $ch.Export("$Images\gallery.png") }
    $null = $s.Range('A1').Select()
    $wb.SaveAs("$Fixtures\chart-styles-gallery.xlsx", 51)
    $wb.Close($false)
} finally {
    $x.Quit()
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x)
}
