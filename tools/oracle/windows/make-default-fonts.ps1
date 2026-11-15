# Has Excel for Windows make default-font-{arial,aptos,meiryo}.xlsx in
# crates/zcel_io/tests/fixtures/excel-oracle (or $Out): one book per
# default font (the Normal style's), Arial 10, Aptos Narrow 11 and Meiryo
# 11, each with, on its one sheet:
#   A1  text in the default font
#   A2  bold text, otherwise the default font
#   A3  text in Calibri 11
#   A4  text in the default family at 14 points
#   B   a column 20 characters wide
# and prints what Excel makes of the font: the standard row height (in
# points) and the standard column's width in characters and points.
# Scrub them with scrub.py before committing. PowerShell 7 and a desktop
# Excel.
param(
    [string] $Out = "$PSScriptRoot\..\..\..\crates\zcel_io\tests\fixtures\excel-oracle"
)
$Out = [IO.Path]::GetFullPath($Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
trap {
    "FAILED: " + $_.Exception.Message
    $_.InvocationInfo.PositionMessage
    try { foreach ($w in @($x.Workbooks)) { $w.Close($false) } } catch {}
    $x.Quit()
    break
}

foreach ($f in @(
        @{ File = 'default-font-arial.xlsx'; Name = 'Arial'; Size = 10 },
        @{ File = 'default-font-aptos.xlsx'; Name = 'Aptos Narrow'; Size = 11 },
        @{ File = 'default-font-meiryo.xlsx'; Name = 'Meiryo'; Size = 11 })) {
    $wb = $x.Workbooks.Add()
    while ($wb.Sheets.Count -gt 1) { $wb.Sheets($wb.Sheets.Count).Delete() }
    $normal = $wb.Styles.Item('Normal').Font
    $normal.Name = $f.Name
    $normal.Size = $f.Size
    $s = $wb.Sheets(1)
    $s.Range('A1').Value2 = 'Default'
    $s.Range('A2').Value2 = 'Bold'
    $s.Range('A2').Font.Bold = $true
    $s.Range('A3').Value2 = 'Calibri'
    $s.Range('A3').Font.Name = 'Calibri'
    $s.Range('A3').Font.Size = 11
    $s.Range('A4').Value2 = 'Large'
    $s.Range('A4').Font.Size = 14
    $s.Columns(2).ColumnWidth = 20
    $wb.SaveAs("$Out\$($f.File)", 51)
    "{0}: Normal {1} {2}; row {3} pt; column {4} chars, {5} pt; B {6} chars, {7} pt" -f $f.File,
        $wb.Styles.Item('Normal').Font.Name, $wb.Styles.Item('Normal').Font.Size,
        $s.StandardHeight, $s.StandardWidth, $s.Columns(1).Width,
        $s.Columns(2).ColumnWidth, $s.Columns(2).Width
    $wb.Close($false)
}
$x.Quit()
