# What Excel makes of references when cells are cut and pasted over
# others: `Range.Cut(destination)` run over COM on a sheet whose A1:F12
# holds 1 and whose column J holds `=SUM(reference)` for each reference
# of a case.
#
#     pwsh tools/oracle/windows/cut-over.ps1
#
# writes crates/zcel_core/tests/oracle/cut-over.txt, a case a line:
#   cut A1 to B1 | B1->#REF! B1:B2->B1:B2 ...
#       each reference and what it became
#   inside | cut A1:A3 to B1 | A1==B1*2 ... => B1==#REF!*2 ...
#       formulas in the cells cut, and as they land
#   names | cut A1:A2 to B1 | NameA=$B$1 ... => NameA=#REF! ...
#       names of the workbook, without their sheet
#   sheets | cut A1:A2 to B1 | Here!A1->There!B1 / There!B1 ...
#       cut from the sheet Here to the sheet There: each reference as a
#       formula on Here and one on There have it afterwards
# `crates/zcel/src/state/cut_over.rs` cuts and pastes the same cells in
# zcel and compares. It needs a desktop Excel, which stays hidden, and
# it closes only the Excel it started.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\tests\oracle\cut-over.txt"
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$Out = [IO.Path]::GetFullPath($Out)

$near = @('B1', 'B1:B2', 'A1:B1', 'B1:B3', 'B:B', '1:1', 'B2', 'B1:C1', '$B$1', '$A$1:B$1', 'A1:A2', 'B3', 'B2:B3', 'A2', 'B1:B5', 'A1:C3')
$cases = @(
    @('A1', 'B1', $near), @('A1:A2', 'B1', $near), @('A1:A2', 'B2', $near), @('B1:B2', 'B2', $near),
    @('A1:A3', 'B1', $near), @('A5', 'B3', $near), @('A5', 'B2', $near), @('A5:A6', 'B5', $near), @('A8', 'B1', $near),
    @('A8:B8', 'B5', @('B1:B5', 'B1:C5', 'C1:C5', 'B5:B6', 'B4:C5', 'A5:D5', 'B5:C5', 'B5:D5', 'A5:C5')),
    @('A8:A9', 'C5', @('B1:C5', 'C1:C5', 'C5:D6', 'C3:D5', 'C5:C7', 'C6:C7', 'C4:C6')),
    @('A8:C9', 'A5', @('B1:B5', 'A1:C5', 'A1:C6', 'A1:D5', 'B6:B8', 'A6:C7', 'B5:B6', 'A4:C7')),
    @('B5', 'B8', @('B1:B5', 'B5:B6', 'B5:C5', 'B3:B7', 'B5:B10', 'B1:B8', 'B8:B9', 'B6:B8', 'B7:B8', 'B5', 'B4:C5')),
    @('B1', 'B8', @('B1:B5', 'B1:C1', 'B1:B10', 'B1:B8', 'B1:B2')),
    @('B5', 'B2', @('B1:B5', 'B3:B5', 'B5:B7', 'B2:B5', 'B2:B3')),
    @('B5', 'D5', @('B1:B5', 'A5:B5', 'B5:C5', 'B5:E5', 'A5:D5', 'A5:C5', '$B5:E$5')),
    @('E5', 'C5', @('A5:E5', 'D5:E5', 'E5:F5', 'C5:E5', 'B5:C5')),
    @('B5', 'D7', @('B1:B5', 'A5:B5', 'B5:C5', 'B5:B6')),
    @('B5:C5', 'B8', @('B1:B5', 'B1:C5', 'B1:D5', 'C3:C5', 'B5:C6', 'B5:C5')),
    @('B4:B5', 'B8', @('B1:B5', 'B1:B4', 'B5:B7', 'B3:B6', 'B4:B6', 'B5:B6', 'B2:B4')),
    @('B1:B2', 'B4', @('B1:B4', 'B1:B5', 'B1:B3', 'B2:B4', 'B2:B6')),
    @('B2:B4', 'B3', @('B1:B5', 'B1:B2', 'B4:B6', 'B5:B6', 'B3:B4', 'B2:B5', 'B4:B5', 'B1:B3')),
    @('B3:B4', 'B2', @('B1:B5', 'B1:B2', 'B4:B6', 'B2:B3', 'B1:B3', 'B2:B5', 'B4:B5', 'B3:B6')),
    @('B2:C3', 'C3', @('B1:C5', 'B2:C5', 'B2:D4', 'A1:C3', 'C3:D4', 'D4:E5', 'C4:D4', 'B3:C4')),
    @('A1:B2', 'D4', @('A1:B5', 'A1:E2', 'A1:B2', 'D4:E6', 'D3:E4', 'C4:D5', 'D4:E5', 'E5'))
)

