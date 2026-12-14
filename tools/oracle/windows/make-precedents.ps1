# Has Excel for Windows say which cells each formula of a small workbook
# reads and which formulas read each cell, and writes the workbook and the
# answers to crates/zcel_core/tests/excel-oracle/precedents.txt, which the
# test `precedents_and_dependents_match_excel`
# (crates/zcel_core/tests/excel_calc.rs) replays.
#
#     pwsh tools/oracle/windows/make-precedents.ps1
#
# The steps that build the workbook, fields separated by tabs:
#
#     sheet  name
#     set    Sheet1!A1  input
#     name   Total  =Sheet1!$A$1:$A$3      a defined name of the workbook
#     list   Sheet1!F1:G4  Sales           a table (ListObject) with headers
#
# and what Excel answered for a cell, areas separated by spaces:
#
#     direct-precedents  Sheet1!B5  Sheet1!A1:A3 Data!B2
#     precedents         Sheet1!B5  Sheet1!A1:A3 ...     every level, own sheet only
#     direct-dependents  Sheet1!A1  Sheet1!B5 Data!C1
#     dependents         Sheet1!A1  Sheet1!B5 ...        every level, own sheet only
#
# Range.DirectPrecedents and its three siblings answer for the cell's own
# sheet only, so the direct ones are completed with the arrows of Trace
# Precedents and Trace Dependents (Range.ShowPrecedents, then
# Range.NavigateArrow for each arrow and each link of the arrow to other
# sheets). A line is written for every cell that holds something or is
# spilled into.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\excel-oracle\precedents.txt"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null

$steps = @(
    'sheet Data', 'sheet Far',
    # Numbers to read.
    'set Sheet1!A1 1', 'set Sheet1!A2 2', 'set Sheet1!A3 3', 'set Sheet1!A4 4', 'set Sheet1!A5 5',
    'set Sheet1!B1 10', 'set Sheet1!B2 20', 'set Sheet1!B3 30',
    'set Data!A1 100', 'set Data!A2 200', 'set Data!B1 7', 'set Data!B2 8', 'set Far!A1 9',
    # Cells, ranges, unions, intersections, whole lines.
    'set Sheet1!C1 =A1+B1', 'set Sheet1!C2 =SUM(A1:A3)', 'set Sheet1!C3 =SUM(A1:B2,A5)', 'set Sheet1!C4 =C1*2+C2',
    'set Sheet1!C5 =SUM(A1:B3 B2:B5)', 'set Sheet1!C6 =SUM((A1,B2,A3))', 'set Sheet1!C7 =COUNT(E:E)', 'set Sheet1!C8 =COUNT(20:20)',
    'set Sheet1!C9 =C4+C5', 'set Sheet1!C10 =A1+A1+$A$1', 'set Sheet1!C11 =IF(A1>0,B1,B2)', 'set Sheet1!C12 =1+2',
    # Other sheets, both ways, and a run of sheets.
    'set Sheet1!D1 =Data!A1', 'set Sheet1!D2 =SUM(Data!A1:A2)+A1', 'set Sheet1!D3 =Data!B1+Far!A1', 'set Sheet1!D4 =SUM(Data:Far!A1)',
    'set Data!C1 =Sheet1!A1*2', 'set Data!C2 =SUM(Sheet1!A1:A3)', 'set Data!C3 =C1+Sheet1!C4', 'set Far!B1 =Data!C1+Sheet1!D1',
    'set Data!C4 =A1+B1', 'set Data!C5 =C4+C1', 'set Sheet1!D5 =Data!C1+B3', 'set Sheet1!D6 =D5+D1',
    # Names.
    'name Total =Sheet1!$A$1:$A$3', 'name Rate =Data!$B$1', 'name Two =Sheet1!$A$1+Sheet1!$B$2', 'name Fixed =0.5',
    'set Sheet1!E1 =SUM(Total)', 'set Sheet1!E2 =Rate*2', 'set Sheet1!E3 =Two', 'set Sheet1!E4 =Fixed*A2', 'set Data!D1 =SUM(Total)',
    # A table and structured references.
    'set Sheet1!G1 Item', 'set Sheet1!H1 Qty', 'set Sheet1!I1 Price', 'set Sheet1!J1 Cost',
    'set Sheet1!G2 a', 'set Sheet1!H2 2', 'set Sheet1!I2 3', 'set Sheet1!G3 b', 'set Sheet1!H3 4', 'set Sheet1!I3 5',
    'set Sheet1!G4 c', 'set Sheet1!H4 6', 'set Sheet1!I4 7',
    'list Sheet1!G1:J4 Sales',
    # Excel fills the column from the first; the lines say so for zcel.
    'set Sheet1!J2 =[@Qty]*[@Price]', 'set Sheet1!J3 =[@Qty]*[@Price]', 'set Sheet1!J4 =[@Qty]*[@Price]',
    'set Sheet1!L1 =SUM(Sales[Qty])', 'set Sheet1!L2 =SUM(Sales[[Qty]:[Price]])', 'set Sheet1!L3 =COUNTA(Sales[#Headers])',
    'set Sheet1!L4 =SUM(Sales[Cost])', 'set Sheet1!L5 =ROWS(Sales[#Data])', 'set Sheet1!L6 =COUNTA(Sales[#All])', 'set Data!D2 =SUM(Sales[Qty])',
    # Spilled arrays.
    'set Sheet1!N1 =SEQUENCE(3)', 'set Sheet1!O1 =A1:A3*2', 'set Sheet1!P1 =SUM(N1#)', 'set Sheet1!P2 =N2+1', 'set Sheet1!P3 =SUM(N1:N3)',
    'set Sheet1!Q1 =O1#+1', 'set Sheet1!R1 =SUM(O2:O3)', 'set Data!D3 =SUM(Sheet1!N1#)',
    # References made as the formula runs.
    'set Sheet1!S1 =OFFSET(A1,1,1)', 'set Sheet1!S2 =INDIRECT("A2")', 'set Sheet1!S3 =SUM(OFFSET(A1,0,0,3,1))', 'set Sheet1!S4 =INDEX(A1:B3,2,2)',
    'set Sheet1!S5 =SUM(A1:INDEX(A1:A5,3))', 'set Sheet1!S6 =VLOOKUP(2,A1:B3,2,FALSE)',
    # Chains, for the levels.
    'set Sheet1!T1 =A5+1', 'set Sheet1!T2 =T1+1', 'set Sheet1!T3 =T2+T1', 'set Sheet1!T4 =SUM(T1:T3)', 'set Sheet1!T5 =T4+C9',
    # Copies down a column, which zcel keeps as one shared formula.
    'set Sheet1!V1 =A1*2', 'set Sheet1!V2 =A2*2', 'set Sheet1!V3 =A3*2', 'set Sheet1!V4 =A4*2', 'set Sheet1!V5 =A5*2',
    'set Sheet1!W1 =SUM($A$1:A1)', 'set Sheet1!W2 =SUM($A$1:A2)', 'set Sheet1!W3 =SUM($A$1:A3)', 'set Sheet1!W4 =SUM($A$1:A4)',
    'set Sheet1!X1 =V1+W1', 'set Sheet1!X2 =V2+W2', 'set Sheet1!X3 =V3+W3'
)

