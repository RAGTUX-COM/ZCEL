# Has Excel for Windows say which error-checking rule flags each cell of
# a workbook (Range.Errors) and records the workbook and the answers in
# crates/zcel_core/tests/excel-oracle/error-checks.txt, which the test
# `error_checks_match_excel` (crates/zcel_core/tests/excel_calc.rs)
# replays.
#
#     pwsh tools/oracle/windows/make-error-checks.ps1
#
# The steps, fields separated by tabs:
#
#     set     A1  input          typed as it stands (a leading ' makes text)
#     format  A1  code           the number format, set before the input
#     unlock  A1                 the cell's Locked protection turned off
#     list    X1:Z4  Name        a table with headers over the range
#     column  Z2:Z4  =[@a]*2     a formula filled down a table's column at once,
#                                which makes it the column's formula
#     ignore  A1  3              the rule ignored for the cell (Errors(3).Ignore)
#
# and for every cell that holds something:
#
#     errors  A1  1 4            the rules whose Errors(i).Value is True
#
# The rules are numbered as XlErrorChecks numbers them: 1 a formula that
# results in an error, 2 a text date with a 2-digit year, 3 a number
# stored as text, 4 a formula inconsistent with those beside it, 5 a
# formula that omits adjacent cells, 6 an unlocked cell with a formula,
# 7 a formula referring to empty cells, 8 invalid data in a table, 9 a
# formula inconsistent with its table column, 10 a misleading number
# format. Rule 7 is off in Excel's options as installed; it is turned on
# for the run and put back.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\excel-oracle\error-checks.txt"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$steps = @(
    # Formulas resulting in an error.
    'set A1 =1/0', 'set A2 =NA()', 'set A3 =SQRT(-1)', 'set A4 =IFERROR(1/0,0)', 'set A5 #N/A', 'set A6 =A1+1', 'set A7 =NoSuchName', 'set A8 ="a"+1', 'set A9 =A5',
    # Numbers stored as text.
    "set B1 '123", 'format B2 @', 'set B2 456', "set B3 'abc", "set B4 '1,234.5", "set B5 '12%", "set B6 ' 12", "set B7 '1e3", "set B8 '`$5",
    'set B9 ="123"', "set B10 '-7", "set B11 '(7)", "set B12 'TRUE", "set B13 '0123", "set B14 '12 ", "set B15 '1.5.2", "set B16 '.5", 'format B17 @', 'set B17 abc', "set B18 '1 1/2", "set B19 '5-", "set B20 '",
    # Text dates with 2-digit years.
    "set C1 '1/1/25", "set C2 '1/1/2025", "set C3 '12/31/99", "set C4 '1-Jan-25", "set C5 'Jan-25", "set C6 '25-01-01", 'format C7 @', 'set C7 1/2/03',
    "set C8 '1/2", "set C9 'January 5, 25", "set C10 '13/1/25", "set C11 '1/1/25 10:30", "set C12 '10:30", "set C13 '2025-01-01", "set C14 '1.1.25", "set C15 'Jan 5, 2025", "set C16 '5 Jan 25",
    # Formulas inconsistent with those beside them.
    'set E1 1', 'set E2 2', 'set E3 3', 'set E4 4', 'set E5 5', 'set E6 6', 'set E7 7', 'set E8 8', 'set E9 9', 'set E10 10',
    'set F1 =E1*2', 'set F2 =E2*2', 'set F3 =E3*3', 'set F4 =E4*2', 'set F5 =E5*2', 'set F7 =E7*2', 'set F8 =E8*9', 'set F9 =E9*2', 'set F10 =E10*2',
    'set G1 =E1+1', 'set G2 =E2+1', 'set G3 =E5+1', 'set G4 =E4+1', 'set G6 =E6+1', 'set G7 =E7+2', 'set G9 =E9', 'set G10 =E10+1',
    'set H1 =E1', 'set H2 =E2', 'set H3 =E3+0', 'set H4 =E4+0', 'set H5 =E5', 'set H6 =E6', 'set H8 =E8', 'set H9 =$E$9', 'set H10 =E10',
    'set I1 =E1', 'set I2 =E2*1', 'set I3 =E3', 'set I5 =E5', 'set I6 5', 'set I7 =E7', 'set I9 =E9', 'set I10 =SUM(E1:E10)',
    'set E12 =E1+1', 'set F12 =F1+1', 'set G12 =G1*5', 'set H12 =H1+1', 'set I12 =I1+1', 'set J12 =J1+2', 'set K12 =K1+1',
    'set E14 =E1', 'set F14 =F1', 'set G14 =G2', 'set E15 =$E$1', 'set F15 =$E$1', 'set G15 =$E$2', 'set H15 =$E$1',
    # Formulas that omit adjacent cells.
    'set M1 1', 'set M2 2', 'set M3 3', 'set M4 4', 'set M5 5', 'set M6 =SUM(M1:M4)',
    'set N1 1', 'set N2 2', 'set N3 3', 'set N4 4', 'set N5 5', 'set N6 =SUM(N2:N5)',
    'set O1 1', 'set O2 2', 'set O3 3', 'set O4 4', 'set O5 5', 'set O6 =SUM(O1:O5)', 'set O7 =SUM(O1:O4)', 'set O8 =AVERAGE(O2:O4)', 'set O9 =O2+O3', 'set O10 =COUNT(O2:O5)',
    'set P1 1', 'set P2 2', 'set P3 x', 'set P4 4', 'set P5 =SUM(P1:P2)', 'set P6 =SUM(P4:P4)', 'set P7 =MAX(P2:P4)',
    'set M12 1', 'set N12 2', 'set O12 3', 'set P12 4', 'set Q12 =SUM(M12:O12)', 'set R12 =SUM(N12:P12)', 'set S12 =SUM(M12:P12)',
    'set Q1 1', 'set Q2 2', 'set Q3 3', 'set R2 =SUM(Q1:Q2)', 'set R3 =SUM(Q2:Q3)', 'set R4 =SUM(Q2:Q2)', 'set R5 =SUM(Q1:Q2)*2', 'set R6 =SUMPRODUCT(Q1:Q2,Q2:Q3)', 'set R7 =SUM(Q:Q)', 'set R8 =SUM($Q$1:$Q$2)',
    # Unlocked cells containing formulas.
    'unlock U1', 'set U1 =1+1', 'unlock U2', 'set U2 5', 'set U3 =2+2',
    # Formulas referring to empty cells.
    'set V1 =W1+1', 'set V2 =SUM(W1:W3)', 'set V3 =W1', 'set V4 =E1+W9', 'set V5 =SUM(E1:E12)', 'set V6 =IF(W1="",1,2)', 'set V7 =E1+1',
    # A table: a calculated column with an exception, and its neighbours.
    'set X1 a', 'set Y1 b', 'set Z1 c', 'set X2 1', 'set X3 2', 'set X4 3', 'set X5 4', 'set Y2 5', 'set Y3 6', 'set Y4 7', 'set Y5 8',
    'set X6 5', 'set Y6 9', 'set X7 6', 'set Y7 9',
    'list X1:Z7 Sales', 'column Z2:Z7 =[@a]*2', 'set Z4 =[@a]*3', 'set Z6 9', 'set Y4 =[@a]+1',
    # Number formats that may mislead.
    'format AB1 m/d/yyyy', 'set AB1 45000', 'format AB2 m/d/yyyy', 'set AB2 45001', 'format AC1 General', 'set AC1 =AB1', 'format AC2 0.00', 'set AC2 =AB1+1', 'format AC3 m/d/yyyy', 'set AC3 =AB2-AB1',
    'format AC4 General', 'set AC4 =AB2-AB1', 'format AC5 General', 'set AC5 =MAX(AB1:AB2)', 'format AC6 0%', 'set AC6 =E1+E2', 'format AB7 0%', 'set AB7 0.5', 'format AC7 General', 'set AC7 =AB7*2',
    'format AB8 $#,##0.00', 'set AB8 12', 'format AC8 General', 'set AC8 =AB8*2', 'format AC9 m/d/yyyy', 'set AC9 =E1*2', 'format AC10 h:mm', 'set AC10 =AB1',
    'set AD1 =AB1', 'format AD1 General', 'set AD2 =AB1', 'format AD2 0.00', 'set AD3 =AB7', 'format AD3 General', 'set AD4 =AB8', 'format AD4 General',
    'set AD5 =AB1', 'format AD5 0%', 'set AD6 =E1', 'format AD6 m/d/yyyy', 'set AD7 =AB1+AB2', 'format AD7 General', 'set AD8 =SUM(AB1:AB2)', 'format AD8 0',
    # Ignored for a cell.
    'ignore A2 1', 'ignore B4 3', 'ignore F3 4', 'ignore M6 5'
)

