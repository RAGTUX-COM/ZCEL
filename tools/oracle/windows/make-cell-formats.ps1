# Has Excel for Windows make cell-formats.xlsx: the cell formats a load
# and save by zcel used to drop (ROADMAP.md, 0.4-B), one to a cell:
#
#   pwsh tools/oracle/windows/make-cell-formats.ps1 [-Out dir]
#
#   Styles   A1 in Good, A2 in Heading 1, A3 in a custom style ("MyStyle":
#            bold on an orange fill), A4 in Good made italic by hand, A5
#            in Normal, A6 in a second custom style with a number format
#            of its own ("Tally": 0.000); B1 a number format of its own
#            (0.0000) in Normal
#   Formats  A1:C1 Center Across Selection (text in A1), A2 Fill
#            alignment, A3 a single and A4 a double accounting underline,
#            A5 a superscript and A6 a subscript cell, A7 right-to-left
#            and A8 left-to-right reading order, A9 a two-colour linear
#            gradient, A10 one at 90 degrees with three stops (theme
#            colours), A11 a gradient from the centre, A12 one from a
#            corner
#   Numbers  A1 to A3 [DBNum1] to [DBNum3] formats (this Excel drops
#            [DBNum4] from a format it is given), A4 General in a locale
#            ([$-412]General), A5 an era format
#   Checks   A1:A3 cell checkboxes (TRUE, FALSE, empty), A4 a bold one
#
# and prints what Excel says of each cell. The default output is
# crates/zcel_io/tests/fixtures/excel-oracle, where
# crates/zcel_io/tests/cell_formats.rs loads and saves the book and
# compares.
#
# The file carries the name of the account that ran Excel: scrub it with
# scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -Namespace CellFormats -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[CellFormats.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
"Excel pid $ExcelPid"
$x.Visible = $false
$x.DisplayAlerts = $false
try {
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -lt 4) { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) | Out-Null }
    while ($wb.Sheets.Count -gt 4) { $wb.Sheets($wb.Sheets.Count).Delete() }

    $s = $wb.Sheets(1); $s.Name = 'Styles'
    $s.Range('A1').Value2 = 'Good'; $s.Range('A1').Style = 'Good'
    $s.Range('A2').Value2 = 'Heading'; $s.Range('A2').Style = 'Heading 1'
    $mine = $wb.Styles.Add('MyStyle'); $mine.Font.Bold = $true; $mine.Interior.Color = 0x00CCFF
    $s.Range('A3').Value2 = 'Mine'; $s.Range('A3').Style = 'MyStyle'
    $s.Range('A4').Value2 = 'Good, italic'; $s.Range('A4').Style = 'Good'; $s.Range('A4').Font.Italic = $true
    $s.Range('A5').Value2 = 'Normal'
    $tally = $wb.Styles.Add('Tally'); $tally.NumberFormat = '0.000'
    $s.Range('A6').Value2 = 1.5; $s.Range('A6').Style = 'Tally'
    $s.Range('B1').Value2 = 2.5; $s.Range('B1').NumberFormat = '0.0000'
    foreach ($c in 'A1', 'A2', 'A3', 'A4', 'A5', 'A6') {
        "Styles!{0}: style {1}" -f $c, $s.Range($c).Style.Name
    }

    $s = $wb.Sheets(2); $s.Name = 'Formats'
    $s.Range('A1').Value2 = 'across'; $s.Range('A1:C1').HorizontalAlignment = 7
    $s.Range('A2').Value2 = 'ab'; $s.Range('A2').HorizontalAlignment = 5
    $s.Range('A3').Value2 = 5; $s.Range('A3').Font.Underline = 4
    $s.Range('A4').Value2 = 6; $s.Range('A4').Font.Underline = 5
    $s.Range('A5').Value2 = 'sup'; $s.Range('A5').Font.Superscript = $true
    $s.Range('A6').Value2 = 'sub'; $s.Range('A6').Font.Subscript = $true
    $s.Range('A7').Value2 = 'rtl'; $s.Range('A7').ReadingOrder = -5004
    $s.Range('A8').Value2 = 'ltr'; $s.Range('A8').ReadingOrder = -5003
    # A linear gradient, left to right, from red to yellow.
    $i = $s.Range('A9').Interior; $s.Range('A9').Value2 = 'linear'
    $i.Pattern = 4000; $i.Gradient.Degree = 0
    $i.Gradient.ColorStops.Clear()
    $i.Gradient.ColorStops.Add(0).Color = 0x0000FF
    $i.Gradient.ColorStops.Add(1).Color = 0x00FFFF
    # Bottom to top, theme colours, three stops.
    $i = $s.Range('A10').Interior; $s.Range('A10').Value2 = 'three'
    $i.Pattern = 4000; $i.Gradient.Degree = 90
    $i.Gradient.ColorStops.Clear()
    $i.Gradient.ColorStops.Add(0).ThemeColor = 5
    $st = $i.Gradient.ColorStops.Add(0.5); $st.ThemeColor = 1
    $st = $i.Gradient.ColorStops.Add(1); $st.ThemeColor = 5; $st.TintAndShade = 0.4
    # From the centre.
    $i = $s.Range('A11').Interior; $s.Range('A11').Value2 = 'centre'
    $i.Pattern = 4001
    $i.Gradient.RectangleLeft = 0.5; $i.Gradient.RectangleRight = 0.5
    $i.Gradient.RectangleTop = 0.5; $i.Gradient.RectangleBottom = 0.5
    $i.Gradient.ColorStops.Clear()
    $i.Gradient.ColorStops.Add(0).Color = 0xFFFFFF
    $i.Gradient.ColorStops.Add(1).Color = 0xFF0000
    # From the top left corner.
    $i = $s.Range('A12').Interior; $s.Range('A12').Value2 = 'corner'
    $i.Pattern = 4001
    $i.Gradient.RectangleLeft = 0; $i.Gradient.RectangleRight = 0
    $i.Gradient.RectangleTop = 0; $i.Gradient.RectangleBottom = 0
    $i.Gradient.ColorStops.Clear()
    $i.Gradient.ColorStops.Add(0).Color = 0xFFFFFF
    $i.Gradient.ColorStops.Add(1).Color = 0x00B050
    $s.Rows('9:12').RowHeight = 30
    foreach ($c in 'A1', 'B1', 'A2', 'A3', 'A4', 'A5', 'A6', 'A7', 'A8') {
        $r = $s.Range($c)
        "Formats!{0}: align {1}, underline {2}, super {3}, sub {4}, reading order {5}" -f $c,
            $r.HorizontalAlignment, $r.Font.Underline, $r.Font.Superscript, $r.Font.Subscript, $r.ReadingOrder
    }
    foreach ($c in 'A9', 'A10', 'A11', 'A12') {
        $i = $s.Range($c).Interior
        "Formats!{0}: pattern {1}, {2} stops" -f $c, $i.Pattern, $i.Gradient.ColorStops.Count
    }

    $s = $wb.Sheets(3); $s.Name = 'Numbers'
    $formats = '[DBNum1][$-411]General', '[DBNum2][$-804]General', '[DBNum3][$-411]0',
        '[$-412]General', '[$-411]ggge"年"m"月"d"日"'
    for ($r = 0; $r -lt $formats.Count; $r++) {
        $c = $s.Cells($r + 1, 1)
        $c.Value2 = if ($r -eq 4) { 45000 } else { 123 }
        $c.NumberFormat = $formats[$r]
        "Numbers!A{0}: {1} shows {2}" -f ($r + 1), $c.NumberFormat, $c.Text
    }
    $s.Columns(1).ColumnWidth = 24

    $s = $wb.Sheets(4); $s.Name = 'Checks'
    $s.Range('A1').Value2 = $true; $s.Range('A2').Value2 = $false
    $s.Range('A4').Value2 = $true
    $s.Range('A1:A4').CellControl.SetCheckbox()
    $s.Range('A4').Font.Bold = $true
    foreach ($c in 'A1', 'A2', 'A3', 'A4', 'B1') {
        "Checks!{0}: control {1}, value {2}" -f $c, $s.Range($c).CellControl.Type, $s.Range($c).Value2
    }

    $wb.Sheets(1).Activate()
    $wb.SaveAs("$Out\cell-formats.xlsx", 51)
    $wb.Close($false)
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
    # Only this script's Excel, should it linger.
    $proc = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($proc -and $proc.ProcessName -eq 'EXCEL' -and -not $proc.WaitForExit(10000)) { $proc.Kill() }
}
