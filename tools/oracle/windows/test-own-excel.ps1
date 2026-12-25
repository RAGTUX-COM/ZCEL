# Tests own-excel.ps1, window-guard.ps1 and leftover-excel.ps1: that they
# stop what they should and nothing else.
#
#   pwsh tools/oracle/windows/test-own-excel.ps1           # starts no Excel
#   pwsh tools/oracle/windows/test-own-excel.ps1 -Excel    # and with hidden ones
#
# Nothing reaches the desktop. The windows shown stand 30,000 pixels off
# the screen and are not activated; the clipboard is neither read nor
# written, and only what decides about it is tested. The ledger is one of
# the test's own. It is run by hand after a change to those scripts, as no
# test of cargo starts Excel. Exits 1 if anything fails.
param([switch] $Excel)
$ErrorActionPreference = 'Stop'
$dir = Join-Path ([IO.Path]::GetTempPath()) "zcel-own-excel-$PID"
New-Item -ItemType Directory $dir | Out-Null
$was = $env:ZCEL_ORACLE_SCRATCH, $env:ZCEL_ORACLE_ON_SCREEN
$env:ZCEL_ORACLE_SCRATCH = $dir
$env:ZCEL_ORACLE_ON_SCREEN = ''
. "$PSScriptRoot\own-excel.ps1"
. "$PSScriptRoot\window-guard.ps1"
Add-Type -Namespace ZcelTest -Name Window -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern System.IntPtr CreateWindowEx(uint ex, string name, string title, uint style, int x, int y, int w, int h, System.IntPtr parent, System.IntPtr menu, System.IntPtr instance, System.IntPtr with);
[DllImport("user32.dll")] public static extern bool DestroyWindow(System.IntPtr window);
[DllImport("user32.dll")] public static extern bool SetWindowPos(System.IntPtr window, System.IntPtr after, int x, int y, int w, int h, uint flags);
'@
$script:failed = 0
function Check([string] $what, $is) {
    if ($is) { "ok      $what" } else { $script:failed++; "FAILED  $what" }
}
function Ticks([int] $id) { (Get-Process -Id $id).StartTime.ToUniversalTime().Ticks }
function Test-Gone([int] $id, [long] $started, [int] $seconds) {
    for ($i = 0; $i -lt $seconds * 10 -and (Get-ExcelProcess $id $started); $i++) { Start-Sleep -Milliseconds 100 }
    -not (Get-ExcelProcess $id $started)
}

