# Has Excel for Windows make the workbooks of
# crates/zcel_io/tests/fixtures/twins (or $Out), each saved as .xlsx and
# the same book as .xlsb, .xls and .ods, so that a test can load the one
# and the other and compare the books. An .xls or .ods file holds less than
# the others, so Excel opens it again and saves NAME.xls.xlsx or
# NAME.ods.xlsx, what it holds:
#   looks     fonts, fills, borders, alignment, number formats, styles,
#             widths, heights, hidden and grouped lines, merges, panes,
#             rich text, two more sheets of which one is hidden
#   rules     notes, links, conditional formats, validation, names, a
#             filter, protection, page setup, breaks
#   formulas  operators, functions, references to sheets, names and
#             another workbook, shared and array formulas, a table
#   objects   a chart and a picture
#   lines     whole columns and rows with looks and number formats, and
#             where they cross; rows hidden to the end of the sheet
# Each of these is also saved as NAME95.xls, a workbook of Excel 5.0/95,
# the oldest format Excel still writes, with NAME95.xls.xlsx for what it
# holds. Three more are saved as that only, for how it says what .xls has
# other records for:
#   links     formulas and a name that go to another workbook
#   gone      formulas that went to a sheet that was deleted
#   texts     letters of the code page and not, long text, text in two
#             fonts, a note, names of sheets
# Personal information is left out by Excel; run scrub.py and check before
# committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\twins",
    [string] $Only = '*'
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$none = [Type]::Missing
# PowerShell keeps the type a property was first set with; this does not.
function Put($range, $value) {
    [void] $range.GetType().InvokeMember('Value2', [Reflection.BindingFlags]::SetProperty, $null, $range, @($value))
}

