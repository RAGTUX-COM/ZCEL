# Has Excel for Windows make the runs of entries of circular-runs-cases.txt
# on two sheets, Sheet1 and Two, and prints what the sheets show after each
# and which circular references Excel reports, as a text fixture:
#
#   pwsh tools/oracle/windows/circular-runs.ps1 > crates/zcel_core/tests/fixtures/circular-runs.txt
#
# A run is written as in circular-cases.txt, `Two!A1=` naming a cell of the
# other sheet. `@iterate 5 0.001` turns iterative calculation on with so many
# iterations and so great a change, `@noiterate` turns it off, and `@calc`
# is F9. The name sw stands for Sheet1!C1=1 and two for Two!A1:A3. Printed
# are the run and below it, for each entry, the cells with something in them
# and Worksheet.CircularReference of both sheets (- for none).
. "$PSScriptRoot/own-excel.ps1"
$x = Start-OwnExcel -Seconds 600
$was = $null
try {
    foreach ($line in Get-Content "$PSScriptRoot/circular-runs-cases.txt" -Encoding utf8) {
        if (-not $line) { continue }
        $book = $x.Workbooks.Add()
        $one = $book.Worksheets(1)
        $two = $book.Worksheets.Add([Type]::Missing, $one)
        $two.Name = 'Two'
        $one.Activate()
        if (-not $was) { $was = $x.Iteration, $x.MaxIterations, $x.MaxChange }
        $x.Iteration = $false
        [void] $book.Names.Add('sw', '=Sheet1!$C$1=1')
        [void] $book.Names.Add('two', '=Two!$A$1:$A$3')
        $line
        foreach ($entry in $line -split ' ; ') {
            if ($entry -match '^@iterate (\S+) (\S+)') {
                # Last, or it iterates with what was set before.
                $x.MaxIterations = [int] $Matches[1]
                $x.MaxChange = [double] $Matches[2]
                $x.Iteration = $true
            } elseif ($entry -eq '@noiterate') {
                $x.Iteration = $false
            } elseif ($entry -eq '@calc') {
                $x.Calculate()
            } else {
                $i = $entry.IndexOf('=')
                $to = $entry.Substring(0, $i)
                $sheet = $one
                if ($to.StartsWith('Two!')) { $sheet = $two; $to = $to.Substring(4) }
                $sheet.Range($to).Formula2 = $entry.Substring($i + 1)
            }
            $shown = foreach ($sheet in $one, $two) {
                $before = if ($sheet.Name -eq 'Two') { 'Two!' } else { '' }
                foreach ($c in $sheet.UsedRange.Cells) {
                    if ($null -ne $c.Value2 -or $c.HasFormula) {
                        "$before$($c.Address($false, $false)):$(Format-OracleValue $c.Value2)"
                    }
                }
            }
            $circles = foreach ($sheet in $one, $two) {
                $c = $sheet.CircularReference
                if ($c) { $c.Address($false, $false) } else { '-' }
            }
            "`t$($shown -join ' ')`t$($circles -join ',')"
        }
        $book.Close($false)
    }
} finally {
    if ($was) { try { $x.MaxIterations = $was[1]; $x.MaxChange = $was[2]; $x.Iteration = $was[0] } catch {} }
    Stop-OwnExcel $x
}
