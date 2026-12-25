# Has Excel for Windows' Solver add-in solve the models of
# solver-cases.txt, and writes each with what Excel answered to
# crates/zcel_core/tests/excel-oracle/solver.txt, which the tests of
# crates/zcel_core/tests/solver_oracle.rs replay.
#
#     pwsh tools/oracle/windows/make-solver.ps1 [-Only name] [-Cases file -Out file]
#
# To each case are added `result N` (what SolverSolve returned), `report`
# (the first report it then offers), `after` lines
# with the variable cells and the objective as Solver left them, and
# `name` lines with the hidden names the model was kept in.
#
# The add-in is opened as a workbook in an Excel of the script's own, for
# that session only: its Installed setting is never touched. No case lets
# the Evolutionary engine run: it comes to its limit of feasible solutions,
# and Solver then asks in a dialog, on the desktop even from a hidden Excel.
# window-guard.ps1 ends that Excel the moment it shows any window.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\excel-oracle\solver.txt",
    [string] $Only = '',
    [string] $Cases = "$PSScriptRoot\solver-cases.txt",
    [int] $Seconds = 1500
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$engines = @{ grg = 1; simplex = 2; evolutionary = 3 }
$relations = @{ '<=' = 1; '=' = 2; '>=' = 3; 'int' = 4; 'bin' = 5; 'dif' = 6 }
$optionNames = 'MaxTime', 'Iterations', 'Precision', 'AssumeLinear', 'StepThru', 'Estimates', 'Derivatives',
    'SearchOption', 'IntTolerance', 'Scaling', 'Convergence', 'AssumeNonNeg', 'PopulationSize', 'RandomSeed',
    'MultiStart', 'RequireBounds', 'MutationRate', 'MaxSubproblems', 'MaxIntegerSols', 'SolveWithout', 'MaxTimeNoImp'

$models = [Collections.Generic.List[object]]::new()
foreach ($line in [IO.File]::ReadAllLines([IO.Path]::GetFullPath($Cases))) {
    if ($line -eq '' -or $line.StartsWith('#')) { continue }
    if ($line.StartsWith('case ')) { $models.Add([Collections.Generic.List[string]]::new()) }
    $models[$models.Count - 1].Add($line)
}

# The Evolutionary engine ends in a dialog on the desktop. Only a model it
# turns down at once is let through: one that requires bounds and has a
# variable cell without an upper one, or without a lower one.
foreach ($case in $models) {
    if ($case -notcontains 'engine evolutionary') { continue }
    $by = @($case -like 'by *')[0].Substring(3)
    $open = $by -match '^[A-Z]+\d+$' -and (-not ($case -like "st $by <=*") -or
        ($case -contains 'option AssumeNonNeg FALSE' -and -not ($case -like "st $by >=*")))
    if (-not $open -or $case -notcontains 'option RequireBounds TRUE' -or $case -like "st $by =*") {
        throw "$($case[0]): the Evolutionary engine ends in a dialog on the desktop"
    }
}

