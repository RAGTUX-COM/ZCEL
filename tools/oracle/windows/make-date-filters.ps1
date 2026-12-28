# Has Excel for Windows make date-filters.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out):
#
#   pwsh tools/oracle/windows/make-date-filters.ps1 [-Out dir]
#
# One sheet for each AutoFilter by groups of dates (years, months, days,
# hours, minutes and seconds, with and without text and empty cells), for
# headings without a dropdown button, for the sorts Excel remembers (a
# filter's own, a table's and that of a plain block, by values, colours,
# icons and a list) and for cells holding empty text. The sheet "Shown"
# says which rows of each Excel shows.
#
# With -Check, Excel opens files zcel saved from it, filters again and
# compares the rows that show with that sheet, and the sorts it remembers
# are listed. Exits 1 when a row differs.
#
#   pwsh tools/oracle/windows/make-date-filters.ps1 -Check saved.xlsx [...]
#
# Empty cells beside groups of dates are left out: Excel writes that filter
# (`<xlrd2:filter blank="1"/>`) and then calls its own file damaged.
#
# crates/zcel_io/tests/silent_losses.rs reads it. Scrub the file with
# scrub.py before committing. PowerShell 7 and a desktop Excel.
[CmdletBinding(PositionalBinding = $false)]
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle",
    [switch] $Check,
    [Parameter(ValueFromRemainingArguments)] [string[]] $Files
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 600
$m = [Type]::Missing
$failures = 0

# Dates under several formats, numbers and times that are no dates, text
# and an empty cell, in A2:A16; the row's number beside each.
function Source($ws) {
    $ws.Range('A1').Value2 = 'When'
    $ws.Range('B1').Value2 = 'Row'
    $rows = @(
        @(45292, 'yyyy-mm-dd'), @(45293.5, 'yyyy-mm-dd hh:mm'), @(45293.5211805556, 'yyyy-mm-dd'),
        @(45351, 'd mmm yyyy'), @(45292, 'General'), @(45292, '#,##0'), @(0.5, 'hh:mm'),
        @(45658, 'yyyy'), @(45658, 'mmm'), @(44927.25, '[h]:mm'), @(44927, 'dddd'), @(60, 'yyyy-mm-dd'))
    for ($i = 0; $i -lt $rows.Count; $i++) {
        $ws.Cells($i + 2, 1).NumberFormat = $rows[$i][1]
        $ws.Cells($i + 2, 1).Value2 = [double] $rows[$i][0]
    }
    $ws.Range('A14').NumberFormat = '@'
    $ws.Range('A14').Value2 = '2024-01-01'
    $ws.Range('A15').Value2 = 'apple'
    foreach ($r in 2..16) { $ws.Cells($r, 2).Value2 = [double] $r }
}

function Shown($ws) { @(2..16 | Where-Object { -not $ws.Rows($_).Hidden }) -join ' ' }

$filters = [ordered]@{
    'Year'    = { param($r) $r.AutoFilter(1, $m, 7, @(0, '1/1/2024')) }
    'Month'   = { param($r) $r.AutoFilter(1, $m, 7, @(1, '1/15/2024')) }
    'Day'     = { param($r) $r.AutoFilter(1, $m, 7, @(2, '1/2/2024')) }
    'Hour'    = { param($r) $r.AutoFilter(1, $m, 7, @(3, '1/2/2024 12:00:00')) }
    'Minute'  = { param($r) $r.AutoFilter(1, $m, 7, @(4, '1/2/2024 12:30:00')) }
    'Second'  = { param($r) $r.AutoFilter(1, $m, 7, @(5, '1/2/2024 12:30:30')) }
    'Several' = { param($r) $r.AutoFilter(1, @('apple'), 7, @(0, '1/1/2025', 1, '2/1/2024', 0, '1/1/1900')) }
    'Texts'   = { param($r) $r.AutoFilter(1, @('2024-01-01', '45,292'), 7) }
    'Buttons' = { param($r) [void] $r.AutoFilter(1, $m, 7, @(0, '1/1/2023'), $false); $r.AutoFilter(2, $m, 1, $m, $false) }
}

