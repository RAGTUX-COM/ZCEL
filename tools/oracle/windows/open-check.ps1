# Opens each file in its own hidden Excel and says of each
#
#   CLEAN     Excel opened it as it is
#   REPAIRED  Excel opens it only after a repair, with what it took out
#   REFUSED   Excel does not open it, repaired or not
#   TIMEOUT   Excel was still at it after -Timeout seconds and was ended
#   WINDOW    Excel showed a window and was ended for it, with what the
#             window said
#
# Alerts are off, where Excel asks nothing: opening a file it would repair
# is an error, and the file is then opened once more with the repair asked
# for (CorruptLoad), which tells REPAIRED from REFUSED. Nothing shows: the
# guard of own-excel.ps1 would end that Excel. A file with a password is
# REFUSED, as a wrong one is given for it, and no macro is run.
#
# Exits 1 unless every file is CLEAN. With -Failed, copies each file that is
# not CLEAN there.
# Usage: open-check.ps1 [-Timeout 60] [-Retries 2] [-Failed dir] file1.xlsx ...
[CmdletBinding(PositionalBinding = $false)]
param(
    [ValidateRange(1, 3600)] [int] $Timeout = 60,
    [int] $Retries = 2,
    [string] $Failed,
    [Parameter(ValueFromRemainingArguments)] [string[]] $Files
)
. "$PSScriptRoot\own-excel.ps1"
# Excel turns calls away while it still works on what it opened, a
# PivotTable to refresh for one: that says nothing of the file.
. "$PSScriptRoot\retry-busy.ps1"

# What Excel took out of the file in a repair since then, from the log it
# writes into the temporary folder, which is removed: it is this check's.
function Read-RepairLog([string] $f, [datetime] $since) {
    foreach ($log in Get-ChildItem ([IO.Path]::GetTempPath()) -Filter 'error*.xml' -File -ErrorAction SilentlyContinue) {
        if ($log.LastWriteTime -lt $since) { continue }
        try { $xml = [xml] (Get-Content -LiteralPath $log.FullName -Raw) } catch { continue }
        if (-not $xml.recoveryLog -or -not "$($xml.recoveryLog.summary)".Contains("'$f'")) { continue }
        # Each kind of repair is a list: removedParts, repairedRecords, ...
        foreach ($list in $xml.recoveryLog.ChildNodes) {
            if ($list.LocalName -notin 'logFileName', 'summary', 'additionalInfo') { $list.ChildNodes | ForEach-Object InnerText }
        }
        Remove-Item -LiteralPath $log.FullName -Confirm:$false -ErrorAction SilentlyContinue
    }
}

# Opens the file in an Excel of its own; $load is Excel's XlCorruptLoad, 0
# to open it as it is and 1 to repair it.
function Open-File([string] $f, [int] $load) {
    $x = $null
    try {
        $x = Start-OwnExcel -Seconds $Timeout
        # Macros off, for this Excel alone.
        $x.AutomationSecurity = 3
        # No links updated, read only, a password nobody has, not added to
        # the recent files. By name: PowerShell cannot always leave out the
        # arguments between.
        $with = [ordered]@{
            Filename = $f; UpdateLinks = 0; ReadOnly = $true; Password = 'no such password'
            IgnoreReadOnlyRecommended = $true; AddToMru = $false; CorruptLoad = $load
        }
        $wb = [object].InvokeMember('Open', [Reflection.BindingFlags]::InvokeMethod, $null, $x.Workbooks,
            [object[]] @($with.Values), $null, [Globalization.CultureInfo] 'en-US', [string[]] @($with.Keys))
        if (-not $wb) { throw 'Open returned no workbook' }
        # What goes wrong now is not the opening of the file.
        try { $wb.Close($false) } catch { Write-Verbose "Close: $($_.Exception.Message)" }
        [pscustomobject]@{ Verdict = 'CLEAN'; Said = '' }
    } catch {
        $said = $_.Exception.GetBaseException().Message
        $end = if ($x) { Get-OwnExcelEnd $x }
        if ($end -like 'its * seconds were up') { [pscustomobject]@{ Verdict = 'TIMEOUT'; Said = '' } }
        elseif ($end) { [pscustomobject]@{ Verdict = 'WINDOW'; Said = $end } }
        else { [pscustomobject]@{ Verdict = 'REFUSED'; Said = $said } }
    } finally {
        # Excel quits once nothing here holds a part of it. Why the guard
        # was first, if it was, is in the verdict.
        $wb = $null
        Stop-AllOwnExcel 3>$null
    }
}

function Check([string] $f) {
    $c = Open-File $f 0
    if ($c.Verdict -eq 'REFUSED') {
        $since = (Get-Date).AddSeconds(-2)
        $repaired = Open-File $f 1
        $log = @(Read-RepairLog $f $since)
        if ($repaired.Verdict -eq 'CLEAN') {
            # Why it did not open first, beside what the repair took out.
            $c = [pscustomobject]@{ Verdict = 'REPAIRED'; Said = @($c.Said) + $log }
        }
    }
    $c
}

$bad = 0
foreach ($f in $Files) {
    $f = (Resolve-Path $f).Path
    # An Excel stopped while starting makes the next one start with "Excel
    # couldn't start last time ... safe mode?", after which the open fails
    # or hangs. A repair is the same every time, so a file that does not
    # open cleanly is tried again before it counts.
    $c = Check $f
    $tries = @()
    for ($try = 1; $c.Verdict -ne 'CLEAN' -and $try -le $Retries; $try++) {
        $tries += "        ($($c.Verdict) on try $try, tried again)"
        $c = Check $f
    }
    $verdict = $c.Verdict
    "{0,-8} {1}" -f $verdict, (Split-Path $f -Leaf)
    $tries
    $c.Said | Where-Object { $_ } | ForEach-Object { "        $_" }
    if ($verdict -ne 'CLEAN') {
        $bad++
        if ($Failed) {
            New-Item -ItemType Directory -Force $Failed | Out-Null
            Copy-Item $f $Failed
        }
    }
}
"{0} of {1} opened cleanly" -f ($Files.Count - $bad), $Files.Count
exit [int]($bad -gt 0)
