# Has Excel for Windows make the pivot format fixtures in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out), from the corpus
# pivot table (Region and Product down the rows, Quarter across the top,
# Sum of Amount):
#   formatted-pivot.xlsx           formats applied with PivotSelect: an item's
#                                  label, an item's labels and values, the
#                                  values of two items and of one item, the
#                                  grand total column, the values, a field's
#                                  labels and the corner; and conditional
#                                  formats over a value field (ScopeType
#                                  data), a field (ScopeType field) and a cell
#   formatted-pivot-<move>.xlsx    the same after Excel moved its fields: the
#                                  rows and columns swapped about (moved), the
#                                  row fields swapped (swap), Region taken off
#                                  (noregion) and put back (regionback), moved
#                                  to the columns (regioncols) and to the
#                                  filters (regionpage), Quarter taken off
#                                  (noquarter), Pears hidden (hidepears), the
#                                  tabular form (tabular) and a second value
#                                  field (addunits)
#   formatted-pivot-values.xlsx    two value fields formatted, Region sorted
#                                  down and Product up with labels formatted,
#                                  and a pivot chart with a series coloured;
#                                  then the value fields swapped (-swapdata),
#                                  Sum of Amount taken off (-noamount) and
#                                  Product taken off (-noproduct)
#   formatted-pivot-buttons.xlsx   the tabular form with its field headings
#                                  (buttons), the grand total line's label and
#                                  a value, and a subtotal's label formatted,
#                                  and captions of its own for the grand
#                                  totals and the compact form's headings;
#                                  then Region moved to the columns after
#                                  Quarter (-regioncols) and before it
#                                  (-regionfirst), Quarter taken off
#                                  (-noquarter), Region to the filters
#                                  (-regionpage) and the compact form
#                                  (-compact)
# Scrub them with scrub.py before committing. PowerShell 7 and a desktop
# Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Corpus = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus"
)
$Out = [IO.Path]::GetFullPath($Out); $Corpus = [IO.Path]::GetFullPath($Corpus)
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
$xlDataAndLabel = 0; $xlLabelOnly = 1; $xlDataOnly = 2; $xlOrigin = 3
$xlCellValue = 1; $xlGreater = 5; $xlLess = 6
$xlFieldsScope = 1; $xlDataFieldScope = 2
$red = 255; $green = 65280; $blue = 16711680; $yellow = 65535; $orange = 49407

# Opens `$from`, has `$change` move the table's fields, refreshes it and
# saves it as `$name`.
function Moved([string] $from, [string] $name, [scriptblock] $change) {
    $wb = Busy { $x.Workbooks.Open("$Out\$from") }
    $pt = Busy { $wb.Worksheets.Item('Pivot').PivotTables(1) }
    & $change $pt
    Busy { $pt.RefreshTable() } | Out-Null
    Busy { $wb.SaveAs("$Out\$name", 51) }
    "${name}: $(Busy { $pt.TableRange1.Address() })"
    Busy { $wb.Close($false) }
}

