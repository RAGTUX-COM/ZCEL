# Makes the fixture of custom table and PivotTable styles, and prints what
# Excel does when one is duplicated, made the default and deleted:
#
#   pwsh tools/oracle/windows/make-table-styles.ps1 [-Out dir]
#
# In -Out (default crates/zcel_io/tests/fixtures/excel-oracle):
#   table-styles.xlsx   a table in a style of the workbook's own ("Mine":
#                       every table element formatted, stripes two rows
#                       and three columns wide), a style for PivotTables
#                       only ("Pivots"), one for both ("Both"),
#                       a copy Excel made of Table Style Medium 2, and
#                       "Mine" and "Pivots" as the workbook's defaults
# Excel stamps the account's name in it: scrub it with scrub.py before
# committing. PowerShell 7 and Excel.
#
# With -Check file, nothing is made: the styles of that file are printed
# as Excel reads them, to compare a save of zcel's with the fixture.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [string] $Check
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

function Format-Rgb($v) {
    if ($null -eq $v -or $v -is [DBNull]) { return '-' }
    $n = [int] $v
    '{0:X2}{1:X2}{2:X2}' -f ($n -band 0xFF), (($n -shr 8) -band 0xFF), (($n -shr 16) -band 0xFF)
}

# The styles of the workbook's own, each element that has a format.
function Show-Styles($book) {
    "default table style: $($book.DefaultTableStyle.Name)"
    "default pivot style: $($book.DefaultPivotTableStyle.Name)"
    foreach ($style in $book.TableStyles) {
        if ($style.BuiltIn) { continue }
        "style $($style.Name)`ttables=$($style.ShowAsAvailableTableStyle)`tpivots=$($style.ShowAsAvailablePivotTableStyle)"
        foreach ($i in 0..27) {
            $e = $style.TableStyleElements($i)
            if (-not $e.HasFormat) { continue }
            $in = $e.Interior
            $fill = if ($in.ColorIndex -eq -4142) { '-' } else { Format-Rgb $in.Color }
            $lines = foreach ($b in 7, 8, 9, 10, 11, 12) {
                try {
                    $edge = $e.Borders($b)
                    if ($edge.LineStyle -eq -4142) { '-' } else { "$($edge.LineStyle)/$($edge.Weight)/$(Format-Rgb $edge.Color)" }
                } catch { '?' }
            }
            $size = try { $e.StripeSize } catch { '-' }
            "  element $i`tsize=$size`tbold=$($e.Font.Bold) italic=$($e.Font.Italic) color=$(Format-Rgb $e.Font.Color)`tfill=$fill`tlines=$($lines -join ' ')"
        }
    }
    foreach ($sheet in $book.Worksheets) {
        foreach ($list in $sheet.ListObjects) { "table $($list.Name)`t$($list.TableStyle.Name)" }
    }
}

