# Has Excel for Windows make the fixtures in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out):
#   groupby.xlsx       data plus GROUPBY/PIVOTBY formulas, computed by Excel
#   pivot-<v>.xlsx     the corpus pivot table rearranged and refreshed by Excel
#   threads-src.xlsx   threaded comments and notes written by Excel
#   header-picture.xlsx  a header picture beside a note, written by Excel
#   charts-src.xlsx    two charts with Excel's style and colour parts
#   chart-extras.xlsx  a column chart with data labels, a trendline, error
#                      bars read from cells and a line on a secondary axis
#   header-picture.xlsx a header picture and a note, written by Excel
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
$x.Quit()
