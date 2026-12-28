# Watches what Excel for Windows does with arrays in the rows it sorts: ones
# entered with Ctrl+Shift+Enter over one cell, a row's cells or several
# rows, and formulas that spill, inside the rows and into them.
#
#   pwsh tools/excel_equation/rundesk.ps1 -Script tools/oracle/windows/sort-arrays.ps1 -Log <file> -Seconds 200
#
# Excel runs unseen on the private desktop rundesk.ps1 makes; nothing is
# copied, saved or set. PowerShell 7 and a desktop Excel.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 180 -PrivateDesktop
try {
    $x.DisplayAlerts = $false
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets.Item(1)
    # A list of keys in A and numbers in B, rows 2 to 5, sorted A2:D5 by A.
    foreach ($case in @(
            @('one cell each', { foreach ($r in 2..5) { $s.Range("C$r").FormulaArray = "=SUM(B$r*{1,2})" } }),
            @('two cells of a row each', { foreach ($r in 2..5) { $s.Range("C${r}:D$r").FormulaArray = "=B$r*{1,2}" } }),
            @('two cells of a row, one outside', { $s.Range('D3:E3').FormulaArray = '=B3*{1,2}' }),
            @('two rows', { $s.Range('C3:C4').FormulaArray = '=B3:B4*2' }),
            @('all four rows', { $s.Range('C2:C5').FormulaArray = '=B2:B5*2' }),
            @('two rows, one outside', { $s.Range('C5:C6').FormulaArray = '=B2:B3*2' }),
            @('spills down', { $s.Range('C2').Formula2 = '=B2:B3*2' }),
            @('spills across', { foreach ($r in 2..5) { $s.Range("C$r").Formula2 = "=B$r*{1,2}" } }),
            @('spills in from above', { $s.Range('C1').Formula2 = '=B1:B4&"x"' }))) {
        [void] $s.Cells.Clear()
        $r = 1
        foreach ($k in 'K', 'd', 'b', 'a', 'c') { $s.Range("A$r").Value2 = $k; $s.Range("B$r").Formula = "$r"; $r++ }
        & $case[1]
        $said = ''
        try { [void] $s.Range('A2:D5').Sort($s.Range('A2'), 1, [Type]::Missing, [Type]::Missing, 1, [Type]::Missing, 1, 2) } catch { $said = "refused: $($_.Exception.InnerException.Message)$($_.Exception.Message); " }
        $cells = foreach ($r in 1..6) {
            ($s.Range("A${r}:E$r").Cells | ForEach-Object { if ($_.Formula2 -ne '') { if ($_.HasArray) { "{$($_.Formula2) in $($_.CurrentArray.Address($false, $false))}" } else { "$($_.Formula2)" } } elseif ($_.Text) { "($($_.Text))" } else { '.' } }) -join ' '
        }
        "$($case[0]): $said$($cells -join ' | ')"
    }
    # Drawings on the row of b (row 3, which goes to row 3 of a and up): one
    # in a cell, one over two cells across, one over two rows; and a rule.
    foreach ($placement in 2, 1, 3, 1, 2) {
        [void] $s.Cells.Clear()
        foreach ($old in @($s.Shapes)) { $old.Delete() }
        $r = 1
        foreach ($k in 'K', 'd', 'b', 'a', 'c') { $s.Range("A$r").Value2 = $k; $s.Range("B$r").Formula = "$r"; $r++ }
        $made = foreach ($where in 'B4', 'C5:D5', 'E2:E3', 'G4') {
            $c = $s.Range($where)
            $shape = $s.Shapes.AddShape(1, $c.Left + 2, $c.Top + 2, $c.Width - 4, $c.Height - 4)
            $shape.Placement = $placement
            @{ shape = $shape; from = $where }
        }
        [void] $s.Range('B4').FormatConditions.Add(1, 5, '=0')
        [void] $s.Range('A2:E5').Sort($s.Range('A2'), 1, [Type]::Missing, [Type]::Missing, 1, [Type]::Missing, 1, 2)
        $now = foreach ($m in $made) { "$($m.from) to $($m.shape.TopLeftCell.Address($false, $false)):$($m.shape.BottomRightCell.Address($false, $false))" }
        $rules = foreach ($i in 1..$s.Cells.FormatConditions.Count) { $s.Cells.FormatConditions.Item($i).AppliesTo.Address($false, $false) }
        "drawings of placement ${placement}: $($now -join ', '); the rule of B4 is on $($rules -join ' '); keys $((2..5 | ForEach-Object { $s.Range("A$_").Text }) -join '')"
    }
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
