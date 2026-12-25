# Has Excel for Windows step through formulas in its Evaluate Formula
# dialog and records what the dialog showed at each step in
# crates/zcel_core/tests/excel-oracle/evaluate.txt, which the test
# `evaluate_formula_steps_match_excel`
# (crates/zcel_core/tests/excel_calc.rs) replays.
#
#     pwsh tools/oracle/windows/make-evaluate.ps1
#
# The dialog has no object model: it is opened with
# Application.Dialogs(xlDialogEvaluateFormula).Show(), which returns when
# it closes, and evaluate-dialog.ps1, started beside this script, reads
# and presses it meanwhile (see there). Excel stays hidden,
# but its dialogs do not: set ZCEL_ORACLE_ON_SCREEN=1 to let them stand on
# the desktop.
#
# The file holds the cells of the workbook, then for each formula
#
#     formula <tab> cell <tab> formula <tab> actions
#     state   <tab> reference <tab> evaluation <tab> buttons
#
# with a state for the dialog as it opens and one after each action: E
# Evaluate, I Step In, O Step Out (an A in the actions is Evaluate
# pressed until it reads Restart, written out as that many states).
# The buttons are those that can be pressed: E, I, O, and R for Restart.
# What is underlined is not readable; it is the part of the evaluation
# that the next Evaluate changes.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\excel-oracle\evaluate.txt"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
Assert-OnScreen 'opens dialogs of Excel, which stand on the desktop though Excel is hidden'

$cells = @(
    @('Sheet1!A1', '5'), @('Sheet1!A2', '10'), @('Sheet1!A3', 'abc'), @('Sheet1!A4', 'TRUE'), @('Sheet1!A6', '=1/0'), @('Sheet1!A7', '2.5'), @('Sheet1!A8', '0.1'),
    @('Sheet1!B1', '=A1*2'), @('Sheet1!B2', '=B1+A2'), @('Sheet1!B3', '=SUM(A1:A2)'), @('Sheet1!B4', '=A3&"!"'),
    @('Sheet1!C1', '1'), @('Sheet1!C2', '2'), @('Sheet1!C3', '3'), @('Sheet1!D1', 'x'), @('Sheet1!D2', 'y'), @('Sheet1!D3', 'z'),
    @('Sheet2!A1', '7'), @('Sheet2!A2', '=A1+Sheet1!A1')
)
$names = @(@('Rate', '=0.1'), @('Total', '=Sheet1!$A$1:$A$2'), @('First', '=Sheet1!$A$1'))
$formulas = @(
    @('=A1+A2*2', 'A'), @('=(A1+A2)*2', 'A'), @('=IF(A1>3,B1*2,SUM(A1:A2))+A1', 'A'), @('=SUM(A1:A2)', 'A'), @('=SUM(A1,A2)', 'A'),
    @('=SUM(A1:A2)/COUNT(A1:A2)', 'A'), @('=A1&" "&A3', 'A'), @('=-A1^2', 'A'), @('=A1%', 'A'), @('=IF(A4,"yes","no")', 'A'),
    @('=IF(A1>100,1,IF(A1>3,2,3))', 'A'), @('=VLOOKUP(2,C1:D3,2,FALSE)', 'A'), @('=INDEX(C1:C3,MATCH(2,C1:C3,0))', 'A'), @('=A6+1', 'A'),
    @('=IFERROR(A1/0,"bad")', 'A'), @('=1/0+A1', 'A'), @('=Rate*A1', 'A'), @('=SUM(Total)', 'A'), @('=First+1', 'A'), @('=B2*2', 'A'), @('=A5+1', 'A'),
    @('=LEN(A3)+A1', 'A'), @('=AND(A1>1,A2>1)', 'A'), @('=SUM(C1:C3*2)', 'A'), @('=SUM({1,2,3})', 'A'), @('=C1:C3', 'A'), @('=A1=5', 'A'),
    @('=1+2*3', 'A'), @('="a"&"b"', 'A'), @('=ROUND(A1/3,2)', 'A'), @('=MAX(A1,A2,B1)', 'A'), @('=NOT(A4)', 'A'), @('=CHOOSE(2,A1,A2,B1)', 'A'),
    @('=Sheet2!A1+A1', 'A'), @('=A1+A2+B1+B2', 'A'), @('=IF(A1>3,A2)', 'A'), @('=A3', 'A'), @('=5', 'A'), @('=LET(x,A1,x*2)', 'A'),
    @('=SUMIF(C1:C3,">1")', 'A'), @('=A1*(A2+(B1-1))', 'A'), @('=TEXT(A1,"0.00")&"%"', 'A'), @('=--A4', 'A'), @('=IF(A6,1,2)', 'A'),
    @('=OFFSET(A1,1,0)', 'A'), @('=A1:A2*2', 'A'), @('=IFS(A1>10,"big",A1>3,"mid",TRUE,"small")', 'A'), @('=XLOOKUP(2,C1:C3,D1:D3)', 'A'),
    @('=1.5+A1/3', 'A'), @('=A1+1E+20', 'A'), @('="x"=A3', 'A'), @('=A7*A8', 'A'), @('=A1/3', 'A'), @('=B4&A3', 'A'), @('=IF(A1<3,A2,B1+1)', 'A'),
    @('=SUM(A1:A2,B1)*2', 'A'), @('=A1+A2 ', 'A'), @('= A1 + A2', 'A'), @('=$A$1+A$2', 'A'), @('=AVERAGE(C1:C3)>A1', 'A'), @('=OR(A1>100,A4)', 'A'),
    @('=IF(AND(A1>1,A2>100),"both","no")', 'A'), @('=CONCAT(D1:D3)', 'A'), @('=A1^2^2', 'A'), @('=10-A1-1', 'A'), @('=+A1', 'A'), @('=(A1)', 'A'),
    @('=SUM((A1,A2))', 'A'), @('=A3&A5', 'A'), @('=ISERROR(A6)', 'A'), @('=A6', 'A'), @('=NA()', 'A'), @('=PI()*2', 'A'), @('=COUNTA(D1:D3)&" items"', 'A'),
    @('=B2*2', 'IIEEOEEOA'), @('=A1+B1', 'IOIEEOA'), @('=B3+1', 'IEOA'), @('=Sheet2!A2*2', 'IEIOEOA'), @('=First+B1', 'EIEEOA'), @('=IF(A1>3,B2,0)', 'EEIEEEOA'),
    @('=Rate*A1', 'IEOA'), @('=SUM(Total)', 'IEOA'), @('=Rate*First', 'EIOA'), @('=A3&"!"', 'IOA'), @('=A5+A1', 'IOA'), @('=SUM(A1:A2)+Total', 'A')
)

