# Has Excel for Windows make the pivot tables that show what sorting and
# filtering fields does, each refreshed by Excel and saved:
#
#   pwsh tools/oracle/windows/make-pivot-filters.ps1 [-Out dir] [-Like name]
#
#   pivot-sort-*.xlsx     the corpus table with a field sorted by its
#                         labels and by a value field, up and down
#                         (PivotField.AutoSort), down and across, under
#                         another field, and by one line's values
#   pivot-filter2-*.xlsx  the corpus table with each kind of label, value
#                         and Top 10 filter (PivotFilters.Add2), alone, on
#                         two fields, twice on one, with ties, and with
#                         items picked by hand beside it
#   pivot-filter2-date-*  a table of dates with date filters
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, where
# `pivot_layouts_match_excel` in crates/zcel_io/tests/excel_oracle.rs
# refreshes each in zcel and compares.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Corpus = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus",
    # Only the tables whose name this regular expression finds.
    [string] $Like = '.'
)
$Out = [IO.Path]::GetFullPath($Out); $Corpus = [IO.Path]::GetFullPath($Corpus)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
New-Item -ItemType Directory -Force $Out | Out-Null
$x = Start-OwnExcel -Seconds 900

# Excel rejects calls while it is busy, or answers a property with nothing.
function Busy([scriptblock] $b) {
    for ($try = 0; $try -lt 100; $try++) {
        try { return & $b }
        catch {
            if ("$($_.Exception.Message)" -notmatch '0x80010001|0x8001010A|null-valued') { throw }
            Start-Sleep -Milliseconds 300
        }
    }
    throw 'Excel stayed busy'
}
$Work = Join-Path ([IO.Path]::GetTempPath()) "zcel-pivot-filters-$PID"
New-Item -ItemType Directory -Force $Work | Out-Null
Copy-Item "$Corpus\pivot.xlsx" "$Work\pivot.xlsx" -Force
function Corpus() {
    $wb = $null
    # An Excel just started may open nothing at first.
    for ($n = 0; $n -lt 20 -and -not $wb; $n++) {
        $wb = Busy { $x.Workbooks.Open("$Work\pivot.xlsx", 0, $true) }
        if (-not $wb) { Start-Sleep -Milliseconds 1500; $wb = $x.ActiveWorkbook }
    }
    $pt = Busy { $wb.Worksheets.Item('Pivot').PivotTables(1) }
    return $wb, $pt
}
# A table of dates, a year and a half of them, and an amount each.
function Dates() {
    $wb = Busy { $x.Workbooks.Add() }
    $ws = Busy { $wb.Worksheets.Item(1) }
    Busy { $ws.Name = 'Data' }
    $rows = @(@('When', 'Kind', 'Amount'),
        @(45235, 'a', 5), @(45306, 'b', 7), @(45322, 'a', 9),
        @(45323, 'b', 11), @(45351, 'a', 13), @(45383, 'b', 17),
        @(45473, 'a', 19), @(45474, 'b', 23), @(45657, 'a', 29),
        @(45658, 'b', 31))
    for ($r = 0; $r -lt $rows.Count; $r++) { for ($c = 0; $c -lt 3; $c++) { Busy { $ws.Cells.Item($r + 1, $c + 1).Formula = [string] $rows[$r][$c] } } }
    Busy { $ws.Range('A2:A11').NumberFormat = 'm/d/yyyy' }
    $pc = Busy { $wb.PivotCaches().Create(1, 'Data!R1C1:R11C3', 6) }
    $ps = Busy { $wb.Worksheets.Add() }
    Busy { $ps.Name = 'Pivot' }
    $pt = Busy { $pc.CreatePivotTable('Pivot!R3C1', 'Dates', $true, 6) }
    Busy { $pt.PivotFields('When').Orientation = 1 }
    Busy { $pt.AddDataField($pt.PivotFields('Amount'), 'Sum of Amount', -4157) } | Out-Null
    return $wb, $pt
}
function Place($pt, [string[]] $rows, [string[]] $cols) {
    foreach ($f in 'Region', 'Product', 'Quarter') { Busy { $pt.PivotFields($f).Orientation = 0 } }
    $n = 1
    foreach ($f in $rows) { Busy { $pt.PivotFields($f).Orientation = 1; $pt.PivotFields($f).Position = $n }; $n++ }
    $n = 1
    foreach ($f in $cols) { Busy { $pt.PivotFields($f).Orientation = 2; $pt.PivotFields($f).Position = $n }; $n++ }
}
function Order($pt, [string] $field, [int] $order, [string] $by) { Busy { $pt.PivotFields($field).AutoSort($order, $by) } }
$none = [Type]::Missing
function Narrow($pt, [string] $field, [int] $type, $data, $one, $two = $none) {
    $on = if ($data) { Busy { $pt.DataFields($data) } } else { $none }
    Busy { $pt.PivotFields($field).PivotFilters.Add2($type, $on, $one, $two) } | Out-Null
}
# Changes cells of the data and refreshes the table.
function Set-Data($cells) {
    foreach ($at in $cells.Keys) { Busy { $wb.Worksheets.Item('Data').Range($at).Formula = [string] $cells[$at] } }
    Busy { $pt.RefreshTable() } | Out-Null
}
function Units($pt) { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null }

