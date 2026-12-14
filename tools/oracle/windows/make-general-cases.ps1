# Has Excel turn numbers into text in each place the General format does
# it, and writes the results where zcel_core's tests read them:
#
#   pwsh tools/oracle/windows/make-general-cases.ps1
#
# The numbers are made here: every power of ten from 1E-320 to 1E+308
# under a few digit strings, and the powers from 1E-22 to 1E+22 under
# digit strings of 1 to 17 significant digits, some of them placed to
# round at the fifteenth, with the negatives of a part of them. Each is
# put into a cell as the double it is (Range.Value2 takes a double
# whole), in the General format.
#
# The results go to crates/zcel_core/src/entry/oracle/general.txt: a `W`
# line with the column widths asked for, in characters, and a `G` line
# for each number, its fields separated by tabs:
#
#   1  the number, in the shortest form that reads back to the same double
#   2  number&""
#   3  TEXT(number,"General")
#   4  what the formula bar shows for the cell (Range.Formula)
#   5  TEXT(number,"@")
#   6  the number as a field of the sheet saved as CSV, the column at its
#      default width
#   7… what the cell shows (Range.Text) at each width of the `W` line
#
# The script also counts, and prints, where CONCAT, LEFT and VALUETOTEXT
# differ from number&"", and where a CSV field differs from what the
# cell shows at the same width.
#
# The Excel is our own, hidden, and is closed by its process id, taken
# from its window handle when it is made.
param(
    [string] $Out = (Join-Path $PSScriptRoot '..\..\..\crates\zcel_core\src\entry\oracle\general.txt')
)
$ErrorActionPreference = 'Stop'
$Out = [IO.Path]::GetFullPath($Out)
$inv = [Globalization.CultureInfo]::InvariantCulture

Add-Type -Namespace GeneralCases -Name User32 -MemberDefinition '
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);'

# The numbers.
$digits = [Collections.Generic.List[string]]::new()
$run = '12345678901234567'
$nines = '99999999999999999'
foreach ($k in 1..17) {
    $digits.Add($run.Substring(0, $k))
    $digits.Add($nines.Substring(0, $k))
}
foreach ($d in '15', '5', '1234567890123454', '1234567890123455', '1234567890123456',
        '12345678901234549', '12345678901234551', '9999999999999994', '9999999999999995',
        '99999999999999949', '1000000000000001', '10000000000000002', '10000000000000009',
        '100000000000001', '1000000000000005', '1000000000000004', '19999999999999996',
        '29999999999999996', '4999999999999995', '4999999999999994', '1005', '10005', '100005',
        '1000005', '10000005', '100000005', '1000000005', '10000000005', '100000000005',
        '12345678905', '123456789015', '1234567895', '9999999995', '99999999995', '999999999995') {
    $digits.Add($d)
}
$seen = [Collections.Generic.HashSet[double]]::new()
$numbers = [Collections.Generic.List[double]]::new()
function Number([string] $d, [int] $exp, [bool] $negative) {
    # `d` with a point after its first digit, times ten to the `exp`.
    $text = $d.Substring(0, 1) + '.' + $d.Substring(1) + '0E' + $exp
    $n = [double]::Parse($text, $inv)
    if ($negative) { $n = -$n }
    if ([double]::IsInfinity($n)) { return }
    if ($seen.Add($n)) { $numbers.Add($n) }
}
$numbers.Add(0); [void]$seen.Add(0)
foreach ($exp in -320..308) {
    foreach ($d in '1', '15', '123456789012345', '999999999999999', '12345678901234567') {
        Number $d $exp $false
    }
    if ($exp % 7 -eq 0) { Number '15' $exp $true; Number '123456789012345' $exp $true }
}
foreach ($exp in -22..22) {
    foreach ($d in $digits) {
        Number $d $exp $false
        if ($d.Length % 3 -eq 0 -or $exp -in -10, -9, -5, -1, 0, 9, 10, 11, 14, 15) { Number $d $exp $true }
    }
}
"$($numbers.Count) numbers"

[double[]] $widths = 3, 4, 5, 6, 7, 8, 8.43, 9, 10, 11, 12, 13, 14, 20, 30

