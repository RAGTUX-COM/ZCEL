# Records the sheets Excel's Forecast Sheet makes
# (`Workbook.CreateForecastSheet`) into forecast-sheet.txt beside the
# tests of zcel_core (or $Out). A line `S` is a cell of the source sheet
# and its number format, `O` the options (an empty one was left out), and
# `R` a cell of the sheet made, with its formula, number format and value;
# `T` is a table with its style, `C` a chart's series with its kind.
param([string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_core\src\book\forecast_sheet\excel.txt")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"
$x = Start-OwnExcel -Seconds 200
$lines = [Collections.Generic.List[string]]::new()
$lines.Add('# Made by tools/oracle/windows/forecast-sheet.ps1.')
$m = [Type]::Missing
function Months($n, $y = 2024, $month = 1, $day = 1, $step = 1) {
    0..($n - 1) | ForEach-Object { [datetime]::new($y, $month, $day).AddMonths($_ * $step).ToOADate() }
}
function Sales($n) { 0..($n - 1) | ForEach-Object { [math]::Round(100 + 2 * $_ + 15 * [math]::Sin($_ * [math]::PI / 6) + (($_ * 7) % 5), 1) } }
function Serial($v) { if ($null -eq $v) { $m } else { [datetime]::FromOADate($v) } }
function Case($name, $dates, $values, $heads, $formats, $o) {
    $b = $x.Workbooks.Add()
    while ($b.Worksheets.Count -gt 1) { [void] $b.Worksheets.Item(2).Delete() }
    $s = $b.Worksheets.Item(1)
    $row = 1
    if ($heads) { $s.Range('A1').Value2 = $heads[0]; $s.Range('B1').Value2 = $heads[1]; $row = 2 }
    for ($i = 0; $i -lt $dates.Count; $i++) {
        $s.Cells.Item($row + $i, 1).Value2 = [double] $dates[$i]
        if ($null -ne $values[$i]) { $s.Cells.Item($row + $i, 2).Value2 = [double] $values[$i] }
    }
    $end = $row + $dates.Count - 1
    if ($formats) { $s.Range("A${row}:A$end").NumberFormat = $formats[0]; $s.Range("B${row}:B$end").NumberFormat = $formats[1] }
    $first = if ($heads -and -not $o.noheads) { 1 } else { $row }
    $given = 'start', 'end', 'confidence', 'season', 'fill', 'kind', 'chart', 'stats'
    $lines.Add("=== $name")
    foreach ($c in $s.UsedRange.Cells) { if ($c.Formula -ne '') { $lines.Add("S`t$($c.Address($false,$false))`t$($c.Formula)`t$($c.NumberFormat)") } }
    $lines.Add("O`tA${first}:A$end`tB${first}:B$end`t" + (($given | ForEach-Object { "$($o[$_])" }) -join "`t"))
    $a = @($s.Range("A${first}:A$end"), $s.Range("B${first}:B$end"), (Serial $o.start), (Serial $o.end))
    foreach ($k in $given[2..7]) { $a += if ($null -eq $o[$k]) { $m } else { $o[$k] } }
    try {
        [void] [System.__ComObject].InvokeMember('CreateForecastSheet', [Reflection.BindingFlags]::InvokeMethod, $null, $b, [object[]] $a)
        $f = $b.ActiveSheet
        foreach ($c in $f.UsedRange.Cells) {
            if ($c.Formula -ne '') { $lines.Add("R`t$($c.Address($false,$false))`t$($c.Formula)`t$($c.NumberFormat)`t$($c.Value2)") }
        }
        foreach ($t in $f.ListObjects) { $lines.Add("T`t$($t.Range.Address($false,$false))`t$($t.TableStyle.Name)") }
        foreach ($co in $f.ChartObjects()) { foreach ($q in $co.Chart.SeriesCollection()) { $lines.Add("C`t$($q.ChartType)`t$($q.Formula)") } }
    } catch { $lines.Add("E`t$($_.Exception.InnerException.Message)") }
    $b.Close($false)
}
try {
    $H = 'Month', 'Sales'
    $F = 'm/d/yyyy', '#,##0.0'
    $v = Sales 24
    Case 'months' (Months 24) $v $H $F @{ end = 46174 }
    Case 'no headings' (1..24) $v $null $null @{ end = 30; season = 6 }
    Case 'headings left out' (Months 24) $v $H $F @{ end = 46082; season = 12; noheads = 1 }
    Case 'columns' (45300..45323) $v ('Day', 'Count') $null @{ start = 45318; end = 45330; confidence = 0.8; season = 7; fill = 0; kind = 1; chart = 1; stats = $true }
    Case 'lines from earlier' (45300..45323) $v ('Day', 'Count') ('d-mmm', '$#,##0.00') @{ start = 45318; end = 45330; confidence = 0.9; season = 7; stats = $true }
    $gaps = @(1..24 | Where-Object { $_ -notin 6, 12, 13 }); $gv = @($gaps | ForEach-Object { $v[$_ - 1] })
    Case 'gaps' $gaps $gv $null $null @{ end = 27.5; confidence = 0.99; season = 0 }
    Case 'gaps as zeros' $gaps $gv $null $null @{ end = 27; season = 0; fill = 0 }
    $twice = 3, 1, 1, 2, 4, 5, 5, 5, 6, 7, 8, 9, 10, 11, 12
    foreach ($k in 1..7) { Case "repeated $k" $twice (Sales 15) ('T', 'V') $null @{ end = 14; season = 1; kind = $k } }
    Case 'gaps in months' (@(Months 24) | Where-Object { $_ -ne 45474 -and $_ -ne 45505 }) (Sales 22) $H $F @{ end = 46100; season = 12 }
    Case 'month ends' (0..23 | ForEach-Object { [datetime]::new(2024, 1, 1).AddMonths($_ + 1).AddDays(-1).ToOADate() }) $v $H $F @{ end = 46203; season = 12 }
    Case 'quarters' (Months 16 2020 1 1 3) (Sales 16) $H $F @{ end = 45658; season = 4 }
    Case 'weeks' (0..19 | ForEach-Object { 45300 + 7 * $_ }) (Sales 20) $H $F @{ end = 45470; season = 4 }
    Case 'no end' (Months 24) $v $H $F @{ season = 12 }
    Case 'columns to the end' (45300..45323) $v $null $null @{ end = 45326; season = 7; chart = 1 }
    Case 'an empty value' (1..12) (5, 6, 7, $null, 9, 10, 11, 12, 13, 14, 15, 16) $null $null @{ end = 14; season = 0 }
} finally {
    Stop-OwnExcel $x
}
[void] (New-Item -ItemType Directory -Force (Split-Path $Out))
[IO.File]::WriteAllText([IO.Path]::GetFullPath($Out), ($lines -join "`n") + "`n")