function Looks($w) {
    $s = $w.Sheets(1); $s.Name = 'Looks'
    $n = 1
    $cell = { param($text) $c = $s.Cells($script:n, 2); Put $c $text; $script:n++; $c }
    $script:n = 1
    (& $cell 'bold').Font.Bold = $true
    (& $cell 'italic').Font.Italic = $true
    (& $cell 'single').Font.Underline = 2
    (& $cell 'double').Font.Underline = -4119
    (& $cell 'single accounting').Font.Underline = 4
    (& $cell 'struck').Font.Strikethrough = $true
    (& $cell 'super').Font.Superscript = $true
    (& $cell 'sub').Font.Subscript = $true
    $c = & $cell 'Courier 14 red'; $c.Font.Name = 'Courier New'; $c.Font.Size = 14; $c.Font.Color = 255
    $c = & $cell 'accent 2, darker'; $c.Font.ThemeColor = 6; $c.Font.TintAndShade = -0.25
    (& $cell 'yellow').Interior.Color = 65535
    $c = & $cell 'accent 1, lighter'; $c.Interior.ThemeColor = 5; $c.Interior.TintAndShade = 0.6
    $c = & $cell 'pattern'; $c.Interior.Pattern = 14; $c.Interior.PatternColor = 16711680; $c.Interior.Color = 13434879
    $c = & $cell 'thin box'; foreach ($e in 7, 8, 9, 10) { $c.Borders($e).LineStyle = 1 }
    $script:n++
    $c = & $cell 'mixed box'
    $c.Borders(7).LineStyle = 1; $c.Borders(7).Weight = 4
    $c.Borders(8).LineStyle = -4115; $c.Borders(8).Color = 255
    $c.Borders(9).LineStyle = -4119
    $c.Borders(10).LineStyle = 4; $c.Borders(10).Weight = -4138
    $script:n++
    $c = & $cell 'diagonal'; $c.Borders(5).LineStyle = 1; $c.Borders(6).LineStyle = 1
    (& $cell 'left').HorizontalAlignment = -4131
    (& $cell 'centre').HorizontalAlignment = -4108
    (& $cell 'right').HorizontalAlignment = -4152
    (& $cell 'fill').HorizontalAlignment = 5
    (& $cell 'justify').HorizontalAlignment = -4130
    (& $cell 'across').HorizontalAlignment = 7
    (& $cell 'distributed').HorizontalAlignment = -4117
    (& $cell 'top').VerticalAlignment = -4160
    (& $cell 'middle').VerticalAlignment = -4108
    $c = & $cell 'indent 3'; $c.HorizontalAlignment = -4131; $c.IndentLevel = 3
    (& $cell 'wrapped text over more than a line').WrapText = $true
    (& $cell 'shrunk to fit its cell').ShrinkToFit = $true
    (& $cell 'up 45').Orientation = 45
    (& $cell 'down 30').Orientation = -30
    (& $cell 'stacked').Orientation = -4166
    (& $cell 'right to left').ReadingOrder = -5004
    (& $cell 'unlocked').Locked = $false
    (& $cell 'hidden formula').FormulaHidden = $true
    (& $cell 'good').Style = 'Good'
    (& $cell 'heading').Style = 'Heading 1'
    $st = $w.Styles.Add('My style'); $st.Font.Color = 16711680; $st.Interior.Color = 15773696; $st.NumberFormat = '0.000'
    (& $cell 'mine').Style = 'My style'
    # Number formats, built in and not.
    $r = 1
    foreach ($f in 'General', '0', '0.00', '#,##0', '#,##0.00', '0%', '0.00%', '0.00E+00', '# ?/?', '# ??/??',
        'm/d/yyyy', 'd-mmm-yy', 'd-mmm', 'mmm-yy', 'h:mm AM/PM', 'h:mm:ss', 'm/d/yyyy h:mm', '@',
        '$#,##0.00_);[Red]($#,##0.00)', '_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)',
        '[Blue]0.0;[Red]-0.0;"none"', 'yyyy-mm-dd', '[h]:mm', '0.0,,"M"', '[$-409]dddd, mmmm d, yyyy', '000-00') {
        $s.Cells($r, 4).NumberFormat = $f
        Put $s.Cells($r, 4) (1234.5678)
        $r++
    }
    Put $s.Range('D30') (-0.000123456789)
    Put $s.Range('D31') (1e300)
    Put $s.Range('D32') (12345678901)
    Put $s.Range('D33') ($true)
    $s.Range('D34').Formula = '#N/A'
    $s.Range('D35').NumberFormat = '@'; Put $s.Range('D35') ('007')
    Put $s.Range('D36') ("two`nlines & <marks>"); $s.Rows(36).RowHeight = 30
    # Lines.
    $s.Columns('A').ColumnWidth = 2.5
    $s.Columns('B').ColumnWidth = 31.7
    $s.Columns('D').ColumnWidth = 24
    $s.Columns('F').Hidden = $true
    $s.Columns('H:J').Group() | Out-Null
    $s.Columns('I').Group() | Out-Null
    $s.Rows(3).RowHeight = 33
    $s.Rows(5).Hidden = $true
    $s.Rows('20:24').Group() | Out-Null
    $s.Rows('21:22').Group() | Out-Null
    $s.Rows(40).Font.Bold = $true; $s.Rows(40).Interior.Color = 14348258
    $s.Columns('L').NumberFormat = '0.00'; $s.Columns('L').Interior.Color = 13434828
    $s.Range('M2:O3').Merge(); Put $s.Range('M2') ('merged'); $s.Range('M2:O3').Interior.Color = 10092543
    $s.Range('M5:M8').Merge()
    $rich = $s.Range('M10'); Put $rich 'plain bold red'
    $rich.Characters(7, 4).Font.Bold = $true
    $rich.Characters(12, 3).Font.Color = 255
    $g = $s.Range('M12').Interior; $g.Pattern = 4000; $g.Gradient.Degree = 90
    $g.Gradient.ColorStops.Clear(); $g.Gradient.ColorStops.Add(0).Color = 255; $g.Gradient.ColorStops.Add(1).ThemeColor = 5
    $s.Tab.Color = 5287936
    $s.Activate()
    $win = $w.Windows(1)
    $win.SplitRow = 1; $win.SplitColumn = 2; $win.FreezePanes = $true
    $win.Zoom = 85
    $two = $w.Sheets.Add($none, $w.Sheets($w.Sheets.Count)); $two.Name = "It's two"
    Put $two.Range('A1') ('no gridlines')
    $two.Range('C4').Select() | Out-Null
    $win.DisplayGridlines = $false; $win.DisplayHeadings = $false; $win.DisplayZeros = $false
    $two.StandardWidth = 14
    $three = $w.Sheets.Add($none, $w.Sheets($w.Sheets.Count)); $three.Name = 'Hidden'
    Put $three.Range('A1') ('hidden sheet')
    $three.Visible = 0
    $two.Activate()
}

