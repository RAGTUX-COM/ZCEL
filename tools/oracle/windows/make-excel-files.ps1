# Has Excel for Windows make the fixtures in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out):
#   groupby.xlsx       data plus GROUPBY/PIVOTBY formulas, computed by Excel
#   pivot-<v>.xlsx     the corpus pivot table rearranged and refreshed by Excel,
#                      and given number formats, captions and a filter on
#                      a column of numbers
#   threads-src.xlsx   threaded comments and notes written by Excel
#   header-picture.xlsx  a header picture beside a note, written by Excel
#   notes-src.xlsx     notes over two lines, moved, resized and shown, and a
#                      thread over two lines with two replies
#   sheet-copy.xlsx    charts, a shape, a picture and sparklines on one sheet
#   table-src.xlsx     a table read by structured references of every form
#   table-unlisted.xlsx  the same after Excel's Convert to Range
#   phonetic.xlsx      phonetic guides in the shared strings, saved by Excel
#   charts-src.xlsx    two charts with Excel's style and colour parts
#   chart-extras.xlsx  a column chart with data labels, a trendline, error
#                      bars read from cells and a line on a secondary axis
#   chart-edited.xlsx  the charts of charts-src.xlsx edited by Excel: series
#                      deleted and added, colours, a line's width, markers,
#                      axis titles, bounds, a unit and a format
#   table-rows-*.xlsx  a table with cells under it, and the same after Excel
#                      showed its totals row, added a row, hid and showed its
#                      header row, and grew over a paste under it
#   sparkline-dates.xlsx  sparklines spaced by date, and a group with every option
#   filters.xlsx       AutoFilter conditions of every kind, one per sheet
#   rich-runs.xlsx     rich text runs sized, raised and lowered, rows fitted
#   links-src.xlsx     hyperlinks on cells, and links-edited.xlsx the same after
#                      Excel sorted, pasted, filled, cut, inserted and deleted
#                      cells, cleared and filled a series over them
# PowerShell 7 and a desktop Excel; see tools/oracle/README.md.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Corpus = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus"
)
$Out = [IO.Path]::GetFullPath($Out); $Corpus = [IO.Path]::GetFullPath($Corpus)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 3600
trap {
    "FAILED: " + $_.Exception.Message
    $_.InvocationInfo.PositionMessage
    Stop-OwnExcel $x
    break
}

# ---- GROUPBY / PIVOTBY ------------------------------------------------
$wb = $x.Workbooks.Add()
$data = $wb.Sheets(1); $data.Name = 'Data'
$rows = @(
    # Extra: values with empty cells and text, every 2024 one empty.
    @('Year', 'Category', 'Product', 'Sales', 'Units', 'Extra'),
    @(2022, 'Fruit', 'Apple', 10, 1, 3),
    @(2023, 'Fruit', 'Banana', 20, 2, $null),
    @(2022, 'Veg', 'Carrot', 5, 3, 'x'),
    @(2023, 'Fruit', 'apple', 15, 4, 6),
    @(2024, 'Veg', 'Carrot', 8, 5, $null),
    @(2022, 'Fruit', 'Banana', 7, 6, 2),
    @(2024, 'Fruit', 'Apple', 12, 7, $null),
    @(2023, 'Veg', $null, 4, 8, 4),
    @(2024, 'Veg', 'Leek', 9, 9, $null)
)
$cols = 'A', 'B', 'C', 'D', 'E', 'F'
for ($r = 0; $r -lt $rows.Count; $r++) {
    for ($c = 0; $c -lt 6; $c++) {
        $v = $rows[$r][$c]
        # PowerShell's COM binder fixes Value2's type at the first
        # assignment; text through Formula is parsed by Excel instead.
        if ($null -ne $v) { $data.Range($cols[$c] + ($r + 1)).Formula = [string]$v }
    }
}
$Y = 'Data!$A$2:$A$10'; $Yh = 'Data!$A$1:$A$10'
$K = 'Data!$B$2:$B$10'
$P = 'Data!$C$2:$C$10'; $Ph = 'Data!$C$1:$C$10'
$KP = 'Data!$B$2:$C$10'; $KPh = 'Data!$B$1:$C$10'
$S = 'Data!$D$2:$D$10'; $Sh = 'Data!$D$1:$D$10'
$SU = 'Data!$D$2:$E$10'; $SUh = 'Data!$D$1:$E$10'
$Ex = 'Data!$F$2:$F$10'
$YK = 'Data!$A$2:$B$10'; $YKh = 'Data!$A$1:$B$10'
$formulas = @(
    "=GROUPBY($Y,$S,SUM)",
    "=GROUPBY($Yh,$Sh,SUM,3)",
    "=GROUPBY($Yh,$Sh,SUM,1)",
    "=GROUPBY($Yh,$Sh,SUM,2)",
    "=GROUPBY($KP,$S,SUM)",
    "=GROUPBY($KPh,$Sh,SUM,3)",
    "=GROUPBY($KP,$S,SUM,,2)",
    "=GROUPBY($KP,$S,SUM,,-2)",
    "=GROUPBY($KP,$S,SUM,0,0)",
    "=GROUPBY($KPh,$Sh,SUM,3,2,,,1)",
    "=GROUPBY($P,$S,SUM,,,-2)",
    "=GROUPBY($P,$S,SUM,,,,$Y>2022)",
    "=GROUPBY($Y,$SU,SUM)",
    "=GROUPBY($Yh,$SUh,SUM,3)",
    "=GROUPBY($Y,$S,HSTACK(SUM,COUNT))",
    "=GROUPBY($Yh,$Sh,HSTACK(SUM,AVERAGE),3)",
    "=GROUPBY($Y,$S,VSTACK(SUM,COUNT))",
    "=GROUPBY($P,$S,PERCENTOF)",
    "=GROUPBY($Y,$P,LAMBDA(x,TEXTJOIN(`"-`",,x)))",
    "=GROUPBY($Y,$P,ARRAYTOTEXT)",
    "=GROUPBY($K,$P,CONCAT)",
    "=PIVOTBY($P,$Y,$S,SUM)",
    "=PIVOTBY($Ph,$Yh,$Sh,SUM,3)",
    "=PIVOTBY($Ph,$Yh,$Sh,SUM,1)",
    "=PIVOTBY($KP,$Y,$S,SUM)",
    "=PIVOTBY($KP,$Y,$S,SUM,,2)",
    "=PIVOTBY($KP,$Y,$S,SUM,,-2,,-1)",
    "=PIVOTBY($KPh,$Yh,$Sh,SUM,3,2)",
    "=PIVOTBY($P,$Y,$S,SUM,,0,,0)",
    "=PIVOTBY($P,$Y,$S,SUM,,,-2,,-1)",
    "=PIVOTBY($P,$Y,$SU,SUM)",
    "=PIVOTBY($Ph,$Yh,$SUh,SUM,3)",
    "=PIVOTBY($P,$Y,$S,HSTACK(SUM,COUNT))",
    "=PIVOTBY($P,$Y,$S,VSTACK(SUM,COUNT))",
    "=PIVOTBY($K,$Y,$S,PERCENTOF)",
    "=PIVOTBY($K,$Y,$S,PERCENTOF,,,,,,,0)",
    "=PIVOTBY($K,$Y,$S,PERCENTOF,,,,,,,1)",
    "=PIVOTBY($K,$Y,$S,PERCENTOF,,,,,,,2)",
    "=PIVOTBY($KP,$Y,$S,PERCENTOF,,2,,,,,3)",
    "=PIVOTBY($KP,$Y,$S,PERCENTOF,,2,,,,,4)",
    "=PIVOTBY($P,$Y,$S,SUM,,,,,,$K=`"Fruit`")",
    # Numeric functions over values with empty cells (2024's all empty).
    "=GROUPBY($Y,$Ex,SUM)",
    "=GROUPBY($Y,$Ex,AVERAGE)",
    "=GROUPBY($Y,$Ex,COUNT)",
    "=GROUPBY($Y,$Ex,COUNTA)",
    "=GROUPBY($Y,$Ex,MIN)",
    "=GROUPBY($Y,$Ex,MAX)",
    "=GROUPBY($Y,$Ex,PRODUCT)",
    "=GROUPBY($Y,$Ex,MEDIAN)",
    "=GROUPBY($Y,$Ex,STDEV.S)",
    "=GROUPBY($Y,$Ex,VAR.P)",
    "=GROUPBY($Y,$Ex,PERCENTOF)",
    "=GROUPBY($Y,$Ex,HSTACK(SUM,COUNT,AVERAGE))",
    "=GROUPBY($Y,$Ex,LAMBDA(x,ROWS(x)))",
    "=GROUPBY($Y,$Ex,LAMBDA(x,SUM(x)))",
    "=GROUPBY($Y,$Ex,LAMBDA(x,COUNTBLANK(x)))",
    "=GROUPBY($Y,$Ex,LAMBDA(x,SUM(x)/COUNT(x)))",
    "=GROUPBY($K,$Ex,SUM,,,-2)",
    "=PIVOTBY($K,$Y,$Ex,SUM)",
    "=PIVOTBY($K,$Y,$Ex,AVERAGE)",
    "=PIVOTBY($K,$Y,$Ex,COUNT)",
    "=PIVOTBY($K,$Y,$Ex,MAX)",
    # Two column fields, with headers shown and not.
    "=PIVOTBY($P,$YK,$S,SUM)",
    "=PIVOTBY($Ph,$YKh,$Sh,SUM)",
    "=PIVOTBY($Ph,$YKh,$Sh,SUM,3)",
    "=PIVOTBY($Ph,$YKh,$Sh,SUM,1)",
    "=PIVOTBY($P,$YK,$S,SUM,2)",
    "=PIVOTBY($Ph,$YKh,$Sh,SUM,3,,,2)",
    "=PIVOTBY($Ph,$YKh,$Sh,SUM,3,,,-2)",
    "=PIVOTBY($Ph,$YKh,$SUh,SUM,3)",
    "=PIVOTBY($Ph,$YKh,$Sh,HSTACK(SUM,COUNT),3)",
    "=PIVOTBY($Ph,$YKh,$Sh,VSTACK(SUM,COUNT),3)",
    "=PIVOTBY($KPh,$YKh,$Sh,SUM,3,2,,2)",
    "=PIVOTBY($Yh,$KPh,$Sh,SUM,3,,,2)",
    "=PIVOTBY($Ph,$YKh,$Sh,SUM,3,,,-1)",
    "=PIVOTBY($KP,$YK,$S,SUM,2,,,-2)",
    # Made up names, and names over a total that comes first.
    "=PIVOTBY($P,$Y,$S,SUM,2)",
    "=PIVOTBY($KP,$Y,$S,SUM,2)",
    "=PIVOTBY($Ph,$Yh,$Sh,SUM,3,,,-1)",
    # Headers found but not shown, whatever the fields.
    "=GROUPBY($KPh,$Sh,SUM)",
    "=GROUPBY($Yh,$SUh,SUM)",
    "=PIVOTBY($KPh,$Yh,$Sh,SUM)",
    "=GROUPBY($KPh,$Sh,SUM,,2)",
    "=PIVOTBY($KPh,$Yh,$Sh,SUM,,2,,1)"
)
# Each formula on its own sheet, so spills never collide.
$list = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)); $list.Name = 'Formulas'
for ($i = 0; $i -lt $formulas.Count; $i++) {
    $sh = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count))
    $sh.Name = 'F' + ($i + 1)
    $sh.Range('A1').Formula2 = $formulas[$i]
    $list.Range('A' + ($i + 1)).Value2 = $sh.Name
    $list.Range('B' + ($i + 1)).Value2 = "'" + $formulas[$i]
}
$x.CalculateFull()
$wb.SaveAs("$Out\groupby.xlsx", 51)
$wb.Close($false)
"groupby.xlsx: $($formulas.Count) formulas"