try {
    # ---- What the guard sees ------------------------------------------------
    # WS_POPUP, and WS_EX_NOACTIVATE with WS_EX_TOOLWINDOW: no button on the
    # taskbar, no focus.
    $hidden = [ZcelTest.Window]::CreateWindowEx(0x08000080, 'Static', 'hidden one', 2147483648, -30000, -30000, 200, 100, 0, 0, 0, 0)
    Check 'a hidden window is not seen' (-not ((Get-ShownWindow $PID) -like '*hidden one*'))
    # SWP_NOACTIVATE, SWP_NOZORDER and SWP_SHOWWINDOW.
    [void] [ZcelTest.Window]::SetWindowPos($hidden, 0, -30000, -30000, 200, 100, 0x54)
    Check 'the window is seen when it shows' ((Get-ShownWindow $PID) -like 'Static *hidden one*')
    Check 'a private desktop excuses no window elsewhere' ((Get-ShownWindow $PID '' 'zcelgal1') -like '*hidden one*')
    Check 'nor is the desktop on the screen ever private' ((Get-ShownWindow $PID '' 'Default') -like '*hidden one*')
    [void] [ZcelTest.Window]::DestroyWindow($hidden)
    Check 'and not when it has gone' (-not ((Get-ShownWindow $PID) -like '*hidden one*'))

    $wait = [ZcelTest.Window]::CreateWindowEx(0x08000080, 'Static', 'Please wait for printer connection', 2147483648, -30000, -30000, 200, 100, 0, 0, 0, 0)
    [void] [ZcelTest.Window]::SetWindowPos($wait, 0, -30000, -30000, 200, 100, 0x54)
    Check 'a wait for a printer is no reason to end Excel' (-not ((Get-ShownWindow $PID $AsksNothing) -like '*printer*'))
    Check 'nor are the buttons of a chart' ('NUIDialog [] 28x28 at 0,0 {NetUIHWND []}' -match $AsksNothing)
    Check 'but a dialog of the same kind is' ('NUIDialog [Microsoft Excel] 420x180 at 700,400 {NetUIHWND []}' -notmatch $AsksNothing -and 'NUIDialog [] 420x180 at 700,400' -notmatch $AsksNothing)
    Add-Type -AssemblyName System.Windows.Forms
    [System.Windows.Forms.Application]::DoEvents()
    Check 'it is hidden' (-not ((Get-ShownWindow $PID) -like '*printer*'))
    [void] [ZcelTest.Window]::DestroyWindow($wait)

    # ---- What may be stopped ------------------------------------------------
    Check 'a process that is no Excel is never one of ours' (-not (Get-ExcelProcess $PID (Ticks $PID)))
    Write-Ledger 'started' $PID (Ticks $PID) 'a script.ps1' "by $PID $(Ticks $PID)"
    $line = @(Read-Ledger)[0]
    Check 'a line of the ledger is read as written' ($line.Pid -eq $PID -and $line.Started -eq (Ticks $PID) -and $line.Script -eq 'a script.ps1')
    Check 'a script still there is at work' (Test-ScriptOf $line)
    $line.Why = "by $PID 1"
    Check 'another process with its id is not that script' (-not (Test-ScriptOf $line))
    [IO.File]::AppendAllText((Get-LedgerPath), "nonsense`r`nstarted`tx`ty`r`n`r`n")
    Check 'what is no line of the ledger is passed over' (@(Read-Ledger).Count -eq 1)
    $told = & "$PSScriptRoot\leftover-excel.ps1" -Stop -AtWork
    Check 'leftover-excel stops no process that is no Excel' ("$told" -like 'no Excel of*')

    # ---- The clipboard ------------------------------------------------------
    Check 'a clipboard nobody touched is left' (-not (Test-MayRestore 5 5 10 10 3))
    Check 'what our Excel put there is replaced' (Test-MayRestore 5 6 10 10 3)
    Check 'what another program put there is left' (-not (Test-MayRestore 5 6 11 10 3))
    Check 'what nobody owns to is left' (-not (Test-MayRestore 5 6 0 10 3))
    Check 'nobody and no Excel are not the same' (-not (Test-MayRestore 5 6 0 0 3))
    Check 'an emptied clipboard gets its text back' (Test-MayRestore 5 6 0 10 0)

    # ---- The screen ---------------------------------------------------------
    $refused = try { Assert-OnScreen; $false } catch { $true }
    Check 'the screen is not taken unasked' ($refused -and -not $script:OwnExcelOnScreen)

    if ($Excel) {
        # ---- Two Excels -----------------------------------------------------
        $a = Start-OwnExcel -Seconds 120
        $aPid = $OwnExcelPid
        $b = Start-OwnExcel -Seconds 120
        $bPid = $OwnExcelPid
        $aTicks, $bTicks = (Ticks $aPid), (Ticks $bPid)
        Check 'two Excels are two processes' ($aPid -ne $bPid)
        Stop-OwnExcel $a
        Check 'the one given is stopped' (-not (Get-ExcelProcess $aPid $aTicks))
        Check 'and the other is not' ((Test-OwnExcel $b) -and $b.Workbooks.Count -eq 0)
        Check 'leftover-excel lists the other, at work' ("$(& "$PSScriptRoot\leftover-excel.ps1" -Stop)" -like "$bPid *at work")
        Check 'and does not end it' (Test-OwnExcel $b)
        Stop-OwnExcel $a
        Check 'stopping one twice stops no other' (Test-OwnExcel $b)
        $c = Start-OwnExcel -Seconds 120
        $cPid = $OwnExcelPid; $cTicks = Ticks $cPid
        Stop-AllOwnExcel
        Check 'Stop-AllOwnExcel stops the rest' (-not (Get-ExcelProcess $bPid $bTicks) -and -not (Get-ExcelProcess $cPid $cTicks))
        $ends = @(Read-Ledger | Where-Object { $_.What -eq 'stopped' })
        Check 'each start and stop is in the ledger once' (($ends.Pid | Sort-Object) -join ' ' -eq (($aPid, $bPid, $cPid | Sort-Object) -join ' '))

        # ---- The guard ------------------------------------------------------
        $x = Start-OwnExcel -Seconds 5
        $id = $OwnExcelPid; $ticks = Ticks $id
        Check 'an Excel whose time is up is ended' (Test-Gone $id $ticks 15)
        "        $(Get-OwnExcelEnd $x)"
        Check 'and the ledger says so' ((Get-OwnExcelEnd $x) -eq 'its 5 seconds were up')
        Stop-OwnExcel $x 3>$null

        $x = Start-OwnExcel -Seconds 120
        $id = $OwnExcelPid; $ticks = Ticks $id
        $clock = [Diagnostics.Stopwatch]::StartNew()
        # Its own hidden window, shown far off the screen and not activated.
        [void] [ZcelTest.Window]::SetWindowPos([IntPtr] $x.Hwnd, 0, -30000, -30000, 200, 100, 0x4054)
        Check 'an Excel that shows a window is ended' (Test-Gone $id $ticks 10)
        "        after $($clock.ElapsedMilliseconds) ms"
        Check 'and the ledger says what it showed' ((Get-OwnExcelEnd $x) -like 'it showed a window: XLMAIN*')
        Stop-OwnExcel $x 3>$null

        $env:ZCEL_ORACLE_ON_SCREEN = '1'
        $x = Start-OwnExcel -Seconds 120
        $id = $OwnExcelPid; $ticks = Ticks $id
        Assert-OnScreen
        [void] [ZcelTest.Window]::SetWindowPos([IntPtr] $x.Hwnd, 0, -30000, -30000, 200, 100, 0x4054)
        Start-Sleep 2
        Check 'a script that said it takes the screen keeps its Excel' (Test-OwnExcel $x)
        $x.Visible = $false
        Stop-OwnExcel $x
        $env:ZCEL_ORACLE_ON_SCREEN = ''

        # The leave holds for the rest of a script, and this one gives it up.
        $script:OwnExcelOnScreen = $false

        # ---- A private desktop ----------------------------------------------
        $refused = try { Start-OwnExcel -PrivateDesktop; $false } catch { "$_" -like '*rundesk*' }
        Check 'an Excel on the desktop is not taken for a private one' ($refused -and -not (Get-ExcelProcess $OwnExcelPid $OwnExcelStarted))
        Set-Content "$dir\private.ps1" (@'
. 'HERE\own-excel.ps1'
. 'HERE\window-guard.ps1'
$x = Start-OwnExcel -Seconds 120 -PrivateDesktop
try {
    $desk = [ZcelOracle.Win32]::DesktopOf([IntPtr] $x.Hwnd)
    Show-OwnExcel $x
    Start-Sleep 3
    'shown and let be: ' + [bool] ((Test-OwnExcel $x) -and $x.Visible)
    'alerts refused: ' + $(try { Show-OwnExcel $x -Alerts; $false } catch { $true })
    'seen without leave: ' + [bool] ((Get-ShownWindow $OwnExcelPid) -like "*on desktop $desk*")
    'not seen with it: ' + -not (Get-ShownWindow $OwnExcelPid '' $desk)
    'seen with the leave of another: ' + [bool] (Get-ShownWindow $OwnExcelPid '' 'zcelgal1')
} finally { Stop-OwnExcel $x }
'@).Replace('HERE', $PSScriptRoot)
        & "$PSScriptRoot\..\..\excel_equation\rundesk.ps1" -Script "$dir\private.ps1" -Log "$dir\private.log" -Seconds 100 | Out-Null
        $told = @(Get-Content "$dir\private.log")
        Check 'an Excel on a private desktop shows there, and there alone' ($told.Count -eq 5 -and -not ($told -notlike '*: True'))
        $told | ForEach-Object { "        $_" }

        # The guard of such an Excel, given one whose window is on the
        # desktop: its own guard is ended first, so that this one is tried.
        $x = Start-OwnExcel -Seconds 120
        $id = $OwnExcelPid; $ticks = Ticks $id
        $own = Find-OwnExcel $x
        $own.Guard.Kill(); $own.Guard.WaitForExit()
        $ready = New-OracleEvent $id $ticks 'ready'
        [void] $ready.Reset()
        $own.Guard = Start-Process pwsh -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile', '-File', "`"$PSScriptRoot\window-guard.ps1`"",
            '-ExcelPid', $id, '-Started', $ticks, '-Seconds', 120, '-Script', 'test', '-Ledger', "`"$(Get-LedgerPath)`"", '-Owner', $PID, '-OwnerStarted', (Ticks $PID), '-PrivateDesktop', 'zcelgal1'
        [void] $ready.WaitOne(60000)
        Start-Sleep 1
        Check 'the guard for a private desktop lets a hidden Excel be' (Test-OwnExcel $x)
        [void] [ZcelTest.Window]::SetWindowPos([IntPtr] $x.Hwnd, 0, -30000, -30000, 200, 100, 0x4054)
        Check 'and ends one that reaches the desktop' (Test-Gone $id $ticks 10)
        "        $(Get-OwnExcelEnd $x)"
        Check 'as the ledger says' ((Get-OwnExcelEnd $x) -like 'it showed a window: XLMAIN*')
        Stop-OwnExcel $x 3>$null

        # A script that is cut off leaves nothing behind.
        $script = "$dir\cut-off.ps1"
        Set-Content $script ". '$PSScriptRoot\own-excel.ps1'; `$x = Start-OwnExcel; [void] `$x.Workbooks.Add(); Set-Content '$dir\cut-off.txt' `$OwnExcelPid; Start-Sleep 100"
        $run = Start-Process pwsh -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile', '-File', "`"$script`""
        for ($i = 0; $i -lt 600 -and -not (Test-Path "$dir\cut-off.txt"); $i++) { Start-Sleep -Milliseconds 100 }
        Start-Sleep -Milliseconds 300
        $id = [int] (Get-Content "$dir\cut-off.txt"); $ticks = Ticks $id
        Stop-Process -Id $run.Id -Force -Confirm:$false
        Check 'the Excel of a script that was cut off is ended' (Test-Gone $id $ticks 15)
        # ---- open-check -----------------------------------------------------
        # A clean file of the corpus, and copies with one thing wrong.
        $clean = Join-Path $PSScriptRoot '..\..\..\crates\zcel_io\tests\fixtures\corpus\values.xlsx'
        Copy-Item -LiteralPath $clean "$dir\clean.xlsx"
        function New-Canary([string] $name, [string] $part, [string] $before, [string] $put) {
            Copy-Item -LiteralPath $clean "$dir\$name.xlsx"
            $zip = [IO.Compression.ZipFile]::Open("$dir\$name.xlsx", 'Update')
            try {
                $entry = $zip.GetEntry($part)
                $r = New-Object IO.StreamReader($entry.Open()); $xml = $r.ReadToEnd(); $r.Close()
                $entry.Delete()
                if (-not $before) { return }
                if (-not $xml.Contains($before)) { throw "$part has no $before" }
                $w = New-Object IO.StreamWriter($zip.CreateEntry($part).Open())
                $w.Write($xml.Replace($before, $put)); $w.Close()
            } finally { $zip.Dispose() }
        }
        Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
        $sheet = 'xl/worksheets/sheet1.xml'
        New-Canary 'repair' $sheet '</sheetData>' '</sheetData><mergeCells count="2"><mergeCell ref="A1:B2"/><mergeCell ref="B2:C3"/></mergeCells>'
        New-Canary 'refused' 'xl/workbook.xml'
        Set-Content "$dir\no-zip.xlsx" 'This is no workbook.'
        # Minutes of calculation, which a cell without a value asks for.
        $long = (1..3000 | ForEach-Object { "<row r=`"$(5000 + $_)`"><c r=`"A$(5000 + $_)`"><f>SUMPRODUCT(SIN(ROW(`$1:`$1048576)+$_))</f></c></row>" }) -join ''
        New-Canary 'long' $sheet '</sheetData>' "$long</sheetData>"
        $told = & "$PSScriptRoot\open-check.ps1" -Retries 0 "$dir\clean.xlsx" "$dir\repair.xlsx" "$dir\refused.xlsx" "$dir\no-zip.xlsx"
        $told = $told -join "`n"
        Check 'open-check fails when a file is not clean' ($LASTEXITCODE -eq 1)
        Check 'a clean file is CLEAN' ($told -match '(?m)^CLEAN +clean\.xlsx$')
        Check 'one that needs a repair is REPAIRED, with what went' ($told -match '(?m)^REPAIRED +repair\.xlsx\n +Removed Records: Merge cells')
        Check 'one without a workbook is REFUSED' ($told -match '(?m)^REFUSED +refused\.xlsx$')
        Check 'one that is no zip is REFUSED, with what Excel says' ($told -match '(?m)^REFUSED +no-zip\.xlsx\n +\S+ .*no-zip\.xlsx')
        $told = (& "$PSScriptRoot\open-check.ps1" -Retries 0 -Timeout 8 "$dir\long.xlsx") -join "`n"
        Check 'one Excel does not get done with is TIMEOUT' ($told -match '(?m)^TIMEOUT +long\.xlsx$')
        "        $($told -replace '\n', "`n        ")"
        Check 'no Excel of open-check showed a window' (-not (Read-Ledger | Where-Object { $_.Script -eq 'open-check.ps1' -and $_.Why -like '*window*' }))

        Check 'no Excel of the test is left' ("$(& "$PSScriptRoot\leftover-excel.ps1")" -like 'no Excel of*')
    }
    "        Excels started: $(@(Read-Ledger | Where-Object { $_.What -eq 'started' -and $_.Pid -ne $PID }).Pid -join ' ')"
} finally {
    Stop-AllOwnExcel
    $env:ZCEL_ORACLE_SCRATCH, $env:ZCEL_ORACLE_ON_SCREEN = $was
    Remove-Item -Recurse -Force $dir -Confirm:$false -ErrorAction SilentlyContinue
}
if ($script:failed) { "$($script:failed) failed"; exit 1 }
'all passed'