function Rules($w) {
    $s = $w.Sheets(1); $s.Name = 'Rules'
    for ($r = 2; $r -le 12; $r++) { for ($c = 1; $c -le 6; $c++) { Put $s.Cells($r, $c) (($r * 7 + $c * 13) % 23) } }
    $h = 'One', 'Two', 'Three', 'Four', 'Five', 'Six'
    for ($c = 0; $c -lt 6; $c++) { Put $s.Cells(1, $c + 1) ($h[$c]) }
    # Conditional formats.
    $f = $s.Range('A2:A12').FormatConditions.Add(1, 5, '=10'); $f.Font.Color = 255; $f.Font.Bold = $true
    $f = $s.Range('A2:A12').FormatConditions.Add(1, 1, '=2', '=4'); $f.Interior.Color = 65535; $f.StopIfTrue = $false
    $f = $s.Range('B2:B12').FormatConditions.Add(2, 0, '=B2>$A2'); $f.Interior.Color = 5296274; $f.Borders.LineStyle = 1
    $s.Range('C2:C12').FormatConditions.AddColorScale(3) | Out-Null
    $s.Range('D2:D12').FormatConditions.AddDatabar() | Out-Null
    $f = $s.Range('E2:E12').FormatConditions.AddIconSetCondition(); $f.IconSet = $w.IconSets(4)
    $f = $s.Range('F2:F12').FormatConditions.AddTop10(); $f.Rank = 3; $f.NumberFormat = '0.0'
    $f = $s.Range('F2:F12').FormatConditions.AddUniqueValues(); $f.DupeUnique = 1; $f.Font.Italic = $true
    $f = $s.Range('H2:H12').FormatConditions.Add(9, $none, $none, $none, 'ab', 0); $f.Font.Color = 16711680
    # Validation.
    $v = $s.Range('H2:H5').Validation
    $v.Add(3, 1, 1, 'yes,no,"maybe"') | Out-Null; $v.InputTitle = 'Pick'; $v.InputMessage = 'One of these'
    $v = $s.Range('I2:I5').Validation
    $v.Add(1, 2, 1, '1', '=A2+5') | Out-Null; $v.ErrorTitle = 'No'; $v.ErrorMessage = 'A whole number'; $v.IgnoreBlank = $false
    $v = $s.Range('J2:J5').Validation; $v.Add(7, 3, 1, '=LEN(J2)<5') | Out-Null
    $v = $s.Range('K2:K5').Validation; $v.Add(4, 1, 5, '1/1/2020') | Out-Null
    $v = $s.Range('L2:L5').Validation; $v.Add(3, 1, 1, '=$A$2:$A$12') | Out-Null; $v.InCellDropdown = $false
    # Notes and links.
    $s.Range('A2').AddComment("first note`nof two lines") | Out-Null
    $s.Range('C5').AddComment('second note') | Out-Null; $s.Range('C5').Comment.Visible = $true
    $s.Hyperlinks.Add($s.Range('H8'), 'https://example.com/a?b=1&c=2', '', 'A tip', 'example') | Out-Null
    $s.Hyperlinks.Add($s.Range('H9'), '', "'Other sheet'!B3", '', 'inside') | Out-Null
    $s.Hyperlinks.Add($s.Range('H10'), 'mailto:nobody@example.com') | Out-Null
    $o = $w.Sheets.Add($none, $s); $o.Name = 'Other sheet'
    Put $o.Range('B3') ('here')
    for ($r = 1; $r -le 9; $r++) { Put $o.Cells($r, 4) ("k$($r % 3)"); Put $o.Cells($r, 5) ($r) }
    Put $o.Range('D1') ('Key'); Put $o.Range('E1') ('Amount')
    $o.Range('D1:E9').AutoFilter(1, 'k1') | Out-Null
    $o.Range('G1:G3').Locked = $false
    $o.Protect('', $true, $true, $true, $false, $true) | Out-Null
    # Names.
    $w.Names.Add('Rate', '=0.075') | Out-Null
    $w.Names.Add('Block', '=Rules!$A$2:$B$12') | Out-Null
    $w.Names.Add('Both', "=Rules!`$A`$2,'Other sheet'!`$E`$2:`$E`$9") | Out-Null
    $s.Names.Add('Local', '=Rules!$C$3') | Out-Null
    $w.Names.Add('Beside', '=Rules!B1') | Out-Null
    $w.Names.Add('Unseen', '=Rate*2', $false) | Out-Null
    # Page setup.
    $s.Activate()
    $p = $s.PageSetup
    $p.PrintArea = '$A$1:$L$12'; $p.PrintTitleRows = '$1:$1'; $p.PrintTitleColumns = '$A:$A'
    $p.Orientation = 2; $p.PaperSize = 9
    $p.LeftMargin = 36; $p.RightMargin = 36; $p.TopMargin = 54; $p.BottomMargin = 72; $p.HeaderMargin = 18; $p.FooterMargin = 27
    $p.CenterHeader = '&"Arial,Bold"&12Title && more'; $p.LeftFooter = '&P of &N'; $p.RightFooter = '&D'
    $p.PrintGridlines = $true; $p.CenterHorizontally = $true
    $p.Zoom = $false; $p.FitToPagesWide = 1; $p.FitToPagesTall = 3
    $o.PageSetup.Zoom = 70
    $s.HPageBreaks.Add($s.Range('A7')) | Out-Null
    # More filters and rules, on a sheet protected with a password.
    $m = $w.Sheets.Add($none, $o); $m.Name = 'More'
    for ($c = 1; $c -le 6; $c++) { Put $m.Cells(1, $c) ("h$c"); for ($r = 2; $r -le 12; $r++) { Put $m.Cells($r, $c) (($r * 5 + $c * 11) % 17) } }
    $m.Range('A1:F12').AutoFilter(1, '>3', 1, '<=14') | Out-Null
    $m.Range('A1:F12').AutoFilter(2, '8', 3) | Out-Null
    $f = $m.Range('A2:A12').FormatConditions.AddIconSetCondition(); $f.IconSet = $w.IconSets(6); $f.ReverseOrder = $true; $f.ShowIconOnly = $true
    $f.IconCriteria(2).Type = 0; $f.IconCriteria(2).Value = 4; $f.IconCriteria(2).Operator = 5
    $f = $m.Range('B2:B12').FormatConditions.AddDatabar(); $f.ShowValue = $false; $f.BarFillType = 0; $f.BarColor.Color = 255
    $f.MinPoint.Modify(0, 2); $f.MaxPoint.Modify(4, '=$A$2*9')
    $f = $m.Range('C2:C12').FormatConditions.AddAboveAverage(); $f.AboveBelow = 1; $f.Interior.Color = 65535
    $f = $m.Range('D2:D12').FormatConditions.Add(2, 0, '=D2>Rules!$A$2'); $f.Interior.Color = 65280
    $v = $m.Range('H2').Validation; $v.Add(3, 1, 1, "='Other sheet'!`$D`$2:`$D`$4") | Out-Null
    $f = $m.Range('E2:E12,A14:B15').FormatConditions.Add(2, 0, '=E2>$A3'); $f.Font.Underline = 2
    $m.PageSetup.Order = 2; $m.PageSetup.BlackAndWhite = $true; $m.PageSetup.OddAndEvenPagesHeaderFooter = $true
    $m.PageSetup.EvenPage.CenterHeader.Text = 'even'; $m.PageSetup.CenterHeader = 'odd'; $m.PageSetup.FirstPageNumber = 5
    $m.VPageBreaks.Add($m.Range('D1')) | Out-Null
    $m.Protect('zcel-test-1') | Out-Null
    $w.Protect('zcel-test-1', $true) | Out-Null
}

