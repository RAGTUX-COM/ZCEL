# What Excel's small helpers at the cell offer, read without a press of the
# mouse and without the clipboard, which is the user's: the menus of a right
# click on a cell and of the two drags with the right button, as its command
# bars have them; what each choice of AutoFill Options makes of a few seeds
# (Range.AutoFill with its type); and the formats Insert Options gives new
# cells (Range.Insert with where they come from). Settings are only read.
#
#     pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/cell-helpers.ps1 -Log helpers.log
#
# The Paste Options button is not here: it takes a paste. The fills are kept
# in crates/zcel_core/tests/oracle/fill-kinds.txt, and the menus are those of
# crates/zcel/src/workbook/cell_helpers.rs.
param([switch] $Bars)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 480 -PrivateDesktop
try {
    Show-OwnExcel $x
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    "options: paste=$($x.DisplayPasteOptions) insert=$($x.DisplayInsertOptions)"
    function List($controls, $in) {
        foreach ($c in $controls) {
            $line = if ($c.BeginGroup) { "$in--`n" } else { '' }
            "$line$in$($c.Caption) | id $($c.Id) | type $($c.Type) | visible $($c.Visible) | enabled $($c.Enabled)"
            if ($c.Type -eq 10) { List $c.Controls "$in    " }
        }
    }
    if ($Bars) { foreach ($b in $x.CommandBars) { "bar: $($b.Name) | type $($b.Type) | $($b.Controls.Count)" } }
    $s.Range('A1').Value2 = 'word'; $s.Range('A2').Value2 = 5
    [void] $s.Range('A3').Select()
    foreach ($name in 'Cell', 'Row', 'Column', 'AutoFill', 'Nondefault Drag and Drop') {
        "== $name"
        try { List $x.CommandBars.Item($name).Controls '' } catch { "  $_" }
    }

    $seeds = [ordered]@{
        'number'      = @(, 5)
        'two numbers' = 1, 3
        'three'       = 1, 2, 4
        'text'        = @(, 'word')
        'item'        = @(, 'Item 1')
        'day'         = @(, 'Mon')
        'date'        = @(, '=DATE(2026,1,30)')
        'two dates'   = '=DATE(2026,1,30)', '=DATE(2026,2,2)'
        'formula'     = @(, '=H1*2')
        'time'        = @(, '=TIME(9,0,0)')
        'mixed'       = 'a', 1
        'two days'    = '=DATE(2026,2,2)', '=DATE(2026,2,3)'
        'a gap'       = '=DATE(2026,2,2)', '=DATE(2026,2,4)'
        'three days'  = '=DATE(2026,2,2)', '=DATE(2026,2,3)', '=DATE(2026,2,4)'
        'firsts'      = '=DATE(2026,1,1)', '=DATE(2026,2,1)'
        'month ends'  = '=DATE(2026,1,31)', '=DATE(2026,2,28)'
        'new years'   = '=DATE(2025,1,1)', '=DATE(2026,1,1)'
        'leap day'    = @(, '=DATE(2024,2,29)')
        'saturday'    = @(, '=DATE(2026,1,31)')
        'month name'  = @(, 'Jan')
        'day names'   = 'Mon', 'Wed'
        'sunday name' = @(, 'Sunday')
        'negative'    = -1, 2
        'halves'      = 8, 4, 2
        'text, date'  = 'a', '=DATE(2026,1,30)'
        'counted'     = 'Item 1', 'Item 3'
    }
    $types = [ordered]@{
        default = 0; copy = 1; series = 2; formats = 3; values = 4; days = 5
        weekdays = 6; months = 7; years = 8; linear = 9; growth = 10
    }
    foreach ($seed in $seeds.Keys) {
        foreach ($type in $types.Keys) {
            [void] $s.Cells.Clear()
            $cells = @($seeds[$seed]); $n = $cells.Count
            for ($i = 0; $i -lt $n; $i++) {
                $c = $s.Cells.Item($i + 1, 1)
                if ("$($cells[$i])" -match '^=(DATE|TIME)') {
                    $c.Formula = $cells[$i]; $v = $c.Value2; $c.Value2 = $v
                    $c.NumberFormat = if ($Matches[1] -eq 'DATE') { 'yyyy-mm-dd' } else { 'hh:mm' }
                } elseif ($cells[$i] -is [int]) { $c.Value2 = [double] $cells[$i] }
                else { $c.Formula = [string] $cells[$i] }
                $c.Font.Bold = $true
            }
            $s.Range('A6').Value2 = 'old'
            try {
                [void] $s.Range("A1:A$n").AutoFill($s.Range('A1:A6'), $types[$type])
                $got = for ($r = $n + 1; $r -le 6; $r++) {
                    $c = $s.Cells.Item($r, 1); $b = if ($c.Font.Bold) { '*' } else { '' }
                    "$($c.Formula)$b[$($c.NumberFormat)]"
                }
                "fill $seed / ${type}: $($got -join ' ')"
            } catch { "fill $seed / ${type}: refused, $($_.Exception.Message)" }
        }
    }

    # Upwards, from the last cells of A1:A6.
    foreach ($seed in 'number', 'two numbers', 'three', 'date', 'two dates', 'two days', 'three days', 'saturday', 'day', 'day names') {
        foreach ($type in $types.Keys) {
            [void] $s.Cells.Clear()
            $cells = @($seeds[$seed]); $n = $cells.Count
            for ($i = 0; $i -lt $n; $i++) {
                $c = $s.Cells.Item(7 - $n + $i, 1)
                if ($cells[$i] -is [int]) { $c.Value2 = [double] $cells[$i] } else { $c.Formula = [string] $cells[$i] }
                if ("$($cells[$i])" -match '^=') { $c.Value2 = $c.Value2; $c.NumberFormat = 'yyyy-mm-dd' }
            }
            try {
                [void] $s.Range("A$(7 - $n):A6").AutoFill($s.Range('A1:A6'), $types[$type])
                $got = for ($r = 6 - $n; $r -ge 1; $r--) { $s.Cells.Item($r, 1).Formula }
                "up $seed / ${type}: $($got -join ' ')"
            } catch { "up $seed / ${type}: refused, $($_.Exception.Message)" }
        }
    }

    # New cells between a bold red one and an italic one with a border.
    foreach ($origin in 0, 1) {
        foreach ($what in 'row', 'column', 'down', 'right') {
            [void] $s.Cells.Clear()
            $a, $b = if ($what -in 'row', 'down') { 'B2', 'B3' } else { 'B2', 'C2' }
            $s.Range($a).Font.Bold = $true; $s.Range($a).NumberFormat = '0.00'
            $s.Range($b).Font.Italic = $true; $s.Range($b).NumberFormat = '0%'
            $s.Range($b).Borders.Item(9).LineStyle = 1
            $s.Rows.Item(3).RowHeight = 30; $s.Columns.Item(3).ColumnWidth = 20
            switch ($what) {
                'row' { [void] $s.Rows.Item(3).Insert(-4121, $origin) }
                'column' { [void] $s.Columns.Item(3).Insert(-4161, $origin) }
                'down' { [void] $s.Range('B3').Insert(-4121, $origin) }
                'right' { [void] $s.Range('C2').Insert(-4161, $origin) }
            }
            $c = $s.Range($b)
            "insert $what from ${origin}: bold=$($c.Font.Bold) italic=$($c.Font.Italic) format=$($c.NumberFormat) bottom=$($c.Borders.Item(9).LineStyle) height=$($c.RowHeight) width=$($c.ColumnWidth)"
        }
    }
} finally {
    Stop-OwnExcel $x
}
