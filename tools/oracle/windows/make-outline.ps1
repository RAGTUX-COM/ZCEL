# Has Excel for Windows make the row and column group fixtures in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out):
#
#   pwsh tools/oracle/windows/make-outline.ps1 [-Out dir]
#
#   outline-src.xlsx   "Src": numbers in A1:J20 with rows 2:9 grouped, 3:5
#                      and 7:8 grouped inside them, 12:14 grouped and
#                      collapsed, 17:18 grouped, columns B:E grouped, C:D
#                      inside them, H:I grouped and collapsed. "Above": the
#                      same numbers with the summary rows above and the
#                      summary columns to the left of their groups, 3:5
#                      and C:D grouped and collapsed.
#   outline-ops.xlsx   one sheet per case below, each the "Src" sheet after
#                      the commands its name spells, done through COM:
#                        g r3-5     Range.Group on rows 3:5 (c for columns)
#                        u r3-5     Range.Ungroup
#                        hd r6      Hide Detail: ShowDetail = False on the
#                                   summary row 6
#                        sd r6      Show Detail
#                        lv 1 2     Outline.ShowLevels(1, 2), 0 for neither
#                        clr r3-5   Range.ClearOutline; "clr all" on Cells
#                        ins r3-5   rows 3:5 inserted; del deletes them
#                        hid r3-5   rows hidden by hand; shw shows them
#                                   (c for columns)
#                        above      summary rows above; left: columns left
#                        sort       A1:J20 sorted by column A, descending
#                      A trailing "xN" repeats a command N times. A command
#                      Excel refuses ends the case and leaves "refused" in
#                      L1 of its sheet.
#
# `groups_change_as_excel_changes_them` in crates/zcel_io/tests/structure.rs
# does the same to "Src" in zcel and compares what is saved with each
# sheet; `write_files_for_excel` there writes zcel's files for
# open-check.ps1.
#
# The files carry the name of the account that ran Excel: scrub them with
# scrub.py before committing. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    # Cases to run in place of the list below, for trying a command out.
    [string[]] $Cases
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -Namespace Outline -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'
# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[Outline.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$x.Visible = $false
$x.DisplayAlerts = $false

