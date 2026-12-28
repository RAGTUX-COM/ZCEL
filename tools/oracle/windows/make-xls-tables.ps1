# Has Excel for Windows save tables as an .xls, and what it reads of that
# as NAME.xls.xlsx, for crates/zcel_io/tests/fixtures/twins:
#   tables  a table with a total row of every kind of total, a calculated
#           column and filters of several kinds; tables with a style of the
#           workbook's own and each of its options, without a header row,
#           without buttons, with one hidden, with a sort, with looks and
#           cell styles for the parts of columns, two on one sheet beside
#           the sheet's own filter, and formulas that name their columns
# -Keep also saves the workbook as it was before, NAME.xlsx. Run scrub.py
# and check before committing. PowerShell 7 and a desktop Excel.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\twins", [switch] $Keep)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
$none = [Type]::Missing
# PowerShell keeps the type a property was first set with; this does not.
function Put($range, $value) {
    [void] $range.GetType().InvokeMember('Value2', [Reflection.BindingFlags]::SetProperty, $null, $range, [object[]] (, $value))
}
function Fill($s, $row, $column, $lines) {
    $all = [object[,]]::new($lines.Count, $lines[0].Count)
    for ($i = 0; $i -lt $lines.Count; $i++) { for ($j = 0; $j -lt $lines[0].Count; $j++) { $all[$i, $j] = $lines[$i][$j] } }
    $range = $s.Range($s.Cells($row, $column), $s.Cells($row + $lines.Count - 1, $column + $lines[0].Count - 1))
    Put $range $all
    , $range
}
$excel = Start-OwnExcel -Seconds 300 -PrivateDesktop
try {
    $w = $excel.Workbooks.Add()
    while ($w.Sheets.Count -lt 4) { [void] $w.Sheets.Add($none, $w.Sheets($w.Sheets.Count)) }
    $rows = @(, @('Item', 'Kind', 'Q1', 'Q2', 'When', 'Note'))
    foreach ($i in 1..12) { $rows += , @("item $i", @('a', 'b', 'c', 'd')[$i % 4], ($i * 3), ($i * $i), (45000 + 40 * $i), "n$($i % 3)") }

    $s = $w.Sheets(1); $s.Name = 'Totals'
    $t = $s.ListObjects.Add(1, (Fill $s 2 2 $rows), $none, 1); $t.Name = 'Sales'
    $c = $t.ListColumns.Add(); $c.Name = 'Both'; $c.DataBodyRange.Formula = '=[@Q1]+[@Q2]*$K$1'
    $c = $t.ListColumns.Add(); $c.Name = 'Part'; $c.DataBodyRange.Formula = '=[@Q1]/SUM([Q1])'
    $t.ListColumns(5).DataBodyRange.NumberFormat = 'yyyy-mm-dd'
    Put $s.Range('K1') 2
    $t.ShowTotals = $true
    $kinds = @{ 2 = 3; 3 = 1; 4 = 2; 5 = 6; 6 = 4; 8 = 7 }
    foreach ($k in $kinds.Keys) { $t.ListColumns($k).TotalsCalculation = $kinds[$k] }
    Put $t.TotalsRowRange.Cells(1, 1) 'All of them'
    $t.TotalsRowRange.Cells(1, 7).Formula = '=SUM(Sales[Q1])*2+Sales[[#Totals],[Q2]]'
    [void] $t.Range.AutoFilter(2, @('a', 'b', 'c'), 7)
    [void] $t.Range.AutoFilter(3, '>5', 1, '<30')
    $s.Range('K3').Formula = '=SUM(Sales[Q2])'
    $s.Range('K4').Formula = '=Sales[[#Headers],[Kind]]&COUNTA(Sales[#All])'
    [void] $w.Names.Add('Quarter', '=Sales[Q1]')

    $s = $w.Sheets(2); $s.Name = 'Looks'
    $st = $w.TableStyles.Add('Own look'); $st.ShowAsAvailablePivotTableStyle = $false
    $st.TableStyleElements(1).Interior.Color = 13434879
    $st.TableStyleElements(1).Borders(9).LineStyle = 1
    $st.TableStyleElements(2).Font.Bold = $true
    $st.TableStyleElements(2).Interior.ThemeColor = 5
    $st.TableStyleElements(5).StripeSize = 2
    $st.TableStyleElements(5).Interior.Color = 16764057
    $t = $s.ListObjects.Add(1, (Fill $s 1 1 $rows), $none, 1); $t.Name = 'Styled'; $t.TableStyle = 'Own look'
    $t.ShowTableStyleFirstColumn = $true; $t.ShowTableStyleLastColumn = $true; $t.ShowTableStyleColumnStripes = $true; $t.ShowTableStyleRowStripes = $false
    $t.ListColumns(3).DataBodyRange.Interior.Color = 65535
    $t.ListColumns(4).DataBodyRange.Style = 'Good'
    $t.HeaderRowRange.Font.Italic = $true
    $t.HeaderRowRange.Cells(1, 2).Interior.Color = 255
    $t.ShowTotals = $true; $t.TotalsRowRange.Font.Color = 16711680
    $t.ListColumns(4).TotalsCalculation = 1
    $t.TotalsRowRange.Cells(1, 4).Font.Bold = $true
    $t = $s.ListObjects.Add(1, (Fill $s 20 1 $rows), $none, 1); $t.Name = 'Bare'; $t.TableStyle = ''
    $t.ShowAutoFilterDropDown = $false
    $t = $s.ListObjects.Add(1, (Fill $s 20 9 $rows), $none, 1); $t.Name = 'Headless'; $t.TableStyle = 'TableStyleLight9'
    $t.ShowHeaders = $false

    $s = $w.Sheets(3); $s.Name = 'Sorted'
    $t = $s.ListObjects.Add(1, (Fill $s 1 1 $rows), $none, 1); $t.Name = 'Sorted_1'; $t.TableStyle = 'TableStyleDark3'
    [void] $t.Sort.SortFields.Add($t.ListColumns(2).DataBodyRange, 0, 2)
    [void] $t.Sort.SortFields.Add($t.ListColumns(4).DataBodyRange, 0, 1)
    $t.Sort.Header = 1; $t.Sort.Apply()
    [void] $t.Range.AutoFilter(1, $none, $none, $none, $false)
    [void] $t.Range.AutoFilter(3, 3, 3)
    [void] $t.Range.AutoFilter(4, 33, 11)
    $t = $s.ListObjects.Add(1, (Fill $s 1 9 $rows), $none, 1); $t.Name = 'Coloured'
    $t.ListColumns(2).DataBodyRange.Cells(2, 1).Interior.Color = 255
    [void] $t.Range.AutoFilter(2, 255, 8)
    $r = Fill $s 30 1 $rows
    [void] $r.AutoFilter(2, 'b')

    $s = $w.Sheets(4); $s.Name = 'Formulas'
    $s.Range('A1').Formula = '=SUM(Styled[Q1])'
    $s.Range('A2').Formula = '=SUM(Sales[[#Data],[Q1]:[Q2]])'
    $s.Range('A3').Formula = '=COUNTA(Headless[Kind])'
    $t = $s.ListObjects.Add(1, (Fill $s 5 1 @(@("two`nlines", "it's [#] 1"), @(1, 2))), $none, 1); $t.Name = "$([char]0x0416)_table"
    $t.Comment = 'said of it'; $t.AlternativeText = 'a title'; $t.Summary = 'a text'
    $w.Sheets(1).Activate()

    $w.CheckCompatibility = $false
    $w.RemovePersonalInformation = $true
    $old = Join-Path $Out 'tables.xls'
    foreach ($p in $old, "$old.xlsx", (Join-Path $Out 'tables.xlsx')) { if (Test-Path $p) { Remove-Item $p } }
    if ($Keep) { $w.SaveAs((Join-Path $Out 'tables.xlsx'), 51) }
    $w.SaveAs($old, 56)
    $w.Close($false)
    $w = $excel.Workbooks.Open($old, 0, $true)
    $w.RemovePersonalInformation = $true
    $w.SaveAs("$old.xlsx", 51)
    $w.Close($false)
} finally { Stop-OwnExcel $excel }