# ---- Pivot layouts ----------------------------------------------------
function SetSubtotals($pf, [bool] $on) {
    $pf.GetType().InvokeMember('Subtotals', [Reflection.BindingFlags]::SetProperty,
        $null, $pf, @(1, $on)) | Out-Null
}
$variants = [ordered]@{
    'compact'             = @{ layout = 0 }
    'compact-blank'       = @{ layout = 0; blank = $true }
    'outline'             = @{ layout = 2 }
    'outline-top'         = @{ layout = 2; where = 1 }
    'outline-bottom'      = @{ layout = 2; where = 2 }
    'outline-none'        = @{ layout = 2; subtotals = $false }
    'outline-repeat'      = @{ layout = 2; repeat = $true }
    'tabular'             = @{ layout = 1 }
    'tabular-repeat'      = @{ layout = 1; repeat = $true }
    'tabular-blank'       = @{ layout = 1; blank = $true; where = 2 }
    'tabular-none'        = @{ layout = 1; subtotals = $false }
    'tabular-nogrand'     = @{ layout = 1; grand = $false }
    # Several value fields, the values (the "Σ Values" field) in the rows
    # or the columns, at a place of their own among the fields there.
    'values-rows'         = @{ layout = 0; sum = 'rows'; at = 3 }
    'values-rows-middle'  = @{ layout = 0; sum = 'rows'; at = 2 }
    'values-rows-outline' = @{ layout = 2; sum = 'rows'; at = 1; rows = @('Region') }
    'values-rows-tabular' = @{ layout = 1; sum = 'rows'; at = 3; where = 2 }
    'values-rows-nocols'  = @{ layout = 0; sum = 'rows'; at = 2; rows = @('Region'); cols = @() }
    'values-cols'         = @{ layout = 0; sum = 'cols'; at = 2 }
    'values-cols-outer'   = @{ layout = 0; sum = 'cols'; at = 1 }
    'values-cols-tabular' = @{ layout = 1; sum = 'cols'; at = 2 }
    'values-cols-two'     = @{ layout = 0; sum = 'cols'; at = 3; rows = @('Product'); cols = @('Quarter', 'Region') }
    # Three column fields.
    'cols3'               = @{ layout = 0; rows = @('Units'); cols = @('Quarter', 'Region', 'Product') }
    'cols3-tabular'       = @{ layout = 1; rows = @('Units'); cols = @('Quarter', 'Region', 'Product') }
    # A filter set to one item.
    'filter-item'         = @{ layout = 0; rows = @('Region'); page = 'Product'; pick = 'Pears' }
    # Each field laid out on its own, as the Field Settings dialog does.
    'field-mixed'         = @{ layout = 0; rows = @('Region', 'Quarter', 'Product'); cols = @(); fields = @(
            @{ name = 'Region'; form = 'tabular'; repeat = $true; blank = $true },
            @{ name = 'Quarter'; form = 'outline'; where = 1 }) }
    'field-subtotals'     = @{ layout = 2; rows = @('Region', 'Quarter', 'Product'); cols = @(); fields = @(
            @{ name = 'Region'; sub = $false },
            @{ name = 'Quarter'; where = 2; blank = $true }) }
    'field-cols'          = @{ layout = 0; rows = @('Product'); cols = @('Quarter', 'Region'); fields = @(
            @{ name = 'Quarter'; sub = $false }) }
    'field-showall'       = @{ layout = 0; rows = @('Product', 'Region'); page = 'Quarter'; pick = 'Q1'; fields = @(
            @{ name = 'Region'; all = $true }) }
}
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
foreach ($name in $variants.Keys) {
    $v = $variants[$name]
    $wb = Busy { $x.Workbooks.Open("$Corpus\pivot.xlsx") }
    $pt = Busy { $wb.Worksheets.Item('Pivot').PivotTables(1) }
    # Fields placed anew: rows, columns, a filter, then a second value.
    if ($v.ContainsKey('rows') -or $v.ContainsKey('cols')) {
        foreach ($f in 'Region', 'Product', 'Quarter') { Busy { $pt.PivotFields($f).Orientation = 0 } }
        $n = 1; foreach ($f in @($v.rows)) { if ($f) { Busy { $pt.PivotFields($f).Orientation = 1 }; Busy { $pt.PivotFields($f).Position = $n }; $n++ } }
        $cols = if ($v.ContainsKey('cols')) { @($v.cols) } else { @('Quarter') }
        if (-not $v.ContainsKey('rows')) { foreach ($f in 'Region', 'Product') { Busy { $pt.PivotFields($f).Orientation = 1 } } }
        $n = 1; foreach ($f in $cols) { if ($f) { Busy { $pt.PivotFields($f).Orientation = 2 }; Busy { $pt.PivotFields($f).Position = $n }; $n++ } }
    }
    if ($v.page) {
        Busy { $pt.PivotFields($v.page).Orientation = 3 }
        Busy { $pt.PivotFields($v.page).CurrentPage = $v.pick }
    }
    if ($v.sum) {
        Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Sum of Units', -4157) } | Out-Null
        Busy { $pt.DataPivotField.Orientation = $(if ($v.sum -eq 'rows') { 1 } else { 2 }) }
        Busy { $pt.DataPivotField.Position = $v.at }
    }
    Busy { $pt.ManualUpdate = $true }
    Busy { $pt.RowAxisLayout($v.layout) }
    foreach ($f in @($v.fields)) {
        if (-not $f) { continue }
        $pf = Busy { $pt.PivotFields($f.name) }
        if ($f.form -eq 'tabular') { Busy { $pf.LayoutForm = 0 } }
        if ($f.form -eq 'outline') { Busy { $pf.LayoutForm = 1 }; Busy { $pf.LayoutCompactRow = $false } }
        if ($f.ContainsKey('sub')) { Busy { SetSubtotals $pf $f.sub } }
        if ($f.where) { Busy { $pf.LayoutSubtotalLocation = $f.where } }
        if ($f.blank) { Busy { $pf.LayoutBlankLine = $true } }
        if ($f.repeat) { Busy { $pf.RepeatLabels = $true } }
        if ($f.all) { Busy { $pf.ShowAllItems = $true } }
    }
    if ($v.repeat) { Busy { $pt.RepeatAllLabels(2) } }
    function Fields($pt, $kind) { $n = $pt.$kind().Count; for ($i = 1; $i -le $n; $i++) { $pt.$kind($i) } }
    foreach ($pf in (Busy { Fields $pt 'RowFields' })) {
        if ((Busy { $pf.Name }) -eq (Busy { $pt.DataPivotField.Name })) { continue }
        if ($v.blank) { Busy { $pf.LayoutBlankLine = $true } }
        if ($v.where) { Busy { $pf.LayoutSubtotalLocation = $v.where } }
        if ($v.ContainsKey('subtotals')) { Busy { SetSubtotals $pf $v.subtotals } }
    }
    if ($v.ContainsKey('grand')) { Busy { $pt.RowGrand = $v.grand }; Busy { $pt.ColumnGrand = $v.grand } }
    Busy { $pt.ManualUpdate = $false }
    Busy { $pt.RefreshTable() } | Out-Null
    $rf = (Busy { Fields $pt 'RowFields' | ForEach-Object { $_.Name } }) -join ','
    $cf = (Busy { Fields $pt 'ColumnFields' | ForEach-Object { $_.Name } }) -join ','
    $addr = Busy { $pt.TableRange1.Address() }
    Busy { $wb.SaveAs("$Out\pivot-$name.xlsx", 51) }
    "pivot-$name.xlsx: $addr rows=[$rf] cols=[$cf]"
    Busy { $wb.Close($false) }
}

