# What Excel's Repeat (F4, Ctrl+Y) does after each command: the command is
# run on one selection through CommandBars.ExecuteMso, another cell is
# selected, and Repeat is run there. For each it
# writes what the Repeat button says it would do, and what of the sheet
# changed. Nothing is copied, as the clipboard is the user's.
#
#     pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/repeat.ps1 -Log repeat.log
#
# zcel's own table is the tests of crates/zcel/src/workbook/repeat.rs.
# E9 is made bold for every case, over COM, which Excel can repeat too: a
# command that leaves "Repeat Font" there is one it does not take note of.
# After an Undo the button says Redo, but the method Repeat still repeats.
# Keys posted to the sheet do not arrive on such a desktop, so Delete and
# typing are not among the cases.
# Sorting is left out: it asks about the cells beside those selected, and
# the question stands on the script's desktop for nobody to answer.
# With -Only the cases of those names alone.
param([string[]] $Only = @())
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 480 -PrivateDesktop
try {
    Show-OwnExcel $x
    $script:wb = $x.Workbooks.Add()
    function Seen($s) {
        $out = @()
        foreach ($a in 'A1', 'B2', 'B3', 'C3', 'B5', 'E8', 'E9', 'F8') {
            $c = $s.Range($a)
            $out += "$a=$($c.Formula)|$($c.NumberFormat)|b$($c.Font.Bold)|u$($c.Font.Underline)|s$($c.Font.Size)|f$($c.Interior.ColorIndex)|h$($c.HorizontalAlignment)|w$($c.WrapText)|i$($c.IndentLevel)|e$($c.Borders.Item(9).LineStyle)|m$($c.MergeCells)|H$($c.RowHeight)|W$($c.ColumnWidth)"
        }
        $out += "sheets=$($script:wb.Sheets.Count)", "zoom=$($x.ActiveWindow.Zoom)", "grid=$($x.ActiveWindow.DisplayGridlines)", "active=$($x.ActiveSheet.Name -replace '\d')"
        $out
    }
    # name, the command, where it is run, where it is repeated
    $cases = @(
        @('bold', 'Bold', 'B2', 'E8'), @('underline', 'Underline', 'B2', 'E8'),
        @('percent', 'PercentStyle', 'B2', 'E8'), @('comma', 'CommaStyle', 'B2', 'E8'),
        @('decimals', 'DecimalsIncrease', 'B2', 'E8'), @('centre', 'AlignCenter', 'B2', 'E8'),
        @('wrap', 'WrapText', 'B2', 'E8'), @('indent', 'IndentIncreaseExcel', 'B2', 'E8'),
        @('larger', 'FontSizeIncrease', 'B2', 'E8'), @('merge', 'MergeCenter', 'B2:C2', 'E8:F8'),
        @('style', 'CellFillColorPicker', 'B2', 'E8'),
        @('insert rows', 'SheetRowsInsert', 'B2', 'E8'), @('insert columns', 'SheetColumnsInsert', 'B2', 'E8'),
        @('delete rows', 'SheetRowsDelete', 'B2', 'B3'), @('delete columns', 'SheetColumnsDelete', 'A1', 'B3'),
        @('hide rows', 'RowsHide', 'B2', 'E8'), @('hide columns', 'ColumnsHide', 'B2', 'E8'),
        @('fit columns', 'ColumnWidthAutoFit', 'B2', 'B5'),
        @('fill down', 'FillDown', 'B2:B3', 'B5:B6'), @('fill right', 'FillRight', 'B2:C2', 'B5:C5'),
        @('clear formats', 'ClearFormats', 'B2', 'E9'), @('clear contents', 'ClearContents', 'B2', 'B5'),
        @('clear all', 'ClearAll', 'B2', 'B5'), @('new sheet', 'SheetInsert', 'B2', 'E8'),
        @('filter', 'Filter', 'B2', 'E8'),
        @('sum', 'AutoSum', 'B2:B4', 'B5:B7'), @('gridlines', 'GridlinesExcel', 'B2', 'E8'),
        @('freeze', 'ViewFreezePanesGallery', 'B2', 'E8'), @('zoom 100', 'ZoomToSelection', 'B2', 'E8'),
        # Whole rows first and a whole column after, and the other way.
        @('rows then a column: smart delete', 'CellsDeleteSmart', '7:7', 'C:C'),
        @('rows then a column: delete', 'CellsDelete', '7:7', 'C:C'),
        @('rows then a column: sheet rows', 'SheetRowsDelete', '7:7', 'C:C'),
        @('rows then a column: smart insert', 'CellsInsertSmart', '7:7', 'C:C'),
        @('a column then rows: smart delete', 'CellsDeleteSmart', 'H:H', '3:3'),
        @('rows then a column: hide', 'RowsHide', '7:7', 'C:C'),
        # Whole lines first and cells after.
        @('rows then a cell: delete', 'CellsDelete', '7:7', 'B3'),
        @('rows then a cell: smart insert', 'CellsInsertSmart', '7:7', 'B3'),
        @('a column then a cell: delete', 'CellsDelete', 'H:H', 'B3'),
        @('rows then a cell and a column', 'CellsDelete', '7:7', 'B3,E:E'),
        @('sheet rows then two areas', 'SheetRowsDelete', 'B7', 'B2,B5'),
        @('undone', 'undone', 'B2', 'E8')
    )
    foreach ($case in $cases) {
        $name, $do, $from, $to = $case
        if ($Only -and $name -notin $Only) { continue }
        $x.DisplayAlerts = $false
        $s = $script:wb.Sheets.Add()
        $s.Range('A1').Value2 = 7; $s.Range('B2').Value2 = 0.5; $s.Range('B3').Value2 = 0.25
        $s.Range('B5').Value2 = 123456789012; $s.Range('B6').Value2 = 3; $s.Range('C3').Value2 = 5
        $s.Range('E9').Font.Bold = $true; $s.Range('E9').Value2 = 'x'
        [void] $s.Range($from).Select()
        try {
            switch -Regex ($do) {
                '^undone$' { $x.CommandBars.ExecuteMso('Bold'); Start-Sleep -Milliseconds 300; $x.CommandBars.ExecuteMso('Undo') }
                default { $x.CommandBars.ExecuteMso($do) }
            }
        } catch { "${name}: not run ($($_.Exception.Message.Trim()))"; continue }
        Start-Sleep -Milliseconds 400
        $on = $x.ActiveSheet
        [void] $on.Range($to).Select()
        # The old menus' Repeat (37) and Redo (128) still say what they would do.
        $label = foreach ($id in 37, 128) {
            try { $c = $x.CommandBars.FindControl([Type]::Missing, $id); if ($c) { "$($c.Caption)($($c.Enabled))" } else { '-' } } catch { '-' }
        }
        $before = Seen $on
        $ran = try { $x.Repeat(); 'ran' } catch { 'refused' }
        Start-Sleep -Milliseconds 500
        $after = Seen $x.ActiveSheet
        "${name}: $($label -join ' ') $ran"
        for ($i = 0; $i -lt $before.Count; $i++) {
            if ($before[$i] -cne $after[$i]) { "    $($before[$i])  ->  $($after[$i])" }
        }
    }
} finally { Stop-OwnExcel $x }