function Formulas($w) {
    $s = $w.Sheets(1); $s.Name = 'Sums'
    $o = $w.Sheets.Add($none, $s); $o.Name = 'Data 2'
    for ($r = 1; $r -le 10; $r++) { Put $o.Cells($r, 1) ($r); Put $o.Cells($r, 2) ($r * $r); Put $s.Cells($r, 1) ($r * 1.5); Put $s.Cells($r, 2) ("t$r") }
    $w.Names.Add('Rate', '=0.25') | Out-Null
    $w.Names.Add('Squares', "='Data 2'!`$B`$1:`$B`$10") | Out-Null
    $r = 1
    foreach ($f in '=A1+A2*2-A3/4', '=-(A1+A2)^2%', '=+A1', '=A1&" x ""y"" "&B1', '=A1<=A2', '=A1<>A2', '=A1=1.5', '=1E-3+0.1+100000',
        '=SUM(A1:A10)', '=SUM($A$1:A5,A7,$A9)', '=SUM(A:A)', '=SUM(1:2)', "=SUM('Data 2'!A1:B10)", "='Data 2'!`$B`$3", '=SUM(Squares)*Rate',
        '=IF(A1>2,"big",IF(A2>2,"mid","small"))', '=IF(A1>2,1)', '=CHOOSE(2,A1,A2,A3)', '=IFERROR(1/0,"none")', '=VLOOKUP(3,''Data 2''!A1:B10,2,FALSE)',
        '=INDEX(''Data 2''!B1:B10,MATCH(4,''Data 2''!A1:A10,0))', '=SUMIFS(A1:A10,A1:A10,">3",A1:A10,"<9")', '=COUNTIF(A1:A10,">3")',
        '=AVERAGEIF(A1:A10,">3")', '=TEXT(A1,"0.00")', '=LEFT(B1,1)&MID(B1,2,1)', '=ROUND(PI(),2)', '=TODAY()>0', '=AND(TRUE,NOT(FALSE))', '=SUM({1,2;3,4})',
        '=MATCH("b",{"a","b","c"},0)', '=SUM((A1:A3,A5:A6))', '=SUM(A1:A5 A3:A9)', '=ISERROR(#REF!)', '=#N/A', '=SUM(''Sums:Data 2''!A1)', '=OFFSET(A1,1,0)',
        '=SUM(OFFSET(A1,0,0,3,1):A5)', '=DATE(2020,1,31)', '=NETWORKDAYS(DATE(2020,1,1),DATE(2020,1,31))', '=CEILING.MATH(4.3)', '=STDEV.S(A1:A10)',
        '=XLOOKUP(3,''Data 2''!A1:A10,''Data 2''!B1:B10)', '=TEXTJOIN(",",TRUE,B1:B3)', '=IFS(A1>5,"a",TRUE,"b")', '=LET(x,A1,x*2)', '=SUM( A1 , A2 )', '=SUM(A1,,A2)', '=(A1)', '=ROW()', '=NOW()-NOW()',
        '=SUBTOTAL(9,A1:A10)', '=AGGREGATE(9,5,A1:A10)', '=HYPERLINK("https://example.com","go")') {
        $s.Cells($r, 4).Formula2 = $f
        $r++
    }
    $s.Range('F1:F10').Formula = '=A1*2+$A$1'
    $s.Range('G1:J1').Formula = '=A1&G$1'
    $s.Range('G1:J1').Formula = '=$A2*COLUMN()'
    $s.Range('L1:L3').FormulaArray = '=A1:A3*2'
    $s.Range('M1').FormulaArray = '=SUM(A1:A3*A1:A3)'
    $s.Range('O1').Formula2 = '=A1:A4*10'
    $s.Range('P1').Formula2 = '=SEQUENCE(3)'
    Put $s.Range('R2') (1); Put $s.Range('R3') (2); $s.Range('S1').Formula = '=A1*3'
    $s.Range('R1:S3').Table($none, $s.Range('A1')) | Out-Null
    $t = $w.Sheets.Add($none, $o); $t.Name = 'Table'
    Put $t.Range('A1') ('Item'); Put $t.Range('B1') ('Qty'); Put $t.Range('C1') ('Price'); Put $t.Range('D1') ('Total')
    for ($r = 2; $r -le 6; $r++) { Put $t.Cells($r, 1) ("i$r"); Put $t.Cells($r, 2) ($r); Put $t.Cells($r, 3) ($r / 4) }
    $l = $t.ListObjects.Add(1, $t.Range('A1:D6'), $null, 1); $l.Name = 'Items'; $l.TableStyle = 'TableStyleMedium4'
    $l.ListColumns(4).DataBodyRange.Formula = '=[@Qty]*[@Price]'
    $l.ShowTotals = $true
    $l.ListColumns(4).TotalsCalculation = 1
    $t.Range('F1').Formula = '=SUM(Items[Total])'
    $t.Range('F2').Formula = '=COUNTA(Items[[#Headers],[Item]:[Price]])'
    $t.Range('F3').Formula = '=ROWS(Items[#All])'
    $s.Activate()
}