function Write-Refs($sheet, $refs) { $i = 1; foreach ($r in $refs) { $sheet.Cells($i, 10).Formula = "=SUM($r)"; $i++ } }
function Read-Ref($sheet, $i) { $f = $sheet.Cells($i, 10).Formula; $f.Substring(5, $f.Length - 6) }

$x = Start-OwnExcel -Seconds 600
try {
    $book = $x.Workbooks.Add()
    $lines = @("# Written by tools/oracle/windows/cut-over.ps1 from Excel $($x.Version) build $($x.Build).")
    foreach ($case in $cases) {
        $from, $to, $refs = $case
        $s = $book.Worksheets.Add()
        $s.Range('A1:F12').Value2 = 1
        Write-Refs $s $refs
        $s.Range($from).Cut($s.Range($to)) | Out-Null
        $got = @(); $i = 1
        foreach ($r in $refs) { $got += "$r->$(Read-Ref $s $i)"; $i++ }
        $lines += "cut $from to $to | " + ($got -join ' ')
    }
    # Formulas in the cells cut.
    $s = $book.Worksheets.Add()
    $s.Range('A1:F12').Value2 = 1
    $inside = [ordered] @{ A1 = '=B1*2'; A2 = '=SUM(B1:B2)'; A3 = '=A1+C1'; A4 = '=SUM(B1:B5)'; A5 = '=SUM(A1:A2)+B4+$B$9' }
    foreach ($cell in $inside.Keys) { $s.Range($cell).Formula = $inside[$cell] }
    $s.Range('A1:A5').Cut($s.Range('B1')) | Out-Null
    $lines += 'inside | cut A1:A5 to B1 | ' + (($inside.Keys | ForEach-Object { "$_=$($inside[$_])" }) -join ' ') + ' => ' +
        ((1..5 | ForEach-Object { "B$_=$($s.Range("B$_").Formula)" }) -join ' ')
    # Names.
    $s = $book.Worksheets.Add(); $s.Name = 'Named'
    $s.Range('A1:F12').Value2 = 1
    $names = [ordered] @{ NameA = '$B$1'; NameB = '$B$1:$B$3'; NameC = '$A$1'; NameD = '$A$1:$A$3'; NameE = '$B$2:$B$3'; NameF = '$B$1:$B$2' }
    foreach ($n in $names.Keys) { $book.Names.Add($n, "=Named!$($names[$n])") | Out-Null }
    $s.Range('A1:A2').Cut($s.Range('B1')) | Out-Null
    $lines += 'names | cut A1:A2 to B1 | ' + (($names.Keys | ForEach-Object { "$_=$($names[$_])" }) -join ' ') + ' => ' +
        (($names.Keys | ForEach-Object { "$_$($book.Names.Item($_).RefersTo.Replace('Named!', ''))" }) -join ' ')
    # From one sheet to another.
    $s = $book.Worksheets.Add(); $s.Name = 'Here'; $t = $book.Worksheets.Add(); $t.Name = 'There'
    $s.Range('A1:F12').Value2 = 1; $t.Range('A1:F12').Value2 = 2
    $refs = @('Here!A1', 'Here!A1:A3', 'Here!A1:B1', 'Here!A1:A2', 'Here!A2:A5', 'Here!A1:B3', 'There!B1', 'There!B1:B2', 'There!B1:B3', 'There!B2:B3', 'There!A1:B1', 'There!B1:C1')
    Write-Refs $s $refs; Write-Refs $t $refs
    $s.Range('A1:A2').Cut($t.Range('B1')) | Out-Null
    $got = @(); $i = 1
    foreach ($r in $refs) { $got += "$r->$(Read-Ref $s $i) / $(Read-Ref $t $i)"; $i++ }
    $lines += 'sheets | cut A1:A2 to B1 | ' + ($got -join '  ')
    $book.Saved = $true
    [IO.File]::WriteAllLines($Out, $lines)
    "wrote $Out ($($lines.Count - 1) cases)"
} finally { Stop-OwnExcel $x }
