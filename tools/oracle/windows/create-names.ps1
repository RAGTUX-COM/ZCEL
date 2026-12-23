# The names Excel's Create from Selection makes: `Range.CreateNames` run
# over COM on labels of many kinds and on blocks of several shapes.
#
#     pwsh tools/oracle/windows/create-names.ps1
#
# writes crates/zcel_core/tests/oracle/create-names.txt, in two parts:
#   label | <what is typed into A1> => <the name made for A2>
#       (`-` where no name is made, `refused` where Excel raises an
#       error; a long label is written `xxx * 85`, its first three
#       characters and how many times they come, and a long name
#       `xxxxxx... of 255`, its start and its length)
#   block | <cell=input ...> | <range> | <sides> => <name=refers to ...>
#       (the sides are of t, l, b, r; `guess` leaves them to Excel, as
#       the dialog's first ticks are)
# `crates/zcel/src/state/create_names.rs` makes the same names in zcel
# and compares. It needs a desktop Excel, which stays hidden, and it
# closes only the Excel it started.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\create-names.txt"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)

$labels = @(
    'Sales', 'Total Sales', 'total  sales', ' Sales ', 'Sales-2024', 'Sales/Costs', 'a.b', 'a_b', 'a\b', 'a?b',
    '2024', '2024 Sales', '1st', '3.5', '-4', '1e3', '50%', '$5', "'2024", "'007",
    'A1', 'a1', 'XFD1', 'XFE1', 'AAAA1', 'A1048577', 'Q1', 'Q4 2024', 'R1C1', 'R', 'C', 'r', 'c', 'RC', 'R2', 'C3', 'R1C',
    'TRUE', 'true', 'FALSE', "'TRUE", '=1+1', '="x"&"y"', '=NA()', '#N/A', '1/2/2024', '12:30',
    'Ünits', 'Größe', 'naïve café', '日本', 'π', 'x²', '€uro', '£', 'Tax (net)', 'Tax & Duty', 'A+B', 'A=B', 'A<B', 'A,B',
    'A;B', 'A:B', 'A!B', 'A"B', "A'B", 'A#B', 'A@B', 'A~B', 'A`B', 'A^B', 'A*B', 'A|B', 'A{B}', 'A[B]',
    '_x', '\x', '.x', '?x', '-x', '(x)', '%', '!', '_', '\', '.', '?', '__', 'x.', 'x?',
    'Criteria', 'SUM', 'Sum', 'IF', 'ab cd ef', "two`nlines", "tab`there",
    '1/2/2024 12:30', '2-Jan', 'Jan-24', "'1/2", "'FALSE", '£x', 'x£', '€', '¥', '§', '©x', '°C', '½', 'x½', '№', 'µ', 'ª',
    'R1048577', 'R1048576', 'C16385', 'C16384', 'RC1', 'R1C1x', 'r2c2', 'A1:B2', 'AB12', '$A$1', 'R[1]C[1]', 'RR', 'CC', 'R_', 'XFD1048576', 'A0', 'A01', 'IV65536', 'IW1',
    '_1', '_A1', 'A1_', '1', "'1", "'1.5", "'-1", "' x", "'x ", 'x_', '_x_', 'x__', 'x ', 'x-', 'x--', '--x', 'x - y', '- -', 'a  -  b',
    "'", "''", ' ', '=""', '="North"', '=T(1)',
    'R2x', 'C3PO', 'R2D2', 'RC1x', 'R1Cx', 'Rx', 'R2_', 'C3_', 'R1C_', 'R1_C1', 'RC_', 'R0', 'C0', 'R0C0', 'R01', 'r', 'R1048577C1', 'R1C16385',
    'A1x', 'A1.', 'true_', 'TRUEx', '\\', '\.', '\_', '\1', '_\x', 'x\', '²', '٣', '_.', '..', '?.', 'a b_', '_ a', 'a _', '1_', '_ _',
    ('xxx' * 85), ('xxx' * 86), ('ab ' * 100)
)
$blocks = @(
    # setup; range; sides
    @('A1=North B1=South A2=1 B2=2 A3=3 B3=4', 'A1:B3', 't'),
    @('A1=North B1=South A2=1 B2=2 A3=3 B3=4', 'A1:B3', 'b'),
    @('A1=North B1=South A2=1 B2=2 A3=3 B3=4', 'A1:B3', 'l'),
    @('A1=North B1=South A2=1 B2=2 A3=3 B3=4', 'A1:B3', 'r'),
    @('A1=Region B1=Q1 C1=Q2 A2=North B2=1 C2=2 A3=South B3=3 C3=4', 'A1:C3', 'tl'),
    @('A1=Region B1=Q1 C1=Q2 A2=North B2=1 C2=2 A3=South B3=3 C3=4', 'A1:C3', 'tlbr'),
    @('A1=Region B1=Q1 C1=Q2 A2=North B2=1 C2=2 A3=South B3=3 C3=4', 'A1:C3', 'br'),
    @('A1=Region B1=Q1 C1=Q2 A2=North B2=1 C2=2 A3=South B3=3 C3=4', 'A1:C3', 'tb'),
    @('A1=Region B1=Q1 C1=Q2 A2=North B2=1 C2=2 A3=South B3=3 C3=4', 'A1:C3', 'lr'),
    @('A1=Region B1=Q1 C1=Q2 A2=North B2=1 C2=2 A3=South B3=3 C3=4', 'A1:C3', 'guess'),
    @('B1=Q1 C1=Q2 A2=North B2=1 C2=2 A3=South B3=3 C3=4', 'A1:C3', 'tl'),
    @('B1=Q1 C1=Q2 A2=North B2=1 C2=2 A3=South B3=3 C3=4', 'A1:C3', 'guess'),
    @('A1=North B1=South A2=1 B2=2 A3=3 B3=4', 'A1:B3', 'guess'),
    @('A1=North B1=1 C1=2 A2=South B2=3 C2=4', 'A1:C2', 'guess'),
    @('A1=1 B1=2 A2=3 B2=4 A3=North B3=South', 'A1:B3', 'guess'),
    @('A1=1 B1=2 C1=North A2=3 B2=4 C2=South', 'A1:C2', 'guess'),
    @('A1=1 B1=2 A2=3 B2=4', 'A1:B2', 'guess'),
    @('A1=x B1=y A2=z B2=w', 'A1:B2', 'guess'),
    @('A1=North A2=1', 'A1:A2', 'guess'),
    @('A1=North B1=1', 'A1:B1', 'guess'),
    @('A1=North', 'A1', 'guess'),
    @('A1=North', 'A1', 't'),
    @('A1=North B1=South', 'A1:B1', 't'),
    @('A1=North A2=South', 'A1:A2', 'l'),
    @('A1=North B1=North A2=1 B2=2', 'A1:B2', 't'),
    @('A1=North B1=north A2=1 B2=2', 'A1:B2', 't'),
    @('A1=North C1=South A2=1 B2=2 C2=3', 'A1:C2', 't'),
    @('A1=North B1=5 C1=South A2=1 B2=2 C2=3', 'A1:C2', 't'),
    @('A1=Total Sales B1=Net-Net A2=1 B2=2 A3=3', 'A1:B5', 't'),
    @('B2=North C2=South B3=1 C3=2 B4=3 C4=4', 'B2:C4', 't'),
    @('B2=Region C2=Q1 B3=North C3=1 B4=South C4=2', 'B2:C4', 'tl'),
    @('A1=North A2=1 A3=2', 'A:A', 't'),
    @('A1=North B1=1 C1=2', '1:1', 'l'),
    @('A1=North B1=South A2=1 B2=2', 'A1:B2,D1:D2', 't'),
    @('A1=Region B1=Q1 A2=North B2=1 A3=North B3=2', 'A1:B3', 'l'),
    @('A1=Q1 B1=Q1 A2=Q1 B2=7', 'A1:B2', 'tl'),
    @('A1=North B1=South A2=1 B2=2 D1=East D2=4', 'A1:B2,D1:D2', 't'),
    @('A1=North B1=1 A2=2 B2=3', 'A1:B2', 'guess'),
    @('A1=North B1=South A2=East B2=1', 'A1:B2', 'guess'),
    @('A1=1 B1=South A2=East B2=2', 'A1:B2', 'guess'),
    @('A1=1 B1=South A2=2 B2=3', 'A1:B2', 'guess'),
    @('A1=1 B1=2 A2=East B2=3', 'A1:B2', 'guess'),
    @('A1=1 B1=2 A2=3 B2=East', 'A1:B2', 'guess'),
    @('A1=1 B1=2 A2=East B2=West', 'A1:B2', 'guess'),
    @('A1=1 B1=East A2=2 B2=West', 'A1:B2', 'guess'),
    @('A1=a B1=b C1=c A2=d B2=e C2=f A3=g B3=h C3=i', 'A1:C3', 'guess'),
    @('A1=a B1=b C1=c A2=1 B2=2 C2=3 A3=g B3=h C3=i', 'A1:C3', 'guess'),
    @('A1=a B1=1 C1=c A2=d B2=2 C2=f A3=g B3=3 C3=i', 'A1:C3', 'guess'),
    @('A1=1 B1=b C1=c A2=d B2=2 C2=3 A3=g B3=4 C3=5', 'A1:C3', 'guess'),
    @('A1=1 B1=2 C1=3 A2=4 B2=5 C2=f A3=6 B3=h C3=7', 'A1:C3', 'guess'),
    @('A1=a B1=5 C1=6 A2=1 B2=2 C2=3 A3=4 B3=7 C3=8', 'A1:C3', 'guess'),
    @('A1=1 B1=b C1=6 A2=1 B2=2 C2=3 A3=4 B3=7 C3=8', 'A1:C3', 'guess'),
    @('A1=1 B1=5 C1=6 A2=d B2=2 C2=3 A3=4 B3=7 C3=8', 'A1:C3', 'guess'),
    @('B1=b C1=c A2=1 B2=2 C2=3 A3=4 B3=7 C3=8', 'A1:C3', 'guess'),
    @('A2=1 B2=2 C2=3 A3=4 B3=7 C3=8', 'A1:C3', 'guess'),
    @('A1=1/2/2024 B1=1/3/2024 A2=1 B2=2', 'A1:B2', 'guess'),
    @('A1=North B1=South A2=East B2=West A3=1 B3=2', 'A1:B3', 'guess'),
    @('A1=North B1=South', 'A1:B1', 'guess'),
    @('A1=North A2=South', 'A1:A2', 'guess'),
    @('A1=1 A2=South', 'A1:A2', 'guess'),
    @('A1=1 B1=South', 'A1:B1', 'guess'),
    @('A1=North B1=South A2=1 B2=2', 'A1:B2', 'tb'),
    @('A1=North B1=South A2=1 B2=2', 'A1:B2', 'lr'),
    @('A1=North B1=South C1=East A2=1 B2=2 C2=3', 'A1:C2', 'lr'),
    @('A1=North B1=South A2=1 B2=2 A3=x B3=y', 'A1:B3', 'tb')
)

