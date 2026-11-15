# Has Excel for Windows make rich-edit.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out): on its one sheet,
# Edits, each row has in A a cell as it was before an edit and in B the
# same cell after Excel formatted some of its characters, typed into it or
# replaced some, through Characters(start, length).Font and .Insert, which
# is what Excel's cell editor does with a selection:
#   1  Hello world          "Hello" bold
#   2  Hello world, bold    "Hello" not bold
#   3  E = mc2 red          "2" superscript; "red" Arial 14, red, italic,
#                           underlined, struck through
#   4  abc                  all of it bold
#   5  Hello world, Hello   "XY" typed after "He", "!" after "HeXYllo"
#      bold
#   6  Hello world, Hello   "Hello" not bold
#      bold
#   7  123                  "1" bold
#   8  H2O                  "2" subscript
#   9  Hello world, Hello   "Bye" typed over "Hello"
#      bold
#  10  Hello world          "world" 16 points and blue
#  11  Hello world, world   ">" typed at the start
#      bold
# and prints, for each B, each run's text and font as Excel reads them.
# Scrub it with scrub.py before committing. PowerShell 7 and a
# desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
try {
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $s = $wb.Sheets(1)
    $s.Name = 'Edits'
    $s.Columns('A:B').ColumnWidth = 20

    # Each case: the value, how both cells start, and the edit made to B.
    $cases = @(
        @('Hello world', {}, { param($c) $c.Characters(1, 5).Font.Bold = $true }),
        @('Hello world', { param($c) $c.Font.Bold = $true },
            { param($c) $c.Characters(1, 5).Font.Bold = $false }),
        @('E = mc2 red', {}, {
                param($c)
                $c.Characters(7, 1).Font.Superscript = $true
                $f = $c.Characters(9, 3).Font
                $f.Name = 'Arial'; $f.Size = 14; $f.Color = 255
                $f.Italic = $true; $f.Underline = 2; $f.Strikethrough = $true
            }),
        @('abc', {}, { param($c) $c.Characters(1, 3).Font.Bold = $true }),
        @('Hello world', { param($c) $c.Characters(1, 5).Font.Bold = $true }, {
                param($c)
                $c.Characters(3, 0).Insert('XY') | Out-Null
                $c.Characters(8, 0).Insert('!') | Out-Null
            }),
        @('Hello world', { param($c) $c.Characters(1, 5).Font.Bold = $true },
            { param($c) $c.Characters(1, 5).Font.Bold = $false }),
        @('123', {}, { param($c) $c.Characters(1, 1).Font.Bold = $true }),
        @('H2O', {}, { param($c) $c.Characters(2, 1).Font.Subscript = $true }),
        @('Hello world', { param($c) $c.Characters(1, 5).Font.Bold = $true },
            { param($c) $c.Characters(1, 5).Insert('Bye') | Out-Null }),
        @('Hello world', {}, {
                param($c)
                $f = $c.Characters(7, 5).Font
                $f.Size = 16; $f.Color = 0xC07000
            }),
        @('Hello world', { param($c) $c.Characters(7, 5).Font.Bold = $true },
            { param($c) $c.Characters(1, 0).Insert('>') | Out-Null })
    )
    $row = 1
    foreach ($case in $cases) {
        foreach ($col in 'A', 'B') {
            $c = $s.Range("$col$row")
            # As typed: 123 is a number.
            $c.Formula = [string]$case[0]
            & $case[1] $c
        }
        & $case[2] $s.Range("B$row")
        $row++
    }
    $wb.SaveAs("$Out\rich-edit.xlsx", 51)

    for ($r = 1; $r -lt $row; $r++) {
        $c = $s.Range("B$r")
        $t = [string]$c.Text
        $runs = @(); $start = 1; $prev = $null
        for ($i = 1; $i -le $t.Length + 1; $i++) {
            $key = $null
            if ($i -le $t.Length) {
                $f = $c.Characters($i, 1).Font
                $key = '{0} {1} b={2} i={3} u={4} s={5} c={6:X6} sup={7} sub={8}' -f $f.Name,
                $f.Size, $f.Bold, $f.Italic, $f.Underline, $f.Strikethrough, [int]$f.Color,
                $f.Superscript, $f.Subscript
            }
            if ($null -ne $prev -and $key -ne $prev) {
                $runs += "'$($t.Substring($start - 1, $i - $start))' $prev"
                $start = $i
            }
            $prev = $key
        }
        "B$r " + ($runs -join ' | ')
    }
    $wb.Close($false)
    "rich-edit.xlsx"
} finally {
    $x.Quit()
    [System.Runtime.InteropServices.Marshal]::ReleaseComObject($x) | Out-Null
}
