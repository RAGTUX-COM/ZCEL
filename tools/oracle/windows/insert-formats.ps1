# The formats Excel gives the cells Insert Cells makes: `Range.Insert`
# run over COM on a sheet whose A1:E6 holds numbers and whose B2, C2, A3,
# A4, B3, C4 and D3 are formatted (see `Setup` below).
#
#     pwsh tools/oracle/windows/insert-formats.ps1
#
# writes crates/zcel_core/tests/oracle/insert-formats.txt, a case a line:
#   down B3:C4 => B3=bold,fill FFFF00,0.00 C3=italic,fill 00FF00,center ...
# for each cell inserted, in this order and only when it is so: bold,
# italic, the fill as RRGGBB, the number format unless General, center,
# unlocked, and `borders` with those of its left, bottom and right sides
# that have a line (its top is the bottom of the cell above, which B2
# has). A cell with none of them is `plain`.
# `crates/zcel/src/state/shift.rs` inserts the same cells in zcel and
# compares. It needs a desktop Excel, which stays hidden, and it closes
# only the Excel it started.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\insert-formats.txt"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)

function Setup($book) {
    $s = $book.Worksheets.Add()
    for ($r = 1; $r -le 6; $r++) { for ($c = 1; $c -le 5; $c++) { $s.Cells($r, $c).Value2 = $r * 10 + $c } }
    $b2 = $s.Range('B2'); $b2.Font.Bold = $true; $b2.Interior.Color = 0x00FFFF; $b2.NumberFormat = '0.00'
    $b2.Borders(9).LineStyle = 1; $b2.Borders(10).LineStyle = 1
    $c2 = $s.Range('C2'); $c2.Font.Italic = $true; $c2.Interior.Color = 0x00FF00; $c2.HorizontalAlignment = -4108
    $s.Range('A3').Interior.Color = 0x0000FF; $s.Range('A3').NumberFormat = '0%'
    $s.Range('A4').Interior.Color = 0xFF0000; $s.Range('A4').Locked = $false
    $s.Range('B3').Interior.Color = 0xFF00FF; $s.Range('C4').Interior.Color = 0xFFFF00; $s.Range('D3').Interior.Color = 0x000080
    $s
}
function Format-Of($c) {
    $parts = @()
    if ($c.Font.Bold) { $parts += 'bold' }
    if ($c.Font.Italic) { $parts += 'italic' }
    if ($c.Interior.ColorIndex -ne -4142) {
        $bgr = [int] $c.Interior.Color
        $parts += 'fill {0:X2}{1:X2}{2:X2}' -f ($bgr -band 0xFF), (($bgr -shr 8) -band 0xFF), (($bgr -shr 16) -band 0xFF)
    }
    if ($c.NumberFormat -ne 'General') { $parts += $c.NumberFormat }
    if ($c.HorizontalAlignment -eq -4108) { $parts += 'center' }
    if (-not $c.Locked) { $parts += 'unlocked' }
    $sides = @()
    foreach ($side in @(@(7, 'left'), @(9, 'bottom'), @(10, 'right'))) { if ($c.Borders($side[0]).LineStyle -ne -4142) { $sides += $side[1] } }
    if ($sides.Count) { $parts += 'borders ' + ($sides -join '+') }
    if ($parts.Count -eq 0) { $parts = @('plain') }
    "$($c.Address($false, $false))=$($parts -join ',')"
}

$down = -4121; $right = -4161
$cases = @(
    @('down', 'B3:C4'), @('right', 'B3:C4'), @('down', 'B1:C1'), @('right', 'A3:A4'), @('down', 'B3'), @('right', 'B3'),
    @('down', 'B4:C4'), @('right', 'B3:B4'), @('down', 'A3:D3'), @('right', 'C2:C5'), @('down', 'B5:C5'), @('right', 'D3:E4')
)
$x = Start-OwnExcel -Seconds 300
try {
    $book = $x.Workbooks.Add()
    $lines = @("# Written by tools/oracle/windows/insert-formats.ps1 from Excel $($x.Version) build $($x.Build).")
    foreach ($case in $cases) {
        $way, $cells = $case
        $s = Setup $book
        $s.Range($cells).Insert($(if ($way -eq 'down') { $down } else { $right })) | Out-Null
        $lines += "$way $cells => " + ((@($s.Range($cells).Cells) | ForEach-Object { Format-Of $_ }) -join ' ')
    }
    $book.Saved = $true
    [IO.File]::WriteAllLines($Out, $lines)
    "wrote $Out ($($lines.Count - 1) cases)"
} finally { Stop-OwnExcel $x }
