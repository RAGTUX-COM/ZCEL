# Has Excel for Windows make the pivot tables that show what collapsing
# items does, each refreshed by Excel and saved, and the sheets Show
# Details makes:
#
#   pwsh tools/oracle/windows/make-pivot-drill.ps1 [-Out dir] [-Parts drill,details]
#
#   pivot-drill-*.xlsx    the corpus table with items collapsed
#                         (PivotItem.ShowDetail) in each form, with
#                         subtotals above, below and hidden, blank lines,
#                         across the top, under three fields and with two
#                         value fields; and with its buttons
#                         (ShowDrillIndicators) and field captions
#                         (DisplayFieldCaptions) hidden
#   pivot-details.txt     what Range.ShowDetail put on a new sheet for
#                         several cells of the corpus table: the sheet's
#                         name and place, its table and every cell
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, where
# `pivot_layouts_match_excel` and `details_of_a_value_are_excels` in
# crates/zcel_io/tests/excel_oracle.rs compare zcel's.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Corpus = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus",
    [string] $Parts = 'drill,details',
    # Only the tables whose name matches this.
    [string] $Like = '*'
)
$Out = [IO.Path]::GetFullPath($Out); $Corpus = [IO.Path]::GetFullPath($Corpus)
$Want = $Parts -split ','
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
New-Item -ItemType Directory -Force $Out | Out-Null
$x = Start-OwnExcel -Seconds 600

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
# Excel can also answer with nothing, or count 0, for a moment; what is
# never either is asked for again.
function Sure([scriptblock] $s) {
    for ($again = 0; $again -lt 100; $again++) {
        $v = Busy $s
        if ($v) { return $v }
        Start-Sleep -Milliseconds 200
    }
    throw 'Excel gave no answer'
}
$Work = Join-Path ([IO.Path]::GetTempPath()) "zcel-pivot-drill-$PID"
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
function Fold($pt, [string] $field, [string[]] $items) {
    foreach ($item in $items) { Busy { $pt.PivotFields($field).PivotItems($item).ShowDetail = $false } }
}

