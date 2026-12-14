# Has Excel for Windows run a data tool (Subtotal, Remove Duplicates, Text
# to Columns, Advanced Filter, Consolidate, ...) over small sheets and
# prints each sheet as it was left, as a text fixture:
#
#   pwsh tools/oracle/windows/data-tools.ps1 -Cases tools/oracle/windows/subtotal-cases.txt `
#       > crates/zcel_core/tests/fixtures/subtotal.txt
#
# A case, apart from the next by an empty line, is
#   case <name>
#   set <cell> <input>     one line per cell, in order
#   do <range> <command>   the command run on the range, as one of
#     Subtotal <column> <function> <column,...> <replace> <breaks> <below>
#     RemoveSubtotal
#     Group                  the range's rows (2:3) or columns (E:F)
#     ClearOutline           the whole sheet's
#     PageBreak              a manual one above the range
# and is printed back followed by what Excel left:
#   error <message>        when the command raised one
#   = <cell> <formula>     each cell that is not empty, by rows
#   rows <row>:<level> ... the rows in a group, from 1
#   cols <col>:<level> ... the columns
#   hidden <row> ...       the hidden rows
#   breaks <row> ...       the rows a manual page break is above
#
# Only these commands run: a line of the file is never run as PowerShell.
#
# PowerShell 7 and a desktop Excel.
param([Parameter(Mandatory)][string] $Cases)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace DataTools -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
$text = Get-Content $Cases -Raw

$Commands = 'Subtotal', 'RemoveSubtotal', 'Group', 'ClearOutline', 'PageBreak'

# Runs one line of a case on the sheet.
function Invoke-Tool($ws, [string] $on, [string] $name, [string[]] $with) {
    $range = $ws.Range($on)
    switch -CaseSensitive ($name) {
        'Subtotal' {
            $totals = [object[]]@($with[2] -split ',' | ForEach-Object { [int]$_ })
            [void]$range.Subtotal([int]$with[0], [int]$with[1], $totals,
                $with[3] -eq 'true', $with[4] -eq 'true', [int]$with[5])
        }
        'RemoveSubtotal' { [void]$range.RemoveSubtotal() }
        'Group' { [void]$range.Group() }
        'ClearOutline' { [void]$ws.Cells.ClearOutline() }
        'PageBreak' { [void]$ws.HPageBreaks.Add($range) }
    }
}

# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[DataTools.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$x.Visible = $false
$x.DisplayAlerts = $false
try {
    $wb = $x.Workbooks.Add()
    $blocks = ($text -replace "`r", '') -split "`n`n+" | Where-Object { $_.Trim() }
    foreach ($block in $blocks) {
        $ws = $wb.Worksheets.Add()
        $out = @()
        foreach ($line in ($block.Trim() -split "`n")) {
            if ($line.StartsWith('#')) { continue }
            $out += $line
            if ($line -match '^set (\S+) (.*)$') {
                $cell = $ws.Range($Matches[1])
                if ($Matches[2].StartsWith("'")) { $cell.NumberFormat = '@'; $cell.Value2 = $Matches[2].Substring(1) }
                else { $cell.Formula = $Matches[2] }
            } elseif ($line -match '^do (\S+) (\w+) ?(.*)$') {
                $on, $name, $with = $Matches[1], $Matches[2], ($Matches[3] -split ' ')
                if ($name -cnotin $Commands) { throw "no command $name" }
                try {
                    Invoke-Tool $ws $on $name $with
                } catch {
                    $out += 'error ' + (($_.Exception.Message -replace '\s+', ' ').Trim())
                }
            }
        }
        $used = $ws.UsedRange
        $r0 = $used.Row; $c0 = $used.Column
        $nr = $used.Rows.Count; $nc = $used.Columns.Count
        for ($r = $r0; $r -lt $r0 + $nr; $r++) {
            for ($c = $c0; $c -lt $c0 + $nc; $c++) {
                $cell = $ws.Cells.Item($r, $c)
                $f = [string]$cell.Formula
                if ($f -ne '') { $out += '= {0} {1}' -f $cell.Address($false, $false), $f }
            }
        }
        $last = [Math]::Max($r0 + $nr + 2, 30)
        $rows = @(1..$last | Where-Object { $ws.Rows.Item($_).OutlineLevel -gt 1 } |
            ForEach-Object { "{0}:{1}" -f $_, ($ws.Rows.Item($_).OutlineLevel - 1) })
        $cols = @(1..30 | Where-Object { $ws.Columns.Item($_).OutlineLevel -gt 1 } |
            ForEach-Object { "{0}:{1}" -f $_, ($ws.Columns.Item($_).OutlineLevel - 1) })
        $hidden = @(1..$last | Where-Object { $ws.Rows.Item($_).Hidden })
        $breaks = @()
        foreach ($b in $ws.HPageBreaks) { if ($b.Type -eq -4135) { $breaks += $b.Location.Row } }
        if ($rows) { $out += 'rows ' + ($rows -join ' ') }
        if ($cols) { $out += 'cols ' + ($cols -join ' ') }
        if ($hidden) { $out += 'hidden ' + ($hidden -join ' ') }
        if ($breaks) { $out += 'breaks ' + ($breaks -join ' ') }
        ($out -join "`n") + "`n"
    }
    $wb.Close($false)
} finally {
    try { $x.Quit() } catch {}
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x)
    Start-Sleep -Seconds 2
    $p = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($p -and $p.ProcessName -eq 'EXCEL') { Stop-Process -Id $ExcelPid -Force }
}
