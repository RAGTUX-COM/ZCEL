# Has Excel for Windows set the PivotTable Options of the corpus's pivot
# table, over the object model, and save each table, refreshed:
#
#   pwsh tools/oracle/windows/make-pivot-options.ps1 [-Out dir] [-Like pages*]
#
#   pivot-options-pages-*    three and four report filters, down then over
#                            and over then down, so many to a column
#   pivot-options-merge-*    merged and centred labels in each form
#   pivot-options-indent-*   labels of the compact form indented 0 and 3
#   pivot-options-empty-*    what empty cells and errors show
#   pivot-options-retain-*   items the data no longer has, kept or not
#   pivot-options-lists-*    items sorted by custom lists, or not
#   pivot-options-print-*    the printing settings
#   pivot-options-*          the rest: the alternative text, the data page
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, where
# `pivot_layouts_match_excel` in crates/zcel_io/tests/excel_oracle.rs
# refreshes each in zcel and compares, and crates/zcel_io/tests/
# pivot_options.rs compares what zcel writes. Scrub the files with scrub.py
# before committing. PowerShell 7 and a desktop Excel. It never touches
# PageSetup, which waits for the printer.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Like = '*'
)
$Out = [IO.Path]::GetFullPath($Out)
$Corpus = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus\pivot.xlsx")
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\retry-busy.ps1"

$Compact = 0; $Tabular = 1; $Outline = 2
# Saves `$name` with `$rows`, `$cols` and `$pages` on the table, one value
# field or two (`$units`), in `$form`, `$more` done to it last. `$data` is
# done to the source first.
function State(
    [string] $name, [string[]] $rows = @(), [string[]] $cols = @(), [string[]] $pages = @(),
    [switch] $units, [int] $form = $Compact, [scriptblock] $data, [scriptblock] $more
) {
    if ($name -notlike $Like) { return }
    $wb = $x.Workbooks.Open($Corpus, 0, $true)
    $wb.RemovePersonalInformation = $true
    $ws = $wb.Worksheets.Item('Pivot')
    $source = $wb.Worksheets.Item('Data')
    $pt = $ws.PivotTables(1)
    foreach ($f in 'Region', 'Product', 'Quarter') { $pt.PivotFields($f).Orientation = 0 }
    if ($data) {
        $pt.PivotCache().MissingItemsLimit = 0
        . $data
        [void] $pt.RefreshTable()
        $pt.PivotCache().MissingItemsLimit = -1
    }
    foreach ($axis in @(1, $rows), @(2, $cols), @(3, $pages)) {
        $n = 1
        foreach ($f in $axis[1]) {
            $pt.PivotFields($f).Orientation = $axis[0]
            $pt.PivotFields($f).Position = $n
            $n++
        }
    }
    if ($units) { [void] $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) }
    $pt.RowAxisLayout($form)
    if ($more) { . $more }
    [void] $pt.RefreshTable()
    $wb.SaveCopyAs("$Out\pivot-options-$name.xlsx")
    $wb.Close($false)
    "pivot-options-$name.xlsx"
}
$Merge = { $pt.MergeLabels = $true }
# An error, a nought and a product nobody sold.
$Holes = { $source.Range('D2').Value2 = 0; $source.Range('D5').Formula = '=1/0' }
$Days = {
    $days = 'Wed', 'apple', 'Tue', 'Sat', 'Mon', 'zoo'
    $source.Range('B2:B13').NumberFormat = '@'
    foreach ($r in 0..11) { $source.Cells($r + 2, 2).Value2 = $days[$r % 6] }
}

