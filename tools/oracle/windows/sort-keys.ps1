# The orders Excel's Sort gives with the keys of its dialog's Sort On,
# Order and Options: a custom list, a font colour, a fill colour or a
# conditional format's icon on top or at the bottom, and columns sorted
# from left to right. `Sort.Apply` run over COM.
#
#     pwsh tools/oracle/windows/sort-keys.ps1
#
# writes crates/zcel_core/tests/oracle/sort-keys.txt, a case a line:
#   rows | list=High,Medium,Low asc | Low zed High _ | - => 3 1 2 4
# `rows` sorts the values down column A, `cols` along row 1 from left to
# right; then the keys in turn, ` ; ` between them (`values asc`,
# `list=a,b desc`, `font=RRGGBB top`, `fill=RRGGBB bottom`, `icon=2 top`
# for the second icon of 3 Arrows, lowest first); the values (`_` an
# empty cell); the marks (`3:FF0000` the third cell's font or fill
# colour, whichever the keys sort on, or `-`; the icon set is over all
# the cells); and after `=>` where the cells stand after the sort, each
# by its place before it. `crates/zcel/src/state/sort_keys.rs` sorts the
# same cells in zcel and compares. It needs a desktop Excel, which stays
# hidden, and it closes only the Excel it started.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\sort-keys.txt"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)

$words = 'Low zed High 5 medium _ apple HIGH TRUE Medium 1 low'
$days = 'Wed mon 3 Sunday Tue _ sun Fri Mon abc'
$numbers = '1 9 5 2 8 4 x _ 7 3 6'
$marks = '2:FF0000 5:FF0000 3:0000FF 7:0000FF 9:000000'
$cases = @(
    @('rows', 'values asc', $words, '-'),
    @('rows', 'list=High,Medium,Low asc', $words, '-'),
    @('rows', 'list=High,Medium,Low desc', $words, '-'),
    @('rows', 'list=Sun,Mon,Tue,Wed,Thu,Fri,Sat asc', $days, '-'),
    @('rows', 'list=Sun,Mon,Tue,Wed,Thu,Fri,Sat desc', $days, '-'),
    @('rows', 'list=low,high asc ; values desc', $words, '-'),
    @('rows', 'font=FF0000 top', $words, $marks),
    @('rows', 'font=FF0000 bottom', $words, $marks),
    @('rows', 'font=FF0000 top ; font=0000FF top', $words, $marks),
    @('rows', 'font=0000FF bottom ; font=FF0000 top', $words, $marks),
    @('rows', 'font=000000 top', $words, $marks),
    @('rows', 'font=0000FF top ; values asc', $words, $marks),
    @('rows', 'fill=FF0000 top ; fill=0000FF bottom', $words, $marks),
    @('rows', 'icon=1 top', $numbers, '-'),
    @('rows', 'icon=1 bottom', $numbers, '-'),
    @('rows', 'icon=3 top', $numbers, '-'),
    @('rows', 'icon=2 top ; icon=3 top', $numbers, '-'),
    @('rows', 'icon=3 top ; values desc', $numbers, '-'),
    @('cols', 'values asc', '3 1 b 2 _ a B 1', '-'),
    @('cols', 'values desc', '3 1 b 2 _ a B 1', '-'),
    @('cols', 'list=High,Medium,Low asc', $words, '-'),
    @('cols', 'font=FF0000 top ; values asc', $words, $marks),
    @('cols', 'fill=0000FF bottom', $words, $marks),
    @('cols', 'icon=3 top ; icon=1 bottom', $numbers, '-')
)
function Bgr($hex) { $n = [Convert]::ToInt32($hex, 16); (($n -band 0xFF) -shl 16) -bor ($n -band 0xFF00) -bor (($n -shr 16) -band 0xFF) }

$x = Start-OwnExcel -Seconds 600
try {
    $book = $x.Workbooks.Add()
    $lines = @("# Written by tools/oracle/windows/sort-keys.ps1 from Excel $($x.Version) build $($x.Build).")
    foreach ($case in $cases) {
        $way, $keys, $values, $marked = $case
        $across = $way -eq 'cols'
        $s = $book.Worksheets.Add()
        $cells = $values -split ' '
        $n = $cells.Count
        $cell = { param($i, $second) if ($across) { $s.Cells(1 + $second, $i) } else { $s.Cells($i, 1 + $second) } }
        for ($i = 1; $i -le $n; $i++) {
            if ($cells[$i - 1] -ne '_') { (& $cell $i 0).Formula = $cells[$i - 1] }
            (& $cell $i 1).Formula = "$i"
        }
        $last = [char] (64 + $n)
        $line = $s.Range($(if ($across) { "A1:${last}1" } else { "A1:A$n" }))
        $all = $s.Range($(if ($across) { "A1:${last}2" } else { "A1:B$n" }))
        $fills = $keys -match 'fill='
        if ($marked -ne '-') {
            foreach ($mark in $marked -split ' ') {
                $at, $hex = $mark -split ':'
                $c = & $cell ([int] $at) 0
                if ($fills) { $c.Interior.Color = (Bgr $hex) } else { $c.Font.Color = (Bgr $hex) }
            }
        }
        if ($keys -match 'icon=') { $set = $line.FormatConditions.AddIconSetCondition(); $set.IconSet = $book.IconSets(1) }
        $s.Sort.SortFields.Clear()
        foreach ($key in $keys -split ' ; ') {
            $what, $order = $key -split ' '
            $down = if ($order -in 'desc', 'bottom') { 2 } else { 1 }
            $kind, $value = $what -split '='
            switch ($kind) {
                'values' { $s.Sort.SortFields.Add($line, 0, $down) | Out-Null }
                'list' { $s.Sort.SortFields.Add($line, 0, $down, $value) | Out-Null }
                'fill' { $f = $s.Sort.SortFields.Add($line, 1, $down); $f.SortOnValue.Color = (Bgr $value) }
                'font' { $f = $s.Sort.SortFields.Add($line, 2, $down); $f.SortOnValue.Color = (Bgr $value) }
                'icon' { $f = $s.Sort.SortFields.Add($line, 3, $down); $f.SetIcon($book.IconSets(1).Item([int] $value)) }
            }
        }
        $s.Sort.SetRange($all); $s.Sort.Header = 2; $s.Sort.MatchCase = $false
        $s.Sort.Orientation = $(if ($across) { 2 } else { 1 })
        $s.Sort.Apply()
        $after = (1..$n | ForEach-Object { (& $cell $_ 1).Text }) -join ' '
        $lines += "$way | $keys | $values | $marked => $after"
    }
    $book.Saved = $true
    [IO.File]::WriteAllLines($Out, $lines)
    "wrote $Out ($($lines.Count - 1) cases)"
} finally { Stop-OwnExcel $x }
