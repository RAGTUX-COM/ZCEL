# Has Excel compute the odd-period bond functions over a grid of cases and
# save the results, so `compare_cached` can check zcel against them:
#
#   pwsh tools/oracle/windows/make-bonds.ps1 [out.xlsx]
#   cargo run -p zcel_io --example compare_cached -- out.xlsx
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle/bonds.xlsx.
# On the Bonds sheet each case is one row, a label in A and the formula
# in B: short and long odd periods, month ends and leap days, and date
# orders Excel rejects, on every frequency and basis. The Edges sheet
# holds the formulas in bond-cases.txt, one per row in A: random dates
# weighted to month ends, and maturities just past a quasi-coupon date.
param([string] $Out = (Join-Path $PSScriptRoot '..\..\..\crates\zcel_io\tests\fixtures\excel-oracle\bonds.xlsx'))
$Out = [System.IO.Path]::GetFullPath($Out)
$edges = Get-Content (Join-Path $PSScriptRoot 'bond-cases.txt') | Where-Object { $_ -and -not $_.StartsWith('#') }

function D($s) { $p = $s -split '-'; "DATE($([int]$p[0]),$([int]$p[1]),$([int]$p[2]))" }

# settlement, maturity, issue, first coupon
$first = [ordered]@{
    'short'          = '2008-11-11', '2021-03-01', '2008-10-15', '2009-03-01'
    'long-early'     = '2008-07-11', '2021-03-01', '2008-06-15', '2009-03-01'
    'long-late'      = '2008-12-11', '2021-03-01', '2008-06-15', '2009-03-01'
    'quarterly'      = '2008-01-20', '2015-03-15', '2007-11-01', '2008-09-15'
    'month-end'      = '2019-02-28', '2024-02-29', '2019-01-31', '2019-08-31'
    'one-day'        = '2020-02-26', '2030-03-01', '2020-02-25', '2020-03-01'
    'settle-at-issue' = '2020-02-25', '2030-03-01', '2020-02-25', '2020-09-01'
}
# settlement, maturity, last interest
$last = [ordered]@{
    'short'          = '2009-02-07', '2009-06-15', '2008-10-15'
    'long'           = '2008-11-11', '2010-03-01', '2008-10-15'
    'month-end'      = '2019-11-30', '2020-02-29', '2019-08-31'
    'long-annual'    = '2020-03-15', '2021-07-31', '2020-01-31'
    'settle-at-last' = '2020-01-31', '2020-07-31', '2020-01-31'
}

$rows = [System.Collections.Generic.List[object]]::new()
foreach ($freq in 1, 2, 4) {
    foreach ($basis in 0..4) {
        foreach ($k in $first.Keys) {
            $s, $m, $i, $fc = $first[$k] | ForEach-Object { D $_ }
            $args1 = "$s,$m,$i,$fc"
            $rows.Add(@("ODDFPRICE $k f$freq b$basis", "=ODDFPRICE($args1,0.0785,0.0625,100,$freq,$basis)"))
            $rows.Add(@("ODDFYIELD $k f$freq b$basis 84.5", "=ODDFYIELD($args1,0.0575,84.5,100,$freq,$basis)"))
            $rows.Add(@("ODDFYIELD $k f$freq b$basis 113.6", "=ODDFYIELD($args1,0.0785,113.6,100,$freq,$basis)"))
        }
        foreach ($k in $last.Keys) {
            $s, $m, $li = $last[$k] | ForEach-Object { D $_ }
            $args1 = "$s,$m,$li"
            $rows.Add(@("ODDLPRICE $k f$freq b$basis", "=ODDLPRICE($args1,0.0375,0.0405,100,$freq,$basis)"))
            $rows.Add(@("ODDLYIELD $k f$freq b$basis 99.88", "=ODDLYIELD($args1,0.0375,99.875,100,$freq,$basis)"))
            $rows.Add(@("ODDLYIELD $k f$freq b$basis 105", "=ODDLYIELD($args1,0.0785,105,100,$freq,$basis)"))
        }
    }
}

. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 3600
try {
    $wb = $x.Workbooks.Add()
    $ws = $wb.Worksheets.Item(1)
    $ws.Name = 'Bonds'
    $ws.Range('A1').Formula = 'Case'
    $ws.Range('B1').Formula = 'Excel'
    $r = 2
    foreach ($row in $rows) {
        # Formula, not Value2: PowerShell's COM binder fixes a property's type
        # at its first assignment (see README).
        $ws.Range("A$r").Formula = $row[0]
        $ws.Range("B$r").Formula = $row[1]
        $r++
    }
    $edge = $wb.Worksheets.Add([Type]::Missing, $ws)
    $edge.Name = 'Edges'
    $r = 1
    foreach ($f in $edges) {
        $edge.Range("A$r").Formula = $f
        $r++
    }
    $x.CalculateFull()
    if (Test-Path $Out) { Remove-Item $Out }
    $wb.SaveAs($Out, 51)
    $wb.Close($false)
    "wrote $($rows.Count + $edges.Count) cases to $Out"
} finally { Stop-OwnExcel $x }