# ---- Pivot captions, number formats and a filter on numbers -----------
# The corpus table given value fields with number formats and captions,
# a field and two items names of their own (pivot-captions), then
# rearranged by Excel (pivot-captions-moved); and filtered on Units, a
# column of numbers no table had used as a field (pivot-filter-number),
# and with Units down the rows (pivot-units-rows).
$wb = Busy { $x.Workbooks.Open("$Corpus\pivot.xlsx") }
$pt = Busy { $wb.Worksheets.Item('Pivot').PivotTables(1) }
$df = Busy { $pt.DataFields(1) }
Busy { $df.NumberFormat = '#,##0.00' }
Busy { $df.Caption = 'Total Amount' }
$du = Busy { $pt.AddDataField($pt.PivotFields('Units'), 'Units sold', -4157) }
Busy { $du.NumberFormat = '0.0' }
Busy { $pt.PivotFields('Region').Caption = 'Area' }
Busy { $pt.PivotFields('Area').PivotItems('North').Caption = 'Northern' }
Busy { $pt.PivotFields('Quarter').PivotItems('Q2').Caption = 'Second' }
Busy { $pt.RefreshTable() } | Out-Null
Busy { $wb.SaveAs("$Out\pivot-captions.xlsx", 51) }
"pivot-captions.xlsx: $(Busy { $pt.TableRange1.Address() })"
# Quarter and Area down the rows, Product across the top, tabular.
Busy { $pt.ManualUpdate = $true }
Busy { $pt.PivotFields('Product').Orientation = 2 }
Busy { $pt.PivotFields('Product').Position = 1 }
Busy { $pt.PivotFields('Quarter').Orientation = 1 }
Busy { $pt.PivotFields('Quarter').Position = 1 }
Busy { $pt.PivotFields('Area').Position = 2 }
Busy { $pt.RowAxisLayout(1) }
Busy { $pt.ManualUpdate = $false }
Busy { $pt.RefreshTable() } | Out-Null
Busy { $wb.SaveAs("$Out\pivot-captions-moved.xlsx", 51) }
"pivot-captions-moved.xlsx: $(Busy { $pt.TableRange1.Address() })"
Busy { $wb.Close($false) }
$wb = Busy { $x.Workbooks.Open("$Corpus\pivot.xlsx") }
$pt = Busy { $wb.Worksheets.Item('Pivot').PivotTables(1) }
Busy { $pt.PivotFields('Product').Orientation = 0 }
Busy { $pt.PivotFields('Units').Orientation = 3 }
Busy { $pt.PivotFields('Units').CurrentPage = '7' }
Busy { $pt.RefreshTable() } | Out-Null
Busy { $wb.SaveAs("$Out\pivot-filter-number.xlsx", 51) }
"pivot-filter-number.xlsx: $(Busy { $pt.TableRange1.Address() })"
Busy { $wb.Close($false) }
$wb = Busy { $x.Workbooks.Open("$Corpus\pivot.xlsx") }
$pt = Busy { $wb.Worksheets.Item('Pivot').PivotTables(1) }
Busy { $pt.PivotFields('Product').Orientation = 0 }
Busy { $pt.PivotFields('Region').Orientation = 2 }
Busy { $pt.PivotFields('Quarter').Orientation = 0 }
Busy { $pt.PivotFields('Units').Orientation = 1 }
Busy { $pt.RefreshTable() } | Out-Null
Busy { $wb.SaveAs("$Out\pivot-units-rows.xlsx", 51) }
"pivot-units-rows.xlsx: $(Busy { $pt.TableRange1.Address() })"
Busy { $wb.Close($false) }

