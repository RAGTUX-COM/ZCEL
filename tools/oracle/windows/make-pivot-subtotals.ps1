# Has Excel for Windows make the pivot tables that show what Field Settings
# does to a field, each refreshed by Excel and saved:
#
#   pwsh tools/oracle/windows/make-pivot-subtotals.ps1 [-Out dir] [-Like name]
#
#   pivot-subtotal-*.xlsx  the corpus table with a field's subtotals by
#                          functions chosen (PivotField.Subtotals), one and
#                          several, in each form, down and across, of an
#                          outer and of the innermost field, and with the
#                          value fields across, down and between
#   pivot-calc-subtotals-*.xlsx  a calculated field under a field whose
#                          subtotals are automatic or by functions chosen
#   pivot-newitems-*.xlsx  an item hidden by hand, then a new one in the
#                          data, with IncludeNewItemsInFilter on and off
#   pivot-break.xlsx       a page break after each item (LayoutPageBreak)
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
$Work = Join-Path ([IO.Path]::GetTempPath()) "zcel-pivot-subtotals-$PID"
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
function Place($pt, [string[]] $rows, [string[]] $cols) {
    foreach ($f in 'Region', 'Product', 'Quarter') { Busy { $pt.PivotFields($f).Orientation = 0 } }
    $n = 1
    foreach ($f in $rows) { Busy { $pt.PivotFields($f).Orientation = 1; $pt.PivotFields($f).Position = $n }; $n++ }
    $n = 1
    foreach ($f in $cols) { Busy { $pt.PivotFields($f).Orientation = 2; $pt.PivotFields($f).Position = $n }; $n++ }
}
# A calculated field `Rate`, summed in the values.
function Rate($pt, [string] $formula) {
    Busy { $pt.CalculatedFields().Add('Rate', $formula) } | Out-Null
    Busy { $pt.AddDataField($pt.PivotFields('Rate'), 'Total Rate', -4157) } | Out-Null
}
# The functions of a field's subtotals by their places in Subtotals: 2 Sum,
# 3 Count, 4 Average, 5 Max, 6 Min, 7 Product, 8 Count Numbers, 9 StdDev,
# 10 StdDevp, 11 Var, 12 Varp.
function Total($pt, [string] $field, [int[]] $which) {
    $f = Busy { $pt.PivotFields($field) }
    foreach ($n in $which) {
        Busy { [void] $f.GetType().InvokeMember('Subtotals', [Reflection.BindingFlags]::SetProperty, $null, $f, @($n, $true)) }
    }
}
function Second($pt) { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null }
function Add-Record($pt) {
    $ws = Busy { $wb.Worksheets.Item('Data') }
    $last = Busy { $ws.UsedRange.Rows.Count }
    $n = 1
    foreach ($v in 'Center', 'Apples', 'Q1', '33', '4') { Busy { $ws.Cells.Item($last + 1, $n).Formula = $v }; $n++ }
    Busy { $pt.SourceData = "Data!R1C1:R$($last + 1)C5" }
}
$cases = [ordered] @{
    'subtotal-one'          = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Region' 4 }
    'subtotal-one-bottom'   = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.SubtotalLocation(2) }; Total $pt 'Region' 5 }
    'subtotal-two'          = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Region' 2, 3 }
    'subtotal-outline'      = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.RowAxisLayout(2) }; Total $pt 'Region' 4, 6 }
    'subtotal-outline-one'  = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.RowAxisLayout(2) }; Total $pt 'Region' 6 }
    'subtotal-tabular'      = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.RowAxisLayout(1) }; Total $pt 'Region' 2, 5 }
    'subtotal-tabular-one'  = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.RowAxisLayout(1) }; Total $pt 'Region' 5 }
    'subtotal-all'          = { Place $pt 'Region', 'Product' @(); Total $pt 'Region' 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 }
    'subtotal-across'       = { Place $pt 'Product' 'Region', 'Quarter'; Total $pt 'Region' 2, 4 }
    'subtotal-across-one'   = { Place $pt 'Product' 'Region', 'Quarter'; Total $pt 'Region' 3 }
    'subtotal-inner'        = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Product' 2, 4 }
    'subtotal-inner-one'    = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Product' 5 }
    'subtotal-inner-both'   = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Region' 2, 3; Total $pt 'Product' 5 }
    'subtotal-inner-tabular' = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.RowAxisLayout(1) }; Total $pt 'Product' 2, 4 }
    'subtotal-inner-outline' = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.RowAxisLayout(2) }; Total $pt 'Product' 3 }
    'subtotal-inner-across' = { Place $pt 'Product' 'Region', 'Quarter'; Total $pt 'Quarter' 2, 4 }
    'subtotal-inner-three'  = { Place $pt @('Region', 'Product', 'Quarter') @(); Total $pt 'Quarter' 2 }
    'subtotal-alone'        = { Place $pt 'Region' 'Quarter'; Total $pt 'Region' 4 }
    'subtotal-three'        = { Place $pt @('Region', 'Product', 'Quarter') @(); Total $pt 'Region' 2, 3; Total $pt 'Product' 4, 5 }
    'subtotal-values'       = { Place $pt 'Region', 'Product' @(); Second $pt; Busy { $pt.ShowValuesRow = $false }; Total $pt 'Region' 2, 4 }
    'subtotal-values-down'  = { Place $pt 'Region', 'Product' 'Quarter'; Second $pt; Busy { $pt.DataPivotField.Orientation = 1 }; Total $pt 'Region' 2, 4 }
    'subtotal-values-down-one' = { Place $pt 'Region', 'Product' 'Quarter'; Second $pt; Busy { $pt.DataPivotField.Orientation = 1 }; Total $pt 'Region' 4 }
    'subtotal-values-first' = { Place $pt 'Region', 'Product' @(); Second $pt; Busy { $pt.DataPivotField.Orientation = 1; $pt.DataPivotField.Position = 1 }; Total $pt 'Region' 2, 4 }
    'subtotal-values-across' = { Place $pt 'Product' 'Region', 'Quarter'; Second $pt; Total $pt 'Region' 2, 4 }
    'subtotal-average'      = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.DataFields(1).Function = -4106 }; Total $pt 'Region' 2, 5 }
    'subtotal-share'        = { Place $pt 'Region', 'Product' @(); Busy { $pt.DataFields(1).Calculation = 7 }; Total $pt 'Region' 2, 4 }
    'subtotal-collapsed'    = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Region' 2, 3; Busy { $pt.PivotFields('Region').PivotItems('North').ShowDetail = $false } }
    'subtotal-collapsed-one' = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Region' 4; Busy { $pt.PivotFields('Region').PivotItems('North').ShowDetail = $false } }
    'subtotal-blank'        = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Region' 2, 3; Busy { $pt.PivotFields('Region').LayoutBlankLine = $true } }
    'subtotal-name'         = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Region' 2, 3; Busy { $pt.PivotFields('Region').PivotItems('North').Caption = 'Up there' } }
    'subtotal-repeat'       = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.RowAxisLayout(1) }; Busy { $pt.RepeatAllLabels(2) }; Total $pt 'Region' 2, 3 }
    'subtotal-page'         = { Place $pt 'Region', 'Product' @(); Total $pt 'Region' 7, 8; Busy { $pt.PivotFields('Quarter').Orientation = 3 }; Total $pt 'Quarter' 2, 3 }
    'subtotal-both'         = { Place $pt 'Region', 'Product' 'Quarter', 'Units'; Total $pt 'Region' 2, 4; Total $pt 'Quarter' 2, 3 }
    'subtotal-both-one'     = { Place $pt 'Region', 'Product' 'Quarter', 'Units'; Total $pt 'Region' 4; Total $pt 'Quarter' 5 }
    'subtotal-inner-values' = { Place $pt 'Region', 'Product' 'Quarter'; Second $pt; Busy { $pt.DataPivotField.Orientation = 1 }; Total $pt 'Product' 2, 4 }
    'subtotal-inner-middle' = { Place $pt 'Region', 'Product' 'Quarter'; Second $pt; Busy { $pt.DataPivotField.Orientation = 1; $pt.DataPivotField.Position = 2 }; Total $pt 'Product' 2, 4 }
    'subtotal-inner-first'  = { Place $pt 'Region', 'Product' @(); Second $pt; Busy { $pt.DataPivotField.Orientation = 1; $pt.DataPivotField.Position = 1 }; Total $pt 'Product' 2, 4 }
    'subtotal-inner-shut'   = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Product' 2, 4; Busy { $pt.PivotFields('Region').PivotItems('North').ShowDetail = $false } }
    'subtotal-inner-all-shut' = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Product' 2, 4; Busy { $pt.PivotFields('Region').ShowDetail = $false } }
    'subtotal-inner-two'    = { Place $pt 'Region', 'Product' 'Quarter', 'Units'; Total $pt 'Product' 2, 4; Total $pt 'Units' 5 }
    'subtotal-inner-sorted' = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Product' 2; Busy { $pt.PivotFields('Product').AutoSort(1, 'Sum of Amount') } }
    'subtotal-inner-blank'  = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Product' 2, 4; Busy { $pt.PivotFields('Region').LayoutBlankLine = $true } }
    'subtotal-inner-share'  = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.DataFields(1).Calculation = 8 }; Total $pt 'Region' 4; Total $pt 'Product' 2 }
    'subtotal-top-one'      = { Place $pt 'Region', 'Product' 'Quarter'; Total $pt 'Region' 4, 6; Busy { $pt.PivotFields('Region').PivotFilters.Add2(1, $pt.DataFields(1), 2) } | Out-Null }
    'calc-subtotals-average'   = { Place $pt 'Region', 'Product'; Rate $pt '=Amount/Units'; Busy { $pt.DataFields('Sum of Amount').Orientation = 0 }; Total $pt 'Region' 4 }
    'calc-subtotals-all'       = { Place $pt 'Region', 'Product'; Rate $pt '=Amount/Units+1'; Total $pt 'Region' (2..12) }
    'calc-subtotals-automatic' = { Place $pt 'Region', 'Product'; Rate $pt '=Amount*2'; Busy { $pt.DataFields('Sum of Amount').Orientation = 0 }; Total $pt 'Region' 1 }
    'newitems-off'          = { Place $pt 'Region' 'Quarter'; Busy { $pt.PivotFields('Region').PivotItems('North').Visible = $false }; Add-Record $pt }
    'newitems-on'           = { Place $pt 'Region' 'Quarter'; Busy { $pt.PivotFields('Region').IncludeNewItemsInFilter = $true }; Busy { $pt.PivotFields('Region').PivotItems('North').Visible = $false }; Add-Record $pt }
    'newitems-all'          = { Place $pt 'Region' 'Quarter'; Add-Record $pt }
    'newitems-page'         = { Place $pt 'Product' 'Quarter'; Busy { $pt.PivotFields('Region').Orientation = 3 }; Busy { $pt.PivotFields('Region').EnableMultiplePageItems = $true }; Busy { $pt.PivotFields('Region').PivotItems('North').Visible = $false }; Add-Record $pt }
    'break'                 = { Place $pt 'Region', 'Product' 'Quarter'; Busy { $pt.PivotFields('Region').LayoutPageBreak = $true } }
}
try {
    foreach ($name in $cases.Keys | Where-Object { $_ -match $Like }) {
        $wb = $null
        try {
            $wb, $pt = Corpus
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
