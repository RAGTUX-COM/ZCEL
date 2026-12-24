# Has Excel for Windows make PivotCharts and change their tables, and says
# what each chart has at every step (kind, title, buttons, series, their
# formulas and values):
#
#   pwsh tools/oracle/windows/make-pivot-charts.ps1 [-Out dir]
#
#   pivot-charts.xlsx            nine tables of one list, a chart of each:
#                                one series, several, levels on the axis,
#                                values across and down, coloured, without
#                                buttons, without fields
#   pivot-charts-changed.xlsx    the same after items were hidden, fields
#                                moved and taken off, and items collapsed
#   pivot-charts-collapsed.xlsx  a chart with an item of its axis collapsed,
#                                its sheet and table named so that they
#                                need quoting
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, which
# crates/zcel_io/tests/pivot_charts.rs reads. Run scrub.py on the files
# before committing them. A PivotChart is made with Shapes.AddChart2 and
# SetSourceData: PivotCaches.CreatePivotChart fails over COM.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle")
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
function Busy([scriptblock] $b) {
    for ($i = 0; $i -lt 100; $i++) {
        try { return & $b }
        catch {
            if ("$($_.Exception.Message)" -notmatch '0x80010001|0x8001010A|null-valued') { throw }
            Start-Sleep -Milliseconds 300
        }
    }
    throw 'Excel stayed busy'
}
$Rows = @(
    @('Region', 'Product', 'Quarter', 'Units', 'Amount'),
    @('North', 'Apples', 'Q1', 4, 120), @('North', 'Pears', 'Q2', 7, 80),
    @('South', 'Apples', 'Q1', 2, 95), @('South', 'Figs', 'Q3', 9, 40),
    @('East', 'Pears', 'Q4', 12, 150), @('East', 'Apples', 'Q2', 3, 60),
    @('West', 'Figs', 'Q1', 5, 70), @('West', 'Pears', 'Q3', 8, 110),
    @('North', 'Apples', 'Q4', 1, 30), @('South', 'Pears', 'Q4', 6, 25)
)
function ShowChart($n, $ch) {
    "$n type $($ch.ChartType) title $($ch.HasTitle) $(if ($ch.HasTitle) { $ch.ChartTitle.Text }) legend $($ch.HasLegend) style $($ch.ChartStyle) pivot $($ch.PivotLayout.PivotTable.Name) buttons all $($ch.ShowAllFieldButtons) rf $($ch.ShowReportFilterFieldButtons) leg $($ch.ShowLegendFieldButtons) ax $($ch.ShowAxisFieldButtons) val $($ch.ShowValueFieldButtons) expand $($ch.ShowExpandCollapseEntireFieldButtons)"
    foreach ($s in @($ch.FullSeriesCollection())) {
        "   $($s.Name) type $($s.ChartType) grp $($s.AxisGroup) | $($s.Formula) | x $(@($s.XValues) -join ',') | v $(@($s.Values) -join ',')"
    }
}
$x = Start-OwnExcel -Seconds 500
try {
    New-Item -ItemType Directory -Force $Out | Out-Null
    $wb = Busy { $x.Workbooks.Add() }
    $wb.RemovePersonalInformation = $true
    $ws = $wb.Worksheets.Item(1); $ws.Name = 'Data'
    for ($r = 0; $r -lt $Rows.Count; $r++) { for ($c = 0; $c -lt 5; $c++) { $v = [string]$Rows[$r][$c]; Busy { $ws.Cells.Item($r + 1, $c + 1).Formula = $v } } }
    $cache = $wb.PivotCaches().Create(1, 'Data!R1C1:R11C5', 6)
    $made = @{}
    function Table($name, $rf, $cf, $pf, $df) {
        $ps = $wb.Worksheets.Add([Type]::Missing, $wb.Worksheets.Item($wb.Worksheets.Count)); $ps.Name = $name
        $pt = $cache.CreatePivotTable("$name!R5C1", "T$name", $true, 6)
        foreach ($f in $pf) { $pt.PivotFields($f).Orientation = 3 }
        foreach ($f in $rf) { $pt.PivotFields($f).Orientation = 1 }
        foreach ($f in $cf) { $pt.PivotFields($f).Orientation = 2 }
        foreach ($f in $df) { [void]$pt.AddDataField($pt.PivotFields($f), "Sum of $f", -4157) }
        $pt
    }
    function Chart($name, $kind, $style) {
        $ps = $wb.Worksheets.Item($name)
        $pt = $ps.PivotTables("T$name")
        $sh = $ps.Shapes.AddChart2($style, $kind, 330, 10, 480, 290)
        $sh.Chart.SetSourceData($pt.TableRange1)
        $sh.Name = "Chart $name"
        $sh.Chart
    }
    $pt = Table 'Column' @('Region') @('Quarter') @('Product') @('Amount')
    $c = Chart 'Column' 51 201; ShowChart 'Column' $c
    $pt = Table 'Pie' @('Product') @() @() @('Units')
    $c = Chart 'Pie' 5 251; ShowChart 'Pie' $c
    $pt = Table 'Levels' @('Region', 'Product') @() @() @('Units', 'Amount')
    $c = Chart 'Levels' 4 227; ShowChart 'Levels' $c
    $pt = Table 'Both' @('Region', 'Product') @('Quarter') @() @('Units', 'Amount')
    $c = Chart 'Both' 58 201; ShowChart 'Both' $c
    $pt = Table 'Some' @('Region') @('Quarter') @('Product') @('Amount')
    $c = Chart 'Some' 52 201
    $c.ShowReportFilterFieldButtons = $false; $c.ShowValueFieldButtons = $false; $c.ShowExpandCollapseEntireFieldButtons = $true
    $c.FullSeriesCollection(1).Format.Fill.ForeColor.RGB = 255
    $c.FullSeriesCollection(2).HasDataLabels = $true
    ShowChart 'Some' $c
    $pt = Table 'None' @('Region', 'Product') @() @() @('Amount')
    $c = Chart 'None' 51 201; $c.ShowAllFieldButtons = $false; ShowChart 'None' $c
    $pt = Table 'OnRows' @('Region') @() @() @('Units', 'Amount')
    $pt.DataPivotField.Orientation = 1
    $c = Chart 'OnRows' 51 201; ShowChart 'OnRows' $c
    $pt = Table 'Tabular' @('Region', 'Product') @() @() @('Units')
    $pt.RowAxisLayout(1)
    $c = Chart 'Tabular' 51 201; ShowChart 'Tabular' $c
    $pt = Table 'Empty' @() @() @() @('Units')
    $c = Chart 'Empty' 51 201; ShowChart 'Empty' $c
    foreach ($k in -4169, 15, 88, 72, 119, 117, 83, -4151, -4120, 80, 81) {
        $c = $wb.Worksheets.Item('Tabular').ChartObjects(1).Chart
        try { $c.ChartType = $k; "kind $k accepted: $($c.ChartType)" } catch { "kind $k refused: $($_.Exception.Message)" }
    }
    $wb.Worksheets.Item('Tabular').ChartObjects(1).Chart.ChartType = 51
    $wb.SaveAs("$Out\pivot-charts.xlsx", 51)
    'after changes'
    $pt = $wb.Worksheets.Item('Column').PivotTables(1); $c = $wb.Worksheets.Item('Column').ChartObjects(1).Chart
    $pt.PivotFields('Region').PivotItems('North').Visible = $false; ShowChart 'North hidden' $c
    $pt.PivotFields('Quarter').PivotItems('Q3').Visible = $false; ShowChart 'Q3 hidden' $c
    $pt.PivotFields('Product').CurrentPage = 'Apples'; ShowChart 'Apples' $c
    $pt.ClearAllFilters(); $pt.PivotFields('Quarter').Orientation = 0; ShowChart 'no quarter' $c
    $pt.PivotFields('Product').Orientation = 2; ShowChart 'product across' $c
    $pt.PivotFields('Region').Orientation = 0; ShowChart 'no rows' $c
    $pt = $wb.Worksheets.Item('Some').PivotTables(1); $c = $wb.Worksheets.Item('Some').ChartObjects(1).Chart
    $pt.PivotFields('Quarter').PivotItems('Q1').Visible = $false; ShowChart 'some without Q1' $c
    $pt.PivotFields('Quarter').Orientation = 0; ShowChart 'some no quarter' $c
    "fill $($c.FullSeriesCollection(1).Format.Fill.ForeColor.RGB)"
    $pt.PivotFields('Quarter').Orientation = 2; ShowChart 'some quarter back' $c
    "fill $($c.FullSeriesCollection(1).Format.Fill.ForeColor.RGB)"
    $pt = $wb.Worksheets.Item('Levels').PivotTables(1); $c = $wb.Worksheets.Item('Levels').ChartObjects(1).Chart
    $pt.PivotFields('Region').PivotItems('North').ShowDetail = $false; ShowChart 'collapsed' $c
    $pt.ClearTable(); try { ShowChart 'cleared' $c } catch { "cleared: $_" }
    $wb.SaveAs("$Out\pivot-charts-changed.xlsx", 51)
    Busy { $wb.Close($false) }

    $wb = Busy { $x.Workbooks.Add() }
    $wb.RemovePersonalInformation = $true
    $ws = $wb.Worksheets.Item(1); $ws.Name = 'Data'
    for ($r = 0; $r -lt $Rows.Count; $r++) { for ($c = 0; $c -lt 5; $c++) { $v = [string]$Rows[$r][$c]; Busy { $ws.Cells.Item($r + 1, $c + 1).Formula = $v } } }
    $ps = $wb.Worksheets.Add(); $ps.Name = "My Pivot's"
    $cache = $wb.PivotCaches().Create(1, 'Data!R1C1:R11C5', 6)
    $pt = $cache.CreatePivotTable("'My Pivot''s'!R5C1", 'Pivot Table!1', $true, 6)
    $pt.PivotFields('Region').Orientation = 1; $pt.PivotFields('Product').Orientation = 1
    $pt.PivotFields('Quarter').Orientation = 2
    [void]$pt.AddDataField($pt.PivotFields('Amount'), 'Sum of Amount', -4157)
    $c = $ps.Shapes.AddChart2(201, 51, 300, 20).Chart
    $c.SetSourceData($pt.TableRange1)
    $pt.PivotFields('Region').PivotItems('North').ShowDetail = $false; ShowChart 'one collapsed' $c
    $wb.SaveAs("$Out\pivot-charts-collapsed.xlsx", 51)
    Busy { $wb.Close($false) }
} finally { Stop-OwnExcel $x }
