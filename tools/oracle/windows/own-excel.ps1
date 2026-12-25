# Starts an Excel of the script's own and closes that one only. Dot-source
# it, then:
#
#     $x = Start-OwnExcel          # hidden, alerts off; its pid is in $OwnExcelPid
#     try { ... } finally { Stop-OwnExcel $x }
#
# A script that holds more than one ends with `finally { Stop-AllOwnExcel }`,
# which stops whatever is left; $OwnExcelPid is that of the last started,
# and $OwnExcelStarted when that was, in ticks of UTC.
#
# The process id is taken from the application's window handle the moment
# it is created, and Stop-OwnExcel ends that process and no other: the
# desktop may hold somebody else's Excel with unsaved work, and a COM
# Quit alone can leave the process behind.
#
# Beside each Excel runs a guard, window-guard.ps1, in a process of its own.
# Start-OwnExcel returns once it is watching. It ends that Excel
#
#     after -Seconds (900 unless said), in case a dialog nobody can see
#     holds it;
#     when the script's own process has gone without stopping it;
#     the moment it shows a window (a message box, a question about a
#     file), unless the script said it takes the screen, as below. What
#     asks nothing (its wait for a printer) is hidden instead.
#
# Stop-OwnExcel warns when the guard was first, and Get-OwnExcelEnd says why.
#
# Each start and stop is a line in ledger.txt in the folder that
# ZCEL_ORACLE_SCRATCH names, or in %TEMP%\zcel-oracle: the process id, its
# start time, and the script with its own process. leftover-excel.ps1 lists the Excels of that
# file that still run, which are a probe's for certain, and can end them.
#
# What else a probe may not do to the person at the machine, and what here
# keeps it from that:
#
#     Show-OwnExcel $x         shows that Excel, and puts its window back
#                              where it was before it closes. It refuses
#                              unless ZCEL_ORACLE_ON_SCREEN is 1, so that no
#                              script takes the screen unasked. -Alerts
#                              turns its alerts on, which no script does
#                              by itself.
#                              An Excel of Start-OwnExcel -PrivateDesktop
#                              is shown without asking, as nobody sees it:
#                              see below.
#     Assert-OnScreen 'why'    the same refusal, for a script whose hidden
#                              Excel opens dialogs: those stand on the
#                              desktop all the same.
#     Assert-OwnInFront        throws unless a window of an Excel started
#                              here is in front. Call it before every key
#                              sent.
#     Save-Clipboard           before the first Copy or Cut with nowhere
#                              named to go. It refuses to go on if the
#                              clipboard holds what cannot be put back in
#                              full; Stop-OwnExcel puts the rest back, and
#                              only over what its own Excel put there.
#
# What can only be read from an Excel that shows (its ribbon) is read on a
# desktop of its own. Such a script says Start-OwnExcel -PrivateDesktop,
# which refuses unless tools/excel_equation/rundesk.ps1 runs it, and then
# Show-OwnExcel. The guard lets windows be on that desktop alone.
#
# Nothing here or in the scripts prints: no PrintOut, no PrintPreview.

if (-not ('ZcelOracle.Win32' -as [type])) {
    Add-Type -Namespace ZcelOracle -Name Win32 -MemberDefinition @'
[DllImport("user32.dll")]
public static extern uint GetWindowThreadProcessId(System.IntPtr hWnd, out uint processId);
[DllImport("user32.dll")]
public static extern System.IntPtr GetForegroundWindow();
[DllImport("user32.dll")]
public static extern System.IntPtr GetClipboardOwner();
[DllImport("user32.dll")]
public static extern uint GetClipboardSequenceNumber();
[DllImport("user32.dll")]
public static extern int CountClipboardFormats();
[DllImport("user32.dll")]
static extern System.IntPtr GetThreadDesktop(uint thread);
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
static extern bool GetUserObjectInformation(System.IntPtr of, int which, System.Text.StringBuilder text, int size, out int needed);
public static string DesktopOf(System.IntPtr window) {
    uint process; int needed;
    var name = new System.Text.StringBuilder(256);
    GetUserObjectInformation(GetThreadDesktop(GetWindowThreadProcessId(window, out process)), 2, name, 512, out needed);
    return name.ToString();
}
'@
}

