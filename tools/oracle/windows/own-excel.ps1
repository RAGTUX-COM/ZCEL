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
#
# What else a probe may not do to the person at the machine, and what here
# keeps it from that:
#
#     Show-OwnExcel $x         shows that Excel, and puts its window back
#                              where it was before it closes. It refuses
#                              unless ZCEL_ORACLE_ON_SCREEN is 1, so that no
#                              script takes the screen unasked.
#     Assert-OnScreen 'why'    the same refusal, for a script whose hidden
#                              Excel opens dialogs: those stand on the
#                              desktop all the same.
#     Assert-OwnInFront        throws unless a window of that Excel is in
#                              front. Call it before every key sent.
#     Save-Clipboard           before the first Copy or Cut with nowhere
#                              named to go. It refuses to go on if the
#                              clipboard holds what cannot be put back in
#                              full; Stop-OwnExcel puts the rest back.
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
'@
}

function Start-OwnExcel([int] $Seconds = 0) {
    $x = New-Object -ComObject Excel.Application
    $script:OwnExcelPlace = $null
    $script:OwnExcelPid = 0
    try {
        [uint32] $processId = 0
        [void] [ZcelOracle.Win32]::GetWindowThreadProcessId([IntPtr] $x.Hwnd, [ref] $processId)
        if ($processId -eq 0) { throw 'could not find the process of the Excel just started' }
        $script:OwnExcelStarted = $started = (Get-Process -Id $processId).StartTime.Ticks
        $script:OwnExcelPid = [int] $processId
        if ($Seconds -gt 0) {
            $watch = "Start-Sleep $Seconds; `$p = Get-Process -Id $processId -ErrorAction SilentlyContinue; " +
                "if (`$p -and `$p.ProcessName -eq 'EXCEL' -and `$p.StartTime.Ticks -eq $started) { Stop-Process -Id $processId -Force -Confirm:`$false }"
            $script:OwnExcelWatchdog = Start-Process pwsh -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile', '-Command', $watch
        }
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

# Whether the Excel started here still runs. Its id may belong to another
# process by now, so its name and start time are compared too.
function Test-OwnExcel {
    if (-not $script:OwnExcelPid) { return $false }
    try {
        $p = Get-Process -Id $script:OwnExcelPid -ErrorAction Stop
        $p.ProcessName -eq 'EXCEL' -and $p.StartTime.Ticks -eq $script:OwnExcelStarted -and -not $p.HasExited
    } catch { $false }
}

# Closes the Excel started here. It never throws: a script's own error, or
# its result, must not be lost because Excel had already gone.
function Stop-OwnExcel($x) {
    if ($script:OwnExcelPlace) {
        # Excel remembers where its window was when it closed.
        try {
            $was = $script:OwnExcelPlace
            $x.WindowState = -4143
            $x.Left = $was.Left; $x.Top = $was.Top; $x.Width = $was.Width; $x.Height = $was.Height
            $x.WindowState = $was.State
        } catch {}
        $script:OwnExcelPlace = $null
    }
    try { $x.DisplayAlerts = $false } catch {}
    try { $x.CutCopyMode = 0 } catch {}
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    Restore-Clipboard
    # Objects of that Excel the script let go of are released while it
    # still answers: released after it has gone, each waits a long while,
    # and the script hangs at its end.
    try { [GC]::Collect(); [GC]::WaitForPendingFinalizers() } catch {}
    try { $x.Quit() } catch {}
    try { [void] [Runtime.InteropServices.Marshal]::FinalReleaseComObject($x) } catch {}
    if ($script:OwnExcelWatchdog) {
        try { Stop-Process -Id $script:OwnExcelWatchdog.Id -Force -Confirm:$false -ErrorAction SilentlyContinue } catch {}
        $script:OwnExcelWatchdog = $null
    }
    for ($i = 0; $i -lt 20 -and (Test-OwnExcel); $i++) { Start-Sleep -Milliseconds 250 }
    if (Test-OwnExcel) {
        try { Stop-Process -Id $script:OwnExcelPid -Force -Confirm:$false -ErrorAction Stop } catch {}
        for ($i = 0; $i -lt 20 -and (Test-OwnExcel); $i++) { Start-Sleep -Milliseconds 250 }
        if (Test-OwnExcel) { Write-Warning "the Excel started here, process $($script:OwnExcelPid), is still running" }
    }
}

# Refuses to go on unless whoever started the script has said it may take
# the screen.
function Assert-OnScreen([string] $Why = 'shows its Excel on the screen') {
    if ($env:ZCEL_ORACLE_ON_SCREEN -ne '1') {
        throw "this script $Why; set ZCEL_ORACLE_ON_SCREEN=1 to let it, when nobody is using the machine"
    }
}

# Shows the Excel started here, where the script has no other way.
function Show-OwnExcel($x) {
    Assert-OnScreen
    if (-not $script:OwnExcelPlace) {
        $script:OwnExcelPlace = @{ State = $x.WindowState; Left = $x.Left; Top = $x.Top; Width = $x.Width; Height = $x.Height }
    }
    $x.Visible = $true
}

# Whether the window in front, which gets the keys, is of the Excel started
# here.
function Test-OwnInFront {
    [uint32] $owner = 0
    [void] [ZcelOracle.Win32]::GetWindowThreadProcessId([ZcelOracle.Win32]::GetForegroundWindow(), [ref] $owner)
    $owner -ne 0 -and $owner -eq $script:OwnExcelPid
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
    $held = [System.Windows.Forms.Clipboard]::GetDataObject()
    $formats = if ($held) { @($held.GetFormats($false)) } else { @() }
    $other = @($formats | Where-Object { $_ -notin 'Text', 'UnicodeText', 'OEMText', 'Locale', 'System.String' })
    if ($other) { throw "the clipboard holds more than plain text ($($other -join ', ')), which could not be put back: empty it first" }
    $text = if ($formats) { [System.Windows.Forms.Clipboard]::GetText() } else { '' }
    if ($formats -and -not $text) { throw 'the text on the clipboard could not be read: empty it first' }
    $script:OwnClipboard = @{ Text = $text }
}

# Puts back what Save-Clipboard kept, unless another program has put
# something there since.
function Restore-Clipboard {
    if (-not $script:OwnClipboard) { return }
    $text = $script:OwnClipboard.Text
    $script:OwnClipboard = $null
    try {
        [uint32] $owner = 0
        [void] [ZcelOracle.Win32]::GetWindowThreadProcessId([ZcelOracle.Win32]::GetClipboardOwner(), [ref] $owner)
        if ($owner -ne 0 -and $owner -ne $script:OwnExcelPid) { return }
        if ($text) { [System.Windows.Forms.Clipboard]::SetText($text) } else { [System.Windows.Forms.Clipboard]::Clear() }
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
