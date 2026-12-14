# Has Excel for Windows run Auto Outline (Range.AutoOutline) over a set of
# small sheets and prints what it grouped, as the text fixture
# crates/zcel_core/tests/fixtures/outline-auto.txt:
#
#   pwsh tools/oracle/windows/outline-auto.ps1 > crates/zcel_core/tests/fixtures/outline-auto.txt
#
# Each case is
#   case <name>
#   set <cell> <input>        one line per cell, in order
#   group <rows or columns>   rows (2:4) or columns (B:C) grouped beforehand
#   on <range>                the range AutoOutline ran on
#   rows <row>:<level> ...    the rows in a group afterwards, from 1
#   cols <col>:<level> ...    the columns, from 1
#   sides <below> <right>     where summary rows and columns are afterwards
#   refused                   in place of the three lines above when Excel
#                             raised an error
#
# -Cases runs a file of cases in this form (their results ignored) in place
# of the list below, for trying one out. PowerShell 7 and a desktop Excel.
param([string] $Cases)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace AutoOutline -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'

$builtin = @'
case column total
set A1 1
set A2 2
set A3 3
set A4 =SUM(A1:A3)
on A1

case two totals and a grand total of ranges
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 3
set A5 4
set A6 =SUM(A4:A5)
set A7 =SUM(A3,A6)
on A1

case grand total over everything
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 3
set A5 4
set A6 =SUM(A4:A5)
set A7 =SUM(A1:A6)
on A1

case subtotal functions
set A1 1
set A2 2
set A3 =SUBTOTAL(9,A1:A2)
set A4 3
set A5 4
set A6 =SUBTOTAL(9,A4:A5)
set A7 =SUBTOTAL(9,A1:A6)
on A1

case row total
set A1 1
set B1 2
set C1 3
set D1 =SUM(A1:C1)
on A1

case both ways
set A1 1
set B1 2
set C1 =SUM(A1:B1)
set A2 3
set B2 4
set C2 =SUM(A2:B2)
set A3 =SUM(A1:A2)
set B3 =SUM(B1:B2)
set C3 =SUM(C1:C2)
on A1

case single cell above
set A1 1
set A2 =A1*2
on A1

case cells added one by one
set A1 1
set A2 2
set A3 3
set A4 =A1+A2+A3
on A1

case total above its rows
set A1 =SUM(A2:A4)
set A2 1
set A3 2
set A4 3
on A1

case total left of its columns
set A1 =SUM(B1:D1)
set B1 1
set C1 2
set D1 3
on A1

case total in another column
set A1 1
set A2 2
set A3 3
set C4 =SUM(A1:A3)
on A1

case a block summed below and beside
set A1 1
set B1 2
set A2 3
set B2 4
set D4 =SUM(A1:B2)
on A1

case no formulas
set A1 1
set A2 2
on A1

case formula with no range
set A1 1
set A2 =5*2
on A1

case a gap before the total
set A1 1
set A2 2
set A5 =SUM(A1:A2)
on A1

case total that skips the row above
set A1 1
set A2 2
set A3 9
set A4 =SUM(A1:A2)
on A1

case only the selection
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A5 3
set A6 4
set A7 =SUM(A5:A6)
on A5:A7

case totals above and below mixed
set A1 =SUM(A2:A3)
set A2 1
set A3 2
set A5 3
set A6 4
set A7 =SUM(A5:A6)
on A1

case average and count
set A1 1
set A2 2
set A3 =AVERAGE(A1:A2)
set B1 1
set B2 2
set B3 =COUNT(B1:B2)
on A1

case three levels
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 3
set A5 =SUM(A4:A4)
set A6 =SUM(A3,A5)
set A7 5
set A8 =SUM(A7:A7)
set A9 =SUM(A6,A8)
on A1

case partial column range
set A1 1
set A2 2
set A3 3
set A4 4
set A5 =SUM(A2:A3)
on A1

case reference to another row range beside
set A1 1
set A2 2
set B3 =A1:A2
on A1

case whole column reference
set A1 1
set A2 2
set C1 =SUM(A:A)
on A1

case lookup into rows above
set A1 1
set A2 2
set A3 =VLOOKUP(1,A1:B2,1)
on A1

case range over own column and others
set A1 1
set A2 2
set B3 =SUM(A1:B2)
on A1

case range ending in own column
set A1 1
set A2 2
set C4 =SUM(A1:C3)
on A1

case below first then above
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A5 =SUM(A6:A7)
set A6 3
set A7 4
on A1

case one above two below
set A1 =SUM(A2:A3)
set A2 1
set A3 2
set A5 3
set A6 4
set A7 =SUM(A5:A6)
set A8 5
set A9 6
set A10 =SUM(A8:A9)
on A1

case two cells added
set A1 1
set A2 2
set A3 =A1+A2
on A1

case same cell twice
set A1 1
set A2 2
set A3 =A2+A2
on A1

case two cells apart
set A1 1
set A2 2
set A3 3
set A5 =A1+A3
on A1

