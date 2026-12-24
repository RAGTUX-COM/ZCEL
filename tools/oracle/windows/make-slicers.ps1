# Has Excel for Windows make slicers on a table and on PivotTables and save
# them, chosen in and set in several ways:
#
#   pwsh tools/oracle/windows/make-slicers.ps1 [-Out dir]
#
#   slicers-table.xlsx     a table with slicers of two columns, North alone
#                          chosen in one and Q1 left out in the other
#   slicers-pivot.xlsx     two PivotTables on one cache: a slicer of both, one
#                          of the first alone, the same items chosen
#   slicers-settings.xlsx  the same with each slicer set another way: columns,
#                          button height, style, no header, a caption, sorted
#                          downwards, items with no data in place or hidden
#   slicers-apart.xlsx     the same with a slicer connected to no table
#   slicers-timeline.xlsx  the same with a timeline, February to June 2024
#                          chosen
#   slicers-timelines.xlsx two timelines of one cache, on both PivotTables,
#                          one set another way, and the dates before March
#                          2024 filtered
#
# and read back, for files of zcel's or its own, what each slicer shows:
#
#   pwsh tools/oracle/windows/make-slicers.ps1 -Read file.xlsx, ...
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, which
# crates/zcel_io/tests/slicers.rs reads. Scrub the files with scrub.py before
# committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string[]] $Read
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

# Excel rejects calls while it is busy; retry.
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

# What every slicer of a workbook is and shows.
function Show($wb) {
    foreach ($c in @($wb.SlicerCaches)) {
        $on = if ($c.List) { "table $($c.ListObject.Name)" } else { "tables $((@($c.PivotTables) | ForEach-Object Name) -join ',')" }
        "  $($c.Name) of $($c.SourceName) on $on, sort $($c.SortItems), cross $($c.CrossFilterType), missing $($c.ShowAllItems)"
        if ($c.SlicerCacheType -ne 2) {
            $items = foreach ($i in @($c.SlicerItems)) { "$(if ($i.Selected) { '+' } else { '-' })$($i.Name)$(if (-not $i.HasData) { '~' })" }
            "    $($items -join ' ')"
        }
        if ($c.SlicerCacheType -eq 2) {
            $state = $c.TimelineState
            $days = try { "$(([datetime]$state.StartDate).ToString('yyyy-MM-dd')) to $(([datetime]$state.EndDate).ToString('yyyy-MM-dd'))" } catch { 'none' }
            "    filter $($state.FilterType), one run $($state.SingleRangeFilterState), days $days"
            foreach ($s in @($c.Slicers)) {
                $view = $s.TimelineViewState
                "    $($s.Name) '$($s.Caption)' on $($s.Parent.Name) at $([int]$s.Left),$([int]$s.Top) $([int]$s.Width)x$([int]$s.Height), level $($view.Level), header $($view.ShowHeader), label $($view.ShowSelectionLabel), levels $($view.ShowTimeLevel), bar $($view.ShowHorizontalScrollbar), $($s.Style.Name)"
            }
            continue
        }
        foreach ($s in @($c.Slicers)) {
            "    $($s.Name) '$($s.Caption)' on $($s.Parent.Name) at $([int]$s.Left),$([int]$s.Top) $([int]$s.Width)x$([int]$s.Height), $($s.NumberOfColumns) columns, buttons $([math]::Round($s.RowHeight, 1)), $($s.Style.Name), header $($s.DisplayHeader), locked $($s.DisableMoveResizeUI)"
        }
    }
    foreach ($ws in @($wb.Worksheets)) {
        foreach ($lo in @($ws.ListObjects)) {
            $rows = $lo.DataBodyRange.Rows | Where-Object { -not $_.Hidden } | ForEach-Object Row
            "  table $($lo.Name) shows rows $($rows -join ' ')"
        }
        foreach ($pt in @($ws.PivotTables())) {
            $cells = foreach ($cell in $pt.TableRange1.Cells) { $cell.Text }
            "  PivotTable $($pt.Name): $($cells -join '|')"
        }
    }
}

$Rows = @(
    @('Region', 'Product', 'Quarter', 'Units', 'Amount', 'When'),
    @('North', 'Apples', 'Q1', 4, 120, 45306), @('North', 'Pears', 'Q2', 7, 80, 45351),
    @('South', 'Apples', 'Q1', 2, 95, 45383), @('South', 'Figs', 'Q3', 9, 40, 45440),
    @('East', 'Pears', 'Q4', 12, 150, 45589), @('East', 'Apples', 'Q2', 3, 60, 45414),
    @('West', 'Figs', 'Q1', 5, 70, 45672), @('West', 'Pears', 'Q3', 8, 110, 45853),
    @('North', 'Apples', 'Q4', 1, 30, 45992), @('South', 'Pears', '', 6, 25, 45700)
)
function Fill($ws) {
    for ($r = 0; $r -lt $Rows.Count; $r++) {
        for ($c = 0; $c -lt 6; $c++) {
            $v = [string]$Rows[$r][$c]
            if ($v) { Busy { $ws.Cells.Item($r + 1, $c + 1).Formula = $v } }
        }
    }
    Busy { $ws.Range('F2:F11').NumberFormat = 'm/d/yyyy' }
}
function Choose($regions, $quarters) {
    foreach ($n in 'South', 'East', 'West') { Busy { $regions.SlicerItems.Item($n).Selected = $false } }
    Busy { $quarters.SlicerItems.Item('Q1').Selected = $false }
}
$None = [Type]::Missing

