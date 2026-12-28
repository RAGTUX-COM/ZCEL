# How the rows and columns look that Excel inserts (Range.Insert, from the
# line before): the lines round them, their size, their group, on a
# protected sheet, and beside conditional formats and validation.
#
#     pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/insert-looks.ps1 -Log looks.log
#
# What it says is held by the tests of crates/zcel/src/state/helpers_tests.rs.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 300 -PrivateDesktop
try {
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    function Lines($cell) {
        $sides = [ordered]@{ L = 7; T = 8; B = 9; R = 10 }
        $c = $s.Range($cell)
        "$cell " + (($sides.Keys | Where-Object { $c.Borders.Item($sides[$_]).LineStyle -ne -4142 }) -join '')
    }
    function Grid { [void] $s.Cells.Clear(); $s.Range('A1:D6').Borders.LineStyle = 1 }
    foreach ($row in 3, 7, 1) { Grid; [void] $s.Rows.Item($row).Insert(-4121, 0); "row: $(Lines "B$row")" }
    foreach ($col in 3, 5) { Grid; [void] $s.Columns.Item($col).Insert(-4161, 0); "column: $(Lines ('ABCDE'[$col - 1] + '2'))" }
    Grid; [void] $s.Range('B3:C3').Insert(-4121, 0); "cells: $(Lines 'B3')"
    # Lines that are not the same on both sides.
    [void] $s.Cells.Clear()
    $s.Range('B2').Borders.Item(7).LineStyle = 1; $s.Range('B3').Borders.Item(7).LineStyle = -4115
    $s.Range('D2').Borders.Item(7).LineStyle = 1; $s.Range('D3').Borders.Item(7).LineStyle = 1; $s.Range('D3').Borders.Item(7).Color = 255
    [void] $s.Rows.Item(3).Insert(-4121, 0); "other style: $(Lines 'B3'), other color: $(Lines 'D3')"

    [void] $s.Cells.Clear()
    $s.Rows.Item(2).RowHeight = 40; $s.Columns.Item(2).ColumnWidth = 25
    [void] $s.Rows.Item(3).Insert(-4121, 0); [void] $s.Columns.Item(3).Insert(-4161, 0)
    "after a row of 40 and a column of 25: $($s.Rows.Item(3).RowHeight) $($s.Columns.Item(3).ColumnWidth)"
    $s = $wb.Sheets.Add(); $s.Range('A2').Value2 = 'big'; $s.Range('A2').Font.Size = 24
    [void] $s.Rows.Item(3).Insert(-4121, 0); "after a row its font made taller: $($s.Rows.Item(3).RowHeight) of $($s.Rows.Item(2).RowHeight)"
    $s = $wb.Sheets.Add(); $s.Range('A2').WrapText = $true; $s.Range('A2').Value2 = 'one two three four five six seven'
    [void] $s.Rows.Item(3).Insert(-4121, 0); "after a row its text made taller: $($s.Rows.Item(3).RowHeight) of $($s.Rows.Item(2).RowHeight)"
    $s = $wb.Sheets.Add(); $s.Rows.Item(2).Hidden = $true; $s.Columns.Item(2).Hidden = $true
    [void] $s.Rows.Item(3).Insert(-4121, 0); [void] $s.Columns.Item(3).Insert(-4161, 0)
    "after hidden ones: $($s.Rows.Item(3).Hidden) $($s.Columns.Item(3).Hidden)"

    $s = $wb.Sheets.Add(); [void] $s.Range('2:4').Rows.Group(); [void] $s.Range('B:C').Columns.Group()
    [void] $s.Rows.Item(5).Insert(-4121, 0); [void] $s.Columns.Item(4).Insert(-4161, 0)
    "after a group: levels $($s.Rows.Item(5).OutlineLevel) $($s.Columns.Item(4).OutlineLevel)"
    [void] $s.Rows.Item(2).Insert(-4121, 0); [void] $s.Columns.Item(2).Insert(-4161, 0)
    "before a group: levels $($s.Rows.Item(2).OutlineLevel) $($s.Columns.Item(2).OutlineLevel)"

    $s = $wb.Sheets.Add(); $s.Range('A2').Font.Bold = $true
    $s.Protect('', $true, $true, $false, $false, $false, $false, $false, $false, $true)
    [void] $s.Rows.Item(3).Insert(-4121, 0); "protected but for inserting rows: bold $($s.Range('A3').Font.Bold)"

    $s = $wb.Sheets.Add()
    [void] $s.Range('A1:A3').FormatConditions.Add(2, 0, '=A1>5'); [void] $s.Range('B1:B3').Validation.Add(1, 1, 1, '1', '10')
    [void] $s.Rows.Item(4).Insert(-4121, 0)
    $rules = try { $s.Range('B4').Validation.Type } catch { 'none' }
    "after conditional formats and validation: $($s.Range('A4').FormatConditions.Count) $rules"
} finally { Stop-OwnExcel $x }