try {
    # ---- Formats and conditional formats ----------------------------------
    $wb = Busy { $x.Workbooks.Open("$Corpus\pivot.xlsx") }
    $ws = Busy { $wb.Worksheets.Item('Pivot') }; Busy { $ws.Activate() }
    $pt = Busy { $ws.PivotTables(1) }
    Busy { $pt.PivotSelect('Region[North]', $xlLabelOnly, $true) }; $x.Selection.Font.Bold = $true
    Busy { $pt.PivotSelect('Product[Pears]', $xlDataAndLabel, $true) }; $x.Selection.Interior.Color = $red
    Busy { $pt.PivotSelect('Region[South] Product[Figs]', $xlDataOnly, $true) }; $x.Selection.Interior.Color = $green
    Busy { $pt.PivotSelect('Quarter[Q2]', $xlDataOnly, $true) }; $x.Selection.Font.Italic = $true
    Busy { $pt.PivotSelect("'Row Grand Total'", $xlDataAndLabel, $true) }; $x.Selection.Interior.Color = $blue
    Busy { $pt.PivotSelect("'Sum of Amount'", $xlDataOnly, $true) }; $x.Selection.NumberFormat = '0.0'
    Busy { $pt.PivotSelect('Region[All]', $xlLabelOnly, $true) }; $x.Selection.Font.Color = $red
    Busy { $pt.PivotSelect('', $xlOrigin, $true) }; $x.Selection.Interior.Color = $yellow
    Busy { $pt.PivotSelect('Region[East] Product[Apples]', $xlDataOnly, $true) }
    $fc = $x.Selection.FormatConditions.Add($xlCellValue, $xlGreater, '=60')
    $fc.Font.Bold = $true; $fc.ScopeType = $xlDataFieldScope
    Busy { $ws.Range('B5').Select() } | Out-Null
    $fc = $x.Selection.FormatConditions.Add($xlCellValue, $xlLess, '=200')
    $fc.Interior.Color = $orange; $fc.ScopeType = $xlFieldsScope
    Busy { $ws.Range('C7').Select() } | Out-Null
    $fc = $x.Selection.FormatConditions.Add($xlCellValue, $xlGreater, '=0')
    $fc.Font.Italic = $true
    Busy { $wb.SaveAs("$Out\formatted-pivot.xlsx", 51) }
    "formatted-pivot.xlsx: $(Busy { $pt.TableRange1.Address() })"
    Busy { $wb.Close($false) }
    $moves = [ordered]@{
        'moved'      = {
            param($pt)
            Busy { $pt.ManualUpdate = $true }
            Busy { $pt.PivotFields('Product').Orientation = 2 }; Busy { $pt.PivotFields('Product').Position = 1 }
            Busy { $pt.PivotFields('Quarter').Orientation = 1 }; Busy { $pt.PivotFields('Quarter').Position = 1 }
            Busy { $pt.PivotFields('Region').Position = 2 }
            Busy { $pt.ManualUpdate = $false }
        }
        'swap'       = { param($pt) Busy { $pt.PivotFields('Product').Position = 1 } }
        'noregion'   = { param($pt) Busy { $pt.PivotFields('Region').Orientation = 0 } }
        'regionback' = {
            param($pt)
            Busy { $pt.PivotFields('Region').Orientation = 0 }
            Busy { $pt.PivotFields('Region').Orientation = 1 }
            Busy { $pt.PivotFields('Region').Position = 1 }
        }
        'regioncols' = { param($pt) Busy { $pt.PivotFields('Region').Orientation = 2 } }
        'regionpage' = { param($pt) Busy { $pt.PivotFields('Region').Orientation = 3 } }
        'noquarter'  = { param($pt) Busy { $pt.PivotFields('Quarter').Orientation = 0 } }
        'hidepears'  = { param($pt) Busy { $pt.PivotFields('Product').PivotItems('Pears').Visible = $false } }
        'tabular'    = { param($pt) Busy { $pt.RowAxisLayout(1) } }
        'addunits'   = { param($pt) Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null }
    }
    foreach ($name in $moves.Keys) { Moved 'formatted-pivot.xlsx' "formatted-pivot-$name.xlsx" $moves[$name] }

    # ---- Value fields, sorted items and a pivot chart --------------------
    $wb = Busy { $x.Workbooks.Open("$Corpus\pivot.xlsx") }
    $ws = Busy { $wb.Worksheets.Item('Pivot') }; Busy { $ws.Activate() }
    $pt = Busy { $ws.PivotTables(1) }
    Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null
    Busy { $pt.PivotFields('Region').AutoSort(2, 'Region') }
    Busy { $pt.PivotFields('Product').AutoSort(1, 'Product') }
    Busy { $pt.RefreshTable() } | Out-Null
    Busy { $pt.PivotSelect("'Sum of Units'", $xlDataOnly, $true) }; $x.Selection.Interior.Color = $red
    Busy { $pt.PivotSelect("'Sum of Amount'", $xlDataOnly, $true) }; $x.Selection.Font.Italic = $true
    Busy { $pt.PivotSelect('Region[North]', $xlLabelOnly, $true) }; $x.Selection.Font.Bold = $true
    Busy { $pt.PivotSelect('Product[Pears]', $xlLabelOnly, $true) }; $x.Selection.Font.Color = $red
    $chart = (Busy { $ws.Shapes.AddChart2(201, 51, 400, 10, 300, 200) }).Chart
    Busy { $chart.SetSourceData($pt.TableRange1) }
    Busy { $chart.SeriesCollection(2).Format.Fill.ForeColor.RGB = $red }
    Busy { $wb.SaveAs("$Out\formatted-pivot-values.xlsx", 51) }
    "formatted-pivot-values.xlsx: $(Busy { $pt.TableRange1.Address() })"
    Busy { $wb.Close($false) }
    $moves = [ordered]@{
        'swapdata'  = { param($pt) Busy { $pt.DataFields('Sum of Units').Position = 1 } }
        'noamount'  = { param($pt) Busy { $pt.DataFields('Sum of Amount').Orientation = 0 } }
        'noproduct' = { param($pt) Busy { $pt.PivotFields('Product').Orientation = 0 } }
    }
    foreach ($name in $moves.Keys) { Moved 'formatted-pivot-values.xlsx' "formatted-pivot-values-$name.xlsx" $moves[$name] }

    # ---- Field headings, grand totals, a subtotal and captions -----------
    $wb = Busy { $x.Workbooks.Open("$Corpus\pivot.xlsx") }
    $ws = Busy { $wb.Worksheets.Item('Pivot') }; Busy { $ws.Activate() }
    $pt = Busy { $ws.PivotTables(1) }
    Busy { $pt.RowAxisLayout(1) }
    Busy { $pt.RefreshTable() } | Out-Null
    # Product's and Quarter's headings, the grand total line's label, its
    # Q1 value, North's subtotal label and Region's heading.
    foreach ($cell in @(@('B4', 'Interior', $red), @('C3', 'Bold', $true), @('A17', 'Italic', $true),
            @('C17', 'Interior', $green), @('A8', 'Interior', $yellow), @('A4', 'Color', $red))) {
        Busy { $ws.Range($cell[0]).Select() } | Out-Null
        switch ($cell[1]) {
            'Interior' { $x.Selection.Interior.Color = $cell[2] }
            'Bold' { $x.Selection.Font.Bold = $cell[2] }
            'Italic' { $x.Selection.Font.Italic = $cell[2] }
            'Color' { $x.Selection.Font.Color = $cell[2] }
        }
    }
    Busy { $pt.GrandTotalName = 'All regions' }
    Busy { $pt.CompactLayoutRowHeader = 'Areas' }
    Busy { $pt.CompactLayoutColumnHeader = 'Quarters' }
    Busy { $wb.SaveAs("$Out\formatted-pivot-buttons.xlsx", 51) }
    "formatted-pivot-buttons.xlsx: $(Busy { $pt.TableRange1.Address() })"
    Busy { $wb.Close($false) }
    $moves = [ordered]@{
        'regioncols'  = { param($pt) Busy { $pt.PivotFields('Region').Orientation = 2 }; Busy { $pt.PivotFields('Region').Position = 2 } }
        'regionfirst' = { param($pt) Busy { $pt.PivotFields('Region').Orientation = 2 }; Busy { $pt.PivotFields('Region').Position = 1 } }
        'noquarter'   = { param($pt) Busy { $pt.PivotFields('Quarter').Orientation = 0 } }
        'regionpage'  = { param($pt) Busy { $pt.PivotFields('Region').Orientation = 3 } }
        'compact'     = { param($pt) Busy { $pt.RowAxisLayout(0) } }
    }
    foreach ($name in $moves.Keys) { Moved 'formatted-pivot-buttons.xlsx' "formatted-pivot-buttons-$name.xlsx" $moves[$name] }
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
}
