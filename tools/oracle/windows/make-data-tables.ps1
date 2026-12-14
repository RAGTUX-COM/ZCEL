# Has Excel for Windows work through data tables (Data > What-If Analysis >
# Data Table) and writes what it did and what every cell then showed to
# crates/zcel_core/tests/excel-oracle/data-tables.txt, which the test
# `data_tables_match_excel` (crates/zcel_core/tests/excel_calc.rs) replays
# in zcel.
#
#     pwsh tools/oracle/windows/make-data-tables.ps1
#
# The file is a list of steps, one a line, fields separated by tabs:
#
#     book   name                         a new workbook with Sheet1
#     sheet  name                         adds a sheet
#     set    Sheet1!A1  input             types into a cell
#     table  Sheet1!A5:C8  row  col       Range.Table; `-` for no input
#     mode   auto|semi|manual             the calculation mode
#     calc                                Application.Calculate (F9)
#     insert|delete  Sheet1  rows|cols  first  count
#     clear  Sheet1!B6:C8                 Range.ClearContents
#     refused  <step>                     Excel refused that step
#     expect Sheet1!A1  value             what the cell shows after a check
#     tableformula Sheet1!B6  =TABLE(,A1) what a result cell's formula is
#
# Values are numbers to 17 digits, text in quotes, TRUE, FALSE or an
# error. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\excel-oracle\data-tables.txt"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null