# ---- Threaded comments and notes ---------------------------------------
$wb = $x.Workbooks.Add()
$b = $wb.Sheets(1); $b.Name = 'Budget'
$b.Range('A1').Value2 = 'Item'; $b.Range('B1').Value2 = 'Cost'
$b.Range('A2').Value2 = 'Rent'; $b.Range('B2').Value2 = 1200
$t = $b.Range('B2').AddCommentThreaded('Is this right?')
$t.AddReply('Yes, checked.') | Out-Null
$b.Range('C3').AddCommentThreaded('Second thread') | Out-Null
$b.Range('D4').AddComment('Old note') | Out-Null
$o = $wb.Sheets.Add([Type]::Missing, $b); $o.Name = 'Other'
$o.Range('A1').AddComment('Plain note') | Out-Null
$wb.SaveAs("$Out\threads-src.xlsx", 51)
$wb.Close($false)
"threads-src.xlsx"

# ---- A header picture beside a note --------------------------------------
# Both live in VML drawings bound in by relationships of one type.
$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Report'
$s.Range('A1').Value2 = 'Item'; $s.Range('B2').Value2 = 42
$s.Range('B2').AddComment('Old note') | Out-Null
$logo = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\assets\icon\hicolor\32.png")
$s.PageSetup.LeftHeaderPicture.Filename = $logo
$s.PageSetup.LeftHeader = '&G'
$s.PageSetup.CenterFooter = 'Page &P'
$wb.SaveAs("$Out\header-picture.xlsx", 51)
$wb.Close($false)
"header-picture.xlsx"

# ---- Pictures in every section of headers and footers --------------------
# On eight sheets: alone, with text, cropped, sized and recoloured, on a
# scaled page, and on first and even pages. `$logo` is 192 by 96 pixels, and
# `$fine` the same at 144 dots per inch.
$wb = $x.Workbooks.Add()
while ($wb.Worksheets.Count -lt 8) { [void]$wb.Worksheets.Add() }
Add-Type -AssemblyName System.Drawing
$logo = "$Out\logo.png"; $fine = "$Out\logo144.png"
foreach ($pair in @(@($logo, 96), @($fine, 144))) {
    $image = [Drawing.Bitmap]::new(192, 96)
    $image.SetResolution($pair[1], $pair[1])
    $paint = [Drawing.Graphics]::FromImage($image)
    $paint.Clear([Drawing.Color]::FromArgb(200, 60, 30))
    $paint.FillRectangle([Drawing.SolidBrush]::new([Drawing.Color]::FromArgb(30, 90, 200)), 0, 0, 96, 48)
    $image.Save($pair[0]); $paint.Dispose(); $image.Dispose()
}
function Put($setup, $section, $text) {
    $setup."${section}Picture".Filename = $logo
    $setup.$section = $text
    $setup."${section}Picture"
}
foreach ($s in $wb.Worksheets) { $s.Range('A1').Value2 = 'x'; $s.PageSetup.PaperSize = 9 }
$six = 'LeftHeader', 'CenterHeader', 'RightHeader', 'LeftFooter', 'CenterFooter', 'RightFooter'
$p = $wb.Worksheets(1).PageSetup; foreach ($at in $six) { [void](Put $p $at '&G') }
$p = $wb.Worksheets(2).PageSetup
[void](Put $p LeftHeader 'Ab&GCd'); [void](Put $p CenterHeader "&G`nBelow"); $p.RightHeader = 'Plain'
[void](Put $p LeftFooter "Above`n&G"); [void](Put $p CenterFooter 'Ab&GCd'); $p.RightFooter = 'Plain'
$p = $wb.Worksheets(3).PageSetup
$g = Put $p LeftHeader '&G'; $g.CropLeft = 24; $g.CropTop = 12
$g = Put $p CenterHeader '&G'; $g.LockAspectRatio = 0; $g.Width = 50; $g.Height = 60
(Put $p RightHeader '&G').ColorType = 2
(Put $p LeftFooter '&G').ColorType = 3
(Put $p CenterFooter '&G').ColorType = 4
$g = Put $p RightFooter '&G'; $g.Brightness = 0.7; $g.Contrast = 0.3
$p = $wb.Worksheets(4).PageSetup; $p.Zoom = 50; [void](Put $p LeftHeader '&G'); $p.RightHeader = 'Plain'
$p = $wb.Worksheets(5).PageSetup; $p.Zoom = 50; $p.ScaleWithDocHeaderFooter = $false
[void](Put $p LeftHeader '&G'); $p.RightHeader = 'Plain'
$p = $wb.Worksheets(6).PageSetup
$p.LeftHeaderPicture.Filename = $fine; $p.LeftHeader = '&G'
$p.DifferentFirstPageHeaderFooter = $true; $p.OddAndEvenPagesHeaderFooter = $true
$p.FirstPage.CenterHeader.Picture.Filename = $logo; $p.FirstPage.CenterHeader.Text = '&G'
$p.EvenPage.RightFooter.Picture.Filename = $logo; $p.EvenPage.RightFooter.Text = '&G'
$wb.Worksheets(6).Range('A120').Value2 = 'y'
$p = $wb.Worksheets(7).PageSetup
$p.LeftHeader = '&G'; $p.CenterHeaderPicture.Filename = $logo; [void](Put $p RightHeader '&G&G')
$p = $wb.Worksheets(8).PageSetup; $p.BlackAndWhite = $true
[void](Put $p LeftHeader '&28Big&G'); (Put $p RightHeader '&G').Height = 36
$wb.SaveAs("$Out\header-pictures.xlsx", 51)
$wb.Close($false)
Remove-Item $logo, $fine
"header-pictures.xlsx"

# ---- Notes in boxes of their own, and threads over several lines -------
# A note over two lines in a box moved and resized, one shown all the
# time, one where Excel puts it, and a thread whose first comment has two
# lines and whose two replies are both the account's.
$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Notes'
$s.Range('A1').Value2 = 'Item'; $s.Range('B2').Value2 = 42
$n = $s.Range('B2').AddComment("First line`nSecond line")
$n.Shape.Left = 300; $n.Shape.Top = 100; $n.Shape.Width = 200; $n.Shape.Height = 90
$n = $s.Range('C5').AddComment('Always shown'); $n.Visible = $true
$s.Range('E3').AddComment('Default box') | Out-Null
$t = $s.Range('D8').AddCommentThreaded("First line`nsecond line")
$t.AddReply('Reply one') | Out-Null
$t.AddReply('Reply two') | Out-Null
$wb.SaveAs("$Out\notes-src.xlsx", 51)
$wb.Close($false)
"notes-src.xlsx"

