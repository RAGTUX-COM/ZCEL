# Opens each file in its own hidden Excel with alerts on, and reports
# whether Excel opened it (CLEAN), refused it (FAILED: a repair or an open
# error), raised a dialog (DIALOG) or hung (TIMEOUT). Excel's wait for the
# printer Windows is connecting to ("Please wait for printer connection or
# cancel connection.") says nothing of the file: it is left to end, noted
# under the file, and is a verdict of its own (PRINTER) only if it lasts
# until the timeout. Exits 1 unless every file is CLEAN. With -Failed,
# copies each file that is not CLEAN there.
# Usage: open-check.ps1 [-Timeout 60] [-Retries 2] [-Failed dir] file1.xlsx ...
[CmdletBinding(PositionalBinding = $false)]
param(
    [int] $Timeout = 60,
    [int] $Retries = 2,
    [string] $Failed,
    [Parameter(ValueFromRemainingArguments)] [string[]] $Files
)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]

function Dialogs($excelPid) {
    $cond = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, [int]$excelPid)
    $A::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $cond) |
        Where-Object { $_.Current.ClassName -in '#32770', 'NUIDialog' }
}

function Check([string] $f) {
    $job = Start-Job -ArgumentList $f -ScriptBlock {
        param($f)
        Add-Type -Namespace OpenCheck -Name User32 -MemberDefinition '
            [DllImport("user32.dll")]
            public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
        $x = New-Object -ComObject Excel.Application
        $p = [uint32]0
        [OpenCheck.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$p) | Out-Null
        # The pid comes first, so only this Excel is watched and stopped:
        # another may be the user's, or another script's. Its start time
        # tells it from a later process given the same id.
        "PID $p $((Get-Process -Id $p).StartTime.Ticks)"
        $x.DisplayAlerts = $true
        try {
            $wb = $x.Workbooks.Open($f, 0, $true)
            if (-not $wb) { throw 'Open returned no workbook' }
            "OPENED " + $wb.Name
            $wb.Close($false)
        } catch { "ERROR " + $_.Exception.Message }
        $x.Quit()
    }
    $verdict = $null; $texts = @(); $printer = $false; $waiting = $false; $out = @(); $excel = $null; $started = $null
    # The Excel the job started, if it still runs: never another process
    # that has its id by now.
    $own = {
        if (-not $excel) { return }
        $p = Get-Process -Id $excel -ErrorAction SilentlyContinue
        if ($p -and $p.ProcessName -eq 'EXCEL' -and "$($p.StartTime.Ticks)" -eq $started) { $p }
    }
    $deadline = (Get-Date).AddSeconds($Timeout)
    while (-not $verdict) {
        Start-Sleep -Milliseconds 500
        $out += @(Receive-Job $job -ErrorAction SilentlyContinue 2>$null)
        if (-not $excel) {
            $line = $out | Where-Object { "$_" -like 'PID *' } | Select-Object -First 1
            if ($line) { $excel = [int]("$line".Split(' ')[1]); $started = "$line".Split(' ')[2] }
        }
        if ($job.State -ne 'Running') { break }
        if ((Get-Date) -gt $deadline) { $verdict = if ($waiting) { 'PRINTER' } else { 'TIMEOUT' }; break }
        if (-not $excel) { continue }
        $waiting = $false
        foreach ($d in (Dialogs $excel)) {
            $said = $d.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                [System.Windows.Automation.Condition]::TrueCondition) |
                ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -Unique
            if ("$said" -match 'wait for printer connection') {
                $printer = $waiting = $true
                continue
            }
            $texts = $said
            $verdict = 'DIALOG'
            # Answer No (do not repair) or close, so Excel can quit.
            $buttons = $d.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty,
                    [System.Windows.Automation.ControlType]::Button)))
            $no = $buttons | Where-Object { $_.Current.Name -in 'No', 'OK', 'Close' } | Select-Object -First 1
            if ($no) { $no.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
        }
    }
    # Another dialog may follow the one answered: no Excel is left on the
    # desktop with a question in it.
    if ($verdict -eq 'DIALOG' -and -not (Wait-Job $job -Timeout 15)) {
        & $own | Stop-Process -Force -ErrorAction SilentlyContinue
        Stop-Job $job
    }
    if ($verdict -in 'TIMEOUT', 'PRINTER') {
        & $own | Stop-Process -Force -ErrorAction SilentlyContinue
        Stop-Job $job
    }
    $out += @(Receive-Job $job -Wait -AutoRemoveJob -ErrorAction SilentlyContinue 2>$null)
    # Give this file's Excel a moment to exit, then stop it if it has not.
    $proc = & $own
    # It may go at any moment, which is no error.
    try { if ($proc -and -not $proc.WaitForExit(10000)) { $proc.Kill() } } catch {}
    $result = $out | Where-Object { "$_" -notlike 'PID *' }
    if (-not $verdict) { $verdict = if ("$result" -like 'OPENED*') { 'CLEAN' } else { 'FAILED' } }
    $notes = @()
    if ($texts) { $notes += "        " + (($texts | Select-Object -First 8) -join ' | ') }
    if ($verdict -eq 'FAILED') { $notes += "        $result" }
    if ($printer) { $notes += '        (Excel waited for a printer connection, which is not the file''s doing)' }
    [pscustomobject]@{ Verdict = $verdict; Notes = $notes }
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
    "{0,-7} {1}" -f $verdict, (Split-Path $f -Leaf)
    $tries
    $c.Notes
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
