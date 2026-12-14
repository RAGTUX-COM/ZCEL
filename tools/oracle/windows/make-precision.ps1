# Has Excel for Windows store numbers with "Set precision as displayed"
# (Workbook.PrecisionAsDisplayed, `fullPrecision="0"` in a file) and
# records what it stored in
# crates/zcel_core/tests/excel-oracle/precision.txt, which the test
# `precision_as_displayed_matches_excel`
# (crates/zcel_core/tests/excel_calc.rs) reads.
#
#     pwsh tools/oracle/windows/make-precision.ps1
#
# For each number format and each number, three cells of a row: the
# number typed before the setting is turned on, the number typed after,
# and a formula giving the number (`=x+0`), all with the format. A line is
#
#     format <tab> number <tab> typed before <tab> typed after <tab> formula's value
#
# and at the end, under `chain`, a sheet of formulas reading rounded
# cells, as `cell <tab> format <tab> input <tab> value` lines, the format
# being the one the cell ended with.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\excel-oracle\precision.txt"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

$formats = @(
    'General', '0', '0.0', '0.00', '0.000000', '#,##0', '#,##0.00', '#', '#.#', '#.##', '?.??', '000.0',
    '0%', '0.00%', '0.0E+00', '0.00E+00', '##0.0E+0', '0E+0',
    '# ?/?', '# ??/??', '# ?/8', '?/?',
    '0,', '0.0,', '0.00,,', '#,##0,',
    '$#,##0.00', '$#,##0.00_);($#,##0.00)', '_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)',
    '0.0;-0.000', '0.0;-0.000;0;@', '[Red]0.0', '[>100]0;0.00', '[<0]0.0;[>1000]0;0.000',
    '"x"0.0"y"', '0.0" units"', '0.0 "1.23"', '\$0.00', '0.0_)', '0.0*-', '00-00', '0.0.0', '0"."00',
    '@', 'm/d/yyyy', 'h:mm', 'h:mm:ss', 'm/d/yyyy h:mm', '[h]:mm', 'mm:ss.0', 'yyyy', 'd'
)
$numbers = @(1234.56789, -1234.56789, 0.000123456, 2.5, -2.5, 0.125, 0.5, 1.005, 123456789.123456, 0.3333333333333333, 99.995, 45000.6789, 0.0449, -0.05, 1E+20, 1.23456789E-07)

function Text($v) { Format-OracleValue $v }

$x = Start-OwnExcel -Seconds 600
$lines = [Collections.Generic.List[string]]::new()
try {
    $lines.Add("# Excel $($x.Version) build $($x.Build); written by tools/oracle/windows/make-precision.ps1")
    $wb = $x.Workbooks.Add()
    $s = $wb.Sheets(1)
    $row = 0
    $plan = foreach ($f in $formats) { foreach ($n in $numbers) { $row++; , @($row, $f, $n) } }
    foreach ($p in $plan) {
        $r = $p[0]
        $s.Range("A${r}:C${r}").NumberFormat = $p[1]
        $s.Cells($r, 1).Value2 = [double] $p[2]
    }
    $wb.PrecisionAsDisplayed = $true
    foreach ($p in $plan) {
        $r = $p[0]
        $s.Cells($r, 2).Value2 = [double] $p[2]
        $s.Cells($r, 3).Formula = '=' + ([double] $p[2]).ToString('R', [Globalization.CultureInfo]::InvariantCulture) + '+0'
    }
    $x.Calculate()
    foreach ($p in $plan) {
        $r = $p[0]
        $n = ([double] $p[2]).ToString('R', [Globalization.CultureInfo]::InvariantCulture)
        $lines.Add("$($p[1])`t$n`t$(Text $s.Cells($r, 1).Value2)`t$(Text $s.Cells($r, 2).Value2)`t$(Text $s.Cells($r, 3).Value2)")
    }
    $lines.Add('chain')
    $c = $wb.Sheets.Add()
    $chain = @(
        @('A1', '0.0', '1.24'), @('A2', '0.0', '1.24'), @('A3', '0.0', '=A1+A2'), @('A4', 'General', '=A1+A2'), @('A5', '0', '=A3*10'),
        @('B1', '0.00', '=1/3'), @('B2', 'General', '=B1*3'), @('B3', '0%', '=B1'), @('B4', 'General', '=B3*3'),
        @('C1', '0.00', '=2/3'), @('C2', '0.0', '=C1'), @('C3', '0', '=C2'), @('C4', 'General', '=C1+C2+C3'),
        @('D1', 'General', '=SUM(A1:A3)'), @('D2', '0', '=AVERAGE(B1,C1)'), @('D3', 'General', '=D2+0.4'),
        @('E1', '0.0', '=IF(TRUE,"1.26",0)'), @('E2', '0.0', '=1.26>1.2'), @('E3', '0.0', '={1.26,2.34}'), @('F4', 'General', '=E3+F3')
    )
    foreach ($e in $chain) { $c.Range($e[0]).NumberFormat = $e[1] }
    $c.Range('F3').NumberFormat = '0.0'
    foreach ($e in $chain) { $c.Range($e[0]).Formula2 = $e[2] }
    $x.Calculate()
    # The format is read back: Excel gives a formula typed into a General
    # cell the format of the cells it reads.
    foreach ($e in $chain) { $lines.Add("$($e[0])`t$($c.Range($e[0]).NumberFormat)`t$($e[2])`t$(Text $c.Range($e[0]).Value2)") }
    $lines.Add("F3`t0.0`t`t$(Text $c.Range('F3').Value2)")
} finally { Stop-OwnExcel $x }
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
"wrote $Out ($($lines.Count) lines)"
