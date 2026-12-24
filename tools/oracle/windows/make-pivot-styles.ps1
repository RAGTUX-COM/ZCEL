# Has Excel for Windows show the corpus's pivot table in each of its 84
# built-in PivotTable styles, and writes down what its cells look like
# (Range.DisplayFormat):
#
#   pwsh tools/oracle/windows/make-pivot-styles.ps1 [-Out dir]
#
#   pivot-styles.txt  a line for each style with its four options on, and
#                     for four of them with the options on and off in every
#                     way; the head of the file says how a line reads
#
# The default output is crates/zcel_io/tests/fixtures/excel-oracle, where
# `pivot_styles_look_as_in_excel` in crates/zcel_io/tests/excel_oracle.rs
# compares zcel's. PowerShell 7 and a desktop Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$Corpus = [IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\corpus\pivot.xlsx")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\own-excel.ps1"

# Excel rejects calls while it is busy (refreshing after an open); retry.
function Busy([scriptblock] $b) {
    for ($i = 0; $i -lt 100; $i++) {
        try { return & $b }
        catch {
            if ("$($_.Exception.Message)" -notmatch '0x80010001|0x8001010A|null-valued') { throw }
            Start-Sleep -Milliseconds 300
        }
    }
    throw 'Excel stayed busy'
}
$x = Start-OwnExcel -Seconds 1500
$lines = [Collections.Generic.List[string]]::new()

# The options `$on` (Row Headers, Column Headers, Banded Rows and Banded
# Columns) of style `$style` put on the table, and its cells written down.
function Add-Look([string] $style, [bool[]] $on) {
    $pt.TableStyle2 = $style
    $pt.ShowTableStyleRowHeaders = $on[0]
    $pt.ShowTableStyleColumnHeaders = $on[1]
    $pt.ShowTableStyleRowStripes = $on[2]
    $pt.ShowTableStyleColumnStripes = $on[3]
    $cells = foreach ($cell in $ws.Range('A3:D17').Cells) {
        $look = $cell.DisplayFormat
        $fill = if ($look.Interior.ColorIndex -eq -4142) { '-' } else { '{0:X6}' -f [int] $look.Interior.Color }
        # Top, bottom, left, right.
        $edges = foreach ($edge in 8, 9, 7, 10) {
            $line = $look.Borders.Item($edge)
            if ($line.LineStyle -eq -4142) { '-' }
            else { "$($line.LineStyle)/$($line.Weight)/{0:X6}" -f [int] $line.Color }
        }
        $font = '{0:X6}' -f [int] $look.Font.Color
        ($fill, $font, ($look.Font.Bold ? 'B' : 'n') + $edges) -join ','
    }
    $lines.Add("$style $(-join ($on | ForEach-Object { [int] $_ }))`t$($cells -join ';')")
}

try {
    $wb = Busy { $x.Workbooks.Open($Corpus, 0, $true) }
    $ws = Busy { $wb.Worksheets.Item('Pivot') }
    $pt = Busy { $ws.PivotTables(1) }
    $styles = @($wb.TableStyles | Where-Object { $_.ShowAsAvailablePivotTableStyle } | ForEach-Object { $_.Name })
    foreach ($style in $styles) { Add-Look $style $true, $true, $true, $true }
    foreach ($style in 'PivotStyleLight16', 'PivotStyleMedium10', 'PivotStyleDark5', 'PivotStyleLight22') {
        foreach ($n in 0..15) { Add-Look $style (8, 4, 2, 1 | ForEach-Object { [bool] ($n -band $_) }) }
    }
    $said = "# What Excel for Windows shows of the corpus's PivotTable (A3:D17 of",
        '# corpus/pivot.xlsx) in each built-in PivotTable style: the style; Row',
        '# Headers, Column Headers, Banded Rows and Banded Columns; then for each',
        '# cell, row by row, its fill, font colour (both BGR) and whether it is',
        '# bold, and its top, bottom, left and right borders (line/weight/BGR).',
        '# Made by make-pivot-styles.ps1.'
    [IO.File]::WriteAllText("$Out\pivot-styles.txt", (($said + $lines) -join "`n") + "`n")
    "$($lines.Count) looks"
}
finally { Stop-OwnExcel $x }
