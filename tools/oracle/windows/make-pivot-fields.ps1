# Has Excel for Windows make the pivot tables that show what its filters
# on several items, "Show Values As", grouping and calculated fields and
# items do, each refreshed by Excel and saved:
#
#   pwsh tools/oracle/windows/make-pivot-fields.ps1 [-Out dir]
#
#   pivot-filter-multi*.xlsx  the corpus table with Product as a filter
#                             letting several items through (or one)
#   pivot-show-*.xlsx         the corpus table's Sum of Amount shown as each
#                             of Excel's calculations (DataField.Calculation,
#                             BaseField, BaseItem)
#   pivot-group-*.xlsx        dates grouped by years, quarters and months,
#                             by days seven at a time, numbers in ranges and
#                             items into a group of their own (Range.Group)
#   pivot-date-*.xlsx         dates left ungrouped, down the rows and across
#                             the top
#   pivot-calc-*.xlsx         calculated fields (CalculatedFields.Add), one
#                             naming another (pivot-calc-nested), and a
#                             calculated item (CalculatedItems.Add)
#   pivot-calc-item-*.xlsx    calculated items under subtotals, outside
#                             another field, naming another item, dividing
#                             by nothing, hiding the items they name, on the
#                             columns, counted, the largest, where the items
#                             named have no records, and off the table
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, where
# `pivot_layouts_match_excel` in crates/zcel_io/tests/excel_oracle.rs
# refreshes each table again in zcel and compares every cell.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Corpus = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus",
    # Which parts to make: filter, show, group, date, calc, nested, item.
    [string] $Parts = 'filter,show,group,date,calc,nested,item'
)
$Out = [IO.Path]::GetFullPath($Out); $Corpus = [IO.Path]::GetFullPath($Corpus)
$Want = $Parts -split ','
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false

# Excel rejects calls while it is busy (refreshing after an open); retry.
function Busy([scriptblock] $b) {
    for ($i = 0; $i -lt 100; $i++) {
        try { return & $b }
        catch {
            if ("$($_.Exception.Message)" -notmatch '0x80010001|0x8001010A') { throw }
            Start-Sleep -Milliseconds 300
        }
    }
    throw 'Excel stayed busy'
}
function Save($wb, $pt, [string] $name) {
    Busy { $pt.RefreshTable() } | Out-Null
    Busy { $wb.SaveAs("$Out\pivot-$name.xlsx", 51) }
    "pivot-$name.xlsx: $(Busy { $pt.TableRange2.Address() })"
    Busy { $wb.Close($false) }
}
# Opened from a copy of its own: another Excel may have the corpus open.
$Work = Join-Path ([IO.Path]::GetTempPath()) "zcel-pivot-fields-$PID"
New-Item -ItemType Directory -Force $Work | Out-Null
Copy-Item "$Corpus\pivot.xlsx" "$Work\pivot.xlsx" -Force
function Corpus() {
    $wb = Busy { $x.Workbooks.Open("$Work\pivot.xlsx", 0, $true) }
    if (-not $wb) { throw "Excel did not open $Work\pivot.xlsx" }
    $pt = Busy { $wb.Worksheets.Item('Pivot').PivotTables(1) }
    return $wb, $pt
}