# Each scenario: a name and its steps. `check` dumps every cell.
$scenarios = [ordered]@{
    'one variable down a column' = @(
        'set Sheet1!A1 5', 'set Sheet1!A2 10',
        'set Sheet1!B5 =A1*2', 'set Sheet1!C5 =A1+A2', 'set Sheet1!D5 =A2',
        'set Sheet1!A6 1', 'set Sheet1!A7 2', 'set Sheet1!A8 3',
        'table Sheet1!A5:D8 - A1', 'check',
        'set Sheet1!A1 6', 'check',
        'set Sheet1!A7 100', 'check',
        'set Sheet1!B5 =A1*5', 'check',
        'set Sheet1!A2 11', 'check',
        'set Sheet1!C7 3', 'clear Sheet1!B6:B7', 'check',
        'clear Sheet1!B6:D8', 'check'
    )
    'one variable along a row' = @(
        'set Sheet1!A1 5',
        'set Sheet1!E5 =A1*3', 'set Sheet1!E6 =A1^2', 'set Sheet1!F4 7', 'set Sheet1!G4 8', 'set Sheet1!H4 =G4+1',
        'table Sheet1!E4:H6 A1 -', 'check',
        'set Sheet1!G4 20', 'check'
    )
    'two variables' = @(
        'set Sheet1!A1 5', 'set Sheet1!A2 10',
        'set Sheet1!A11 =A1*100+A2',
        'set Sheet1!B11 1', 'set Sheet1!C11 2', 'set Sheet1!D11 3',
        'set Sheet1!A12 10', 'set Sheet1!A13 20',
        'table Sheet1!A11:D13 A1 A2', 'check',
        'set Sheet1!A11 =A1-A2', 'check'
    )
    'loan payments' = @(
        'set Sheet1!B1 0.05', 'set Sheet1!B2 30', 'set Sheet1!B3 250000',
        'set Sheet1!B4 =PMT(B1/12,B2*12,-B3)',
        'set Sheet1!E3 =B4', 'set Sheet1!F3 =B4*B2*12-B3',
        'set Sheet1!D4 0.04', 'set Sheet1!D5 0.045', 'set Sheet1!D6 0.05', 'set Sheet1!D7 0.055', 'set Sheet1!D8 0.06',
        'table Sheet1!D3:F8 - B1',
        'set Sheet1!H3 =B4',
        'set Sheet1!I3 10', 'set Sheet1!J3 15', 'set Sheet1!K3 20', 'set Sheet1!L3 30',
        'set Sheet1!H4 0.03', 'set Sheet1!H5 0.04', 'set Sheet1!H6 0.05', 'set Sheet1!H7 0.06',
        'table Sheet1!H3:L7 B2 B1', 'check',
        'set Sheet1!B3 300000', 'check'
    )
    'nested lookups' = @(
        'set Sheet1!A1 "b"', 'set Sheet1!A2 2',
        'set Sheet1!D1 a', 'set Sheet1!D2 b', 'set Sheet1!D3 c',
        'set Sheet1!E1 10', 'set Sheet1!E2 20', 'set Sheet1!E3 30',
        'set Sheet1!F1 0.1', 'set Sheet1!F2 0.2', 'set Sheet1!F3 0.3',
        'set Sheet1!B4 =VLOOKUP(A1,D1:F3,A2+1,FALSE)',
        'set Sheet1!B5 =INDEX(E1:F3,MATCH(A1,D1:D3,0),A2)*2',
        'set Sheet1!B6 =IFERROR(B4+B5,"none")',
        'set Sheet1!A9 =B6',
        'set Sheet1!B9 1', 'set Sheet1!C9 2', 'set Sheet1!D9 3',
        'set Sheet1!A10 a', 'set Sheet1!A11 b', 'set Sheet1!A12 c', 'set Sheet1!A13 d',
        'table Sheet1!A9:D13 A2 A1', 'check',
        'set Sheet1!E2 25', 'check'
    )
    'a table reading another' = @(
        'set Sheet1!A1 5', 'set Sheet1!A2 10',
        'set Sheet1!E1 =A1*2+A2', 'set Sheet1!D2 1', 'set Sheet1!D3 2',
        'table Sheet1!D1:E3 - A1',
        'set Sheet1!H1 =SUM(E2:E3)+A2', 'set Sheet1!G2 100', 'set Sheet1!G3 200',
        'table Sheet1!G1:H3 - A2', 'check',
        # Excel computes every data table at every recalculation, in an
        # order of its own, so a table reading another may show what that
        # one held before until the next recalculation: F9 settles it.
        'set Sheet1!D3 7', 'calc', 'check',
        'set Sheet1!A2 1', 'calc', 'check',
        'set Sheet1!E1 =A1*3+A2', 'calc', 'check'
    )
    'what the input takes' = @(
        'set Sheet1!A1 5', 'set Sheet1!A4 =A1+1',
        'set Sheet1!M1 42',
        'set Sheet1!O1 =IF(ISERROR(A1),"err",IF(ISLOGICAL(A1),"bool",IF(ISBLANK(A1),"blank",IF(ISTEXT(A1),"text",A1))))',
        'set Sheet1!P1 =ROW()*1000+COLUMN()+N(A1)', 'set Sheet1!Q1 =INDIRECT("A1")&"!"', 'set Sheet1!R1 =A4',
        'set Sheet1!L2 TRUE', 'set Sheet1!L3 =1/0', 'set Sheet1!L5 txt', 'set Sheet1!L6 =""', 'set Sheet1!L7 7', 'set Sheet1!L8 0.1',
        'table Sheet1!L1:R8 - A1',
        'set Sheet1!K11 =A4*10', 'set Sheet1!J12 1', 'set Sheet1!J13 =J12+1',
        'table Sheet1!J11:K13 - A4',
        'check'
    )
    'values that read the input' = @(
        'set Sheet1!A1 5',
        'set Sheet1!B1 =A1', 'set Sheet1!A2 =A1+1', 'set Sheet1!A3 =A2+1', 'set Sheet1!A4 =A3*2',
        'table Sheet1!A1:B4 - A1', 'check'
    )
    'a corner that sums up the results' = @(
        'set Sheet1!A1 5', 'set Sheet1!D1 =A1*2', 'set Sheet1!C2 1', 'set Sheet1!C3 2',
        'set Sheet1!C1 =SUM(D2:D3)', 'set Sheet1!B1 =C1+1',
        'table Sheet1!C1:D3 - A1', 'check',
        'set Sheet1!C3 10', 'calc', 'check'
    )
    'values another table computes' = @(
        'set Sheet1!A1 5', 'set Sheet1!D1 =A1*2', 'set Sheet1!E1 =A1*3', 'set Sheet1!F1 =A1+100',
        'set Sheet1!C2 1', 'set Sheet1!C3 2',
        'table Sheet1!C1:E3 - A1', 'table Sheet1!E1:F3 - A1', 'calc', 'check',
        'set Sheet1!C3 7', 'calc', 'check'
    )
    'a formula reading its own table' = @(
        'set Sheet1!A1 5', 'set Sheet1!D1 =A1+N(D3)', 'set Sheet1!C2 1', 'set Sheet1!C3 2',
        'table Sheet1!C1:D3 - A1', 'check'
    )
    'the input cell deleted' = @(
        'set Sheet1!A2 5', 'set Sheet1!D4 =A2*2', 'set Sheet1!C5 1', 'set Sheet1!C6 2',
        'table Sheet1!C4:D6 - A2', 'check',
        'delete Sheet1 rows 2 1', 'check',
        'set Sheet1!D3 =7', 'set Sheet1!C4 9', 'check'
    )
    'another sheet between' = @(
        'sheet Other',
        'set Sheet1!A1 5',
        'set Other!A1 =Sheet1!A1*1000',
        'set Sheet1!T1 =Other!A1+1', 'set Sheet1!S2 3', 'set Sheet1!S3 4',
        'table Sheet1!S1:T3 - A1',
        'set Sheet1!U5 =SUM(T2:T3)', 'set Other!B2 =Sheet1!T3*2', 'check',
        'set Sheet1!S3 5', 'check'
    )
    'automatic except for data tables' = @(
        'set Sheet1!A1 5', 'set Sheet1!A2 10',
        'set Sheet1!B5 =A1*2', 'set Sheet1!C5 =A1+A2',
        'set Sheet1!A6 1', 'set Sheet1!A7 2',
        'table Sheet1!A5:C7 - A1',
        'set Sheet1!E6 =SUM(B6:C7)',
        'mode semi',
        'set Sheet1!A7 50', 'set Sheet1!A2 11', 'check',
        'calc', 'check',
        'mode auto', 'set Sheet1!A6 3', 'check',
        'mode manual', 'set Sheet1!A6 4', 'set Sheet1!A2 12', 'check',
        'calc', 'check'
    )
    'what Excel refuses' = @(
        'set Sheet1!A1 5', 'set Sheet1!A2 10',
        'set Sheet1!C11 =A1*100+A2',
        'set Sheet1!D11 1', 'set Sheet1!E11 2',
        'set Sheet1!C12 10', 'set Sheet1!C13 20',
        'table Sheet1!C11:E13 A1 A2',
        'set Sheet1!D12 3', 'clear Sheet1!D12:D13',
        'table Sheet1!C11:E13 D12 A2', 'table Sheet1!C11:E13 C11 A2', 'table Sheet1!C11:E13 D11 A2',
        'table Sheet1!C11:E13 - -', 'table Sheet1!C11:C13 A1 A2', 'table Sheet1!C11:E11 A1 A2',
        'table Sheet1!C12:E13 - A1', 'table Sheet1!D11:E13 A1 -',
        'insert Sheet1 rows 12 1', 'insert Sheet1 rows 13 1', 'delete Sheet1 rows 12 1', 'delete Sheet1 rows 13 1',
        'insert Sheet1 cols 4 1', 'insert Sheet1 cols 5 1', 'delete Sheet1 cols 5 1',
        'check',
        'insert Sheet1 rows 11 1', 'check',
        # One line at a time: after two lines inserted at once above the
        # table, Excel 16.0.20625 showed 10 in both cells of its last row
        # (120 and 220 by its own rules) and kept showing it after F9.
        'insert Sheet1 rows 1 1', 'check', 'calc', 'check', 'insert Sheet1 rows 1 1', 'check', 'calc', 'check',
        'insert Sheet1 cols 2 1', 'check', 'calc', 'check',
        'set Sheet1!A3 7', 'check',
        'delete Sheet1 rows 1 1', 'check', 'calc', 'check',
        'insert Sheet1 rows 16 1', 'insert Sheet1 cols 7 1', 'check', 'calc', 'check',
        'delete Sheet1 rows 14 2', 'check', 'calc', 'check'
    )
    'lines through the frame' = @(
        'set Sheet1!A1 5',
        'set Sheet1!D5 =A1*2', 'set Sheet1!E5 =A1*3',
        'set Sheet1!C6 1', 'set Sheet1!C7 2',
        'table Sheet1!C5:E7 - A1',
        'insert Sheet1 rows 6 1', 'check',
        'insert Sheet1 cols 4 1', 'check',
        'delete Sheet1 rows 5 1', 'check'
    )
}