function Objects($w) {
    $s = $w.Sheets(1); $s.Name = 'Objects'
    for ($r = 1; $r -le 5; $r++) { Put $s.Cells($r, 1) ("c$r"); Put $s.Cells($r, 2) ($r * 3 % 7) }
    $c = $s.ChartObjects().Add(150, 20, 300, 180); $c.Name = 'A chart'
    $c.Chart.ChartType = 51; $c.Chart.SetSourceData($s.Range('A1:B5'))
    $c.Chart.HasTitle = $true; $c.Chart.ChartTitle.Text = 'Bars'
    Add-Type -AssemblyName System.Drawing
    $png = Join-Path $Out 'dot.png'
    $b = [Drawing.Bitmap]::new(12, 8); for ($x = 0; $x -lt 12; $x++) { for ($y = 0; $y -lt 8; $y++) { $b.SetPixel($x, $y, [Drawing.Color]::FromArgb(20 * $x, 30 * $y, 90)) } }
    $b.Save($png, [Drawing.Imaging.ImageFormat]::Png); $b.Dispose()
    $s.Shapes.AddPicture($png, 0, -1, 40, 120, 60, 40).Name = 'A picture'
    Remove-Item $png -Confirm:$false
}

function Lines($w) {
    while ($w.Sheets.Count -lt 8) { [void] $w.Sheets.Add($none, $w.Sheets($w.Sheets.Count)) }
    $s = $w.Sheets(1); $s.Name = 'Columns'
    Put $s.Range('A1') 1; Put $s.Range('B3') 2; Put $s.Range('C5') 3
    $s.Columns(2).Interior.Color = 65535
    $s.Columns(3).NumberFormat = '0.00'
    $s.Columns(5).Font.Bold = $true
    $s.Range('E7').Interior.Color = 255
    [void] $s.Range('E8').ClearFormats()
    [void] $s.Range('B3').ClearFormats()
    $s = $w.Sheets(2); $s.Name = 'Rows'
    Put $s.Range('A1') 1; Put $s.Range('B5') 2; Put $s.Range('D3') 3
    $s.Rows(3).Interior.Color = 65535
    $s.Rows(5).NumberFormat = '0.00'
    [void] $s.Range('C3:D3').ClearFormats()
    $s.Range('G9').NumberFormat = '0.0%'
    $s = $w.Sheets(3); $s.Name = 'Crossing'
    $s.Columns(2).Interior.Color = 65535
    $s.Rows(3).Font.Bold = $true
    $s.Rows(6).NumberFormat = '0.00'
    $s.Columns(4).NumberFormat = '0%'
    $s = $w.Sheets(4); $s.Name = 'All'
    Put $s.Range('B2') 1
    $s.Cells.Interior.Color = 65535
    $s = $w.Sheets(5); $s.Name = 'From a row on'
    $s.Range('5:1048576').Interior.Color = 65535
    $s = $w.Sheets(6); $s.Name = 'Below a heading'
    Put $s.Range('B1') 'heading'
    $s.Range('B2:B1048576').NumberFormat = '0.00'
    $s = $w.Sheets(7); $s.Name = 'Rest hidden'
    Put $s.Range('A1') 1; Put $s.Range('A3') 3; Put $s.Range('B9') 9
    $s.Range('A5:A1048576').EntireRow.Hidden = $true
    $s = $w.Sheets(8); $s.Name = 'All hidden but'
    Put $s.Range('A1') 1
    $s.Rows.Hidden = $true
    $s.Range('2:4').EntireRow.Hidden = $false
    $s.Range('10:10').EntireRow.Hidden = $false
    $s.Rows(3).RowHeight = 30
}