# The Excels started here and not yet stopped.
$script:OwnExcels = New-Object System.Collections.ArrayList
$script:OwnExcelPid = 0
$script:OwnExcelStarted = [long] 0
$script:OwnExcelOnScreen = $false

# ---- The ledger -------------------------------------------------------------

function Get-LedgerPath {
    $dir = if ($env:ZCEL_ORACLE_SCRATCH) { $env:ZCEL_ORACLE_SCRATCH } else { Join-Path ([IO.Path]::GetTempPath()) 'zcel-oracle' }
    Join-Path $dir 'ledger.txt'
}

# Adds a line: what happened, the process id, its start time in ticks of
# UTC, the script, the time now and why, with tabs between. Several scripts
# may write at once, so a file in use is tried again.
function Write-Ledger([string] $What, [int] $ExcelPid, [long] $Started, [string] $Script, [string] $Why = '', [string] $Path = (Get-LedgerPath)) {
    $now = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
    $line = ($What, $ExcelPid, $Started, $Script, $now, $Why | ForEach-Object { "$_" -replace '\s+', ' ' }) -join "`t"
    $bytes = (New-Object Text.UTF8Encoding $false).GetBytes("$line`r`n")
    [void] [IO.Directory]::CreateDirectory((Split-Path $Path))
    for ($try = 1; ; $try++) {
        try {
            $file = New-Object IO.FileStream($Path, [IO.FileMode]::Append, [IO.FileAccess]::Write, [IO.FileShare]::Read)
            try { $file.Write($bytes, 0, $bytes.Length) } finally { $file.Dispose() }
            return
        } catch [IO.IOException] {
            if ($try -ge 50) { throw }
            Start-Sleep -Milliseconds 40
        }
    }
}