try {
    if ($Check) {
        foreach ($file in $Files) {
            $wb = $x.Workbooks.Open([IO.Path]::GetFullPath($file), 0, $true)
            $says = $wb.Sheets('Shown')
            for ($r = 1; $says.Cells($r, 1).Text; $r++) {
                $ws = $wb.Sheets($says.Cells($r, 1).Text)
                $was = Shown $ws
                $ws.AutoFilter.ApplyFilter()
                $now = Shown $ws
                $ok = $was -eq $says.Cells($r, 2).Text -and $now -eq $was
                if (-not $ok) { $failures++ }
                '{0,-6} {1,-8} {2} / {3}' -f $(if ($ok) { 'OK' } else { 'DIFFER' }), $ws.Name, $was, $now
            }
            foreach ($sort in @($wb.Sheets('Sorted').AutoFilter.Sort, $wb.Sheets('Table').ListObjects(1).Sort, $wb.Sheets('Block').Sort)) {
                $keys = @($sort.SortFields | ForEach-Object { "$($_.Key.Address($false, $false)) on $($_.SortOn) order $($_.Order) list $($_.CustomOrder)" })
                "sort, case $($sort.MatchCase): $($keys -join '; ')"
            }
            $e = $wb.Sheets('Empty text')
            "empty text: $($e.Range('B1').Value2) counted, $($e.Range('B2').Value2)"
            $wb.Close($false)
        }
    } else {
        $wb = $x.Workbooks.Add()
        while ($wb.Sheets.Count -lt $filters.Count + 5) { [void] $wb.Sheets.Add($m, $wb.Sheets($wb.Sheets.Count)) }
        $i = 1
        $shown = [ordered]@{}
        foreach ($name in $filters.Keys) {
            $ws = $wb.Sheets($i); $i++
            $ws.Name = $name
            Source $ws
            [void] (& $filters[$name] $ws.Range('A1:B16'))
            $shown[$name] = Shown $ws
        }

        # The filter's own sort: by a colour, then a list, capitals apart.
        $ws = $wb.Sheets($i); $i++; $ws.Name = 'Sorted'
        Source $ws
        $ws.Range('A5').Interior.Color = 255
        [void] $ws.Range('A1:B16').AutoFilter()
        $sort = $ws.AutoFilter.Sort
        $field = $sort.SortFields.Add($ws.Range('A1:A16'), 1, 1)
        $field.SortOnValue.Color = 255
        [void] $sort.SortFields.Add($ws.Range('B1:B16'), 0, 1, '9,8,7')
        $sort.MatchCase = $true
        $sort.Header = 1
        $sort.Apply()

        $ws = $wb.Sheets($i); $i++; $ws.Name = 'Table'
        Source $ws
        $table = $ws.ListObjects.Add(1, $ws.Range('A1:B16'), $null, 1)
        [void] $table.Range.AutoFilter(1, @('apple'), 7, @(0, '1/1/2024'))
        [void] $table.Sort.SortFields.Add($ws.Range('B1:B16'), 0, 2)
        $table.Sort.Header = 1
        $table.Sort.Apply()

        # A plain block sorted from left to right.
        $ws = $wb.Sheets($i); $i++; $ws.Name = 'Block'
        foreach ($c in 1..4) { $ws.Cells(3, $c).Value2 = [double] $c }
        $sort = $ws.Sort
        [void] $sort.SortFields.Add($ws.Range('A3:D3'), 0, 2)
        $sort.SetRange($ws.Range('A3:D3'))
        $sort.Header = 2
        $sort.Orientation = 2
        $sort.Apply()

        $ws = $wb.Sheets($i); $i++; $ws.Name = 'Empty text'
        $ws.Range('A1:A3').Value2 = "'"
        $ws.Range('A3').Font.Bold = $true
        $ws.Range('B1').Formula = '=COUNTA(A1:A4)'
        $ws.Range('B2').Formula = '=ISBLANK(A2)'

        $ws = $wb.Sheets($i); $ws.Name = 'Shown'
        $r = 1
        foreach ($name in $shown.Keys) {
            $ws.Cells($r, 1).NumberFormat = '@'; $ws.Cells($r, 2).NumberFormat = '@'
            $ws.Cells($r, 1).Value2 = $name; $ws.Cells($r, 2).Value2 = $shown[$name]
            $r++
        }
        $wb.RemovePersonalInformation = $true
        $wb.SaveAs("$Out\date-filters.xlsx", 51)
        $wb.Close($false)
        'date-filters.xlsx'
        $shown.GetEnumerator() | ForEach-Object { "$($_.Key): $($_.Value)" }
    }
} finally {
    Stop-OwnExcel $x
}
if ($failures) { exit 1 }