$x = New-Object -ComObject Excel.Application
$x.Visible = $false
$x.DisplayAlerts = $false
$ExcelPid = [uint32]0
[GeneralCases.User32]::GetWindowThreadProcessId([IntPtr]$x.Hwnd, [ref]$ExcelPid) | Out-Null
$csv = Join-Path ([IO.Path]::GetTempPath()) "zcel-general-$PID.csv"
$other = Join-Path ([IO.Path]::GetTempPath()) "zcel-general-$PID-other.csv"
try {
    $wb = $x.Workbooks.Add()
    $ws = $wb.Worksheets.Item(1)
    $n = $numbers.Count
    $cells = New-Object 'object[,]' $n, 1
    for ($i = 0; $i -lt $n; $i++) { $cells[$i, 0] = $numbers[$i] }
    $ws.Range("A1:A$n").Value2 = $cells
    # What Excel kept: it holds no number below the smallest normal one.
    $kept = $ws.Range("A1:A$n").Value2
    $bar = $ws.Range("A1:A$n").Formula

    $formulas = '=A1&""', '=TEXT(A1,"General")', '=CONCAT(A1)', '=LEFT(A1,400)', '=VALUETOTEXT(A1)', '=TEXT(A1,"@")'
    $texts = foreach ($k in 0..5) {
        $col = [char]([int][char]'C' + $k)
        $ws.Range("${col}1:${col}$n").Formula2 = $formulas[$k]
        , $ws.Range("${col}1:${col}$n").Value2
    }
    foreach ($k in 2..5) {
        $differ = 0
        for ($i = 1; $i -le $n; $i++) {
            if ($texts[$k][$i, 1] -cne $texts[0][$i, 1]) {
                $differ++
                if ($differ -le 5) { "  $($formulas[$k]) of $($kept[$i, 1].ToString('R', $inv)): $($texts[$k][$i, 1]) against $($texts[0][$i, 1])" }
            }
        }
        "$differ results of $($formulas[$k]) differ from &`"`""
    }
    $ws.Range("C1:H$n").Clear() | Out-Null

    # What the cell shows at each width, and what a CSV file gets.
    $shown = New-Object 'string[,]' $n, $widths.Count
    $csvDefault = $null
    $csvDiffers = 0
    for ($w = 0; $w -lt $widths.Count; $w++) {
        $ws.Columns.Item(1).ColumnWidth = $widths[$w]
        for ($i = 1; $i -le $n; $i++) { $shown[($i - 1), $w] = $ws.Cells.Item($i, 1).Text }
        # Excel holds the file it saved last, so a second one is saved
        # to let go of the first.
        $wb.SaveAs($csv, 6)
        $wb.SaveAs($other, 6)
        $lines = [IO.File]::ReadAllLines($csv)
        if ($widths[$w] -eq 8.43) { $csvDefault = $lines }
        if ($w -eq 0) { $csvFirst = $lines } else {
            $moved = 0
            for ($i = 0; $i -lt $n; $i++) { if ($lines[$i] -cne $csvFirst[$i]) { $moved++ } }
            "$moved CSV fields at width $($widths[$w]) differ from those at width $($widths[0])"
        }
        for ($i = 0; $i -lt $n; $i++) {
            if ($lines[$i] -cne $shown[$i, $w]) {
                $csvDiffers++
                if ($csvDiffers -le 10) { "  CSV at width $($widths[$w]) of $($kept[($i + 1), 1].ToString('R', $inv)): $($lines[$i]) against $($shown[$i, $w])" }
            }
        }
        "width $($widths[$w]) read"
    }
    "$csvDiffers CSV fields differ from what the cell shows"

    $result = [Collections.Generic.List[string]]::new()
    $result.Add("W`t" + (($widths | ForEach-Object { $_.ToString($inv) }) -join "`t"))
    # Excel keeps no number below the smallest normal one, so many of the
    # smallest came back as zero: each number it kept is written once.
    $written = [Collections.Generic.HashSet[double]]::new()
    for ($i = 1; $i -le $n; $i++) {
        if (-not $written.Add($kept[$i, 1])) { continue }
        $row = @($kept[$i, 1].ToString('R', $inv), $texts[0][$i, 1], $texts[1][$i, 1], $bar[$i, 1], $texts[5][$i, 1], $csvDefault[$i - 1])
        $row += 0..($widths.Count - 1) | ForEach-Object { $shown[($i - 1), $_] }
        $result.Add("G`t" + ($row -join "`t"))
    }
    [IO.File]::WriteAllText($Out, (($result -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
    "wrote $($written.Count) numbers to $Out"
    $wb.Close($false)
} finally {
    try { $x.Quit() } catch {}
    Start-Sleep -Milliseconds 500
    if ($ExcelPid -ne 0) {
        Stop-Process -Id $ExcelPid -Force -ErrorAction SilentlyContinue
    }
    Remove-Item $csv, $other -ErrorAction SilentlyContinue
}