function Split-Address([string] $a) { $i = $a.IndexOf('!'); $a.Substring(0, $i), $a.Substring($i + 1) }

# The areas of a range, as `Sheet!A1:B2` words.
function Areas($range) {
    if ($null -eq $range) { return @() }
    $name = $range.Worksheet.Name
    @(foreach ($area in $range.Areas) { "$name!$($area.Address($false, $false))" })
}

# What the property of that name gives for the cell, or nothing.
function Same-Sheet($cell, [string] $property) {
    try { Areas $cell.$property } catch { @() }
}

# The ends of the arrows Trace Precedents (or Dependents) draws from the
# cell, on any sheet.
function Arrows($cell, [bool] $towardPrecedents) {
    $found = [Collections.Generic.List[string]]::new()
    $home_ = "$($cell.Worksheet.Name)!$($cell.Address($false, $false))"
    $cell.Worksheet.Activate()
    if ($towardPrecedents) { [void] $cell.ShowPrecedents() } else { [void] $cell.ShowDependents() }
    for ($arrow = 1; $arrow -le 200; $arrow++) {
        $any = $false
        for ($link = 1; $link -le 200; $link++) {
            try { $end = $cell.NavigateArrow($towardPrecedents, $arrow, $link) } catch { break }
            $areas = @(Areas $end)
            if ($areas.Count -eq 1 -and $areas[0] -eq $home_) { break }
            $new = $false
            foreach ($a in $areas) { if (-not $found.Contains($a)) { $found.Add($a); $new = $true } }
            # An arrow within the sheet has one end; asking for a second
            # link gives the same again.
            if (-not $new) { break }
            $any = $true
        }
        if (-not $any) { break }
    }
    $cell.Worksheet.Activate()
    $cell.Worksheet.ClearArrows()
    $found
}

$x = Start-OwnExcel -Seconds 900
$lines = [Collections.Generic.List[string]]::new()
try {
    $lines.Add("# Excel $($x.Version) build $($x.Build); written by tools/oracle/windows/make-precedents.ps1")
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $wb.Sheets(1).Name = 'Sheet1'
    foreach ($step in $steps) {
        $verb, $rest = $step -split ' ', 2
        switch ($verb) {
            'sheet' {
                $s = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)); $s.Name = $rest
                $lines.Add("sheet`t$rest")
            }
            'set' {
                $addr, $input = $rest -split ' ', 2
                $sn, $a = Split-Address $addr
                $wb.Sheets($sn).Range($a).Formula2 = $input
                $lines.Add("set`t$addr`t$input")
            }
            'name' {
                $n, $refers = $rest -split ' ', 2
                [void] $wb.Names.Add($n, $refers)
                $lines.Add("name`t$n`t$refers")
            }
            'list' {
                $addr, $n = $rest -split ' '
                $sn, $a = Split-Address $addr
                $t = $wb.Sheets($sn).ListObjects.Add(1, $wb.Sheets($sn).Range($a), [Type]::Missing, 1); $t.Name = $n
                $lines.Add("list`t$addr`t$n")
            }
        }
    }
    $x.Calculate()
    foreach ($s in $wb.Sheets) {
        $s.Activate()
        foreach ($cell in $s.UsedRange.Cells) {
            if ($null -eq $cell.Value2) { continue }
            $at = "$($s.Name)!$($cell.Address($false, $false))"
            $direct = @(Same-Sheet $cell 'DirectPrecedents') + @(Arrows $cell $true) | Select-Object -Unique
            $lines.Add("direct-precedents`t$at`t$($direct -join ' ')")
            $lines.Add("precedents`t$at`t$((Same-Sheet $cell 'Precedents') -join ' ')")
            $direct = @(Same-Sheet $cell 'DirectDependents') + @(Arrows $cell $false) | Select-Object -Unique
            $lines.Add("direct-dependents`t$at`t$($direct -join ' ')")
            $lines.Add("dependents`t$at`t$((Same-Sheet $cell 'Dependents') -join ' ')")
        }
    }
} finally { Stop-OwnExcel $x }
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
"wrote $Out ($($lines.Count) lines)"
