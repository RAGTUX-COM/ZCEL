# Starts an Excel of the script's own and closes that one only. Dot-source
# it, then:
#
#     $x = Start-OwnExcel          # hidden, alerts off; its pid is in $OwnExcelPid
#     try { ... } finally { Stop-OwnExcel $x }
#
# Start-OwnExcel -Seconds 300 also starts a watchdog that ends that Excel
# after so long, in case a dialog nobody can see holds it (the watchdog
# checks the process is still the one started, by its start time).
#
# The process id is taken from the application's window handle the moment
# it is created, and Stop-OwnExcel ends that process and no other: the
# desktop may hold somebody else's Excel with unsaved work, and a COM
# Quit alone can leave the process behind.

if (-not ('ZcelOracle.Win32' -as [type])) {
    Add-Type -Namespace ZcelOracle -Name Win32 -MemberDefinition @'
[DllImport("user32.dll")]
public static extern uint GetWindowThreadProcessId(System.IntPtr hWnd, out uint processId);
'@
}

function Start-OwnExcel([int] $Seconds = 0) {
    $x = New-Object -ComObject Excel.Application
    [uint32] $processId = 0
    [void] [ZcelOracle.Win32]::GetWindowThreadProcessId([IntPtr] $x.Hwnd, [ref] $processId)
    if ($processId -eq 0) { throw 'could not find the process of the Excel just started' }
    $script:OwnExcelPid = [int] $processId
    $script:OwnExcelStarted = $started = (Get-Process -Id $processId).StartTime.Ticks
    if ($Seconds -gt 0) {
        $watch = "Start-Sleep $Seconds; `$p = Get-Process -Id $processId -ErrorAction SilentlyContinue; " +
            "if (`$p -and `$p.ProcessName -eq 'EXCEL' -and `$p.StartTime.Ticks -eq $started) { Stop-Process -Id $processId -Force -Confirm:`$false }"
        $script:OwnExcelWatchdog = Start-Process pwsh -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile', '-Command', $watch
    }
    $x.Visible = $false
    $x.DisplayAlerts = $false
    $x
}

function Stop-OwnExcel($x) {
    $processId = $script:OwnExcelPid
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    # Objects of that Excel the script let go of are released while it
    # still answers: released after it has gone, each waits a long while,
    # and the script hangs at its end.
    [GC]::Collect(); [GC]::WaitForPendingFinalizers()
    try { $x.Quit() } catch {}
    try { [void] [Runtime.InteropServices.Marshal]::FinalReleaseComObject($x) } catch {}
    if ($script:OwnExcelWatchdog) {
        try { Stop-Process -Id $script:OwnExcelWatchdog.Id -Force -Confirm:$false -ErrorAction SilentlyContinue } catch {}
        $script:OwnExcelWatchdog = $null
    }
    if ($processId) {
        # It may end at any moment, after which its start time cannot be
        # read and it cannot be stopped: that is what is wanted, no error.
        try {
            $p = Get-Process -Id $processId -ErrorAction Stop
            # Its id may belong to another Excel by now, if the watchdog ended it.
            if ($p.ProcessName -eq 'EXCEL' -and $p.StartTime.Ticks -eq $script:OwnExcelStarted) {
                if (-not $p.WaitForExit(5000)) { Stop-Process -Id $processId -Force -Confirm:$false -ErrorAction Stop }
            }
        } catch {
            if (Get-Process -Id $processId -ErrorAction SilentlyContinue |
                Where-Object { try { $_.ProcessName -eq 'EXCEL' -and $_.StartTime.Ticks -eq $script:OwnExcelStarted } catch { $false } }) { throw }
        }
    }
}

# A value as the case files hold it: numbers with 17 significant digits,
# text in quotes, booleans, errors by name, nothing for an empty cell.
function Format-OracleValue($v) {
    if ($null -eq $v) { return '' }
    if ($v -is [bool]) { return $(if ($v) { 'TRUE' } else { 'FALSE' }) }
    if ($v -is [string]) { return '"' + $v + '"' }
    if ($v -is [int] -and $v -lt -2146820000) {
        switch ($v) {
            -2146826281 { return '#DIV/0!' }
            -2146826246 { return '#N/A' }
            -2146826259 { return '#NAME?' }
            -2146826288 { return '#NULL!' }
            -2146826252 { return '#NUM!' }
            -2146826265 { return '#REF!' }
            -2146826273 { return '#VALUE!' }
            -2146826225 { return '#SPILL!' }
            -2146826224 { return '#CALC!' }
            -2146826243 { return '#SPILL!' }
            -2146826238 { return '#CALC!' }
            default { return "#ERR$v" }
        }
    }
    return ([double] $v).ToString('R', [Globalization.CultureInfo]::InvariantCulture)
}
