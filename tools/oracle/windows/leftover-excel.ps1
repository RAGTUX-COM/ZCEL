# Lists the Excels that scripts of tools/ started and that still run, from
# the ledger own-excel.ps1 keeps:
#
#   pwsh tools/oracle/windows/leftover-excel.ps1 [-Ledger file] [-Stop]
#
# An Excel is listed only if a process of that id, called EXCEL, started at
# the very time the ledger has: it is a script's for certain. An Excel that
# is not listed may be anybody's, and is to be left alone. A script that is
# at work has its Excel in the list too, with `at work` beside it.
#
# With -Stop those whose script has gone are ended, and no others; -Stop
# -AtWork ends the others in the list too. The ledger is that of the folder
# ZCEL_ORACLE_SCRATCH names, or of %TEMP%\zcel-oracle.
param([string] $Ledger, [switch] $Stop, [switch] $AtWork)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
if (-not $Ledger) { $Ledger = Get-LedgerPath }
$left = foreach ($line in Read-Ledger $Ledger | Where-Object What -EQ 'started') {
    $excel = Get-ExcelProcess $line.Pid $line.Started
    if ($excel) { [pscustomobject]@{ Excel = $excel; Line = $line; Working = Test-ScriptOf $line } }
}
if (-not $left) { "no Excel of $Ledger is left"; return }
foreach ($one in $left) {
    $said = "$($one.Line.Pid)  $($one.Line.Script), started $($one.Line.At)$(if ($one.Working) { ', at work' })"
    if ($Stop -and ($AtWork -or -not $one.Working)) {
        try { $one.Excel.Kill(); [void] $one.Excel.WaitForExit(5000) } catch {}
        if ($one.Excel.HasExited) {
            Write-Ledger 'stopped' $one.Line.Pid $one.Line.Started $one.Line.Script 'leftover-excel.ps1 ended it' $Ledger
            $said += ': ended'
        } else { $said += ': could not be ended' }
    }
    $said
}