$x = Start-OwnExcel -Seconds 600
$lines = [Collections.Generic.List[string]]::new()
$options = $x.ErrorCheckingOptions
$emptyBefore = $options.EmptyCellReferences
try {
    $lines.Add("# Excel $($x.Version) build $($x.Build); written by tools/oracle/windows/make-error-checks.ps1")
    $options.EmptyCellReferences = $true
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1)
    foreach ($step in $steps) {
        $verb, $at, $rest = $step -split ' ', 3
        switch ($verb) {
            'set' { $s.Range($at).Formula2 = $rest; $lines.Add("set`t$at`t$rest") }
            'format' { $s.Range($at).NumberFormat = $rest; $lines.Add("format`t$at`t$rest") }
            'unlock' { $s.Range($at).Locked = $false; $lines.Add("unlock`t$at") }
            'column' { $s.Range($at).Formula2 = $rest; $lines.Add("column`t$at`t$rest") }
            'list' { $t = $s.ListObjects.Add(1, $s.Range($at), [Type]::Missing, 1); $t.Name = $rest; $lines.Add("list`t$at`t$rest") }
            'ignore' { $s.Range($at).Errors.Item([int] $rest).Ignore = $true; $lines.Add("ignore`t$at`t$rest") }
        }
    }
    $x.Calculate()
    # The formats the formulas ended with: Excel gives a formula typed
    # into a General cell the format of the cells it reads.
    foreach ($cell in $s.UsedRange.Cells) {
        if ($cell.HasFormula) { $lines.Add("format`t$($cell.Address($false, $false))`t$($cell.NumberFormat)") }
    }
    foreach ($cell in $s.UsedRange.Cells) {
        if ($null -eq $cell.Formula2 -or '' -eq [string] $cell.Formula2) { continue }
        $found = @(for ($i = 1; $i -le 10; $i++) {
            try { if ($cell.Errors.Item($i).Value) { $i } } catch {}
        })
        $ignored = @(for ($i = 1; $i -le 10; $i++) {
            try { if ($cell.Errors.Item($i).Ignore) { "i$i" } } catch {}
        })
        $lines.Add("errors`t$($cell.Address($false, $false))`t$(($found + $ignored) -join ' ')")
    }
} finally {
    $options.EmptyCellReferences = $emptyBefore
    Stop-OwnExcel $x
}
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
"wrote $Out ($($lines.Count) lines)"