$S = 'Sum of Amount'
$cases = [ordered]@{
    'sort-up'            = { Order $pt 'Region' 1 'Region' }
    'sort-down'          = { Order $pt 'Region' 2 'Region' }
    'sort-value-up'      = { Order $pt 'Region' 1 $S }
    'sort-value-down'    = { Order $pt 'Region' 2 $S }
    'sort-inner-down'    = { Order $pt 'Product' 2 $S }
    'sort-both'          = { Order $pt 'Region' 1 $S; Order $pt 'Product' 2 $S }
    'sort-cols-down'     = { Order $pt 'Quarter' 2 'Quarter' }
    'sort-cols-value'    = { Place $pt @('Region') @('Product'); Order $pt 'Product' 1 $S }
    'sort-line'          = { Busy { $pt.PivotFields('Region').AutoSort(2, $S, $pt.PivotColumnAxis.PivotLines(2), 1) } }
    'sort-line-inner'    = { Set-Data @{ C11 = 'Q2' }; Busy { $pt.PivotFields('Product').AutoSort(2, $S, $pt.PivotColumnAxis.PivotLines(2), 1) } }
    'sort-units'         = { Units $pt; Order $pt 'Product' 2 'Sum of Units' }
    'sort-share'         = { Busy { $pt.DataFields(1).Calculation = 6 }; Order $pt 'Region' 1 $S }
    'sort-line-up'       = { Busy { $pt.PivotFields('Region').AutoSort(1, $S, $pt.PivotColumnAxis.PivotLines(2), 1) } }
    'sort-blank-down'      = { Set-Data @{ C11 = 'Q2'; D7 = -60 }; Busy { $pt.PivotFields('Product').AutoSort(2, $S, $pt.PivotColumnAxis.PivotLines(2), 1) } }
    'sort-blank-up'        = { Set-Data @{ C11 = 'Q2'; D7 = -60 }; Busy { $pt.PivotFields('Product').AutoSort(1, $S, $pt.PivotColumnAxis.PivotLines(2), 1) } }
    'sort-running'       = { Busy { $pt.DataFields(1).Calculation = 5; $pt.DataFields(1).BaseField = 'Product' }; Order $pt 'Region' 2 $S; Order $pt 'Product' 2 $S }
    'sort-names'         = { Set-Data @{ B5 = ''; B9 = 'TRUE'; B10 = 12; B13 = 3 }; Busy { $pt.PivotFields('Product').PivotItems('Apples').Caption = 'Quinces' }; Order $pt 'Product' 2 'Product' }
    'sort-show-all'      = { Busy { $pt.PivotFields('Product').ShowAllItems = $true }; Order $pt 'Product' 1 $S }
    'sort-numbers'       = { Place $pt @() @(); Busy { $pt.PivotFields('Units').Orientation = 1 }; Order $pt 'Units' 2 'Units' }
    'filter2-equals'     = { Narrow $pt 'Product' 15 0 'pears' }
    'filter2-not'        = { Narrow $pt 'Product' 16 0 'Pears' }
    'filter2-begins'     = { Narrow $pt 'Product' 17 0 'a' }
    'filter2-not-begins' = { Narrow $pt 'Product' 18 0 'A' }
    'filter2-ends'       = { Narrow $pt 'Product' 19 0 's' }
    'filter2-not-ends'   = { Narrow $pt 'Region' 20 0 'th' }
    'filter2-contains'   = { Narrow $pt 'Region' 21 0 'o*t' }
    'filter2-not-contains' = { Narrow $pt 'Product' 22 0 'p?l' }
    'filter2-greater'    = { Narrow $pt 'Product' 23 0 'Figs' }
    'filter2-at-least'   = { Narrow $pt 'Product' 24 0 'Figs' }
    'filter2-less'       = { Narrow $pt 'Product' 25 0 'Figs' }
    'filter2-at-most'    = { Narrow $pt 'Product' 26 0 'Figs' }
    'filter2-between'    = { Narrow $pt 'Product' 27 0 'B' 'G' }
    'filter2-not-between' = { Narrow $pt 'Product' 28 0 'B' 'G' }
    'filter2-numbers'    = { Place $pt @() @(); Busy { $pt.PivotFields('Units').Orientation = 1 }; Narrow $pt 'Units' 27 0 '3' '9' }
    'filter2-as-text'    = { Place $pt @() @(); Busy { $pt.PivotFields('Units').Orientation = 1 }; Narrow $pt 'Units' 25 0 '3' }
    'filter2-value-eq'   = { Narrow $pt 'Region' 7 $S 155 }
    'filter2-value-not'  = { Narrow $pt 'Region' 8 $S 155 }
    'filter2-value-gt'   = { Narrow $pt 'Region' 9 $S 350 }
    'filter2-value-ge'   = { Narrow $pt 'Region' 10 $S 350 }
    'filter2-value-lt'   = { Narrow $pt 'Region' 11 $S 350 }
    'filter2-value-le'   = { Narrow $pt 'Region' 12 $S 350 }
    'filter2-value-between' = { Narrow $pt 'Region' 13 $S 200 400 }
    'filter2-value-not-between' = { Narrow $pt 'Region' 14 $S 200 400 }
    'filter2-value-inner' = { Narrow $pt 'Product' 9 $S 100 }
    'filter2-value-cols' = { Narrow $pt 'Quarter' 9 $S 400 }
    'filter2-value-units' = { Units $pt; Narrow $pt 'Product' 9 'Sum of Units' 9 }
    'filter2-top'        = { Narrow $pt 'Region' 1 $S 2 }
    'filter2-bottom'     = { Narrow $pt 'Region' 2 $S 1 }
    'filter2-top-inner'  = { Narrow $pt 'Product' 1 $S 1 }
    'filter2-top-percent' = { Narrow $pt 'Region' 3 $S 50 }
    'filter2-bottom-percent' = { Narrow $pt 'Region' 4 $S 40 }
    'filter2-top-sum'    = { Narrow $pt 'Region' 5 $S 500 }
    'filter2-bottom-sum' = { Narrow $pt 'Region' 6 $S 160 }
    'filter2-top-ties'   = { Set-Data @{ D7 = 375 }; Narrow $pt 'Region' 1 $S 1 }
    'filter2-top-sorted' = { Order $pt 'Region' 1 $S; Narrow $pt 'Region' 1 $S 2 }
    'filter2-two-fields' = { Narrow $pt 'Region' 1 $S 2; Narrow $pt 'Product' 16 0 'Figs' }
    'filter2-two-values' = { Narrow $pt 'Region' 1 $S 1; Narrow $pt 'Product' 9 $S 200 }
    'filter2-two-other'  = { Narrow $pt 'Product' 9 $S 200; Narrow $pt 'Region' 1 $S 1 }
    'filter2-two-raw'    = { Narrow $pt 'Region' 9 $S 345; Narrow $pt 'Product' 9 $S 100 }
    'filter2-two-raw-other' = { Narrow $pt 'Product' 9 $S 100; Narrow $pt 'Region' 9 $S 345 }
    'filter2-top-cols-empty' = { Place $pt @('Region') @(); Busy { $pt.PivotFields('Units').Orientation = 2 }; Narrow $pt 'Region' 2 $S 1 }
    'filter2-none-left'  = { Narrow $pt 'Region' 9 $S 5000 }
    'filter2-label-none' = { Narrow $pt 'Product' 15 0 'Plums' }
    'filter2-both-kinds' = { Busy { $pt.AllowMultipleFilters = $true }; Narrow $pt 'Product' 16 0 'Figs'; Narrow $pt 'Product' 1 $S 1 }
    'filter2-by-hand'    = { Busy { $pt.AllowMultipleFilters = $true }; Busy { $pt.PivotFields('Region').PivotItems('North').Visible = $false }; Narrow $pt 'Region' 1 $S 1 }
    'filter2-collapsed'  = { Busy { $pt.PivotFields('Region').PivotItems('North').ShowDetail = $false }; Narrow $pt 'Product' 16 0 'Figs' }
    'filter2-page'       = { Busy { $pt.PivotFields('Quarter').Orientation = 3 }; Busy { $pt.PivotFields('Quarter').CurrentPage = 'Q1' }; Narrow $pt 'Region' 1 $S 1 }
    'filter2-date-is'    = { Narrow $pt 'When' 29 0 '1/31/2024' }
    'filter2-date-not'   = { Narrow $pt 'When' 30 0 '1/31/2024' }
    'filter2-date-before' = { Narrow $pt 'When' 31 0 '2/1/2024' }
    'filter2-date-after' = { Narrow $pt 'When' 33 0 '2/1/2024' }
    'filter2-date-until' = { Narrow $pt 'When' 32 0 '2/1/2024' }
    'filter2-date-from'  = { Narrow $pt 'When' 34 0 '2/1/2024' }
    'filter2-date-between' = { Narrow $pt 'When' 35 0 '1/31/2024' '4/1/2024' }
    'filter2-date-not-between' = { Narrow $pt 'When' 36 0 '1/31/2024' '4/1/2024' }
    'filter2-date-quarter' = { Narrow $pt 'When' 53 0 $none }
    'filter2-date-january' = { Narrow $pt 'When' 57 0 $none }
}
try {
    foreach ($name in $cases.Keys | Where-Object { $_ -match $Like }) {
        $wb = $null
        try {
            if ($name -like 'filter2-date-*') { $wb, $pt = Dates } else { $wb, $pt = Corpus }
            . $cases[$name]
            Busy { $pt.RefreshTable() } | Out-Null
            Busy { $wb.SaveAs("$Out\pivot-$name.xlsx", 51) }
            "pivot-$name.xlsx: $(Busy { $pt.TableRange2.Address() })"
        } catch { "FAILED ${name}: $($_.Exception.Message)" }
        if ($wb) { Busy { $wb.Close($false) } }
    }
} finally {
    Stop-OwnExcel $x
    Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
}