$x = Start-OwnExcel -Seconds 400
try {
    if ($Read) {
        foreach ($file in $Read) {
            $wb = Busy { $x.Workbooks.Open([IO.Path]::GetFullPath($file), 0, $true) }
            [IO.Path]::GetFileName($file)
            Show $wb
            Busy { $wb.Close($false) }
        }
        return
    }
    $Out = [IO.Path]::GetFullPath($Out)
    $wb = Busy { $x.Workbooks.Add() }
    $wb.RemovePersonalInformation = $true
    $ws = $wb.Worksheets.Item(1); $ws.Name = 'List'
    Fill $ws
    $table = $ws.ListObjects.Add(1, $ws.Range('A1:F11'), $null, 1); $table.Name = 'Sales'
    $regions = $wb.SlicerCaches.Add2($table, 'Region')
    [void]$regions.Slicers.Add($ws, $None, 'Region', 'Region', 10, 450, 144, 187)
    $quarters = $wb.SlicerCaches.Add2($table, 'Quarter')
    [void]$quarters.Slicers.Add($ws, $None, 'Quarter', 'Quarter', 10, 610, 144, 187)
    Choose $regions $quarters
    $wb.SaveAs("$Out\slicers-table.xlsx", 51)
    'slicers-table.xlsx'; Show $wb
    Busy { $wb.Close($false) }

    $wb = Busy { $x.Workbooks.Add() }
    $wb.RemovePersonalInformation = $true
    $ws = $wb.Worksheets.Item(1); $ws.Name = 'Data'
    Fill $ws
    $cache = $wb.PivotCaches().Create(1, 'Data!R1C1:R11C6', 6)
    $ps = $wb.Worksheets.Add(); $ps.Name = 'Pivot'
    $one = $cache.CreatePivotTable('Pivot!R3C1', 'One', $true, 6)
    $one.PivotFields('Region').Orientation = 1
    [void]$one.AddDataField($one.PivotFields('Amount'), 'Sum of Amount', -4157)
    $two = $cache.CreatePivotTable('Pivot!R3C5', 'Two', $true, 6)
    $two.PivotFields('Product').Orientation = 1
    [void]$two.AddDataField($two.PivotFields('Units'), 'Sum of Units', -4157)
    $regions = $wb.SlicerCaches.Add2($one, 'Region')
    $region = $regions.Slicers.Add($ps, $None, 'Region', 'Region', 10, 450, 144, 187)
    $quarters = $wb.SlicerCaches.Add2($one, 'Quarter')
    $quarter = $quarters.Slicers.Add($ps, $None, 'Quarter', 'Quarter', 10, 610, 144, 187)
    $regions.PivotTables.AddPivotTable($two)
    Choose $regions $quarters
    $wb.SaveAs("$Out\slicers-pivot.xlsx", 51)
    'slicers-pivot.xlsx'; Show $wb

    $region.NumberOfColumns = 2
    $region.RowHeight = 24
    $region.Style = 'SlicerStyleDark2'
    $region.Caption = 'Where'
    $region.DisableMoveResizeUI = $true
    $regions.SortItems = 3
    $regions.CrossFilterType = 3
    $quarter.DisplayHeader = $false
    $quarters.CrossFilterType = 1
    $quarters.ShowAllItems = $false
    $products = $wb.SlicerCaches.Add2($two, 'Product')
    [void]$products.Slicers.Add($ps, $None, 'Product', 'Product', 210, 450, 144, 150)
    $wb.SaveAs("$Out\slicers-settings.xlsx", 51)
    'slicers-settings.xlsx'; Show $wb

    foreach ($pt in $one, $two) { Busy { $regions.PivotTables.RemovePivotTable($pt) } }
    $wb.SaveAs("$Out\slicers-apart.xlsx", 51)
    'slicers-apart.xlsx'; Show $wb
    Busy { $wb.Close($false) }

    $wb = Busy { $x.Workbooks.Open("$Out\slicers-pivot.xlsx") }
    $wb.RemovePersonalInformation = $true
    $dates = $wb.SlicerCaches.Add2($wb.Worksheets.Item('Pivot').PivotTables('One'), 'When', 'Dates', 2)
    [void]$dates.Slicers.Add($wb.Worksheets.Item('Pivot'), $None, 'When', 'When', 210, 450, 300, 140)
    [void]$dates.TimelineState.SetFilterDateRange('2/1/2024', '6/30/2024')
    # Slicers follow a timeline at the next refresh only.
    [void]$wb.Worksheets.Item('Pivot').PivotTables('One').RefreshTable()
    $wb.SaveAs("$Out\slicers-timeline.xlsx", 51)
    'slicers-timeline.xlsx'; Show $wb

    $ps = $wb.Worksheets.Item('Pivot')
    $dates.PivotTables.AddPivotTable($ps.PivotTables('Two'))
    [void]$dates.TimelineState.SetFilterDateRange('1/1/2024', '12/31/2024')
    $other = $dates.Slicers.Add($ps, $None, 'When too', 'Sold', 360, 450, 320, 130)
    $other.TimelineViewState.Level = 1
    $other.TimelineViewState.ShowSelectionLabel = $false
    $other.TimelineViewState.ShowHorizontalScrollbar = $false
    $other.Style = 'TimeSlicerStyleDark2'
    $dates.ClearDateFilter()
    [void]$ps.PivotTables('One').PivotFields('When').PivotFilters.Add2(31, $None, '3/1/2024')
    [void]$ps.PivotTables('One').RefreshTable()
    $wb.SaveAs("$Out\slicers-timelines.xlsx", 51)
    'slicers-timelines.xlsx'; Show $wb
    Busy { $wb.Close($false) }
} finally {
    Stop-OwnExcel $x
}