function Split-Address([string] $a) { $i = $a.IndexOf('!'); $a.Substring(0, $i), $a.Substring($i + 1) }

$x = Start-OwnExcel -Seconds 600
$lines = [Collections.Generic.List[string]]::new()
try {
    $lines.Add("# Excel $($x.Version) build $($x.Build); written by tools/oracle/windows/make-data-tables.ps1")
    foreach ($name in $scenarios.Keys) {
        $wb = $x.Workbooks.Add()
        while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
        $wb.Sheets(1).Name = 'Sheet1'
        $x.Calculation = -4105
        $lines.Add("book`t$name")
        foreach ($step in $scenarios[$name]) {
            $verb, $rest = $step -split ' ', 2
            $refused = $false
            $line = $null
            try {
                switch ($verb) {
                    'sheet' {
                        $s = $wb.Sheets.Add([Type]::Missing, $wb.Sheets($wb.Sheets.Count)); $s.Name = $rest
                        $line = "sheet`t$rest"
                    }
                    'set' {
                        $addr, $input = $rest -split ' ', 2
                        $sn, $a = Split-Address $addr
                        $cell = $wb.Sheets($sn).Range($a)
                        $before = $cell.Formula
                        $typed = $input
                        if ($input -match '^"(.*)"$') { $typed = $Matches[1] }
                        $cell.Formula = $typed
                        # With alerts off Excel leaves a data table's cell as it was.
                        if ([string] $before -like '=TABLE(*' -and [string] $cell.Formula -eq [string] $before) { $refused = $true }
                        $line = "set`t$addr`t$typed"
                    }
                    'table' {
                        $addr, $row, $col = $rest -split ' '
                        $sn, $a = Split-Address $addr
                        $s = $wb.Sheets($sn)
                        $r = if ($row -eq '-') { [Type]::Missing } else { $s.Range($row) }
                        $c = if ($col -eq '-') { [Type]::Missing } else { $s.Range($col) }
                        $line = "table`t$addr`t$row`t$col"
                        [void] $s.Range($a).Table($r, $c)
                    }
                    'mode' {
                        $x.Calculation = @{ auto = -4105; semi = 2; manual = -4135 }[$rest]
                        $line = "mode`t$rest"
                    }
                    'calc' { $x.Calculate(); $line = 'calc' }
                    'clear' {
                        $sn, $a = Split-Address $rest
                        $line = "clear`t$rest"
                        [void] $wb.Sheets($sn).Range($a).ClearContents()
                    }
                    { $_ -in 'insert', 'delete' } {
                        $sn, $axis, $first, $count = $rest -split ' '
                        $s = $wb.Sheets($sn)
                        $line = "$verb`t$sn`t$axis`t$first`t$count"
                        $last = [int] $first + [int] $count - 1
                        # Assigned in each branch: as the value of an `if`, a
                        # range of several lines would come out as its lines.
                        if ($axis -eq 'rows') { $lines_ = $s.Range($s.Rows([int] $first), $s.Rows($last)) }
                        else { $lines_ = $s.Range($s.Columns([int] $first), $s.Columns($last)) }
                        if ($verb -eq 'insert') { [void] $lines_.Insert() } else { [void] $lines_.Delete() }
                    }
                    'check' {
                        $lines.Add('check')
                        foreach ($s in $wb.Sheets) {
                            $used = $s.UsedRange
                            foreach ($cell in $used.Cells) {
                                $v = $cell.Value2
                                if ($null -eq $v) { continue }
                                $a = $cell.Address($false, $false)
                                $lines.Add("expect`t$($s.Name)!$a`t$(Format-OracleValue $v)")
                                $f = [string] $cell.Formula
                                if ($f -like '=TABLE(*') { $lines.Add("tableformula`t$($s.Name)!$a`t$f") }
                            }
                        }
                    }
                }
            } catch {
                $refused = $true
                $lines.Add("# $($_.Exception.Message)")
            }
            if ($line) { $lines.Add($(if ($refused) { "refused`t$line" } else { $line })) }
        }
        $wb.Close($false)
    }
} finally { Stop-OwnExcel $x }
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
"wrote $Out ($($lines.Count) lines)"