try {
    # ---- Filters letting several items through -------------------------
    if ($Want -contains 'filter') { foreach ($v in @(
            @{ name = 'filter-multi'; hide = @('Figs') },
            @{ name = 'filter-multi-one'; hide = @('Apples', 'Figs') })) {
        $wb, $pt = Corpus
        $pf = Busy { $pt.PivotFields('Product') }
        Busy { $pf.Orientation = 3 }
        Busy { $pf.EnableMultiplePageItems = $true }
        foreach ($item in $v.hide) { Busy { $pf.PivotItems($item).Visible = $false } }
        Save $wb $pt $v.name
    } }

    # ---- Show Values As --------------------------------------------------
    # xlDifferenceFrom 2, xlPercentOf 3, xlPercentDifferenceFrom 4,
    # xlRunningTotal 5, xlPercentOfRow 6, xlPercentOfColumn 7,
    # xlPercentOfTotal 8, xlIndex 9, xlPercentOfParentRow 10,
    # xlPercentOfParentColumn 11, xlPercentOfParent 12,
    # xlPercentRunningTotal 13, xlRankAscending 14, xlRankDescending 15.
    $shows = [ordered]@{
        'show-total'       = @{ calc = 8 }
        'show-row'         = @{ calc = 6 }
        'show-col'         = @{ calc = 7 }
        'show-index'       = @{ calc = 9 }
        'show-of'          = @{ calc = 3; base = 'Quarter'; pick = 'Q1' }
        'show-of-region'   = @{ calc = 3; base = 'Region'; pick = 'South' }
        'show-of-prev'     = @{ calc = 3; base = 'Product'; pick = '(previous)' }
        'show-parent-row'  = @{ calc = 10 }
        'show-parent-col'  = @{ calc = 11 }
        'show-parent'      = @{ calc = 12; base = 'Region' }
        'show-diff'        = @{ calc = 2; base = 'Quarter'; pick = 'Q1' }
        'show-diff-next'   = @{ calc = 2; base = 'Product'; pick = '(next)' }
        'show-diff-region' = @{ calc = 2; base = 'Region'; pick = 'North' }
        'show-pctdiff'     = @{ calc = 4; base = 'Quarter'; pick = 'Q1' }
        'show-running'     = @{ calc = 5; base = 'Product' }
        'show-running-q'   = @{ calc = 5; base = 'Quarter' }
        'show-pctrunning'  = @{ calc = 13; base = 'Region' }
        'show-rank-asc'    = @{ calc = 14; base = 'Product' }
        'show-rank-desc'   = @{ calc = 15; base = 'Region' }
        # A second value field, the values across the top.
        'show-two'         = @{ calc = 7; units = $true }
    }
    if ($Want -contains 'show') { foreach ($name in $shows.Keys) {
        $v = $shows[$name]
        $wb, $pt = Corpus
        if ($v.units) {
            $df = Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) }
        } else {
            $df = Busy { $pt.DataFields(1) }
        }
        Busy { $df.Calculation = $v.calc }
        if ($v.base) { Busy { $df.BaseField = $v.base } }
        if ($v.pick) { Busy { $df.BaseItem = $v.pick } }
        Save $wb $pt $name
    } }

    # ---- Grouping --------------------------------------------------------
    # A book of its own: the corpus data with a column of dates, and one
    # pivot table of it.
    function Dated($rows, $cols) {
        $wb = Busy { $x.Workbooks.Add() }
        $ws = Busy { $wb.Worksheets.Item(1) }
        Busy { $ws.Name = 'Data' }
        $data = @(
            @('Region', 'Product', 'Quarter', 'Amount', 'Units', 'Date'),
            @('North', 'Apples', 'Q1', 120, 10, '2024-01-15'),
            @('North', 'Pears', 'Q1', 80, 7, '2024-02-20'),
            @('South', 'Apples', 'Q1', 95, 9, '2024-04-03'),
            @('South', 'Figs', 'Q2', 40, 3, '2024-05-28'),
            @('North', 'Apples', 'Q2', 150, 12, '2024-07-04'),
            @('East', 'Pears', 'Q2', 60, 5, '2024-08-19'),
            @('East', 'Apples', 'Q1', 70, 6, '2024-10-01'),
            @('South', 'Pears', 'Q2', 110, 8, '2024-12-24'),
            @('North', 'Figs', 'Q2', 30, 2, '2025-01-09'),
            @('East', 'Figs', 'Q1', 25, 2, '2025-03-14'),
            @('South', 'Apples', 'Q2', 105, 9, '2025-06-30'),
            @('North', 'Pears', 'Q2', 90, 8, '2025-11-11'))
        for ($r = 0; $r -lt $data.Count; $r++) {
            for ($c = 0; $c -lt 6; $c++) {
                $value = $data[$r][$c]
                if ($c -eq 5 -and $r -gt 0) {
                    $d = [datetime]::ParseExact($value, 'yyyy-MM-dd', $null)
                    Busy { $ws.Cells.Item($r + 1, 6).Formula = "=DATE($($d.Year),$($d.Month),$($d.Day))" }
                    Busy { $ws.Cells.Item($r + 1, 6).NumberFormat = 'm/d/yyyy' }
                } else {
                    Busy { $ws.Cells.Item($r + 1, $c + 1).Formula = [string]$value }
                }
            }
        }
        $ps = Busy { $wb.Worksheets.Add([Type]::Missing, $ws) }
        Busy { $ps.Name = 'Pivot' }
        $pc = Busy { $wb.PivotCaches().Create(1, 'Data!R1C1:R13C6', 6) }
        $pt = Busy { $pc.CreatePivotTable('Pivot!R3C1', 'Sales') }
        $n = 1
        foreach ($f in $rows) { Busy { $pt.PivotFields($f).Orientation = 1 }; Busy { $pt.PivotFields($f).Position = $n }; $n++ }
        foreach ($f in $cols) { Busy { $pt.PivotFields($f).Orientation = 2 } }
        Busy { $pt.AddDataField($pt.PivotFields('Amount'), 'Sum of Amount', -4157) } | Out-Null
        return $wb, $pt
    }
    $no = [Type]::Missing
    if ($Want -contains 'group') {
    # Seconds, minutes, hours, days, months, quarters, years.
    $wb, $pt = Dated @('Date') @()
    $cell = Busy { $pt.PivotFields('Date').DataRange.Cells(1) }
    Busy { $cell.Group($true, $true, $no, [object[]]@($false, $false, $false, $false, $true, $true, $true)) } | Out-Null
    Save $wb $pt 'group-months'
    $wb, $pt = Dated @('Date') @('Quarter')
    $cell = Busy { $pt.PivotFields('Date').DataRange.Cells(1) }
    Busy { $cell.Group($true, $true, $no, [object[]]@($false, $false, $false, $false, $false, $true, $true)) } | Out-Null
    Save $wb $pt 'group-quarters'
    $wb, $pt = Dated @('Date') @()
    $cell = Busy { $pt.PivotFields('Date').DataRange.Cells(1) }
    Busy { $cell.Group($true, $true, 60, [object[]]@($false, $false, $false, $true, $false, $false, $false)) } | Out-Null
    Save $wb $pt 'group-days'
    $wb, $pt = Dated @('Units') @('Quarter')
    $cell = Busy { $pt.PivotFields('Units').DataRange.Cells(1) }
    Busy { $cell.Group(1, 12, 4) } | Out-Null
    Save $wb $pt 'group-number'
    $wb, $pt = Dated @('Product') @('Quarter')
    $labels = Busy { $pt.PivotFields('Product').DataRange }
    $apples = $null; $pears = $null
    foreach ($c in $labels.Cells) { if ($c.Text -eq 'Apples') { $apples = $c }; if ($c.Text -eq 'Pears') { $pears = $c } }
    Busy { $x.Union($apples, $pears).Group() } | Out-Null
    Save $wb $pt 'group-items'
    }

    # ---- Dates left ungrouped -------------------------------------------
    # Down the rows, and across the top under Quarter.
    if ($Want -contains 'date') {
    $wb, $pt = Dated @('Date') @()
    Save $wb $pt 'date-rows'
    $wb, $pt = Dated @('Quarter', 'Date') @()
    Busy { $pt.PivotFields('Date').Orientation = 2 }
    Busy { $pt.PivotFields('Quarter').Orientation = 1 }
    Save $wb $pt 'date-cols'
    }

    # ---- Calculated fields and items ----------------------------------
    if ($Want -contains 'calc') {
    $wb, $pt = Corpus
    $cf = Busy { $pt.CalculatedFields().Add('Profit', '=Amount-Units*5', $true) }
    Busy { $pt.AddDataField($pt.PivotFields('Profit'), 'Sum of Profit', -4157) } | Out-Null
    Save $wb $pt 'calc-field'
    $wb, $pt = Corpus
    Busy { $pt.DataFields(1).Orientation = 0 }
    $cf = Busy { $pt.CalculatedFields().Add('Price', '=Amount/Units', $true) }
    Busy { $pt.AddDataField($pt.PivotFields('Price'), 'Sum of Price', -4157) } | Out-Null
    Save $wb $pt 'calc-ratio'
    $wb, $pt = Corpus
    Busy { $pt.PivotFields('Region').Orientation = 0 }
    Busy { $pt.PivotFields('Product').CalculatedItems().Add('Orchard', '=Apples+Pears', $true) } | Out-Null
    Save $wb $pt 'calc-item'
    }
    # A calculated field naming another.
    if ($Want -contains 'nested') {
    $wb, $pt = Corpus
    Busy { $pt.CalculatedFields().Add('Profit', '=Amount-Units*5', $true) } | Out-Null
    Busy { $pt.CalculatedFields().Add('Margin', '=Profit/Amount', $true) } | Out-Null
    Busy { $pt.AddDataField($pt.PivotFields('Margin'), 'Sum of Margin', -4157) } | Out-Null
    Save $wb $pt 'calc-nested'
    }

    # ---- Calculated items --------------------------------------------
    # Each a corpus table given items worked out from others.
    function Item($pt, [string] $field, [string] $name, [string] $formula) {
        Busy { $pt.PivotFields($field).CalculatedItems().Add($name, $formula, $true) } | Out-Null
    }
    if ($Want -contains 'item') {
    # Region outside Product: each region's subtotal takes in the item.
    $wb, $pt = Corpus
    Item $pt 'Product' 'Orchard' '=Apples+Pears'
    Save $wb $pt 'calc-item-sub'
    # Product outside Region: the item has a line for each region.
    $wb, $pt = Corpus
    Busy { $pt.PivotFields('Product').Position = 1 } | Out-Null
    Item $pt 'Product' 'Orchard' '=Apples+Pears'
    Save $wb $pt 'calc-item-outer'
    # A formula of constants and several items, and an item naming another.
    $wb, $pt = Corpus
    Busy { $pt.PivotFields('Region').Orientation = 0 }
    Item $pt 'Product' 'Mix' '=Apples*2-Figs/2'
    Item $pt 'Product' 'Half' '=Mix/2'
    Save $wb $pt 'calc-item-formula'
    # An item dividing by nothing in a column, and its total.
    $wb, $pt = Corpus
    Busy { $pt.PivotFields('Region').Orientation = 0 }
    Item $pt 'Product' 'Ratio' '=Apples/(Pears-80)'
    Save $wb $pt 'calc-item-error'
    # The items an item names hidden.
    $wb, $pt = Corpus
    Busy { $pt.PivotFields('Region').Orientation = 0 }
    Item $pt 'Product' 'Orchard' '=Apples+Pears'
    Busy { $pt.PivotFields('Product').PivotItems('Apples').Visible = $false }
    Busy { $pt.PivotFields('Product').PivotItems('Pears').Visible = $false }
    Save $wb $pt 'calc-item-hidden'
    # An item of the column field.
    $wb, $pt = Corpus
    Busy { $pt.PivotFields('Region').Orientation = 0 }
    Item $pt 'Quarter' 'Growth' '=Q2-Q1'
    Save $wb $pt 'calc-item-cols'
    # Counted and the largest, not summed. Excel takes Max, Min, Product and Count Numbers
    # too, but will not average (nor StdDev, Var) with calculated items:
    # "Unable to set the Function property".
    foreach ($v in @(@{ name = 'count'; f = -4112 }, @{ name = 'max'; f = -4136 })) {
        $wb, $pt = Corpus
        Busy { $pt.PivotFields('Region').Orientation = 0 }
        Item $pt 'Product' 'Orchard' '=Apples+Pears'
        Busy { $pt.DataFields(1).Function = $v.f }
        Save $wb $pt "calc-item-$($v.name)"
    }
    # Where the items an item names have no records: Product outside
    # Quarter, by region across the top, and filtered to North.
    foreach ($v in @(@{ name = 'empty'; region = 2 }, @{ name = 'filter'; region = 3 })) {
        $wb, $pt = Corpus
        Busy { $pt.PivotFields('Quarter').Orientation = 1 }
        Busy { $pt.PivotFields('Region').Orientation = $v.region }
        if ($v.region -eq 3) { Busy { $pt.PivotFields('Region').CurrentPage = 'North' } }
        Busy { $pt.PivotFields('Product').Position = 1 } | Out-Null
        Item $pt 'Product' 'Twice' '=Figs*2'
        Item $pt 'Product' 'Plus' '=Figs+10'
        Save $wb $pt "calc-item-$($v.name)"
    }
    # The field with the item taken off the table: the total takes it in.
    $wb, $pt = Corpus
    Busy { $pt.PivotFields('Region').Orientation = 0 }
    Item $pt 'Product' 'Orchard' '=Apples+Pears'
    Busy { $pt.PivotFields('Product').Orientation = 0 }
    Busy { $pt.PivotFields('Region').Orientation = 1 }
    Save $wb $pt 'calc-item-off'
    }
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
    Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
}