$x = Start-OwnExcel -Seconds 240
try {
    if ($Check) {
        $book = $x.Workbooks.Open([IO.Path]::GetFullPath($Check), 0, $true)
        Show-Styles $book
        $book.Close($false)
        return
    }
    $Out = [IO.Path]::GetFullPath($Out)
    New-Item -ItemType Directory -Force $Out | Out-Null
    $scratch = Join-Path ([IO.Path]::GetTempPath()) "zcel-table-styles-$PID"
    New-Item -ItemType Directory -Force $scratch | Out-Null
    $book = $x.Workbooks.Add()
    $sheet = $book.Sheets(1)
    foreach ($c in 1..4) { $sheet.Cells(1, $c).Value2 = "h$c" }
    foreach ($r in 2..7) { foreach ($c in 1..4) { $sheet.Cells($r, $c).Value2 = $r * $c } }
    $list = $sheet.ListObjects.Add(1, $sheet.Range('A1:D7'), [Type]::Missing, 1)
    $list.ShowTotals = $true

    # xlTableStyleElementType: WholeTable 0, HeaderRow 1, TotalRow 2,
    # GrandTotalRow 2, FirstColumn 3, LastColumn 4, RowStripe1 5,
    # RowStripe2 6, ColumnStripe1 7, ColumnStripe2 8, FirstHeaderCell 9,
    # LastHeaderCell 10, FirstTotalCell 11, LastTotalCell 12, which is
    # also the element's place in TableStyleElements.
    # A style made here is offered for neither until it is said to be.
    $mine = $book.TableStyles.Add('Mine')
    $mine.ShowAsAvailableTableStyle = $true
    $mine.ShowAsAvailablePivotTableStyle = $false
    $whole = $mine.TableStyleElements(0)
    foreach ($b in 7, 8, 9, 10) { $whole.Borders($b).LineStyle = 1; $whole.Borders($b).Weight = -4138; $whole.Borders($b).Color = 0x804020 }
    $whole.Borders(12).LineStyle = 1; $whole.Borders(12).ThemeColor = 5; $whole.Borders(12).TintAndShade = 0.4
    $whole.Borders(11).LineStyle = -4115; $whole.Borders(11).Color = 0x808080
    $head = $mine.TableStyleElements(1)
    $head.Font.Bold = $true; $head.Font.ThemeColor = 1; $head.Interior.ThemeColor = 5
    $total = $mine.TableStyleElements(2)
    $total.Font.Bold = $true; $total.Borders(8).LineStyle = -4119; $total.Borders(8).ThemeColor = 5
    $first = $mine.TableStyleElements(3)
    $first.Font.Italic = $true; $first.Font.Color = 0x0000C0
    $last = $mine.TableStyleElements(4)
    $last.Font.Bold = $true
    $stripe = $mine.TableStyleElements(5)
    $stripe.Interior.ThemeColor = 5; $stripe.Interior.TintAndShade = 0.8; $stripe.StripeSize = 2
    $stripe2 = $mine.TableStyleElements(6)
    $stripe2.Interior.Color = 0xF0F0F0
    $cols = $mine.TableStyleElements(7)
    $cols.Font.Color = 0x008000; $cols.StripeSize = 3
    $cols2 = $mine.TableStyleElements(8)
    $cols2.Font.Underline = 2
    $mine.TableStyleElements(9).Interior.Color = 0x00FFFF
    $mine.TableStyleElements(10).Interior.Color = 0xFFFF00
    $mine.TableStyleElements(11).Font.Strikethrough = $true
    $mine.TableStyleElements(12).Interior.Color = 0xFF00FF
    $list.TableStyle = 'Mine'

    $pivots = $book.TableStyles.Add('Pivots')
    $pivots.ShowAsAvailableTableStyle = $false
    $pivots.ShowAsAvailablePivotTableStyle = $true
    $pivots.TableStyleElements(0).Interior.Color = 0xEEEEEE
    $pivots.TableStyleElements(1).Font.Bold = $true
    # xlSubtotalRow1 is 16 and xlPageFieldLabels 26.
    $pivots.TableStyleElements(16).Font.Bold = $true
    $pivots.TableStyleElements(26).Font.Italic = $true
    $tables = $book.TableStyles.Add('Both')
    $tables.ShowAsAvailableTableStyle = $true
    $tables.ShowAsAvailablePivotTableStyle = $true
    $tables.TableStyleElements(1).Interior.Color = 0x00C0FF
    $copy = $book.TableStyles('TableStyleMedium2').Duplicate('Medium2 Copy')
    $pcopy = $book.TableStyles('PivotStyleLight16').Duplicate('Light16 Copy')
    "a copy of PivotStyleLight16: tables=$($pcopy.ShowAsAvailableTableStyle) pivots=$($pcopy.ShowAsAvailablePivotTableStyle)"
    $pcopy.Delete()
    # The name Excel gives a copy nobody named.
    try {
        $unnamed = $mine.Duplicate([Type]::Missing)
        "a copy of Mine is called: $($unnamed.Name)"
        $unnamed.Delete()
    } catch {
        # Excel makes the copy and then fails to hand it over.
        "a copy without a name: $(@($book.TableStyles | Where-Object { -not $_.BuiltIn -and $_.Name -like 'Mine ?*' } | ForEach-Object Name) -join ', ')"
        try { $book.TableStyles('Mine 2').Delete() } catch {}
    }
    "defaults of a new workbook: $($book.DefaultTableStyle.Name), $($book.DefaultPivotTableStyle.Name)"
    $book.DefaultTableStyle = 'Mine'
    $book.DefaultPivotTableStyle = 'Pivots'
    $sheet.Range('A1').Select() | Out-Null

    $book.SaveAs((Join-Path $scratch 'fixture.xlsx'), 51)
    Show-Styles $book
    $path = Join-Path $Out 'table-styles.xlsx'
    Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue
    $book.SaveCopyAs($path)
    "wrote $path"

    # What deleting does: to the table in the style, and to the defaults.
    $second = $sheet.ListObjects.Add(1, $sheet.Range('F1:G3'), [Type]::Missing, 2)
    $second.TableStyle = 'Both'
    $book.TableStyles('Both').Delete()
    "== after Both, not the default, is deleted"
    "default table style: $($book.DefaultTableStyle.Name)"
    foreach ($l in $sheet.ListObjects) { "table $($l.Name)`t$($l.TableStyle.Name)" }
    [void] $book.TableStyles.Add('Both')
    $book.TableStyles('Mine').Delete()
    "== after Mine, the default, is deleted"
    "default table style: $($book.DefaultTableStyle.Name)"
    foreach ($l in $sheet.ListObjects) { "table $($l.Name)`t$($l.TableStyle.Name)" }
    $book.TableStyles('Pivots').Delete()
    "default pivot style after Pivots is deleted: $($book.DefaultPivotTableStyle.Name)"
    foreach ($bad in 'Both', 'both', 'TableStyleMedium2', '') {
        try { [void] $book.TableStyles.Add($bad); "a style called '$bad' is made" } catch { "a style called '$bad' is refused: $($_.Exception.Message)" }
    }
    try { $book.TableStyles('TableStyleLight1').Delete(); 'a built-in style is deleted' } catch { "deleting a built-in style is refused: $($_.Exception.Message)" }
    $book.Close($false)
    Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
} finally {
    Stop-OwnExcel $x
    "excel pid $OwnExcelPid stopped"
}
