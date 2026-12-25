# Opens a copy of data-table-src.xlsx that zcel saved and checks that its
# three data tables are still data tables to Excel: each result shows a
# TABLE formula, and a new value beside a table recalculates its results.
# Exits 1 otherwise.
#
#   pwsh tools/oracle/windows/check-data-table.ps1 saved.xlsx [...]
#
# The files are opened read-only in an Excel of the script's own, hidden,
# and closed without saving. PowerShell 7 and a desktop Excel.
[CmdletBinding(PositionalBinding = $false)]
param([Parameter(ValueFromRemainingArguments)] [string[]] $Files)
$ErrorActionPreference = 'Stop'
# An Excel of its own, hidden: others may be running on this desktop.
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 3600
$failures = 0
try {
    foreach ($file in $Files) {
        $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($file), 0, $true)
        $ws = $wb.Sheets('Src')
        $x.Calculation = -4105    # xlCalculationAutomatic
        # A result, its TABLE formula, the cell beside the table to change,
        # the value to give it and the result that must follow.
        $checks = @(
            @('B6', '=TABLE(,A1)', 'A6', 50, 100),
            @('F5', '=TABLE(A1,)', 'F4', 7, 8),
            @('C13', '=TABLE(A1,B1)', 'C11', 9, 1800)
        )
        foreach ($c in $checks) {
            $formula = $ws.Range($c[0]).Formula
            $ws.Range($c[2]).Value2 = $c[3]
            $x.Calculate()
            $value = $ws.Range($c[0]).Value2
            $ok = ($formula -eq $c[1]) -and ($value -eq $c[4])
            if (-not $ok) { $failures++ }
            '{0,-8} {1,-28} {2} {3,-16} {4} = {5} -> {6} (wanted {7})' -f $(if ($ok) { 'OK' } else { 'FAILED' }),
                (Split-Path $file -Leaf), $c[0], $formula, $c[2], $c[3], $value, $c[4]
        }
        $wb.Close($false)
    }
} finally {
    Stop-OwnExcel $x
}
if ($failures) { exit 1 }