case one-column lookup
set A1 1
set A2 2
set A3 =VLOOKUP(1,A1:A2,1)
on A1

case if over a range
set A1 1
set A2 2
set A3 =IF(A1>0,A2,0)
on A1

case above and beside in one formula
set A1 1
set B1 2
set C1 3
set C2 4
set C3 =SUM(A3:B3)+SUM(C1:C2)
set A3 5
set B3 6
on A1

case above and below in one formula
set A1 1
set A2 2
set A3 =SUM(A1:A2)+SUM(A4:A5)
set A4 3
set A5 4
on A1

case different extents in one row
set A1 1
set A2 2
set A3 3
set A4 4
set B3 5
set B4 6
set A5 =SUM(A1:A4)
set B5 =SUM(B3:B4)
on A1

case absolute references
set A1 1
set A2 2
set A3 =SUM($A$1:$A$2)
on A1

case union of single cells
set A1 1
set A2 2
set A3 =SUM(A1,A2)
on A1

case text formula
set A1 a
set A2 b
set A3 =A1&A2
on A1

case single cell and a range elsewhere
set A1 1
set A2 2
set B1 3
set B2 4
set A3 =A2+SUM(B1:B2)
on A1

case range of one cell
set A1 1
set A2 =SUM(A1:A1)
on A1

case nine levels
set A1 1
set A2 1
set A3 =SUM(A1:A2)
set A4 =SUM(A1:A3)
set A5 =SUM(A1:A4)
set A6 =SUM(A1:A5)
set A7 =SUM(A1:A6)
set A8 =SUM(A1:A7)
set A9 =SUM(A1:A8)
set A10 =SUM(A1:A9)
set A11 =SUM(A1:A10)
on A1

case selection without formulas
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set C1 1
set C2 2
on C1:C2

case rows and columns apart
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set E5 1
set F5 2
set G5 =SUM(E5:F5)
on A1

case total of totals by cells
set A1 1
set A2 2
set A3 =A1+A2
set A4 3
set A5 4
set A6 =A4+A5
set A7 =A3+A6
on A1

case formula below with reference to total above it
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 =A3*2
on A1

case percent of total beside
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set B1 =A1/A3
set B2 =A2/A3
on A1

case left first then right
set A1 =SUM(B1:C1)
set B1 1
set C1 2
set E1 3
set F1 4
set G1 =SUM(E1:F1)
on A1

case constants apart
set A1 1
set A2 2
set A3 3
set A4 4
set A5 5
set A6 6
set A7 =A3+A6
on A1

case formulas apart
set A1 =1+1
set A2 5
set A3 =2+2
set A5 =A1+A3
on A1

case four nested
set A1 1
set A2 1
set A3 =SUM(A1:A2)
set A4 =SUM(A1:A3)
set A5 =SUM(A1:A4)
set A6 =SUM(A1:A5)
on A1

case seven nested
set A1 1
set A2 1
set A3 =SUM(A1:A2)
set A4 =SUM(A1:A3)
set A5 =SUM(A1:A4)
set A6 =SUM(A1:A5)
set A7 =SUM(A1:A6)
set A8 =SUM(A1:A7)
set A9 =SUM(A1:A8)
on A1

case eight nested
set A1 1
set A2 1
set A3 =SUM(A1:A2)
set A4 =SUM(A1:A3)
set A5 =SUM(A1:A4)
set A6 =SUM(A1:A5)
set A7 =SUM(A1:A6)
set A8 =SUM(A1:A7)
set A9 =SUM(A1:A8)
set A10 =SUM(A1:A9)
on A1

case union apart
set A1 1
set A2 2
set A3 3
set A5 =SUM(A1,A3)
on A1

case groups made by hand before
set A1 1
set A2 2
set A3 =SUM(A1:A2)
group 10:12
group B:C
on A1

case totals two rows from their grand total
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 3
set A5 4
set A6 =SUM(A4:A5)
set A9 =A3+A6
on A1

case a first formula that does not count
set A1 =SUM(C5:D9)
set A2 =SUM(A3:A4)
set A3 1
set A4 2
set A6 3
set A7 4
set A8 =SUM(A6:A7)
on A1

case adjacent totals added
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 =SUM(A1:A2)
set A5 =A3+A4
on A1

case two ranges apart
set A1 1
set A2 2
set A4 3
set A5 4
set A7 =SUM(A1:A2)+SUM(A4:A5)
on A1

case four nested by pairs
set A1 1
set A2 1
set A3 =SUM(A1:A2)
set A4 =SUM(A2:A3)
set A5 =SUM(A3:A4)
set A6 =SUM(A4:A5)
on A1

case inner at start then a row then total
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 3
set A5 =SUM(A1:A4)
on A1

case two nested
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 =SUM(A1:A3)
on A1

case inner not at start
set A1 1
set A2 2
set A3 3
set A4 =SUM(A2:A3)
set A5 =SUM(A1:A4)
on A1

case inner at start then rows
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 3
set A5 4
set A6 =SUM(A1:A5)
on A1