# The ledger's lines as objects. A line that is not one of them is passed over.
function Read-Ledger([string] $Path = (Get-LedgerPath)) {
    if (-not (Test-Path -LiteralPath $Path)) { return }
    $file = New-Object IO.FileStream($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
    $reader = New-Object IO.StreamReader($file)
    try { $lines = $reader.ReadToEnd() -split "`r?`n" } finally { $reader.Dispose() }
    foreach ($line in $lines) {
        $what, $id, $started, $script, $at, $why = $line.Split("`t")
        if ($what -notin 'started', 'stopped' -or $id -notmatch '^\d{1,9}$' -or $started -notmatch '^\d{1,18}$') { continue }
        [pscustomobject]@{ What = $what; Pid = [int] $id; Started = [long] $started; Script = $script; At = $at; Why = $why }
    }
}

# The process with this id if it is an Excel that started at that time, and
# nothing otherwise: an id is given to another process once its own has
# gone. The process is held from before it is looked at, so that what is
# stopped through it is what was looked at.
function Get-ExcelProcess([int] $ExcelPid, [long] $Started) {
    if ($ExcelPid -le 0 -or $Started -le 0) { return }
    try {
        $p = [Diagnostics.Process]::GetProcessById($ExcelPid)
        [void] $p.Handle
        if ($p.ProcessName -eq 'EXCEL' -and $p.StartTime.ToUniversalTime().Ticks -eq $Started -and -not $p.HasExited) { $p }
    } catch {}
}

# Whether the script that started the Excel of this line of the ledger is
# still there: the line ends in its process id and start time.
function Test-ScriptOf($Line) {
    if ("$($Line.Why)" -notmatch '^by (\d{1,9}) (\d{1,18})$') { return $false }
    $id, $started = [int] $Matches[1], [long] $Matches[2]
    try { [Diagnostics.Process]::GetProcessById($id).StartTime.ToUniversalTime().Ticks -eq $started } catch { $false }
}

# ---- Starting and stopping --------------------------------------------------

function New-OracleEvent([int] $ExcelPid, [long] $Started, [string] $Name) {
    New-Object Threading.EventWaitHandle($false, [Threading.EventResetMode]::ManualReset, "Local\zcel-oracle-$ExcelPid-$Started-$Name")
}

function Start-OwnExcel([ValidateRange(1, 14400)] [int] $Seconds = 900, [switch] $PrivateDesktop) {
    $caller = Get-PSCallStack | Where-Object { $_.ScriptName -and $_.ScriptName -ne $PSCommandPath } | Select-Object -First 1
    $name = if ($caller) { Split-Path $caller.ScriptName -Leaf } else { 'a prompt' }
    $x = New-Object -ComObject Excel.Application
    $own = @{ App = $x; Pid = 0; Started = [long] 0; Script = $name; Place = $null; Guard = $null; OnScreen = $null; Desktop = '' }
    [void] $script:OwnExcels.Add($own)
    try {
        [uint32] $processId = 0
        [void] [ZcelOracle.Win32]::GetWindowThreadProcessId([IntPtr] $x.Hwnd, [ref] $processId)
        if ($processId -eq 0) { throw 'could not find the process of the Excel just started' }
        $own.Started = $script:OwnExcelStarted = (Get-Process -Id $processId).StartTime.ToUniversalTime().Ticks
        $own.Pid = $script:OwnExcelPid = [int] $processId
        $born = (Get-Process -Id $PID).StartTime.ToUniversalTime().Ticks
        Write-Ledger 'started' $own.Pid $own.Started $name "by $PID $born"
        if ($PrivateDesktop) {
            $own.Desktop = [ZcelOracle.Win32]::DesktopOf([IntPtr] $x.Hwnd)
            if ($own.Desktop -cnotmatch '^zcelgal\d+$') { throw "its Excel is on the desktop '$($own.Desktop)', where it could be seen: run this script through tools/excel_equation/rundesk.ps1" }
        }
        $own.OnScreen = New-OracleEvent $own.Pid $own.Started 'on-screen'
        if ($script:OwnExcelOnScreen) { [void] $own.OnScreen.Set() }
        $ready = New-OracleEvent $own.Pid $own.Started 'ready'
        $allowed = if ($own.Desktop) { '-PrivateDesktop', $own.Desktop } else { @() }
        $own.Guard = Start-Process pwsh -WindowStyle Hidden -PassThru -ArgumentList (@(
            '-NoProfile', '-File', "`"$PSScriptRoot\window-guard.ps1`"", '-ExcelPid', $own.Pid, '-Started', $own.Started,
            '-Seconds', $Seconds, '-Script', "`"$name`"", '-Ledger', "`"$(Get-LedgerPath)`"",
            '-Owner', $PID, '-OwnerStarted', $born) + $allowed)
        # Nothing is asked of this Excel before it is watched.
        if (-not $ready.WaitOne(60000)) { throw 'the guard of the Excel just started did not start' }
        $x.Visible = $false
        $x.DisplayAlerts = $false
    } catch {
        # The caller never gets it, so nobody else would close it.
        $why = $_
        Stop-OwnExcel $x
        throw $why
    }
    $x
}

function Find-OwnExcel($x) {
    foreach ($own in $script:OwnExcels) { if ([object]::ReferenceEquals($own.App, $x)) { return $own } }
}

# Whether that Excel, started here, still runs.
function Test-OwnExcel($x) {
    $own = Find-OwnExcel $x
    [bool] ($own -and (Get-ExcelProcess $own.Pid $own.Started))
}

# Why the guard ended that Excel, or nothing if it did not.
function Get-OwnExcelEnd($x) {
    $own = Find-OwnExcel $x
    if (-not $own -or (Get-ExcelProcess $own.Pid $own.Started)) { return }
    # The guard writes its line just after it ended Excel, and then goes.
    if ($own.Guard) { [void] $own.Guard.WaitForExit(20000) }
    Read-Ledger | Where-Object { $_.What -eq 'stopped' -and $_.Pid -eq $own.Pid -and $_.Started -eq $own.Started } |
        Select-Object -First 1 -ExpandProperty Why
}

# Closes the Excel given, which was started here, and no other. It never
# throws: a script's own error, or its result, must not be lost because
# Excel had already gone.
function Stop-OwnExcel($x) {
    $own = Find-OwnExcel $x
    if (-not $own) {
        # Nothing is said of one that was stopped before: it cannot be
        # looked at any more.
        try { if ($null -ne $x -and $script:OwnExcels.Count) { Write-Warning 'asked to stop what is no Excel started here: nothing was stopped' } } catch {}
        return
    }
    $early = Get-OwnExcelEnd $x
    if ($early) { Write-Warning "the guard ended the Excel of $($own.Script): $early" }
    if ($own.Place) {
        # Excel remembers where its window was when it closed.
        try {
            $was = $own.Place
            $x.WindowState = -4143
            $x.Left = $was.Left; $x.Top = $was.Top; $x.Width = $was.Width; $x.Height = $was.Height
            $x.WindowState = $was.State
        } catch {}
    }
    try { $x.DisplayAlerts = $false } catch {}
    try { $x.CutCopyMode = 0 } catch {}
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    Restore-Clipboard $own.Pid
    # Objects of that Excel the script let go of are released while it
    # still answers: released after it has gone, each waits a long while,
    # and the script hangs at its end.
    try { [GC]::Collect(); [GC]::WaitForPendingFinalizers() } catch {}
    try { $x.Quit() } catch {}
    try { [void] [Runtime.InteropServices.Marshal]::FinalReleaseComObject($x) } catch {}
    # Its guard watches until it has gone: quitting may ask something too.
    for ($i = 0; $i -lt 20 -and (Get-ExcelProcess $own.Pid $own.Started); $i++) { Start-Sleep -Milliseconds 250 }
    $how = 'quit'
    $left = Get-ExcelProcess $own.Pid $own.Started
    if ($left) {
        $how = 'ended'
        try { $left.Kill(); [void] $left.WaitForExit(5000) } catch {}
    }
    if (Get-ExcelProcess $own.Pid $own.Started) {
        # Its guard and its line in the ledger stay.
        Write-Warning "the Excel started here, process $($own.Pid), is still running"
    } else {
        # Quitting may have shown something, and the guard been first.
        if (-not $early) { $early = Get-OwnExcelEnd $x; if ($early) { Write-Warning "the guard ended the Excel of $($own.Script): $early" } }
        if ($own.Pid -and -not $early) {
            try { Write-Ledger 'stopped' $own.Pid $own.Started $own.Script $how } catch { Write-Warning "the ledger could not be written: $($_.Exception.Message)" }
        }
        if ($own.Guard) { try { if (-not $own.Guard.WaitForExit(3000)) { $own.Guard.Kill() } } catch {} }
    }
    $script:OwnExcels.Remove($own)
    if (-not $script:OwnExcels.Count) { $script:OwnClipboard = $null }
}

# Closes every Excel started here that still is one of the script's.
function Stop-AllOwnExcel {
    foreach ($own in @($script:OwnExcels)) { Stop-OwnExcel $own.App }
}

# ---- The screen, the keyboard and the clipboard -----------------------------

# Refuses to go on unless whoever started the script has said it may take
# the screen; from then on the guards let its Excels show windows.
function Assert-OnScreen([string] $Why = 'shows its Excel on the screen') {
    if ($env:ZCEL_ORACLE_ON_SCREEN -ne '1') {
        throw "this script $Why; set ZCEL_ORACLE_ON_SCREEN=1 to let it, when nobody is using the machine"
    }
    $script:OwnExcelOnScreen = $true
    foreach ($own in $script:OwnExcels) { if ($own.OnScreen) { [void] $own.OnScreen.Set() } }
}

# Shows the Excel started here, where the script has no other way. With
# -Alerts it asks its questions from then on, for a script that reads them;
# nothing else turns the alerts on. One on a private desktop takes nobody's
# screen, so it need not ask, and its alerts stay off.
function Show-OwnExcel($x, [switch] $Alerts) {
    $own = Find-OwnExcel $x
    if (-not $own) { throw 'asked to show what is no Excel started here' }
    if (-not $own.Desktop) { Assert-OnScreen }
    elseif ($Alerts) { throw 'the alerts of an Excel on a private desktop stay off' }
    elseif ([ZcelOracle.Win32]::DesktopOf([IntPtr] $x.Hwnd) -cne $own.Desktop) { throw "the Excel is no longer on the desktop $($own.Desktop)" }
    if (-not $own.Place) {
        $own.Place = @{ State = $x.WindowState; Left = $x.Left; Top = $x.Top; Width = $x.Width; Height = $x.Height }
    }
    $x.Visible = $true
    if ($Alerts) { $x.DisplayAlerts = $true }
}

# Whether the window in front, which gets the keys, is of an Excel started
# here.
function Test-OwnInFront {
    [uint32] $owner = 0
    [void] [ZcelOracle.Win32]::GetWindowThreadProcessId([ZcelOracle.Win32]::GetForegroundWindow(), [ref] $owner)
    $owner -ne 0 -and [bool] ($script:OwnExcels | Where-Object { $_.Pid -eq $owner })
}

function Assert-OwnInFront {
    if (-not (Test-OwnInFront)) { throw 'another program is in front: no key was sent to it' }
}

# Keeps what the clipboard holds, for Restore-Clipboard. Only nothing and
# plain text can be put back exactly; with anything else there (a picture,
# files, cells, formatted text) this throws, and the clipboard is as it was.
function Save-Clipboard {
    if ($script:OwnClipboard) { return }
    Add-Type -AssemblyName System.Windows.Forms
    if ([Threading.Thread]::CurrentThread.GetApartmentState() -ne 'STA') { throw 'the clipboard can only be kept in an STA session (pwsh -STA)' }
    $sequence = [ZcelOracle.Win32]::GetClipboardSequenceNumber()
    $held = [System.Windows.Forms.Clipboard]::GetDataObject()
    $formats = if ($held) { @($held.GetFormats($false)) } else { @() }
    $other = @($formats | Where-Object { $_ -notin 'Text', 'UnicodeText', 'OEMText', 'Locale', 'System.String' })
    if ($other) { throw "the clipboard holds more than plain text ($($other -join ', ')), which could not be put back: empty it first" }
    $text = if ($formats) { [System.Windows.Forms.Clipboard]::GetText() } else { '' }
    if ($formats -and -not $text) { throw 'the text on the clipboard could not be read: empty it first' }
    $script:OwnClipboard = @{ Text = $text; Sequence = $sequence }
}

# Whether what was kept may be put on the clipboard: something was put
# there or taken off since ($Sequence is not $Kept), and that was done by
# the Excel being stopped, or left nothing there that could be lost.
# Whatever another program put there, or nobody owns to, stays.
function Test-MayRestore([uint32] $Kept, [uint32] $Sequence, [int] $Owner, [int] $ExcelPid, [int] $Formats) {
    if ($Kept -eq $Sequence) { return $false }
    ($ExcelPid -ne 0 -and $Owner -eq $ExcelPid) -or $Formats -eq 0
}

# Puts back what Save-Clipboard kept, over what that Excel put there.
function Restore-Clipboard([int] $ExcelPid) {
    if (-not $script:OwnClipboard) { return }
    try {
        [uint32] $owner = 0
        [void] [ZcelOracle.Win32]::GetWindowThreadProcessId([ZcelOracle.Win32]::GetClipboardOwner(), [ref] $owner)
        $may = Test-MayRestore $script:OwnClipboard.Sequence ([ZcelOracle.Win32]::GetClipboardSequenceNumber()) $owner $ExcelPid ([ZcelOracle.Win32]::CountClipboardFormats())
        if (-not $may) { return }
        $text = $script:OwnClipboard.Text
        if ($text) { [System.Windows.Forms.Clipboard]::SetText($text) } else { [System.Windows.Forms.Clipboard]::Clear() }
        # Kept for the script's other Excels, which may copy after this.
        $script:OwnClipboard.Sequence = [ZcelOracle.Win32]::GetClipboardSequenceNumber()
    } catch { Write-Warning "the clipboard could not be put back: $($_.Exception.Message)" }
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