# ---- A sheet with charts, a shape, a picture and sparklines --------------
# What a copy of the sheet has to take along. One chart and one sparkline
# also read another sheet, which a copy keeps reading.
$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Data'
$o = $wb.Sheets.Add([Type]::Missing, $s); $o.Name = 'Other'
$rows = @(@('Month', 'North', 'South', 'East'), @('Jan', 10, 20, 30), @('Feb', 15, 18, 25), @('Mar', 12, 22, 28))
for ($r = 0; $r -lt 4; $r++) { for ($c = 0; $c -lt 4; $c++) { $s.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] } }
for ($r = 1; $r -le 4; $r++) { $o.Cells($r, 1).Formula = [string](5 * $r); $o.Cells(1, $r).Formula = [string](3 * $r) }
$chart = $s.Shapes.AddChart2(-1, 51, 300, 10, 300, 180).Chart
$chart.SetSourceData($s.Range('A1:D4'))
$chart = $s.Shapes.AddChart2(-1, 4, 300, 200, 300, 180).Chart
while ($chart.SeriesCollection().Count -gt 0) { $chart.SeriesCollection(1).Delete() }
$series = $chart.SeriesCollection().NewSeries()
$series.Values = '=Other!$A$1:$A$4'
$series.Name = '=Data!$B$1'
$series = $chart.SeriesCollection().NewSeries()
$series.Values = '=Data!$C$2:$C$4'
$series.XValues = '=Data!$A$2:$A$4'
$box = $s.Shapes.AddShape(1, 10, 120, 120, 50)
$box.TextFrame2.TextRange.Text = 'A note in a box'
$s.Shapes.AddPicture($logo, 0, -1, 10, 190, 32, 32) | Out-Null
$s.Range('E2:E4').SparklineGroups.Add(1, 'Data!B2:D4') | Out-Null
$s.Range('F2').SparklineGroups.Add(2, 'Other!A1:D1') | Out-Null
$wb.SaveAs("$Out\sheet-copy.xlsx", 51)
$wb.Close($false)
"sheet-copy.xlsx"

# ---- A table read by structured references, before and after Convert to Range
# Every form of structured reference, inside the table, beside it, on
# another sheet and in defined names.
$wb = $x.Workbooks.Add()
$d = $wb.Sheets(1); $d.Name = 'Data'
$rows = @(
    @('Region', 'Qty', 'Price'),
    @('East', 3, 10),
    @('West', 5, 4),
    @('East', 2, 7),
    @('North', 6, 2)
)
for ($r = 0; $r -lt $rows.Count; $r++) {
    for ($c = 0; $c -lt 3; $c++) { $d.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] }
}
$lo = $d.ListObjects.Add(1, $d.Range('A1:C5'), [Type]::Missing, 1)
$lo.Name = 'Sales'
# Calculated columns: this row, a this-row span, an unqualified column.
$d.Range('D1').Value2 = 'Amount'
$d.Range('D2').Formula = '=[@Qty]*[@Price]'
$d.Range('E1').Value2 = 'Span'
$d.Range('E2').Formula = '=SUM(Sales[@[Qty]:[Price]])'
$d.Range('F1').Value2 = 'Share'
$d.Range('F2').Formula = '=[@Amount]/SUM([Amount])'
$lo.ShowTotals = $true
$lo.ListColumns('Region').TotalsCalculation = 0
$d.Range('A6').Value2 = 'Total'
$lo.ListColumns('Qty').TotalsCalculation = 1
$lo.ListColumns('Amount').TotalsCalculation = 1
$lo.ListColumns('Price').TotalsCalculation = 2
# Outside the table, on its sheet.
$same = [ordered]@{
    'H2'  = '=SUM(Sales[Qty])'
    'H3'  = '=Sales[[#Headers],[Qty]]'
    'H4'  = '=SUM(Sales[[Qty]:[Price]])'
    'H5'  = '=Sales[[#Totals],[Amount]]'
    'H6'  = '=ROWS(Sales[#All])'
    'H7'  = '=ROWS(Sales[#Data])'
    'H8'  = '=COUNTA(Sales[#Headers])'
    'H9'  = '=SUM(Sales[[#Data],[#Totals],[Qty]])'
    'H10' = '=SUM(Sales[#Totals])'
    'H11' = '=SUM(Sales)'
    'H12' = '=COUNTA(Sales[[#Headers],[Region]:[Price]])'
    'H13' = '=SUM(Sales[[#All],[Amount]])'
    'H14' = '=SUM(Sales[[#Totals],[Qty]:[Price]])'
    'H15' = '=INDEX(Sales[[#Data],[Qty]:[Amount]],2,3)'
    'H16' = '=SUM(TotalQty)'
    'H17' = '=SUM(Sales[Qty],Sales[Price])'
    'H18' = '=COUNTIF(Sales[Region],"East")'
    'I3'  = '=Sales[@Qty]'
    'I4'  = '=Sales[@[Region]:[Qty]]'
}
foreach ($k in $same.Keys) { $d.Range($k).Formula2 = $same[$k] }
# On another sheet.
$o = $wb.Sheets.Add([Type]::Missing, $d); $o.Name = 'Report Sheet'
$other = [ordered]@{
    'A1' = '=SUM(Sales[Amount])'
    'A2' = '=Sales[[#Headers],[Region]]'
    'A3' = '=INDEX(Sales[Region],2)'
    'A4' = '=COUNTIF(Sales[Region],"East")'
    'A5' = '=SUM(Sales[[#Totals],[Qty]])'
    'A6' = '=ROWS(Sales[#All])'
    'A7' = '=SUM(Sales[[Qty]:[Price]])'
    'A8' = '=SUM(TotalQty)'
    'A9' = '=COUNTA(RegionList)'
    'A10' = '=SUM(INDIRECT("Sales[Qty]"))'
}
foreach ($k in $other.Keys) { $o.Range($k).Formula2 = $other[$k] }
# Defined names that read the table.
$wb.Names.Add('TotalQty', '=Sales[Qty]') | Out-Null
$wb.Names.Add('RegionList', '=Sales[Region]') | Out-Null
$wb.Names.Add('SalesHeaders', '=Sales[#Headers]') | Out-Null
# Conditional formatting and validation: structured references are not
# allowed in their formulas, so they read the table by a name.
try {
    $fc = $d.Range('B2:B5').FormatConditions.Add(2, 0, '=B2>AVERAGE(Sales[Qty])')
    'cf with a structured reference: accepted'
} catch { 'cf with a structured reference: refused' }
$fc = $d.Range('C2:C5').FormatConditions.Add(2, 0, '=C2>AVERAGE(TotalQty)')
$fc.Interior.Color = 255
try {
    $v = $o.Range('C1').Validation
    $v.Add(3, 1, 1, '=Sales[Region]')
    'validation with a structured reference: accepted'
} catch { 'validation with a structured reference: refused' }
$v = $o.Range('C2').Validation
$v.Add(3, 1, 1, '=RegionList')
$v = $o.Range('C3').Validation
$v.Add(3, 1, 1, '=INDIRECT("Sales[Region]")')
$x.CalculateFull()
$wb.SaveAs("$Out\table-src.xlsx", 51)
$lo.Unlist()
$x.CalculateFull()
$wb.SaveAs("$Out\table-unlisted.xlsx", 51)
$wb.Close($false)
"table-src.xlsx, table-unlisted.xlsx"