function Three($w) {
    $s = $w.Sheets(1); $s.Name = 'First'
    foreach ($name in 'Second one', 'Third', 'Gone') { $w.Sheets.Add($none, $w.Sheets($w.Sheets.Count)).Name = $name }
    for ($i = 1; $i -le 4; $i++) { for ($r = 1; $r -le 6; $r++) { Put $w.Sheets($i).Cells($r, 1) ($r * [Math]::Pow(10, $i - 1)) } }
    $s
}

function Links($w) {
    # The other workbook, open while the formulas are typed.
    $b = $x.Workbooks.Add(); $b.Sheets(1).Name = 'Rates'
    $b.Sheets.Add($none, $b.Sheets(1)).Name = 'More rates'
    for ($r = 1; $r -le 3; $r++) { Put $b.Sheets(1).Cells($r, 1) ($r / 10); Put $b.Sheets(2).Cells($r, 2) ("m$r") }
    $b.Names.Add('Factor', '=Rates!$A$2') | Out-Null
    $b.RemovePersonalInformation = $true
    $path = Join-Path $Out 'book.xlsx'; $b.SaveAs($path, 51)
    $s = Three $w
    $r = 1
    foreach ($f in '=[book.xlsx]Rates!A1', '=SUM([book.xlsx]Rates!$A$1:$A$3)', "='[book.xlsx]More rates'!B2", '=[book.xlsx]Rates!$A2*2', '=book.xlsx!Factor*2') { $s.Cells($r, 3).Formula = $f; $r++ }
    $w.Sheets(2).Range('D1:D4').Formula = '=[book.xlsx]Rates!$A1'
    $w.Names.Add('Outside', '=[book.xlsx]Rates!$A$3') | Out-Null
    $w.Sheets(3).Range('C1').Formula = '=Outside'
    # Saved while it is open, it is named without its folder.
}