if (-not $Cases) {
    $Cases = @(
        # Group and Ungroup.
        'g r11-11', 'g r3-5', 'g r1-20', 'g r5-7', 'g r19-20', 'g r10-11', 'g r15-16',
        'g r12-14', 'g r13-13', 'g r14-14', 'hd r6, g r4-4',
        'u r3-4', 'u r12-14', 'u r19-20', 'u r2-9', 'u r2-9 x2', 'u r13-13', 'u r1-20',
        'hd r6, u r4-4', 'hd r6, u r3-5', 'hd r19, u r17-18',
        'g r3-5 x5', 'g r3-5 x6', 'g r3-5 x5, g r1-20',
        'g c7-7', 'g c3-4', 'g c1-10', 'u c3-3', 'u c8-9', 'u c2-5', 'g c3-4 x6',
        # Show Detail and Hide Detail.
        'hd r6', 'hd r10', 'hd r9', 'hd r10, sd r10', 'hd r6, hd r10', 'hd r6, hd r10, sd r10',
        'sd r15', 'sd r15, hd r15', 'hd r19', 'hd c6', 'hd c5', 'sd c10', 'hd c5, hd c6, sd c6',
        'hd r1', 'hd r3', 'hd r2', 'hd r20',
        # The level buttons.
        'lv 1 0', 'lv 2 0', 'lv 3 0', 'lv 8 0', 'lv 0 1', 'lv 0 2', 'lv 1 1', 'lv 2 2',
        'lv 1 1, lv 2 2', 'lv 0 1, lv 0 2', 'lv 0 2, lv 0 1, lv 0 2', 'lv 1 0, lv 3 0',
        'lv 1 0, sd r10', 'lv 2 0, hd r10', 'lv 1 0, lv 2 0', 'hd r6, lv 1 0, lv 3 0',
        'hd r6, lv 2 0', 'hd r6, hd r10, lv 8 0', 'hd c5, hd c6, lv 0 2',
        # Clear Outline.
        'clr r3-5', 'clr r12-14', 'clr all', 'clr c3-4', 'clr r2-9', 'clr r13-13', 'clr c8-9',
        'hd r6, clr r3-5', 'hd r6, clr r4-4', 'hd r10, clr r6-6',
        # Rows and columns inserted and deleted.
        'ins r4-5', 'ins r3-3', 'ins r2-2', 'ins r6-6', 'ins r10-10', 'ins r12-12', 'ins r13-13',
        'ins r15-15', 'ins r16-16', 'ins r1-1', 'ins r9-9', 'ins r19-19',
        'hd r10, ins r5-5', 'hd r10, ins r10-10', 'hd r6, ins r4-4', 'hd r6, ins r6-6',
        'hd r6, ins r3-3', 'hd r10, ins r2-2', 'hd r10, ins r11-11',
        'del r4-4', 'del r3-5', 'del r6-6', 'del r15-15', 'del r12-14', 'del r9-10', 'del r2-2',
        'del r1-1', 'del r11-11', 'del r14-15', 'del r12-15', 'del r13-14', 'hd r10, del r10-10',
        'hd r6, del r6-6', 'hd r6, del r5-6', 'hd r6, hd r10, del r10-10',
        'ins c3-3', 'ins c2-2', 'ins c6-6', 'ins c9-9', 'ins c10-10', 'del c3-4', 'del c10-10',
        'del c6-6', 'del c1-1', 'hd c6, ins c4-4', 'hd c6, del c6-6',
        # Rows hidden and shown by hand.
        'hid r3-5', 'hid r2-9', 'shw r12-14', 'shw r13-13', 'hid r17-18', 'hid r6-6',
        'hid c3-4', 'shw c8-9', 'hid r3-5, sd r6', 'shw r12-14, hd r15', 'hid r4-4, hd r6, sd r6',
        'hid r4-4, hd r10, sd r10', 'hid r17-18, del r19-19', 'hid r17-18, sd r19',
        'hid r1-1, clr all', 'hid r4-4, clr r3-5', 'hid r20-20, lv 8 0', 'hid r4-4, lv 8 0',
        'hid r4-4, u r3-5', 'hid r17-18, ins r18-18', 'hid r17-18, g r20-20',
        'hid r17-18, lv 2 0', 'hid r16-16, lv 1 0', 'hid r19-19, hd r19', 'shw r12-14, lv 8 0',
        'hd r10, shw r9-9', 'hd r10, shw r6-6', 'hd r10, shw r2-9', 'hd r10, hid r11-11',
        'hd r10, ins r9-9', 'hd r10, ins r7-7', 'hd r10, del r9-9', 'hid r3-4', 'hid r3-4, hid r5-5',
        'hid r4-6', 'hid r3-6',
        # The summary lines on the other side.
        'above', 'left', 'above, hd r2', 'above, lv 1 0', 'left, lv 0 1', 'above, lv 2 0',
        'above, left, lv 1 1, lv 2 2', 'above, hd r1', 'above, hd r6', 'above, sd r11',
        'left, hd c1', 'left, hd c2', 'above, ins r12-12', 'above, ins r11-11',
        'above, del r11-11', 'above, g r11-11', 'above, ins r3-3', 'above, del r10-11',
        'above, hd r3', 'above, u r12-12', 'above, clr r13-13', 'hd r6, above', 'hd r6, hd r10, above',
        'above, hid r3-5', 'above, hid r12-14', 'above, shw r13-13',
        # Sorting moves each outermost group as one.
        'sort', 'lv 8 0, sort', 'clr all, sort', 'above, sort'
    )
}

# Row * 100 + column in A1:J20, and the groups of "Src".
function Source($ws) {
    $v = [object[, ]]::new(20, 10)
    for ($r = 1; $r -le 20; $r++) { for ($c = 1; $c -le 10; $c++) { $v[($r - 1), ($c - 1)] = $r * 100 + $c } }
    $ws.Range('A1:J20').Value2 = $v
    $ws.Range('2:9').Group() | Out-Null
    $ws.Range('3:5').Group() | Out-Null
    $ws.Range('7:8').Group() | Out-Null
    $ws.Range('12:14').Group() | Out-Null
    $ws.Range('17:18').Group() | Out-Null
    $ws.Range('B:E').Group() | Out-Null
    $ws.Range('C:D').Group() | Out-Null
    $ws.Range('H:I').Group() | Out-Null
    $ws.Rows(15).ShowDetail = $false
    $ws.Columns(10).ShowDetail = $false
}

# The whole rows or columns a command names (r3-5 or c3-5), as a range.
# Built where it is used: a range returned from a function is unrolled
# into its cells.
function Address([string] $spec) {
    if ($spec -notmatch '^([rc])(\d+)-(\d+)$') { throw "bad lines $spec" }
    $a = [int]$Matches[2]; $b = [int]$Matches[3]
    if ($Matches[1] -eq 'r') { "${a}:${b}" } else { "$([char](64 + $a)):$([char](64 + $b))" }
}

