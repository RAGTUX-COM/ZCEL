# The order Excel sorts characters and texts in, for
# crates/zcel_core/src/collation.txt and collation_tests.txt.
#
#   pwsh tools/oracle/windows/text-order.ps1 -Out <folder>
#
# chars.tsv gets each character by its place, with what Excel says of it
# beside the one before: the same, the same letter, less; and whether it is
# passed over between two letters. text-order.py makes the table of it.
# With texts.txt in the folder, a text a line with \n and \t for a line
# break and a tab, texts.tsv gets them in order, with = before those Excel
# takes for the same as the one before.
param([Parameter(Mandatory)] [string] $Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 1700
try {
    $codes = foreach ($r in @(0x20, 0x7E), @(0xA0, 0x7FF), @(0x900, 0x97F), @(0xE00, 0xE7F), @(0x1E00, 0x1FFF),
        @(0x2010, 0x2027), @(0x2030, 0x205E), @(0x2070, 0x209C), @(0x20A0, 0x20BF), @(0x2100, 0x22FF),
        @(0x2500, 0x26FF), @(0x3000, 0x30FF), @(0xFF01, 0xFFEE)) { $r[0]..$r[1] }
    $codes = @($codes | Where-Object { [Globalization.CharUnicodeInfo]::GetUnicodeCategory([char]$_) -ne 'OtherNotAssigned' })
    $n = $codes.Count
    $wb = $x.Workbooks.Add()
    $s = $wb.Worksheets.Item(1)
    $x.Calculation = -4135
    $cells = [Array]::CreateInstance([object], $n, 1)
    for ($i = 0; $i -lt $n; $i++) { $cells[$i, 0] = $codes[$i] }
    $s.Range("A1:A$n").Value2 = $cells
    $s.Range('B1').Formula2 = "=SORTBY(A1:A$n,UNICHAR(A1:A$n))"
    $s.Range("C1:C$n").Formula2 = '=UNICHAR(B1)'
    $s.Range("D1:D$n").Formula2 = '=C1=""'
    $s.Range("E2:E$n").Formula2 = '=C1=C2'
    $s.Range("F2:F$n").Formula2 = '=(C2&"a")<(C1&"b")'
    $s.Range("G2:G$n").Formula2 = '=C1<C2'
    $s.Range("H1:H$n").Formula2 = '=("a"&C1&"b")<"ac"'
    $s.Range("I1:I$n").Formula2 = '=("a"&C1&"c")>"ab"'
    $s.Range("J1:J$n").Formula2 = '=("a"&C1&"b")="ab"'
    $x.Calculate()
    $v = $s.Range("A1:J$n").Value2
    $lines = foreach ($i in 1..$n) { (@(2, 4, 5, 6, 7, 8, 9, 10) | ForEach-Object { "$($v[$i, $_])" }) -join "`t" }
    [IO.File]::WriteAllLines("$Out\chars.tsv", [string[]]$lines)
    if (Test-Path "$Out\texts.txt") {
        $texts = @([IO.File]::ReadAllLines("$Out\texts.txt") | ForEach-Object { $_.Replace('\n', "`n").Replace('\t', "`t") })
        $n = $texts.Count
        $s = $wb.Worksheets.Add()
        $cells = [Array]::CreateInstance([object], $n, 1)
        for ($i = 0; $i -lt $n; $i++) { $cells[$i, 0] = $texts[$i] }
        $s.Range("A1:A$n").NumberFormat = '@'
        $s.Range("A1:A$n").Value2 = $cells
        [void]$s.Range("A1:A$n").Sort($s.Range('A1'), 1, [Type]::Missing, [Type]::Missing, 1, [Type]::Missing, 1, 2)
        $s.Range("B2:B$n").Formula2 = '=A1=A2'
        $x.Calculate()
        $v = $s.Range("A1:B$n").Value2
        $lines = foreach ($i in 1..$n) { "$(if ($v[$i, 2] -eq $true) { '=' } else { '<' })$($v[$i, 1])".Replace("`n", '\n').Replace("`t", '\t') }
        [IO.File]::WriteAllLines("$Out\texts.tsv", [string[]]$lines)
    }
    $wb.Close($false)
} finally { Stop-OwnExcel $x }
