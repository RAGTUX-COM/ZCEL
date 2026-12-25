# Makes a workbook with a Solver model on each of three sheets through
# Excel's Solver add-in, for the round trip in
# crates/zcel_io/tests/solver.rs, or checks a workbook zcel wrote: with
# -Check, prints what the add-in reads of the models in it and what
# solving each gives.
#
#     pwsh tools/oracle/windows/make-solver-file.ps1
#     pwsh tools/oracle/windows/make-solver-file.ps1 -Check saved.xlsx
#
# The add-in is opened for the session only (see make-solver.ps1). Run
# scrub.py on the file made before it is added.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\solver.xlsx",
    [string] $Check = ''
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 170
Write-Host "excel $OwnExcelPid"
function Invoke-Solver([string] $macro, [object[]] $with = @()) {
    $x.Run.Invoke([object[]] (@("SOLVER.XLAM!$macro") + $with))
}
try {
    if ($Check) {
        $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($Check))
        [void] $x.Workbooks.Open("$($x.LibraryPath)\SOLVER\SOLVER.XLAM")
        $wb.Activate()
        foreach ($s in $wb.Worksheets) {
            $s.Activate()
            $got = foreach ($what in 1..5) { Invoke-Solver 'SolverGet' @($what) }
            $result = Invoke-Solver 'SolverSolve' @($true)
            [void] (Invoke-Solver 'SolverFinish' @(1))
            $at = ([string] $got[0]) -replace '^.*!', ''
            $value = $s.Range($at).Value2
            Write-Host "$($s.Name): $($got -join ' ; ') -> $result, $value"
        }
        return
    }
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -lt 3) { [void] $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
    [void] $x.Workbooks.Open("$($x.LibraryPath)\SOLVER\SOLVER.XLAM")
    $wb.Activate()

    $s = $wb.Sheets(1); $s.Name = 'Mix'; $s.Activate()
    [void] (Invoke-Solver 'SolverReset')
    $s.Range('A1:C1').Value2 = 20
    $s.Range('A3').Formula = '=2*A1+3*B1+C1'; $s.Range('B3').Value2 = 500
    $s.Range('A4').Formula = '=4*A1+B1+2*C1'; $s.Range('B4').Value2 = 1100
    $s.Range('A5').Formula = '=3*A1+4*B1+2*C1'; $s.Range('B5').Value2 = 800
    $s.Range('D1').Formula = '=5*A1+4*B1+3*C1'
    [void] (Invoke-Solver 'SolverOk' @('$D$1', 1, 0, '$A$1:$C$1', 2))
    [void] (Invoke-Solver 'SolverAdd' @('$A$3:$A$5', 1, '$B$3:$B$5'))

    $s = $wb.Sheets(2); $s.Name = 'Two areas'; $s.Activate()
    [void] (Invoke-Solver 'SolverReset')
    $s.Range('A1:A2').Value2 = 1; $s.Range('C1').Value2 = 1
    $s.Range('B1').Formula = '=(A1-2.4)^2+(A2-1.2)^2+(C1-0.7)^2'
    [void] (Invoke-Solver 'SolverOk' @('$B$1', 2, 0, '$A$1:$A$2,$C$1', 1))
    [void] (Invoke-Solver 'SolverAdd' @('$A$1:$A$2', 4))
    [void] (Invoke-Solver 'SolverAdd' @('$C$1', 5))
    [void] (Invoke-Solver 'SolverAdd' @('$A$1', 1, '=2*4'))
    $with = @([Type]::Missing) * 21
    $with[0] = 100; $with[8] = 0; $with[13] = 5
    [void] (Invoke-Solver 'SolverOptions' $with)

    $s = $wb.Sheets(3); $s.Name = 'Value'; $s.Activate()
    # Not reset first, it has no solver_neg: its variables may be below 0.
    $s.Range('A1').Value2 = 1
    $s.Range('B1').Formula = '=A1^3-2*A1'
    [void] (Invoke-Solver 'SolverOk' @('$B$1', 3, 7, '$A$1', 1))

    $wb.Sheets(1).Activate()
    $wb.RemovePersonalInformation = $true
    $to = [IO.Path]::GetFullPath($Out)
    if (Test-Path $to) { Remove-Item $to }
    $wb.SaveAs($to, 51)
    Write-Host "wrote $to"
} finally { Stop-OwnExcel $x }