$x = Start-OwnExcel -Seconds $Seconds
Write-Host "excel $OwnExcelPid"
$seen = [IO.Path]::GetTempFileName()
$guard = Start-Process pwsh -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile', '-File', "$PSScriptRoot\window-guard.ps1", $OwnExcelPid, $OwnExcelStarted, $seen, $Seconds
$lines = [Collections.Generic.List[string]]::new()
function Invoke-Solver([string] $macro, [object[]] $with = @()) {
    $x.Run.Invoke([object[]] (@("SOLVER.XLAM!$macro") + $with))
}
try {
    $lines.Add("# Excel $($x.Version) build $($x.Build); written by tools/oracle/windows/make-solver.ps1")
    [void] $x.Workbooks.Open("$($x.LibraryPath)\SOLVER\SOLVER.XLAM")
    foreach ($case in $models) {
        $name = $case[0].Substring(5)
        if ($Only -and $name -notlike $Only) { continue }
        $wb = $x.Workbooks.Add()
        while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
        $s = $wb.Sheets(1)
        $lines.Add('')
        foreach ($l in $case) { $lines.Add($l) }
        $aim = 1; $target = 0; $set = ''; $by = ''; $engine = 1; $st = @(); $options = @()
        foreach ($l in $case) {
            if ($l -match '^([A-Z]+\d+) = (.*)$') { $s.Range($Matches[1]).Formula2 = $Matches[2] }
            elseif ($l -match '^max (\S+)$') { $aim = 1; $set = $Matches[1] }
            elseif ($l -match '^min (\S+)$') { $aim = 2; $set = $Matches[1] }
            elseif ($l -match '^value (\S+) (\S+)$') { $aim = 3; $target = [double] $Matches[1]; $set = $Matches[2] }
            elseif ($l -match '^by (\S+)$') { $by = $Matches[1] }
            elseif ($l -match '^engine (\S+)$') { $engine = $engines[$Matches[1]] }
            elseif ($l -match '^st (\S+) (\S+) ?(.*)$') { $st += , @($Matches[1], $relations[$Matches[2]], $Matches[3]) }
            elseif ($l -match '^option (\S+) (\S+)$') { $options += , @($Matches[1], $Matches[2]) }
        }
        [void] (Invoke-Solver 'SolverReset')
        $objective = if ($set) { $s.Range($set).Address() } else { [Type]::Missing }
        $did = Invoke-Solver 'SolverOk' @($objective, $aim, $target, $s.Range($by).Address(), $engine)
        if ($did -ne 0) { throw "$name`: SolverOk $did" }
        foreach ($c in $st) {
            $rhs = if ($c[1] -ge 4) { [Type]::Missing } elseif ($c[2] -match '^[A-Z]') { $s.Range($c[2]).Address() } else { $c[2] }
            $did = Invoke-Solver 'SolverAdd' @($s.Range($c[0]).Address(), $c[1], $rhs)
            if ($did -ne 0) { throw "$name`: SolverAdd $c $did" }
        }
        foreach ($o in $options) {
            $with = @([Type]::Missing) * 21
            $with[$optionNames.IndexOf($o[0])] = if ($o[1] -in 'TRUE', 'FALSE') { $o[1] -eq 'TRUE' } else { [double] $o[1] }
            [void] (Invoke-Solver 'SolverOptions' $with)
        }
        $result = Invoke-Solver 'SolverSolve' @($true)
        $lines.Add("result $result")
        # The Feasibility report of a model with integers never ends.
        $whole = $st | Where-Object { $_[1] -ge 4 }
        $finish = if ($result -eq 5 -and $whole) { @(1) } else { @(1, [object[]] @(1)) }
        try { [void] (Invoke-Solver 'SolverFinish' $finish) } catch {}
        if ($wb.Sheets.Count -gt 1) {
            $report = $wb.Sheets | Where-Object Name -NE $s.Name | Select-Object -First 1
            $lines.Add("report $($report.Name)")
        }
        foreach ($cell in $s.Range($by).Cells) { $lines.Add("after $($cell.Address($false, $false)) $(Format-OracleValue $cell.Value2)") }
        if ($set) { $lines.Add("after $set $(Format-OracleValue $s.Range($set).Value2)") }
        foreach ($n in $wb.Names) { $lines.Add("name $($n.Name -replace '^.*!', '') $($n.RefersTo)") }
        $wb.Close($false)
        Write-Host "$name $result"
        # What is known so far, should the run be cut short.
        [IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
    }
} finally {
    Stop-OwnExcel $x
    try { Stop-Process -Id $guard.Id -Force -Confirm:$false -ErrorAction SilentlyContinue } catch {}
    Get-Content $seen
    Remove-Item $seen -Confirm:$false
}
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
"wrote $Out ($($lines.Count) lines)"