$log = [IO.Path]::GetTempFileName()
$plan = [IO.Path]::GetTempFileName()
[IO.File]::WriteAllLines($plan, [string[]] @($formulas | ForEach-Object { $_[1] }))
$x = Start-OwnExcel -Seconds 900
$lines = [Collections.Generic.List[string]]::new()
$helper = $null
try {
    $lines.Add("# Excel $($x.Version) build $($x.Build); written by tools/oracle/windows/make-evaluate.ps1")
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $s = $wb.Sheets(1); $s.Name = 'Sheet1'
    $s2 = $wb.Sheets.Add([Type]::Missing, $s); $s2.Name = 'Sheet2'
    foreach ($c in $cells) {
        $sheet, $at = $c[0] -split '!'
        $wb.Sheets($sheet).Range($at).Formula2 = $c[1]
        $lines.Add("set`t$($c[0])`t$($c[1])")
    }
    foreach ($n in $names) { [void] $wb.Names.Add($n[0], $n[1]); $lines.Add("name`t$($n[0])`t$($n[1])") }
    $s.Activate()
    $row = 0
    foreach ($f in $formulas) { $row++; $s.Range("H$row").Formula2 = $f[0] }
    $x.Calculate()
    $helper = Start-Process powershell.exe -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$PSScriptRoot\evaluate-dialog.ps1", '-ExcelPid', $script:OwnExcelPid, '-Plan', $plan, '-Log', $log
    $row = 0
    foreach ($f in $formulas) {
        $row++
        $s.Range("H$row").Select() | Out-Null
        [void] $x.Dialogs(709).Show()
    }
    [void] $helper.WaitForExit(10000)
    $shown = @(Get-Content -LiteralPath $log)
    $n = -1
    foreach ($line in $shown) {
        if ($line -like "dialog`t*") {
            $n++
            # The formula as Excel holds it, which is what the dialog starts from.
            $lines.Add("formula`tH$($n + 1)`t$($s.Range("H$($n + 1)").Formula2)`t$($formulas[$n][1])")
        } else { $lines.Add($line) }
    }
} finally {
    if ($helper -and -not $helper.HasExited) { Stop-Process -Id $helper.Id -Force -Confirm:$false }
    Stop-OwnExcel $x
    Remove-Item -LiteralPath $plan -ErrorAction SilentlyContinue
}
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue
"wrote $Out ($($lines.Count) lines)"
