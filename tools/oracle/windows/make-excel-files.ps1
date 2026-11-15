# Has Excel for Windows make the fixtures in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out):
#   groupby.xlsx       data plus GROUPBY/PIVOTBY formulas, computed by Excel
#   pivot-<v>.xlsx     the corpus pivot table rearranged and refreshed by Excel
#   threads-src.xlsx   threaded comments and notes written by Excel
#   header-picture.xlsx  a header picture beside a note, written by Excel
#   table-src.xlsx     a table read by structured references of every form
#   table-unlisted.xlsx  the same after Excel's Convert to Range
# PowerShell 7 and a desktop Excel; see tools/oracle/README.md.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Corpus = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus"
)
$Out = [IO.Path]::GetFullPath($Out); $Corpus = [IO.Path]::GetFullPath($Corpus)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
trap {
    "FAILED: " + $_.Exception.Message
    $_.InvocationInfo.PositionMessage
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    break
}

# ---- GROUPBY / PIVOTBY ------------------------------------------------
$wb = $x.Workbooks.Add()
$data = $wb.Sheets(1); $data.Name = 'Data'
$rows = @(
    @('Year', 'Category', 'Product', 'Sales', 'Units'),
    @(2022, 'Fruit', 'Apple', 10, 1),
    @(2023, 'Fruit', 'Banana', 20, 2),
    @(2022, 'Veg', 'Carrot', 5, 3),
    @(2023, 'Fruit', 'apple', 15, 4),
    @(2024, 'Veg', 'Carrot', 8, 5),
    @(2022, 'Fruit', 'Banana', 7, 6),
    @(2024, 'Fruit', 'Apple', 12, 7),
    @(2023, 'Veg', $null, 4, 8),
    @(2024, 'Veg', 'Leek', 9, 9)
)
$cols = 'A', 'B', 'C', 'D', 'E'
for ($r = 0; $r -lt $rows.Count; $r++) {
    for ($c = 0; $c -lt 5; $c++) {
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
    "=PIVOTBY($P,$Y,$S,SUM,,,,,,$K=`"Fruit`")"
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
    Busy { $pt.ManualUpdate = $true }
    Busy { $pt.RowAxisLayout($v.layout) }
    if ($v.repeat) { Busy { $pt.RepeatAllLabels(2) } }
    function Fields($pt, $kind) { $n = $pt.$kind().Count; for ($i = 1; $i -le $n; $i++) { $pt.$kind($i) } }
    foreach ($pf in (Busy { Fields $pt 'RowFields' })) {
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

$x.Quit()