try {
    if ($Want -contains 'drill') {
    $cases = [ordered]@{
        'one'          = { Fold $pt 'Region' 'North' }
        'field'        = { Busy { $pt.PivotFields('Region').ShowDetail = $false } }
        'outline'      = { Busy { $pt.RowAxisLayout(2) }; Fold $pt 'Region' 'North' }
        'bottom'       = { Busy { $pt.RowAxisLayout(2) }; Busy { $pt.SubtotalLocation(2) }; Fold $pt 'Region' 'North' }
        'tabular'      = { Busy { $pt.RowAxisLayout(1) }; Fold $pt 'Region' 'North' }
        'tabular-none' = { Busy { $pt.RowAxisLayout(1) }; Busy { $pt.PivotFields('Region').Subtotals(1) = $false }; Fold $pt 'Region' 'North' }
        'none'         = { Busy { $pt.PivotFields('Region').Subtotals(1) = $false }; Fold $pt 'Region' 'North' }
        'blank'        = { Busy { $pt.PivotFields('Region').LayoutBlankLine = $true }; Fold $pt 'Region' 'North' }
        'repeat'       = { Busy { $pt.RowAxisLayout(1) }; Busy { $pt.RepeatAllLabels(2) }; Fold $pt 'Region' 'North' }
        'three'        = { Place $pt @('Region', 'Product', 'Quarter') @(); Fold $pt 'Product' 'Apples' }
        'three-both'   = { Place $pt @('Region', 'Product', 'Quarter') @(); Fold $pt 'Product' 'Apples'; Fold $pt 'Region' 'East' }
        'three-tabular' = { Place $pt @('Region', 'Product', 'Quarter') @(); Busy { $pt.RowAxisLayout(1) }; Fold $pt 'Product' 'Apples'; Fold $pt 'Region' 'East' }
        'cols'         = { Place $pt @('Region') @('Quarter', 'Product'); Fold $pt 'Quarter' 'Q1' }
        'cols-field'   = { Place $pt @('Region') @('Quarter', 'Product'); Busy { $pt.PivotFields('Quarter').ShowDetail = $false } }
        'cols-tabular' = { Place $pt @('Region') @('Quarter', 'Product'); Busy { $pt.RowAxisLayout(1) }; Fold $pt 'Quarter' 'Q1' }
        'values-cols'  = { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null; Fold $pt 'Region' 'North' }
        'values-rows'  = { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null; Busy { $pt.DataPivotField.Orientation = 1 }; Fold $pt 'Region' 'North' }
        'values-rows-tabular' = { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null; Busy { $pt.DataPivotField.Orientation = 1 }; Busy { $pt.RowAxisLayout(1) }; Fold $pt 'Region' 'North' }
        'values-across' = { Place $pt @('Region') @('Quarter', 'Product'); Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null; Fold $pt 'Quarter' 'Q1' }
        'values-middle' = { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null; Busy { $pt.DataPivotField.Orientation = 1; $pt.DataPivotField.Position = 2 }; Fold $pt 'Region' 'North' }
        'share'        = { Busy { $pt.DataFields(1).Calculation = 10 }; Fold $pt 'Region' 'North' }
        'nobuttons'    = { Busy { $pt.ShowDrillIndicators = $false } }
        'noheads'      = { Busy { $pt.DisplayFieldCaptions = $false } }
        'noheads-tabular' = { Busy { $pt.RowAxisLayout(1) }; Busy { $pt.DisplayFieldCaptions = $false } }
        'noheads-rows' = { Place $pt @('Region', 'Product') @(); Busy { $pt.DisplayFieldCaptions = $false } }
        'noheads-two' = { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null; Busy { $pt.DisplayFieldCaptions = $false } }
        'noheads-values-rows' = { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null; Busy { $pt.DataPivotField.Orientation = 1 }; Busy { $pt.DisplayFieldCaptions = $false } }
        'noheads-nodata' = { Busy { $pt.DataFields(1).Orientation = 0 }; Busy { $pt.DisplayFieldCaptions = $false } }
        'noheads-cols' = { Place $pt @() @('Quarter', 'Product'); Busy { $pt.DisplayFieldCaptions = $false } }
        'noheads-values' = { Place $pt @('Region') @(); Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null; Busy { $pt.DisplayFieldCaptions = $false } }
    }
    foreach ($name in $cases.Keys | Where-Object { $_ -like $Like }) {
        $wb, $pt = Corpus
        try {
            . $cases[$name]
            Busy { $pt.RefreshTable() } | Out-Null
            Busy { $wb.SaveAs("$Out\pivot-drill-$name.xlsx", 51) }
            "pivot-drill-$name.xlsx: $(Busy { $pt.TableRange2.Address() })"
        } catch { "FAILED ${name}: $($_.Exception.Message)" }
        Busy { $wb.Close($false) }
    } }

    if ($Want -contains 'details') {
    $lines = [Collections.Generic.List[string]]::new()
    $cases = [ordered]@{
        'cell'      = @{ at = 2, 2; do = {} }
        'subtotal'  = @{ at = 1, 1; do = {} }
        'row total' = @{ at = 1, 3; do = {} }
        'grand'     = @{ at = -1, -1; do = {} }
        'empty'     = @{ at = 0, 0; do = {} }
        'filter'    = @{ at = 1, 1; do = { Busy { $pt.PivotFields('Quarter').Orientation = 3 }; Busy { $pt.PivotFields('Quarter').CurrentPage = 'Q2' } } }
        'hidden'    = @{ at = -1, -1; do = { Busy { $pt.PivotFields('Product').PivotItems('Figs').Visible = $false } } }
        'three'     = @{ at = -1, -1; do = { Place $pt @('Region', 'Product', 'Quarter') @() } }
        'turned'    = @{ at = -1, -1; do = { Place $pt @('Quarter', 'Region', 'Product') @() } }
        'one'       = @{ at = -1, -1; do = { Place $pt @('Region') @() } }
        'product'   = @{ at = -1, -1; do = { Place $pt @('Product') @() } }
        'across'    = @{ at = -1, -1; do = { Place $pt @('Region') @('Quarter', 'Product') } }
        'across 2'  = @{ at = -1, -1; do = { Place $pt @('Product') @('Region', 'Quarter') } }
        'only cols' = @{ at = -1, -1; do = { Place $pt @() @('Region', 'Product') } }
        'page'      = @{ at = -1, -1; do = { Place $pt @('Region') @(); Busy { $pt.PivotFields('Product').Orientation = 3 } } }
        'page 2'    = @{ at = -1, -1; do = { Place $pt @('Region') @(); Busy { $pt.PivotFields('Quarter').Orientation = 3 }; Busy { $pt.PivotFields('Product').Orientation = 3 } } }
        'nothing'   = @{ at = 1, 1; do = { Place $pt @() @() } }
        'collapsed' = @{ at = 1, 1; do = { Fold $pt 'Region' 'North' } }
        'units'     = @{ at = 1, 2; do = { Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null } }
    }
    foreach ($name in $cases.Keys) {
        $wb, $pt = Corpus
        . $cases[$name].do
        $body = $null; while (-not $body) { $body = $pt.DataBodyRange }
        $r, $c = $cases[$name].at
        # The cell by its address: a Range handed through a function comes
        # apart into its cells.
        if ($name -eq 'empty') { $where = 'B8' } else {
            if ($r -lt 0) { $r = Sure { $body.Rows.Count } }; if ($c -lt 0) { $c = Sure { $body.Columns.Count } }
            $where = Sure { $body.Cells.Item($r, $c).Address($false, $false) }
        }
        $value = Busy { $wb.Worksheets.Item('Pivot').Range($where).Value2 }
        $lines.Add("== $name $where = $(Format-OracleValue $value)")
        try { Busy { $wb.Worksheets.Item('Pivot').Range($where).ShowDetail = $true } } catch { $lines.Add("error $($_.Exception.Message)"); Busy { $wb.Close($false) }; continue }
        $ws = Busy { $x.ActiveSheet }
        $lines.Add("sheet $($ws.Name) at $($ws.Index) of $($wb.Worksheets.Count), selected $($x.Selection.Address($false, $false))")
        foreach ($lo in $ws.ListObjects) { $lines.Add("table $($lo.Name) $($lo.Range.Address($false, $false)) $($lo.TableStyle.Name) filter $($lo.ShowAutoFilterDropDown)") }
        $rows = Sure { $ws.UsedRange.Rows.Count }; $cols = Sure { $ws.UsedRange.Columns.Count }
        for ($r = 1; $r -le $rows; $r++) {
            $cells = foreach ($c in 1..$cols) { Format-OracleValue (Busy { $ws.Cells.Item($r, $c).Value2 }) }
            $lines.Add("$r`t" + ($cells -join "`t"))
        }
        $lines.Add("widths " + ((1..5 | ForEach-Object { $ws.Columns($_).ColumnWidth }) -join ' ') + " bold $($ws.Range('A1').Font.Bold) formats " + ((1..5 | ForEach-Object { $ws.Cells.Item(5, $_).NumberFormat }) -join ' '))
        Busy { $wb.Close($false) }
    }
    [IO.File]::WriteAllText("$Out\pivot-details.txt", ($lines -join "`n") + "`n")
    $lines
    }
} finally {
    Stop-OwnExcel $x
    Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
}
