# Has Excel for Windows run Goal Seek (Range.GoalSeek) over the cases
# below and writes what it answered to
# crates/zcel_core/tests/excel-oracle/goal-seek.txt, which the test
# `goal_seek_matches_excel` (crates/zcel_core/tests/excel_calc.rs) replays.
#
#     pwsh tools/oracle/windows/make-goal-seek.ps1
#
# A line of the file is a case, its fields separated by tabs: the formula
# of the set cell B1 (reading the changing cell A1), what A1 starts with,
# the target, the maximum iterations and maximum change of the
# calculation options, then Excel's answer: `TRUE` or `FALSE` (what
# GoalSeek returned), the value A1 was left with and the value of B1; or
# `refused` when Excel would not start.
#
# Excel does not show the steps of its search. They were worked out from
# runs like these: a maximum change swept from large to small shows each
# value at which the search came closer than ever before, and maximum
# iterations of 100, 101, 102 and so on show the value tried at each
# step of a search that never ends (below 100 the option changes nothing:
# Excel allows itself 100 evaluations at least).
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\excel-oracle\goal-seek.txt"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null

# formula, start, target
$cases = @(
    @('=2*A1+3', '0', 11), @('=2*A1+3', '1', 11), @('=2*A1+3', '10', 11), @('=2*A1+3', '', 11), @('=2*A1+3', '-250', 11),
    @('=A1^2', '1', 2), @('=A1^2', '0', 2), @('=A1^2', '100', 2), @('=A1^2', '1', 1000), @('=A1^2', '-3', 1000),
    @('=A1^2', '50', 1000), @('=A1^2', '-3', 4), @('=A1^2', '1E10', 1000), @('=A1^2', '1E-10', 1000), @('=A1^2', '3', 0),
    @('=EXP(A1)', '0', 5), @('=A1^3-2*A1', '1', 7), @('=1/A1', '1', 0.25), @('=A1^3', '0.001', 50), @('=A1^3', '-2', 27),
    @('=LN(A1)', '1', 10), @('=ATAN(A1)', '0', 1.5), @('=COS(A1)', '0', 0), @('=-A1', '7', 100), @('=ABS(A1)', '3', 1),
    @('=A1*1E-6', '0', 1E-5), @('=A1*1E6', '0', 1E7), @('=A1', '1', 1.0005), @('=A1', '1', 1.5), @('=10-A1', '1', 1.5),
    @('=(A1-2)^2', '0', 0), @('=IF(A1<10,A1,10+(A1-10)*0.001)', '0', 10.5),
    @('=PMT(A1/12,360,-250000)', '0.05', 1500), @('=NPV(A1,-1000,300,400,500,200)', '0.1', 0),
    @('=FV(0.04/12,A1,-200)', '12', 50000), @('=A1*(1-0.2)-35', '100', 90), @('=SQRT(A1)+A1', '4', 30),
    @('=A1^3', '1', 1.001), @('=A1^3', '1', 0.999), @('=A1', '0', 0.001), @('=A1', '0', 0.5), @('=A1', '2', 2.0009),
    @('=A1^2+1', '1', 0), @('=A1^2+1', '0', 0), @('=SIN(A1)', '0', 2), @('=5+0*A1', '1', 0), @('=5+0*A1', '3', 0),
    @('=SQRT(A1)', '1', -1), @('=IF(A1>2,10,0)', '1', 5), @('=ABS(A1)', '3', -1), @('=COS(A1)', '0', 3), @('=EXP(A1)', '0', -1),
    @('=C1+1', '3', 4), @('=1/A1', '0', 4), @('=SQRT(A1)', '-4', 4), @('=A1&"x"', '1', 10), @('=A1*2', 'abc', 20),
    @('=A1*2', 'TRUE', 20), @('=A1*2', '=1+1', 10), @('5', '1', 10)
)
$limits = @(
    @(100, 0.001), @(1, 0.001), @(100, 0.1), @(100, 0.01), @(100, 1E-6), @(100, 1E-9), @(100, 0.5),
    @(101, 0.001), @(102, 0.001), @(103, 0.001), @(104, 0.001), @(105, 0.001), @(106, 0.001), @(107, 0.001),
    @(108, 0.001), @(113, 0.001), @(120, 0.001), @(127, 0.001), @(150, 0.001), @(1000, 0.001)
)

$x = Start-OwnExcel -Seconds 900
$lines = [Collections.Generic.List[string]]::new()
$was = $null
try {
    $lines.Add("# Excel $($x.Version) build $($x.Build); written by tools/oracle/windows/make-goal-seek.ps1")
    $lines.Add("# formula`tstart`ttarget`titerations`tchange`tfound`tvalue`tresult")
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1)
    $was = $x.MaxIterations, $x.MaxChange
    $inv = [Globalization.CultureInfo]::InvariantCulture
    foreach ($case in $cases) {
        foreach ($limit in $limits) {
            $x.MaxIterations = [int] $limit[0]
            $x.MaxChange = [double] $limit[1]
            $s.Range('A1:C1').ClearContents() | Out-Null
            $s.Range('A1').Formula = $case[1]
            $s.Range('B1').Formula = $case[0]
            $head = "$($case[0])`t$($case[1])`t$(([double] $case[2]).ToString('R', $inv))`t$($limit[0])`t$(([double] $limit[1]).ToString('R', $inv))"
            try {
                $ok = $s.Range('B1').GoalSeek([double] $case[2], $s.Range('A1'))
                $lines.Add("$head`t$(Format-OracleValue $ok)`t$(Format-OracleValue $s.Range('A1').Value2)`t$(Format-OracleValue $s.Range('B1').Value2)")
            } catch {
                $lines.Add("$head`trefused")
            }
        }
    }
} finally {
    if ($was) { try { $x.MaxIterations = $was[0]; $x.MaxChange = $was[1] } catch {} }
    Stop-OwnExcel $x
}
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
"wrote $Out ($($lines.Count) lines)"
