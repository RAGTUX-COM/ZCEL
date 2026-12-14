# Makes crates/zcel_io/tests/fixtures/excel-oracle/cell-styles.xlsx with
# desktop Excel over COM: every built-in cell style in a cell of its own,
# named in the cell, and beside them what applying, changing and deleting
# a style does to cells formatted by hand. What Excel answers is printed.
#
# tools/cell_styles/generate.py reads the built-in styles' definitions
# from the book, and crates/zcel_io/tests/cell_styles.rs checks zcel's
# against it. The file carries the name of the account that ran Excel:
# scrub it with scrub.py before committing. PowerShell 7 and Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -Namespace CellStyles -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[CellStyles.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
"Excel pid $ExcelPid"
$x.Visible = $false
$x.DisplayAlerts = $false
function Show($what, $r) {
    $f = $r.Font
    "{0}: style '{1}' format '{2}' {3} {4} bold {5} italic {6} colour {7:X6} fill {8} {9:X6} align {10}/{11} wrap {12} locked {13} bottom {14}" -f $what,
        $r.Style.Name, $r.NumberFormat, $f.Name, $f.Size, $f.Bold, $f.Italic, [int]$f.Color,
        $r.Interior.Pattern, [int]$r.Interior.Color, $r.HorizontalAlignment, $r.VerticalAlignment,
        $r.WrapText, $r.Locked, $r.Borders(9).LineStyle
}
try {
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -lt 2) { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) | Out-Null }
    $s = $wb.Sheets(1); $s.Name = 'Built in'
    $names = @($wb.Styles | ForEach-Object { $_.Name })
    $row = 1
    foreach ($name in $names) {
        $st = $wb.Styles($name)
        $c = $s.Cells($row, 1); $c.Formula = "$name"; $c.Style = $name
        "{0}: built in {1}, number {2} alignment {3} font {4} border {5} patterns {6} protection {7}, format '{8}'" -f $name,
            $st.BuiltIn, $st.IncludeNumber, $st.IncludeAlignment, $st.IncludeFont, $st.IncludeBorder,
            $st.IncludePatterns, $st.IncludeProtection, $st.NumberFormat
        $row++
    }

    $s = $wb.Sheets(2); $s.Name = 'Applied'
    function ByHand($at) {
        $c = $s.Range($at); $c.Formula = 'x'; $c.Font.Italic = $true; $c.Font.Size = 16
        $c.Interior.Color = 0x00FFFF; $c.HorizontalAlignment = -4108; $c.WrapText = $true
        $c.NumberFormat = '0.00'; $c.Locked = $false; $c.Borders(9).LineStyle = 1
        $c
    }
    $n = 1
    foreach ($name in 'Good', 'Percent', 'Heading 1', 'Accent1', 'Normal') {
        $c = ByHand "A$n"; $c.Style = $name; Show "$name over a cell formatted by hand" $c; $n++
    }
    # One of the user's own, all six parts, and one with the number only.
    $mine = $wb.Styles.Add('Mine')
    "Mine, new: number $($mine.IncludeNumber) alignment $($mine.IncludeAlignment) font $($mine.IncludeFont) border $($mine.IncludeBorder) patterns $($mine.IncludePatterns) protection $($mine.IncludeProtection)"
    $mine.Font.Bold = $true; $mine.Interior.Color = 0x00CCFF; $mine.NumberFormat = '0.000'
    $half = $wb.Styles.Add('Number only'); $half.NumberFormat = '0.0000'
    foreach ($p in 'IncludeAlignment', 'IncludeFont', 'IncludeBorder', 'IncludePatterns', 'IncludeProtection') { $half.$p = $false }
    $c = ByHand 'A6'; $c.Style = 'Mine'; Show 'Mine over a cell formatted by hand' $c
    $c = ByHand 'A7'; $c.Style = 'Number only'; Show 'Number only over a cell formatted by hand' $c

    # Changing a style: B1 follows it, B2 has a font of its own, B3 a fill.
    foreach ($i in 1..3) { $c = $s.Range("B$i"); $c.Formula = 'b'; $c.Style = 'Mine' }
    $s.Range('B2').Font.Italic = $true; $s.Range('B3').Interior.Color = 0xFF00FF
    $mine.Font.Size = 14; $mine.Interior.Color = 0x00FF00; $mine.HorizontalAlignment = -4152
    foreach ($i in 1..3) { Show "B$i after Mine changed" $s.Range("B$i") }

    $wb.Sheets(1).Activate()
    $wb.SaveAs("$Out\cell-styles.xlsx", 51)

    # What follows changes the book past saving: it is only printed.
    # Deleting one: what its cells are left with.
    $gone = $wb.Styles.Add('Gone'); $gone.Font.Bold = $true; $gone.NumberFormat = '0.0'
    $s.Range('C1').Formula = 'c'; $s.Range('C1').Style = 'Gone'
    $s.Range('C2').Formula = 'c'; $s.Range('C2').Style = 'Gone'; $s.Range('C2').Interior.Color = 0x00FFFF
    $s.Range('C3').Formula = 'c'; $s.Range('C3').Style = 'Gone'; $s.Range('C3').Font.Italic = $true
    $gone.Delete()
    foreach ($i in 1..3) { Show "C$i after its style was deleted" $s.Range("C$i") }
    try { $wb.Styles('Normal').Delete(); 'Normal deleted' } catch { "Normal: $($_.Exception.Message)" }
    $wb.Styles('Bad').Delete() | Out-Null
    "Bad after deleting: $(@($wb.Styles | Where-Object { $_.Name -eq 'Bad' }).Count)"
    $s.Range('D1').Formula = 'bad'
    try { $s.Range('D1').Style = 'Bad'; Show 'D1, Bad applied again' $s.Range('D1') } catch { "Bad: $($_.Exception.Message)" }
    foreach ($bad in 'Mine', 'mine', 'Good', ('n' * 255), ('n' * 256)) {
        try { $t = $wb.Styles.Add($bad); "Add of '$($bad.Length) $($bad.Substring(0, [Math]::Min(5, $bad.Length)))': $($t.Name.Length)"; $t.Delete() | Out-Null }
        catch { "Add of '$($bad.Length) $($bad.Substring(0, [Math]::Min(5, $bad.Length)))': $($_.Exception.Message)" }
    }

    # Merging another book's styles in, one of which is here already.
    $two = $x.Workbooks.Add()
    $t = $two.Styles.Add('Mine'); $t.Font.Italic = $true; $t = $two.Styles.Add('Theirs'); $t.Font.Strikethrough = $true
    $two.Styles('Good').Font.Bold = $true
    $wb.Styles.Merge($two) | Out-Null
    foreach ($name in 'Mine', 'Theirs', 'Good') { "$name after merging: bold $($wb.Styles($name).Font.Bold) italic $($wb.Styles($name).Font.Italic) strikethrough $($wb.Styles($name).Font.Strikethrough)" }
    $s.Range('D2').Formula = 'theirs'; $s.Range('D2').Style = 'Theirs'
    Show 'B1 after merging' $s.Range('B1')
    # A cell copied from a book with a style this one has not.
    $t = $two.Styles.Add('Carried'); $t.Font.Color = 0x0000FF
    $two.Sheets(1).Range('A1').Formula = 'carried'; $two.Sheets(1).Range('A1').Style = 'Carried'
    $two.Sheets(1).Range('A2').Formula = 'mine'; $two.Sheets(1).Range('A2').Style = 'Mine'
    $mine.Font.Underline = 2
    $two.Sheets(1).Range('A1:A2').Copy($s.Range('E1')) | Out-Null
    Show 'E1, pasted from another book' $s.Range('E1'); Show "E2, pasted in a style both have" $s.Range('E2')
    "E2 underline $($s.Range('E2').Font.Underline)"
    $two.Close($false)
    $wb.Close($false)
} finally {
    $x.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
}