function Gone($w) {
    $s = Three $w
    $s.Range('C1').Formula = '=Gone!A1+1'
    $s.Range('C2').Formula = '=SUM(Gone!A1:B2)'
    $w.Names.Add('Nowhere', '=Gone!$A$3') | Out-Null
    $s.Range('C3').Formula = '=Nowhere'
    $w.Sheets('Second one').Names.Add('There', "='Second one'!`$A`$2") | Out-Null
    $s.Range('C4').Formula = "='Second one'!There"
    $w.Sheets('Second one').Range('C1').Formula = '=There'
    $r = 5
    foreach ($f in "=SUM('First:Third'!B1:B2)", "='Second one'!A65536", '=A16384', '=SUM(A5:IV5)', '=EDATE(A1,2)', '=SUM(A1:A20000)', '=IF(A1,,3)') { $s.Cells($r, 3).Formula = $f; $r++ }
    $s.Range('E1:F2').FormulaArray = '={1,2;"x",TRUE}'
    $w.Sheets('Gone').Delete()
}

function Texts($w) {
    $s = Three $w
    Put $s.Range('B1') ("caf$([char]0xe9) $([char]0x20ac) $([char]0x201c)q$([char]0x201d)")
    Put $s.Range('B2') ("$([char]0x41f)$([char]0x440)$([char]0x438)")
    Put $s.Range('B3') ('long ' * 80)
    $s.Range('B4').Formula = '=REPT("ab",200)'
    $s.Range('B5').Formula = "=A1&`"$([char]0xe9)`""
    $rich = $s.Range('B6'); Put $rich ("r$([char]0xe9)d bold"); $rich.Characters(1, 3).Font.Color = 255; $rich.Characters(5, 4).Font.Bold = $true
    $s.Range('A2').AddComment(('note ' * 300)) | Out-Null
    $s.Range('A20:D20').Merge()
    $s.Activate()
    $w.Windows(1).GridlineColor = 255; $w.Windows(1).Zoom = 120
}

$x = Start-OwnExcel -Seconds 900
try {
    foreach ($name in 'looks', 'rules', 'formulas', 'objects', 'lines') {
        if ($name -notlike $Only) { continue }
        $w = $x.Workbooks.Add()
        $w.RemovePersonalInformation = $true
        try { & $name $w } catch { "  $name line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)"; throw }
        $w.CheckCompatibility = $false
        foreach ($f in @('.xlsx', 51), @('.xlsb', 50), @('.xls', 56), @('.ods', 60), @('95.xls', 39)) {
            $path = Join-Path $Out "$name$($f[0])"
            if (Test-Path $path) { Remove-Item $path -Confirm:$false }
            # The .xlsx is saved first and opened again for each of the
            # others: a save as .xls takes away what that cannot hold.
            if ($f[1] -eq 51) { $w.SaveAs($path, 51); $w.Close($false); continue }
            $w = $x.Workbooks.Open((Join-Path $Out "$name.xlsx"))
            $w.CheckCompatibility = $false
            $w.RemovePersonalInformation = $true
            # An .ods file cannot hold passwords.
            if ($f[1] -eq 60 -and $name -eq 'rules') { $w.Unprotect('zcel-test-1'); $w.Sheets('More').Unprotect('zcel-test-1') }
            # Excel encrypts an .xls file whose structure is protected, and
            # so hides from scrub.py what is in it.
            if ($f[1] -in 56, 39 -and $name -eq 'rules') { $w.Unprotect('zcel-test-1') }
            $w.SaveAs($path, $f[1])
            $w.Close($false)
            # What these cannot hold is not in what zcel is compared with.
            if ($f[1] -in 56, 39, 60) {
                $w = $x.Workbooks.Open($path)
                $w.RemovePersonalInformation = $true
                if (Test-Path "$path.xlsx") { Remove-Item "$path.xlsx" -Confirm:$false }
                $w.SaveAs("$path.xlsx", 51)
                $w.Close($false)
            }
        }
        $name
    }
    foreach ($name in 'links', 'gone', 'texts') {
        if ($name -notlike $Only) { continue }
        $w = $x.Workbooks.Add()
        $w.RemovePersonalInformation = $true
        & $name $w
        $w.CheckCompatibility = $false
        $path = Join-Path $Out "${name}95.xls"
        foreach ($old in $path, "$path.xlsx") { if (Test-Path $old) { Remove-Item $old -Confirm:$false } }
        $w.SaveAs($path, 39)
        foreach ($open in @($x.Workbooks)) { $open.Close($false) }
        $w = $x.Workbooks.Open($path, 0)
        $w.RemovePersonalInformation = $true
        $w.SaveAs("$path.xlsx", 51)
        $w.Close($false)
        if ($name -eq 'links') { Remove-Item (Join-Path $Out 'book.xlsx') -Confirm:$false }
        $name
    }
} finally { Stop-OwnExcel $x }