$x = Start-OwnExcel -Seconds 900
"Excel is process $OwnExcelPid"
try {
    $three = 'Product', 'Quarter', 'Units'
    foreach ($c in @('down', 1), @('over', 2)) {
        foreach ($wrap in 0, 1, 2) {
            $order = $c[1]
            State "pages-$($c[0])-$wrap" Region -pages $three -more { $pt.PageFieldOrder = $order; $pt.PageFieldWrapCount = $wrap }
        }
        State "pages-$($c[0])-3of4" -pages (@('Region') + $three) -more { $pt.PageFieldOrder = $order; $pt.PageFieldWrapCount = 3 }
    }

    foreach ($form in @('compact', $Compact), @('outline', $Outline), @('tabular', $Tabular)) {
        State "merge-$($form[0])" Region, Product Quarter -form $form[1] -more $Merge
        State "merge-$($form[0])-values" Region, Product Quarter -units -form $form[1] -more $Merge
    }
    State 'merge-cols' Region Quarter, Product -more $Merge
    State 'merge-cols-tabular' Region Quarter, Product -units -form $Tabular -more $Merge
    State 'merge-rows3' Region, Product, Quarter -form $Tabular -more $Merge
    State 'merge-nototals' Region, Product, Quarter -form $Tabular -more {
        . $Merge
        foreach ($f in 'Region', 'Product') { $pt.PivotFields($f).Subtotals(1) = $false }
        $pt.ColumnGrand = $false
    }
    State 'merge-blank' Region, Product -form $Tabular -more { . $Merge; $pt.PivotFields('Region').LayoutBlankLine = $true }
    State 'merge-repeat' Region, Product -form $Tabular -more { . $Merge; $pt.RepeatAllLabels(2) }
    State 'merge-values-down' Region, Product Quarter -units -form $Tabular -more { . $Merge; $pt.DataPivotField.Orientation = 1 }
    State 'merge-values-first' Region Quarter -units -form $Tabular -more { . $Merge; $pt.DataPivotField.Orientation = 2; $pt.DataPivotField.Position = 1 }
    State 'merge-collapsed' Region, Product Quarter -form $Tabular -more { . $Merge; $pt.PivotFields('Region').PivotItems('North').ShowDetail = $false }
    State 'merge-pages' Region Quarter -pages Product -form $Tabular -more $Merge
    State 'merge-functions' Region, Product Quarter -form $Tabular -more { . $Merge; $pt.PivotFields('Region').Subtotals(2) = $true; $pt.PivotFields('Region').Subtotals(3) = $true }

    foreach ($by in 0, 3) { State "indent-$by" Region, Product, Quarter -more { $pt.CompactRowIndent = $by } }
    State 'indent-outline' Region, Product, Quarter -more { $pt.PivotFields('Region').LayoutCompactRow = $false; $pt.CompactRowIndent = 5 }

    State 'empty-plain' Region, Product Quarter -data $Holes
    State 'empty-text' Region, Product Quarter -data $Holes -more { $pt.NullString = 'none'; $pt.ErrorString = 'n/a'; $pt.DisplayErrorString = $true }
    State 'empty-number' Region, Product Quarter -data $Holes -more { $pt.NullString = '-'; $pt.ErrorString = '7'; $pt.DisplayErrorString = $true }
    State 'empty-off' Region, Product Quarter -data $Holes -more { $pt.NullString = 'none'; $pt.DisplayNullString = $false; $pt.ErrorString = 'n/a' }
    State 'empty-blank' Region, Product Quarter -data $Holes -more { $pt.DisplayErrorString = $true }
    State 'empty-tabular' Region, Product Quarter -units -form $Tabular -data $Holes -more {
        $pt.NullString = 'none'; $pt.PivotFields('Region').LayoutBlankLine = $true; $pt.PivotFields('Product').ShowAllItems = $true
    }
    foreach ($as in @('row', 6), @('index', 9), @('percent', 3), @('difference', 2)) {
        State "empty-as-$($as[0])" Region, Product Quarter -more {
            $pt.NullString = 'none'; $pt.ErrorString = 'n/a'; $pt.DisplayErrorString = $true
            $f = $pt.DataFields(1); $f.Calculation = $as[1]
            if ($as[1] -lt 4) { $f.BaseField = 'Product'; $f.BaseItem = 'Apples' }
        }
    }

    $NoFigs = { foreach ($r in 2..13) { if ($source.Cells($r, 2).Value2 -eq 'Figs') { $source.Cells($r, 2).Value2 = 'Plums' } } }
    foreach ($limit in @('none', 0), @('max', 1048576), @('auto', -1)) {
        State "retain-$($limit[0])" Region, Product Quarter -more { $pt.PivotCache().MissingItemsLimit = $limit[1]; . $NoFigs }
    }

    State 'lists-on' Product -data $Days
    State 'lists-on-za' Product -data $Days -more { $pt.PivotFields('Product').AutoSort(2, 'Product') }
    State 'lists-off' Product -more { $pt.PivotFields('Product').AutoSort(1, 'Product') } -data { $pt.SortUsingCustomLists = $false; . $Days }

    State 'print-titles' Region, Product Quarter -form $Tabular -more { $pt.PrintTitles = $true }
    State 'print-titles-pages' Region Quarter -pages Product -more { $pt.PrintTitles = $true }
    State 'print-buttons' Region, Product -more { $pt.PrintDrillIndicators = $true; $pt.RepeatItemsOnEachPrintedPage = $false }

    State 'alt' Region -more { $pt.AlternativeText = 'Sales <by> region & quarter'; $pt.Summary = "Line one`r`nLine ""two""" }
    State 'data' Region -more { $pt.SaveData = $false; $pt.EnableDrilldown = $false }
    State 'auto-refresh' Region -more { $pt.AutoRefresh = $true }
    State 'format' Region -more { $pt.PreserveFormatting = $false; $pt.DisplayContextTooltips = $false }
} finally {
    Stop-OwnExcel $x
}
