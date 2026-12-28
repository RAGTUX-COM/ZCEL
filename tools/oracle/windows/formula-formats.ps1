# The number format Excel gives a cell when a formula is entered in it.
#
#   pwsh tools/excel_equation/rundesk.ps1 -Script C:\full\path\formula-formats.ps1 -Log C:\scratch\formats.log -Seconds 1500 [-ScriptArgs '-Family functions']
#
# Reads formula-format-cases/<family>.txt and writes the same lines with
# Excel's answers to crates/zcel_core/tests/oracle/formula-formats/. A line
# is
#
#   the cell's own format (General for none), a tab, the entry
#
# and the answer adds the format of the cell after it and what the cell then
# holds. A line Excel did not take is named in the log and left out. Several entries one
# after the other into the same cell have ` | ` between them. Lines that
# begin with `#` and have no tab stay (a format may begin with `#` too).
# `book.txt` says what the workbook holds: a cell of a
# sheet, its format and what is in it, names (`name`, a tab, what it refers
# to) and tables (`table`, its name, its cells), which get a row of totals.
#
# Entries are typed, as key messages to the sheet's window of an Excel on
# the private desktop rundesk.ps1 makes: Excel gives a formula typed other
# formats than one given to Range.Formula2, which -Assigned does instead to
# show it. -Every 5 takes each fifth.
# Nothing here uses the clipboard and no setting is changed.
param([string[]] $Family, [switch] $Assigned, [int] $Every = 1, [string] $Cases = "$PSScriptRoot\formula-format-cases",
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\formula-formats")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)
[void] [IO.Directory]::CreateDirectory($Out)
if (-not $Family) { $Family = Get-ChildItem $Cases -Filter *.txt | Where-Object BaseName -ne 'book' | ForEach-Object BaseName }
Add-Type -Namespace ZcelFormats -Name Win32 -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern System.IntPtr FindWindowEx(System.IntPtr parent, System.IntPtr after, string kind, string title);
[DllImport("user32.dll")]
public static extern bool PostMessage(System.IntPtr window, uint message, System.IntPtr w, System.IntPtr l);
'@
$x = Start-OwnExcel -Seconds 3500 -PrivateDesktop
try {
    if (-not $Assigned) { Show-OwnExcel $x }
    $wb = $x.Workbooks.Add()
    $s = $wb.Worksheets.Item(1); $s.Name = 'Sheet1'
    $other = $wb.Worksheets.Add([Type]::Missing, $s); $other.Name = 'Other'
    $s.Activate()
    foreach ($line in [IO.File]::ReadAllLines("$Cases\book.txt")) {
        if (-not $line -or $line[0] -eq '#') { continue }
        $f = $line -split "`t"
        if ($f[0] -eq 'name') { [void] $wb.Names.Add($f[1], $f[2]); continue }
        if ($f[0] -eq 'table') {
            $sheet, $at = $f[2] -split '!'
            $t = $wb.Worksheets.Item($sheet).ListObjects.Add(1, $wb.Worksheets.Item($sheet).Range($at), $null, 1)
            $t.Name = $f[1]; $t.ShowTotals = $true; continue
        }
        $sheet, $at = $f[0] -split '!'
        $c = $wb.Worksheets.Item($sheet).Range($at)
        $c.NumberFormat = $f[1]
        if ($f[2]) { $c.Formula2 = $f[2]; $c.NumberFormat = $f[1] }
    }
    $cell = $s.Range('H20')
    if (-not $Assigned) {
        $desk = [ZcelFormats.Win32]::FindWindowEx([IntPtr] $x.Hwnd, [IntPtr]::Zero, 'XLDESK', [NullString]::Value)
        $grid = [ZcelFormats.Win32]::FindWindowEx($desk, [IntPtr]::Zero, 'EXCEL7', [NullString]::Value)
    }
    function Enter-It([string] $text) {
        if ($Assigned) { $cell.Formula2 = $text; return }
        # A letter may be lost while Excel is busy: what came of it is read
        # back, and typed again when it is another.
        $last = ''
        for ($try = 0; $try -lt 4; $try++) {
            for ($i = 0; $i -lt 40; $i++) { try { [void] $cell.Select(); break } catch { Start-Sleep -Milliseconds 50 } }
            $before = [string] $cell.Formula2
            foreach ($ch in $text.ToCharArray()) { [void] [ZcelFormats.Win32]::PostMessage($grid, 0x102, [IntPtr] [int] $ch, [IntPtr] 1) }
            Start-Sleep -Milliseconds 60
            [void] [ZcelFormats.Win32]::PostMessage($grid, 0x100, [IntPtr] 0x0D, [IntPtr] 1)
            for ($i = 0; $i -lt 40; $i++) {
                Start-Sleep -Milliseconds 25
                # A busy Excel answers before it has read the keys.
                try { [void] $cell.Select(); if ($cell.Formula2 -cne $before) { break } } catch {}
            }
            $now = [string] $cell.Formula2
            # Excel may write it otherwise, but does so each time.
            if ($text[0] -ne '=' -or $now -ceq $text -or ($now -and $now -ceq $last)) { return }
            $last = $now
            for ($i = 0; $i -lt 3; $i++) { [void] [ZcelFormats.Win32]::PostMessage($grid, 0x100, [IntPtr] 0x1B, [IntPtr] 1); Start-Sleep -Milliseconds 150 }
            [void] $cell.ClearContents()
        }
        throw "not entered: $text"
    }
    foreach ($name in $Family) {
        $result = [Collections.Generic.List[string]]::new()
        $n = 0; $k = 0
        foreach ($line in [IO.File]::ReadAllLines("$Cases\$name.txt")) {
            if (-not $line -or ($line[0] -eq '#' -and $line -notmatch "`t")) { $result.Add($line); continue }
            $f = $line -split "`t"
            if ($k++ % $Every) { continue }
            [void] $s.Range('H20:N40').Clear()
            if ($f[0] -ne 'General') { $cell.NumberFormat = $f[0] }
            $got = ''
            try {
                foreach ($entry in $f[1] -split ' \| ') { Enter-It $entry }
                $got = [string] $cell.NumberFormat
            } catch {
                $got = 'refused'
                "$($_.Exception.Message)"
            }
            if ($got -eq 'refused') { continue }
            $n++
            $result.Add("$($f[0])`t$($f[1])`t$got`t$(Format-OracleValue $cell.Value2)")
        }
        [IO.File]::WriteAllText("$Out\$name.txt", ($result -join "`n") + "`n", [Text.UTF8Encoding]::new($false))
        "wrote $n cases of $name"
    }
    $wb.Saved = $true
} finally { Stop-OwnExcel $x }
