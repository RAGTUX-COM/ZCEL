# Has Excel for Windows enter the formulas of circular-cases.txt and prints
# what each shows and whether Excel calls it a circular reference, as a
# text fixture:
#
#   pwsh tools/oracle/windows/circular.ps1 > crates/zcel_core/tests/fixtures/circular.txt
#
# A line that begins with = is a formula entered in A1 of an empty sheet;
# any other is a run of entries, `B1=TRUE ; A1==IF(B1,A1,5)`, made one
# after another. The name nm stands for A1:A3. Printed are, apart by tabs,
# the formula, its value, and the cell Worksheet.CircularReference gives
# (- for none); and for a run the run itself and below it, for each entry,
# the cells that hold something and that cell. Each formula was also seen
# to give the same after CalculateFull, which the script checks.
. "$PSScriptRoot/own-excel.ps1"
$x = Start-OwnExcel -Seconds 600
try {
    $book = $x.Workbooks.Add()
    $sheet = $book.Worksheets(1)
    [void] $book.Names.Add('nm', '=' + $sheet.Name + '!$A$1:$A$3')
    function Get-Circle { $c = $sheet.CircularReference; if ($c) { $c.Address($false, $false) } else { '-' } }
    foreach ($line in Get-Content "$PSScriptRoot/circular-cases.txt" -Encoding utf8) {
        if (-not $line) { continue }
        [void] $sheet.Cells.Clear()
        if ($line.StartsWith('=')) {
            $cell = $sheet.Range('A1')
            $cell.Formula2 = $line
            $entered = "$(Format-OracleValue $cell.Value2)`t$(Get-Circle)"
            $x.CalculateFull()
            $full = "$(Format-OracleValue $cell.Value2)`t$(Get-Circle)"
            if ($full -ne $entered) { throw "$line is $entered when entered and $full when calculated" }
            "$line`t$entered"
            continue
        }
        $line
        foreach ($entry in $line -split ' ; ') {
            $i = $entry.IndexOf('=')
            $sheet.Range($entry.Substring(0, $i)).Formula2 = $entry.Substring($i + 1)
            $shown = foreach ($c in $sheet.UsedRange.Cells) {
                if ($c.Formula2 -ne '') { "$($c.Address($false, $false)):$(Format-OracleValue $c.Value2)" }
            }
            "`t$($shown -join ' ')`t$(Get-Circle)"
        }
    }
} finally { Stop-OwnExcel $x }