case subtotal and grand total
set A1 1
set A2 2
set A3 =SUBTOTAL(9,A1:A2)
set A4 =SUBTOTAL(9,A1:A3)
on A1

case total of a grand total
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 3
set A5 4
set A6 =SUM(A4:A5)
set A7 =SUM(A1:A6)
set A8 =SUM(A1:A7)
on A1

case inner at end
set A1 1
set A2 2
set A3 3
set A4 =SUM(A2:A3)
set A5 9
set A6 =SUM(A1:A5)
on A1

case total right under inner total not at start
set A1 1
set A2 2
set A3 3
set A4 =SUM(A2:A3)
set A5 =SUM(A1:A3)
on A1

case two inner then total by cells with a row between
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 7
set A5 3
set A6 4
set A7 =SUM(A5:A6)
set A8 =A3+A7
on A1

case columns nested
set A1 1
set B1 2
set C1 =SUM(A1:B1)
set D1 =SUM(A1:C1)
on A1

case second column makes the outer group
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 3
set B1 1
set B2 2
set B3 3
set B4 4
set B5 =SUM(B1:B4)
on A1

case columns four nested
set A1 1
set B1 1
set C1 =SUM(A1:B1)
set D1 =SUM(A1:C1)
set E1 =SUM(A1:D1)
set F1 =SUM(A1:E1)
on A1

case two nested in column C from row 3
set C3 1
set C4 2
set C5 =SUM(C3:C4)
set C6 =SUM(C3:C5)
on A1

case same start under an inner total not at the top
set A1 1
set A2 2
set A3 3
set A4 =SUM(A2:A3)
set A5 =SUM(A2:A4)
on A1

case two nested above
set A1 =SUM(A2:A4)
set A2 =SUM(A3:A4)
set A3 1
set A4 2
on A1

case two nested left
set A1 =SUM(B1:D1)
set B1 =SUM(C1:D1)
set C1 1
set D1 2
on A1

case columns total of a grand total
set A1 1
set B1 2
set C1 =SUM(A1:B1)
set D1 3
set E1 4
set F1 =SUM(D1:E1)
set G1 =SUM(A1:F1)
set H1 =SUM(A1:G1)
on A1

case two nested with other rows of data
set A1 1
set A2 2
set A3 =SUM(A1:A2)
set A4 =SUM(A1:A3)
set B1 1
set B2 2
set B3 =SUM(B1:B2)
set B4 =SUM(B1:B3)
on A1

case columns two nested two rows
set A1 1
set B1 2
set C1 =SUM(A1:B1)
set D1 =SUM(A1:C1)
set A2 1
set B2 2
set C2 =SUM(A2:B2)
set D2 =SUM(A2:C2)
on A1
'@
$text = if ($Cases) { Get-Content $Cases -Raw } else { $builtin }

# An Excel of its own, hidden: others may be running on this desktop.
$x = New-Object -ComObject Excel.Application
$ExcelPid = [uint32]0
[AutoOutline.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$x.Visible = $false
$x.DisplayAlerts = $false
try {
    $wb = $x.Workbooks.Add()
    $blocks = ($text -replace "`r", '') -split "`n`n+" | Where-Object { $_.Trim() }
    foreach ($block in $blocks) {
        $ws = $wb.Worksheets.Add()
        $on = 'A1'
        $out = @()
        foreach ($line in ($block.Trim() -split "`n")) {
            if ($line -match '^set (\S+) (.*)$') {
                $ws.Range($Matches[1]).Formula = $Matches[2]
                $out += $line
            } elseif ($line -match '^group (\S+)$') {
                $ws.Range($Matches[1]).Group() | Out-Null
                $out += $line
            } elseif ($line -match '^on (\S+)$') {
                $on = $Matches[1]
                $out += $line
            } elseif ($line -match '^case ') {
                $out += $line
            }
        }
        $refused = $false
        try { $ws.Range($on).AutoOutline() | Out-Null } catch { $refused = $true }
        if ($refused) {
            $out += 'refused'
        } else {
            $rows = @(1..30 | Where-Object { $ws.Rows.Item($_).OutlineLevel -gt 1 } |
                ForEach-Object { "{0}:{1}" -f $_, ($ws.Rows.Item($_).OutlineLevel - 1) })
            $cols = @(1..30 | Where-Object { $ws.Columns.Item($_).OutlineLevel -gt 1 } |
                ForEach-Object { "{0}:{1}" -f $_, ($ws.Columns.Item($_).OutlineLevel - 1) })
            $out += ('rows ' + ($rows -join ' ')).TrimEnd()
            $out += ('cols ' + ($cols -join ' ')).TrimEnd()
            # xlSummaryBelow is 1 and xlSummaryOnRight -4152.
            $out += 'sides {0} {1}' -f ($ws.Outline.SummaryRow -eq 1).ToString().ToLower(),
                ($ws.Outline.SummaryColumn -eq -4152).ToString().ToLower()
        }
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
