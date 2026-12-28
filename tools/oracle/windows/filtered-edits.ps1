# What commands do to rows that a filter hides, told by Excel: a small
# list is filtered (by AutoFilter, a table's filter and an advanced
# filter), or has rows hidden by hand, and is deleted, cleared, filled and
# formatted. Prints the list after each, hidden rows with a star.
#
#   pwsh tools/oracle/windows/filtered-edits.ps1

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'own-excel.ps1')
$excel = Start-OwnExcel -Seconds 600 -PrivateDesktop

# a, b, a, b, a, c with 1 to 6; a filter leaves the rows of a. Below it
# three cells, the middle one in a row hidden by hand.
function New-List([string] $by) {
    $s = $book.Worksheets.Add()
    $rows = 'k|v', 'a|1', 'b|2', 'a|3', 'b|4', 'a|5', 'c|6'
    for ($i = 0; $i -lt $rows.Count; $i++) {
        $key, $value = $rows[$i].Split('|')
        $s.Cells.Item($i + 1, 1).Formula = $key
        $s.Cells.Item($i + 1, 2).Formula = $value
    }
    10..12 | ForEach-Object { $s.Cells.Item($_, 2).Formula = "$_" }
    switch ($by) {
        'filter' { [void]$s.Range('A1:B7').AutoFilter(1, 'a') }
        'table' {
            $table = $s.ListObjects.Add(1, $s.Range('A1:B7'), $null, 1)
            [void]$table.Range.AutoFilter(1, 'a')
        }
        'advanced' {
            $s.Range('H1').Formula = 'k'
            $s.Range('H2').Formula = 'a'
            [void]$s.Range('A1:B7').AdvancedFilter(1, $s.Range('H1:H2'))
        }
        'hand' { 3, 5, 7 | ForEach-Object { $s.Rows.Item($_).Hidden = $true } }
    }
    $s.Rows.Item(11).Hidden = $true
    $s
}

function Show-List([string] $what, $s) {
    $rows = 1..13 | ForEach-Object {
        $star = if ($s.Rows.Item($_).Hidden) { '*' } else { '' }
        $bold = if ($s.Cells.Item($_, 2).Font.Bold) { '!' } else { '' }
        $star + (($s.Cells.Item($_, 1).Formula, $s.Cells.Item($_, 2).Formula, $s.Cells.Item($_, 3).Formula) -join ',') + $bold
    }
    '{0}: {1}' -f $what, ($rows -join ' | ')
}

$edits = [ordered]@{
    'delete rows'         = { param($s) [void]$s.Range('A2:A6').EntireRow.Delete() }
    'delete a hidden row' = { param($s) [void]$s.Range('A3').EntireRow.Delete() }
    'rows below'          = { param($s) [void]$s.Range('A10:A12').EntireRow.Delete() }
    'delete cells'        = { param($s) [void]$s.Range('A2:B6').Delete(-4162) }
    'clear contents'      = { param($s) [void]$s.Range('B2:B6').ClearContents() }
    'clear all'           = { param($s) [void]$s.Range('B2:B6').Clear() }
    'clear a column'      = { param($s) [void]$s.Columns.Item(2).ClearContents() }
    'enter in all'        = { param($s) $s.Range('C2:C6').Value2 = 9 }
    'fill down'           = { param($s) $s.Range('C2').Formula = '=B2*2'; [void]$s.Range('C2:C6').FillDown() }
    'bold'                = { param($s) $s.Range('B2:B6').Font.Bold = $true }
    'bold column'         = { param($s) $s.Columns.Item(2).Font.Bold = $true }
}

try {
    $excel.DisplayAlerts = $false
    $book = $excel.Workbooks.Add()
    foreach ($by in 'filter', 'table', 'advanced', 'hand') {
        foreach ($name in $edits.Keys) {
            $sheet = New-List $by
            try {
                & $edits[$name] $sheet
                Show-List "$by, $name" $sheet
            } catch {
                "$by, ${name}: $($_.Exception.Message)"
            }
        }
    }
    $book.Close($false)
} finally {
    Stop-OwnExcel $excel
}