# ---- Phonetic guides ----------------------------------------------------
# Excel authors guides only with Japanese among its editing languages
# (Range.Phonetics is null and Characters.PhoneticCharacters is ignored
# otherwise), so Excel writes the cells, the guides are put into its
# shared strings as Excel writes them, and Excel opens and saves the
# result, which keeps them.
function U([int[]] $c) { -join ($c | ForEach-Object { [char]$_ }) }
$tokyo = U 0x6771, 0x4EAC; $osaka = U 0x5927, 0x962A; $shi = U 0x5E02
$yamada = U 0x5C71, 0x7530; $taro = U 0x592A, 0x90CE
$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Names'
$s.Range('A1').Value2 = $tokyo
$s.Range('A2').Value2 = $osaka + $shi
$s.Range('A3').Value2 = $yamada + $taro
$s.Range('A3').Characters(1, 2).Font.Bold = $true
$s.Range('A4').Value2 = 'plain'
$base = "$env:TEMP\zcel-phonetic-base.xlsx"
$wb.SaveAs($base, 51)
$wb.Close($false)
Add-Type -AssemblyName System.IO.Compression
$zip = [IO.Compression.ZipFile]::Open($base, 'Update')
function Patch($name, [scriptblock] $f) {
    $e = $zip.GetEntry($name)
    $r = New-Object IO.StreamReader($e.Open()); $xml = $r.ReadToEnd(); $r.Close()
    $new = & $f $xml
    $e.Delete()
    $w = New-Object IO.StreamWriter($zip.CreateEntry($name).Open(), (New-Object Text.UTF8Encoding($false)))
    $w.Write($new); $w.Close()
}
$guide = @{ tokyo = U 0x30C8, 0x30A6, 0x30AD, 0x30E7, 0x30A6
    osaka = U 0x304A, 0x304A, 0x3055, 0x304B; shi = U 0x3057
    yamada = U 0x30E4, 0x30DE, 0x30C0; taro = U 0x30BF, 0x30ED, 0x30A6 }