function Names-Of($book) {
    $made = @()
    foreach ($n in @($book.Names)) { $made += ($n.Name + $n.RefersTo) }
    ($made | Sort-Object) -join ' '
}
function Clear-Names($book) { foreach ($n in @($book.Names)) { $n.Delete() } }

$x = Start-OwnExcel -Seconds 600
try {
    $book = $x.Workbooks.Add()
    $s = $book.Worksheets(1)
    $s.Name = 'Sheet1'
    $lines = @("# Written by tools/oracle/windows/create-names.ps1 from Excel $($x.Version) build $($x.Build).")
    foreach ($label in $labels) {
        $s.Cells.Clear() | Out-Null
        Clear-Names $book
        $s.Range('A1').Formula = $label
        $s.Range('A2').Value2 = 1
        try {
            $s.Range('A1:A2').CreateNames($true, $false, $false, $false) | Out-Null
            $names = @($book.Names)
            $result = if ($names.Count) { ($names | ForEach-Object { $_.Name }) -join ' ' } else { '-' }
            if ($result.Length -gt 60) { $result = "$($result.Substring(0, 6))... of $($result.Length)" }
        } catch { $result = 'refused' }
        $shown = $label.Replace("`n", '\n').Replace("`t", '\t')
        if ($shown.Length -gt 60) { $shown = "$($shown.Substring(0, 3)) * $($shown.Length / 3)" }
        $lines += "label | $shown => $result"
    }
    foreach ($block in $blocks) {
        $setup, $range, $sides = $block
        $s.Cells.Clear() | Out-Null
        Clear-Names $book
        foreach ($pair in ($setup -split ' (?=[A-Z]+[0-9]+=)')) {
            $cell, $input = $pair -split '=', 2
            $s.Range($cell).Formula = $input
        }
        try {
            if ($sides -eq 'guess') {
                $s.Range($range).CreateNames() | Out-Null
            } else {
                $s.Range($range).CreateNames($sides.Contains('t'), $sides.Contains('l'), $sides.Contains('b'), $sides.Contains('r')) | Out-Null
            }
            $result = Names-Of $book
            if ($result -eq '') { $result = '-' }
        } catch { $result = 'refused' }
        $lines += "block | $setup | $range | $sides => $result"
    }
    $book.Saved = $true
    [IO.File]::WriteAllLines($Out, $lines)
    "wrote $Out ($($lines.Count - 1) cases)"
} finally { Stop-OwnExcel $x }