# The summary row or column a Show or Hide Detail names: r6 or c6.
function Line($ws, [string] $spec) {
    if ($spec -notmatch '^([rc])(\d+)$') { throw "bad line $spec" }
    if ($Matches[1] -eq 'r') { $ws.Rows([int]$Matches[2]) } else { $ws.Columns([int]$Matches[2]) }
}

function Run($ws, [string] $command) {
    $words = $command.Trim() -split ' +'
    $times = 1
    if ($words[-1] -match '^x(\d+)$') { $times = [int]$Matches[1]; $words = $words[0..($words.Count - 2)] }
    for ($i = 0; $i -lt $times; $i++) {
        switch ($words[0]) {
            'g' { $ws.Range((Address $words[1])).Group() | Out-Null }
            'u' { $ws.Range((Address $words[1])).Ungroup() | Out-Null }
            'hd' { (Line $ws $words[1]).ShowDetail = $false }
            'sd' { (Line $ws $words[1]).ShowDetail = $true }
            'lv' { $ws.Outline.ShowLevels([int]$words[1], [int]$words[2]) | Out-Null }
            'clr' {
                if ($words[1] -eq 'all') { $ws.Cells.ClearOutline() | Out-Null }
                else { $ws.Range((Address $words[1])).ClearOutline() | Out-Null }
            }
            'ins' { $ws.Range((Address $words[1])).Insert([Type]::Missing, [Type]::Missing) | Out-Null }
            'del' { $ws.Range((Address $words[1])).Delete([Type]::Missing) | Out-Null }
            { $_ -in 'hid', 'shw' } {
                $r = $ws.Range((Address $words[1]))
                if ($words[1].StartsWith('r')) { $r.EntireRow.Hidden = $words[0] -eq 'hid' }
                else { $r.EntireColumn.Hidden = $words[0] -eq 'hid' }
            }
            'above' { $ws.Outline.SummaryRow = 0 }
            'left' { $ws.Outline.SummaryColumn = -4131 }
            'sort' {
                $m = [Type]::Missing
                $ws.Range('A1:J20').Sort($ws.Range('A1'), 2, $m, $m, 1, $m, 1, 2) | Out-Null
            }
            default { throw "unknown command $command" }
        }
    }
}

try {
    # ---- The sheets zcel keeps -------------------------------------------
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -lt 2) { $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) | Out-Null }
    while ($wb.Sheets.Count -gt 2) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $ws = $wb.Sheets(1); $ws.Name = 'Src'
    Source $ws
    $ws = $wb.Sheets(2); $ws.Name = 'Above'
    $v = [object[, ]]::new(20, 10)
    for ($r = 1; $r -le 20; $r++) { for ($c = 1; $c -le 10; $c++) { $v[($r - 1), ($c - 1)] = $r * 100 + $c } }
    $ws.Range('A1:J20').Value2 = $v
    $ws.Outline.SummaryRow = 0
    $ws.Outline.SummaryColumn = -4131
    $ws.Range('3:9').Group() | Out-Null
    $ws.Range('4:5').Group() | Out-Null
    $ws.Range('C:F').Group() | Out-Null
    $ws.Range('D:E').Group() | Out-Null
    $ws.Rows(3).ShowDetail = $false
    $ws.Columns(3).ShowDetail = $false
    $wb.SaveAs("$Out\outline-src.xlsx", 51)
    $wb.Close($false)
    'outline-src.xlsx'

    # ---- One sheet per case ----------------------------------------------
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $first = $true
    foreach ($case in $Cases) {
        if ($first) { $ws = $wb.Sheets(1); $first = $false }
        else { $ws = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)) }
        $ws.Name = $case
        Source $ws
        $verdict = 'done'
        foreach ($command in ($case -split ',')) {
            try { Run $ws $command }
            catch {
                $verdict = 'refused: ' + $_.Exception.Message
                $ws.Range('L1').Value2 = 'refused'
                break
            }
        }
        '{0,-32} {1}' -f $case, $verdict
    }
    $wb.SaveAs("$Out\outline-ops.xlsx", 51)
    $wb.Close($false)
    'outline-ops.xlsx'
} finally {
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
    # Only this script's Excel, should it linger.
    $proc = Get-Process -Id $ExcelPid -ErrorAction SilentlyContinue
    if ($proc -and $proc.ProcessName -eq 'EXCEL' -and -not $proc.WaitForExit(10000)) { $proc.Kill() }
}