# The guides' font, added after Excel's own.
$script:pf = 0
Patch 'xl/styles.xml' {
    param($xml)
    $font = '<font><sz val="6"/><name val="Yu Gothic"/><family val="3"/><charset val="128"/><scheme val="minor"/></font>'
    $m = [regex]::Match($xml, '<fonts count="(\d+)"')
    $script:pf = [int]$m.Groups[1].Value
    $xml.Replace($m.Value, "<fonts count=`"$($script:pf + 1)`"").Replace('</fonts>', "$font</fonts>")
}
Patch 'xl/sharedStrings.xml' {
    param($xml)
    $xml.Replace("<t>$tokyo</t></si>",
        "<t>$tokyo</t><rPh sb=`"0`" eb=`"2`"><t>$($guide.tokyo)</t></rPh><phoneticPr fontId=`"$($script:pf)`"/></si>").
    Replace("<t>$osaka$shi</t></si>",
        "<t>$osaka$shi</t><rPh sb=`"0`" eb=`"2`"><t>$($guide.osaka)</t></rPh><rPh sb=`"2`" eb=`"3`"><t>$($guide.shi)</t></rPh><phoneticPr fontId=`"$($script:pf)`" type=`"Hiragana`" alignment=`"center`"/></si>").
    Replace("<t>$taro</t></r></si>",
        "<t>$taro</t></r><rPh sb=`"0`" eb=`"2`"><t>$($guide.yamada)</t></rPh><rPh sb=`"2`" eb=`"4`"><t>$($guide.taro)</t></rPh><phoneticPr fontId=`"$($script:pf)`"/></si>")
}
Patch 'xl/worksheets/sheet1.xml' {
    param($xml)
    ($xml -replace '<c r="A1"( s="\d+")? t="s">', '<c r="A1"$1 t="s" ph="1">').
        Replace('</sheetData>', "</sheetData><phoneticPr fontId=`"$($script:pf)`"/>")
}
$zip.Dispose()
$wb = $x.Workbooks.Open($base)
$wb.SaveAs("$Out\phonetic.xlsx", 51)
$wb.Close($false)
Remove-Item $base
"phonetic.xlsx"

# ---- Two charts, each with its style and colours parts ------------------
$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Sales'
$rows = @(@('Month', 'North', 'South'), @('Jan', 10, 30), @('Feb', 40, -5), @('Mar', 25, 15))
for ($r = 0; $r -lt $rows.Count; $r++) {
    for ($c = 0; $c -lt 3; $c++) { $s.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] }
}
$a = $s.Shapes.AddChart2(201, 51, 250, 10, 300, 180)   # clustered column
$a.Chart.SetSourceData($s.Range('A1:C4'))
$a.Chart.ChartTitle.Text = 'Columns'
$b = $s.Shapes.AddChart2(227, 4, 250, 200, 300, 180)   # line
$b.Chart.SetSourceData($s.Range('A1:C4'))
$b.Chart.ChartTitle.Text = 'Lines'
$wb.SaveAs("$Out\charts-src.xlsx", 51)
$wb.Close($false)
"charts-src.xlsx"

# ---- Charts edited: series taken out and added, colours, lines, axes -----
# Excel's own edits to the charts of charts-src.xlsx, which zcel's are
# compared with: the column chart loses North and gets it back last, South
# turns red, and its axes get titles, bounds, a unit and a format, the
# value axis losing its gridlines; the line chart's North gets a green
# line 4 points wide, South markers, and a series named in the chart.
$wb = $x.Workbooks.Open("$Out\charts-src.xlsx")
$s = $wb.Sheets(1)
$c = $s.ChartObjects(1).Chart
$c.SeriesCollection(1).Delete()
$n = $c.SeriesCollection().NewSeries()
$n.Name = '=Sales!$B$1'; $n.Values = '=Sales!$B$2:$B$4'; $n.XValues = '=Sales!$A$2:$A$4'
$c.SeriesCollection(1).Format.Fill.ForeColor.RGB = 0x0000FF      # red, as BGR
$v = $c.Axes(2)
$v.HasTitle = $true; $v.AxisTitle.Text = 'Amount'
$v.MinimumScale = -10; $v.MaximumScale = 50; $v.MajorUnit = 10
$v.TickLabels.NumberFormat = '0.0'
$v.HasMajorGridlines = $false
$k = $c.Axes(1); $k.HasTitle = $true; $k.AxisTitle.Text = 'Month'
$c = $s.ChartObjects(2).Chart
$l = $c.SeriesCollection(1)
$l.Format.Line.ForeColor.RGB = 0x50B000                          # 00B050
$l.Format.Line.Weight = 4
$c.SeriesCollection(2).MarkerStyle = 8                            # circle
$n = $c.SeriesCollection().NewSeries()
$n.Name = 'Copy'; $n.Values = '=Sales!$C$2:$C$4'; $n.XValues = '=Sales!$A$2:$A$4'
$wb.SaveAs("$Out\chart-edited.xlsx", 51)
$wb.Close($false)
"chart-edited.xlsx"

# ---- A chart with what zcel keeps but does not draw ---------------------
$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Sales'
$rows = @(@('Month', 'North', 'South', 'Margin', 'Spread'),
    @('Jan', 10, 30, 0.12, 2), @('Feb', 40, 25, 0.3, 4), @('Mar', 25, 15, 0.22, 3), @('Apr', 35, 20, 0.28, 5))
for ($r = 0; $r -lt $rows.Count; $r++) {
    for ($c = 0; $c -lt 5; $c++) { $s.Cells($r + 1, $c + 1).Formula = [string]$rows[$r][$c] }
}
$ch = $s.Shapes.AddChart2(201, 51, 300, 10, 400, 250).Chart   # clustered column
$ch.SetSourceData($s.Range('A1:D5'), 2)                         # series down the columns
$ch.ChartTitle.Text = 'Sales'
$north = $ch.SeriesCollection(1)
$north.HasDataLabels = $true
$north.Trendlines().Add(-4132) | Out-Null                       # linear
$north.ErrorBar(1, 1, -4114, '=Sales!$E$2:$E$5', '=Sales!$E$2:$E$5') | Out-Null   # y, both, custom
$margin = $ch.SeriesCollection(3)
$margin.ChartType = 65                                          # line with markers
$margin.AxisGroup = 2                                           # secondary
$margin.HasDataLabels = $true
$wb.SaveAs("$Out\chart-extras.xlsx", 51)
$wb.Close($false)
"chart-extras.xlsx"

# ---- A table's header, totals and new rows moving the cells below ---------
# A table with cells under it in its columns and beside them, formulas, names,
# a conditional format and validation reading them, and a second table below;
# then what Excel makes of it when the totals row is shown, a row is added at
# the end (as Tab from the last cell does), the header row is hidden and shown
# with the row above it taken, and two rows are pasted under it.
function TableRowsSource {
    $wb = $x.Workbooks.Add()
    $d = $wb.Sheets(1); $d.Name = 'Data'
    $cells = [ordered]@{
        B2 = 'Name'; C2 = 'Qty'; B3 = 'a'; C3 = '1'; B4 = 'b'; C4 = '2'; B5 = 'c'; C5 = '3'
        B6 = 'x6'; C7 = 'y7'; E6 = 'e6'; B9 = 'Code'; C9 = 'Size'; B10 = 'k'; C10 = '9'
        H1 = 'p'; I1 = '7'; H2 = 'q'; I2 = '8'
        F1 = '=B6&C7'; F2 = '=SUM(B6:C8)'; F3 = '=SUM(C3:C12)'; F4 = '=E6'; F5 = '=SUM(B6:E6)'
        F7 = '=C3'
    }
    # Written before the tables are made, so none grows over them.
    foreach ($k in $cells.Keys) { $d.Range($k).Formula = $cells[$k] }
    $lo = $d.ListObjects.Add(1, $d.Range('B2:C5'), [Type]::Missing, 1); $lo.Name = 'T'
    $u = $d.ListObjects.Add(1, $d.Range('B9:C10'), [Type]::Missing, 1); $u.Name = 'U'
    # Typed beside the table, a calculated column joins it.
    $d.Range('D2').Formula = 'Dbl'
    $d.Range('D3').Formula = '=[@Qty]*2'
    $d.Range('F6').Formula = '=SUM(T[Qty])'
    $wb.Names.Add('Below', '=Data!$B$6') | Out-Null
    $wb.Names.Add('Span', '=Data!$C$3:$C$12') | Out-Null
    $fc = $d.Range('B6:C6').FormatConditions.Add(2, 0, '=B6<>""')
    $fc.Interior.Color = 255
    $d.Range('C7').Validation.Add(1, 1, 1, '0', '99') | Out-Null
    $wb, $d, $lo
}
$wb, $d, $lo = TableRowsSource
$wb.SaveAs("$Out\table-rows-src.xlsx", 51)
$lo.ShowTotals = $true
$wb.SaveAs("$Out\table-rows-totals.xlsx", 51)
$wb.Close($false)
$wb, $d, $lo = TableRowsSource
$lo.ListRows.Add() | Out-Null
$wb.SaveAs("$Out\table-rows-added.xlsx", 51)
$wb.Close($false)
$wb, $d, $lo = TableRowsSource
$lo.ShowHeaders = $false
$d.Range('B2').Formula = 'p2'
$lo.ShowHeaders = $true
$wb.SaveAs("$Out\table-rows-header.xlsx", 51)
$wb.Close($false)
$wb, $d, $lo = TableRowsSource
Save-Clipboard
$d.Range('H1:I2').Copy() | Out-Null
$d.Paste($d.Range('B6'))
$wb.SaveAs("$Out\table-rows-pasted.xlsx", 51)
$wb.Close($false)
"table-rows-src.xlsx, table-rows-totals.xlsx, table-rows-added.xlsx, table-rows-header.xlsx, table-rows-pasted.xlsx"

# ---- Sparklines spaced by date, and a group with every option ----------
# Dates days 0, 1, 9, 10 and 31 apart in row 1, one missing in row 4.
$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Data'
$dates = '2024-01-01', '2024-01-02', '2024-01-10', '2024-01-11', '2024-02-01'
$rows = @(@(3, 5, 2, 6, 4), @(1, -2, 3, -1, 2))
for ($c = 0; $c -lt 5; $c++) {
    $s.Cells(1, $c + 1).Formula = $dates[$c]
    if ($c -ne 2) { $s.Cells(4, $c + 1).Formula = $dates[$c] }
    for ($r = 0; $r -lt 2; $r++) { $s.Cells($r + 2, $c + 1).Formula = [string]$rows[$r][$c] }
}
$s.Columns('F:H').ColumnWidth = 30
$s.Rows('2:3').RowHeight = 40
$g = $s.Range('F2').SparklineGroups.Add(1, 'Data!A2:E2'); $g.DateRange = 'Data!A1:E1'
$g = $s.Range('G2').SparklineGroups.Add(2, 'Data!A2:E2'); $g.DateRange = 'Data!A1:E1'
$g = $s.Range('H2').SparklineGroups.Add(1, 'Data!A2:E2'); $g.DateRange = 'Data!A4:E4'
$g = $s.Range('F3').SparklineGroups.Add(2, 'Data!A2:E2')
$g.Points.Firstpoint.Visible = $true; $g.Points.Lastpoint.Visible = $true
$g.Points.Lastpoint.Color.Color = 0x00FF00
$g.Axes.Horizontal.RightToLeftPlotOrder = $true
$g = $s.Range('G3').SparklineGroups.Add(1, 'Data!A3:E3')
foreach ($p in 'Markers', 'Highpoint', 'Lowpoint', 'Firstpoint', 'Lastpoint', 'Negative') { $g.Points.$p.Visible = $true }
$g.Points.Highpoint.Color.Color = 0x00FF00
$g.Axes.Horizontal.Axis.Visible = $true
$g.Axes.Vertical.MinScaleType = 3; $g.Axes.Vertical.CustomMinScaleValue = -5
$g.Axes.Vertical.MaxScaleType = 1
$g.Axes.Horizontal.RightToLeftPlotOrder = $true
$g.DisplayBlanksAs = 3; $g.DisplayHidden = $true; $g.LineWeight = 1.5
$wb.SaveAs("$Out\sparkline-dates.xlsx", 51)
$wb.Close($false)
"sparkline-dates.xlsx"

# ---- AutoFilter conditions, one per sheet, applied by Excel -------------
# Text, numbers, dates and a column mixing numbers with text (some of it
# text that looks like a number), each filtered by a condition of the kind
# Excel's Number, Text and Date Filters menus set. Excel saves the rows it
# hid and what it writes for each condition.
$wb = $x.Workbooks.Add()
$rows = @(
    @('Name', 'Amount', 'Date', 'Code'),
    @('apple', '10', '2026-11-15', '101'),
    @('banana', '20', '2026-11-14', 'A1'),
    @('pear', '30', '2026-11-16', '12'),
    @('Apricot', '5', '2025-10-11', 'b2'),
    @('grape', '25', '2027-12-20', '1'),
    @('', '', '', ''),
    @('mango', '15', '2026-09-16', '210'),
    @('kiwi', '40', '2027-01-14', 'x'),
    @('plum', '20', '2026-03-01', "'10"),
    @('lime', '-5', '2026-03-15', "'1"),
    @('fig', '35.5', '2025-12-31', 'apple pie'),
    @('a*b', '0', '2026-01-02', '10')
)
$filters = @(
    @('num-noteq', 2, '<>20', 0, $null),
    @('num-gt', 2, '>15', 0, $null),
    @('num-le', 2, '<=15', 0, $null),
    @('num-between', 2, '>=10', 1, '<=30'),
    @('num-or', 2, '<10', 2, '>30'),
    @('text-begins', 1, '=ap*', 0, $null),
    @('text-ends', 1, '=*e', 0, $null),
    @('text-contains', 1, '=*an*', 0, $null),
    @('text-notcontains', 1, '<>*an*', 0, $null),
    @('text-gt', 1, '>kiwi', 0, $null),
    @('text-tilde', 1, '=*~**', 0, $null),
    @('text-or', 1, '=pear', 2, '=fig'),
    @('mixed-contains', 4, '=*1*', 0, $null),
    @('mixed-gt', 4, '>10', 0, $null),
    @('mixed-gt-text', 4, '>b', 0, $null),
    @('mixed-ne', 4, '<>10', 0, $null),
    @('mixed-q', 4, '=??', 0, $null),
    @('mixed-nonblank', 4, '<>', 0, $null),
    @('top3', 2, '3', 3, $null),
    @('bottom20pc', 2, '20', 6, $null),
    @('above-avg', 2, 33, 11, $null),
    @('below-avg', 2, 34, 11, $null),
    @('q1', 3, 17, 11, $null),
    @('march', 3, 23, 11, $null),
    @('date-after', 3, '>46082', 0, $null),
    @('date-between', 3, '>=46082', 1, '<=46100')
)
$first = $true
foreach ($f in $filters) {
    if ($first) { $s = $wb.Sheets(1); $first = $false } else { $s = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
    $s.Name = $f[0]
    for ($r = 0; $r -lt $rows.Count; $r++) {
        for ($c = 0; $c -lt 4; $c++) {
            $v = $rows[$r][$c]
            if ($v -ne '') { $s.Cells($r + 1, $c + 1).Formula = $v }
        }
    }
    $s.Range('C2:C13').NumberFormat = 'yyyy-mm-dd'
    $range = $s.Range('A1:D13')
    if ($null -ne $f[4]) { $range.AutoFilter($f[1], $f[2], $f[3], $f[4]) | Out-Null }
    elseif ($f[3] -ne 0) { $range.AutoFilter($f[1], $f[2], $f[3]) | Out-Null }
    else { $range.AutoFilter($f[1], $f[2]) | Out-Null }
}
$wb.Sheets(1).Activate()
$wb.SaveAs("$Out\filters.xlsx", 51)
$wb.Close($false)
"filters.xlsx"

# ---- Rich text runs of other sizes, raised and lowered, rows fitted -----
# Excel's AutoFit sets each row's height (ht) for its runs; the rows are
# fitted on a screen at 150%, so Excel stores heights for that screen.
$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Runs'
$s.Columns('A').ColumnWidth = 30
$s.Columns('B').ColumnWidth = 14
# Each case: cell, text, wrap, runs (start, length, size, script).
$cases = @(
    @('A1', 'plain text', $false, @()),
    @('A2', 'small Big small', $false, @(, @(7, 3, 20, ''))),
    @('A3', 'E = mc2', $false, @(, @(7, 1, 0, 'sup'))),
    @('A4', 'H2O water', $false, @(, @(2, 1, 0, 'sub'))),
    @('A5', 'x2 big', $false, @(@(2, 1, 0, 'sup'), @(4, 3, 18, ''))),
    @('A6', 'only 16', $false, @(, @(1, 7, 16, ''))),
    @('B7', 'one two three four five six seven eight nine ten', $true, @()),
    @('B8', 'one two three four five six seven eight nine ten', $true, @(, @(9, 5, 18, ''))),
    @('B9', 'one two three four five six seven eight nine ten', $true, @(, @(41, 4, 20, ''))),
    @('B10', 'a2 b2 c2 d2 e2 f2 g2 h2 i2 j2 k2 l2', $true, @(@(2, 1, 0, 'sup'), @(14, 1, 0, 'sub'))),
    @('B11', 'small words then BIG at the end', $true, @(, @(17, 15, 14, ''))),
    @('A12', 'E = mc2 big', $false, @(@(1, 11, 18, ''), @(7, 1, 0, 'sup'))),
    @('A13', 'H2O big', $false, @(@(1, 7, 18, ''), @(2, 1, 0, 'sub')))
)
foreach ($c in $cases) {
    $cell = $s.Range($c[0])
    $cell.Value2 = $c[1]
    $cell.WrapText = $c[2]
    foreach ($r in $c[3]) {
        $f = $cell.Characters($r[0], $r[1]).Font
        if ($r[2] -ne 0) { $f.Size = $r[2] }
        if ($r[3] -eq 'sup') { $f.Superscript = $true }
        if ($r[3] -eq 'sub') { $f.Subscript = $true }
    }
}
$s.Rows('1:13').AutoFit() | Out-Null
$wb.SaveAs("$Out\rich-runs.xlsx", 51)
$wb.Close($false)
"rich-runs.xlsx"

# ---- Hyperlinks moved with their cells ---------------------------------
# Links on single cells, on two rows of a column and to a place in the
# workbook, then what Excel does with them: a sort, a paste, Paste Values,
# Fill Down, a cut, Insert and Delete Cells, a transposed paste, Clear
# Contents and a series filled by the handle. links-src.xlsx is before,
# links-edited.xlsx after.
$wb = $x.Workbooks.Add()
$s = $wb.Sheets(1); $s.Name = 'Links'
$vals = 3, 9, 5, 1, 7, 2
for ($i = 0; $i -lt 6; $i++) {
    $s.Cells($i + 1, 1).Value2 = $vals[$i]; $s.Cells($i + 1, 2).Value2 = "r$($i + 1)"
}
$s.Range('C1').Value2 = 'c'; $s.Range('N1').Value2 = 1; $s.Range('N2').Value2 = 2
$null = $s.Hyperlinks.Add($s.Range('B1'), 'https://one.example/')
$null = $s.Hyperlinks.Add($s.Range('B3'), '', 'Links!H1')
$null = $s.Hyperlinks.Add($s.Range('A5'), 'https://five.example/')
$null = $s.Hyperlinks.Add($s.Range('B6'), 'https://six.example/')
$null = $s.Hyperlinks.Add($s.Range('C1:C2'), 'https://c.example/')
$null = $s.Hyperlinks.Add($s.Range('D2'), 'https://d.example/')
$null = $s.Hyperlinks.Add($s.Range('N1'), 'https://n.example/')
$wb.SaveAs("$Out\links-src.xlsx", 51)
$null = $s.Range('A1:C6').Sort($s.Range('A1'), 2)
$null = $s.Range('A2:B3').Copy($s.Range('F1'))
Save-Clipboard
$null = $s.Range('B3:B5').Copy(); $null = $s.Range('H1').PasteSpecial(-4163)
$x.CutCopyMode = 0
$null = $s.Range('F1:F4').FillDown()
$null = $s.Range('A4:B5').Cut($s.Range('J10'))
$null = $s.Range('B2').Insert(-4121)
$null = $s.Range('A1').Delete(-4162)
$null = $s.Range('A1:B1').Copy(); $null = $s.Range('P1').PasteSpecial(-4104, -4142, $false, $true)
$x.CutCopyMode = 0
$null = $s.Range('F3').ClearContents()
$null = $s.Range('N1:N2').AutoFill($s.Range('N1:N6'), 0)
$wb.SaveAs("$Out\links-edited.xlsx", 51)
$wb.Close($false)
"links-src.xlsx, links-edited.xlsx"
Stop-OwnExcel $x
